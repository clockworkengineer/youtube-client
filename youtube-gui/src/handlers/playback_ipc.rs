//! Background MPV IPC synchronization loop (SRP).
//!
//! Polls live MPV playback progress, pause state, SponsorBlock auto-skip, confirmed
//! resume seeks, and queue auto-advance without blocking the GUI thread.

use eframe::egui;
use std::sync::{Arc, Mutex, mpsc::Sender};

use crate::handlers::playback::handle_playback_action;
use crate::handlers::playback_diagnostics::{handle_mpv_process_exit, poll_child_exit};
use crate::types::{AppState, PendingAction, PlayerCommand, lock_state};

/// Background polling loop that syncs playback progress, pause state, SponsorBlock auto-skip,
/// and auto-next from a live MPV IPC pipe. Never tears down GUI transport controls while the
/// MPV OS process is still running.
#[allow(clippy::too_many_arguments)]
pub(crate) fn spawn_mpv_ipc_sync_loop(
    state: Arc<Mutex<AppState>>,
    audio_tx: Sender<PlayerCommand>,
    ctx: egui::Context,
    child_arc: Arc<Mutex<std::process::Child>>,
    pipe_path: String,
    video_id: String,
    initial_target: String,
    title: String,
    channel_title: Option<String>,
    thumbnail_url: Option<String>,
) {
    tokio::spawn(async move {
        let ipc = youtube_client_lib::MpvIpcClient::new(pipe_path.clone());
        let mut last_save = std::time::Instant::now();
        let mut eof_dispatched = false;

        // Wait for MPV to finish script initialization and open its IPC server,
        // exiting early only if another session replaced this pipe or the MPV process exited.
        loop {
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
            let still_active = lock_state(&state).player_state.mpv_pipe_path.as_deref()
                == Some(pipe_path.as_str());
            if !still_active {
                return;
            }
            if let Some(exit_opt) = poll_child_exit(&child_arc) {
                handle_mpv_process_exit(&state, &audio_tx, &ctx, &pipe_path, exit_opt);
                return;
            }
            if ipc.poll_snapshot().is_ok() {
                break;
            }
        }

        loop {
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;

            let still_active = lock_state(&state).player_state.mpv_pipe_path.as_deref()
                == Some(pipe_path.as_str());
            if !still_active {
                return;
            }

            if let Some(exit_opt) = poll_child_exit(&child_arc) {
                handle_mpv_process_exit(&state, &audio_tx, &ctx, &pipe_path, exit_opt);
                return;
            }

            match ipc.poll_snapshot() {
                Ok(snap) => {
                    let pos_opt = snap.time_pos;
                    let dur_opt = snap.duration;
                    let paused_opt = snap.paused;
                    let eof = snap.eof_reached.unwrap_or(false);
                    let mpv_path = snap.path;

                    let active_vid = lock_state(&state)
                        .player_state
                        .current_video_id
                        .clone()
                        .unwrap_or_else(|| video_id.clone());

                    // Ignore transient property reads from the outgoing track while `loadfile` is switching media
                    if let Some(ref loaded_path) = mpv_path {
                        let matches_initial =
                            active_vid == video_id && loaded_path == &initial_target;
                        if !matches_initial && !loaded_path.contains(&active_vid) {
                            continue;
                        }
                    }

                    let mut pending_seek_target: Option<f64> = None;
                    let mut sb_seek_target: Option<f64> = None;
                    let mut dispatch_next = false;

                    {
                        let mut s = lock_state(&state);
                        if let Some(mut pos) = pos_opt {
                            s.player_state.mpv_stream_failures = 0;
                            if let Some((ref seek_vid, target_sec)) =
                                s.player_state.pending_mpv_seek
                            {
                                if seek_vid == &active_vid {
                                    pending_seek_target = Some(target_sec);
                                    pos = target_sec;
                                }
                            }
                            s.player_state.position_secs = pos as f32;
                        }
                        if let Some(dur) = dur_opt {
                            s.player_state.duration_secs = dur as f32;
                        }
                        if let Some(paused) = paused_opt {
                            s.player_state.playing = !paused;
                        }

                        // Live SponsorBlock auto-skip over MPV IPC
                        if pos_opt.is_some() && !eof && pending_seek_target.is_none() {
                            let cur_pos = s.player_state.position_secs as f64;
                            let sb_hit = s.sponsor_segments.get(&active_vid).and_then(|segs| {
                                segs.iter()
                                    .find(|seg| {
                                        cur_pos >= seg.start_secs
                                            && cur_pos < (seg.end_secs - 0.5)
                                            && seg.end_secs > seg.start_secs
                                    })
                                    .map(|seg| {
                                        (seg.category.display_name().to_string(), seg.end_secs)
                                    })
                            });
                            if let Some((cat_name, end_secs)) = sb_hit {
                                s.player_state.position_secs = end_secs as f32;
                                sb_seek_target = Some(end_secs);
                                s.set_toast(format!("🛡 SponsorBlock skipped {cat_name}"), false);
                            }
                        }

                        let pos = s.player_state.position_secs;
                        let dur = s.player_state.duration_secs;
                        let cur_title = if !s.player_state.current_title.is_empty() {
                            Some(s.player_state.current_title.clone())
                        } else {
                            Some(title.clone())
                        };
                        let (cur_channel, cur_thumb) = if let Some(q) =
                            s.queue.current().filter(|q| q.video_id == active_vid)
                        {
                            (
                                Some(q.channel_title.clone()).filter(|c| !c.is_empty()),
                                Some(q.thumbnail_url.clone()).filter(|t| !t.is_empty()),
                            )
                        } else if active_vid == video_id {
                            (channel_title.clone(), thumbnail_url.clone())
                        } else {
                            (None, None)
                        };

                        s.record_playback_progress(
                            active_vid.clone(),
                            pos,
                            dur,
                            cur_title,
                            cur_channel,
                            cur_thumb,
                        );
                        if pos > 5.0 && last_save.elapsed() > std::time::Duration::from_secs(3) {
                            last_save = std::time::Instant::now();
                            s.save_playback_positions();
                        }

                        if !eof && pos_opt.is_some() {
                            eof_dispatched = false;
                        }

                        let playing_from_queue =
                            s.queue.current().is_some_and(|q| q.video_id == active_vid);
                        if eof
                            && !eof_dispatched
                            && playing_from_queue
                            && (!s.queue.is_empty()
                                || s.queue.repeat_mode() != youtube_client_lib::RepeatMode::Off)
                        {
                            eof_dispatched = true;
                            dispatch_next = true;
                        }
                    }

                    if let Some(seek_sec) = pending_seek_target {
                        if ipc.seek_absolute(seek_sec).is_ok() {
                            let mut s = lock_state(&state);
                            if s.player_state
                                .pending_mpv_seek
                                .as_ref()
                                .is_some_and(|(v, _)| v == &active_vid)
                            {
                                s.player_state.pending_mpv_seek = None;
                            }
                        }
                    } else if let Some(seek_sec) = sb_seek_target {
                        let _ = ipc.seek_absolute(seek_sec);
                    }

                    ctx.request_repaint();
                    if dispatch_next {
                        handle_playback_action(
                            &PendingAction::PlayNextInQueue,
                            &state,
                            &audio_tx,
                            &ctx,
                        );
                    }
                }
                Err(_) => {
                    if let Some(exit_opt) = poll_child_exit(&child_arc) {
                        handle_mpv_process_exit(&state, &audio_tx, &ctx, &pipe_path, exit_opt);
                        return;
                    }
                }
            }
        }
    });
}
