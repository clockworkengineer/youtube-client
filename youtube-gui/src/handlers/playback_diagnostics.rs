//! MPV process diagnostics, exit recovery, browser fallback, and temp cache pruning (SRP + DIP).

use eframe::egui;
use std::sync::{Arc, Mutex, mpsc::Sender};
use youtube_client_lib::utils::append_to_log;

use crate::handlers::playback::handle_playback_action;
use crate::types::{ActiveBackend, AppState, PendingAction, PlayerCommand, lock_state};

/// Inspect the tail of `youtube-client.log` to diagnose why MPV failed to load a stream.
pub(crate) fn diagnose_recent_mpv_log_error(log_file: &std::path::Path) -> Option<&'static str> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(log_file).ok()?;
    let len = file.metadata().ok()?.len();
    let tail_offset = len.saturating_sub(3072);
    let _ = file.seek(SeekFrom::Start(tail_offset));
    let mut bytes = Vec::with_capacity(3072);
    let _ = file.take(3072).read_to_end(&mut bytes);
    let lower = String::from_utf8_lossy(&bytes).to_lowercase();
    if lower.contains("failed to decrypt with dpapi")
        || lower.contains("could not copy chrome cookie database")
    {
        Some(
            "Chromium cookie DB is locked/DPAPI-encrypted on Windows — set a cookies.txt file in Settings instead",
        )
    } else if lower.contains("not a bot") || lower.contains("sign in to confirm") {
        Some(
            "YouTube bot-check rate limit — export a cookies.txt file in Settings if this persists",
        )
    } else if lower.contains("private video")
        || lower.contains("video unavailable")
        || lower.contains("has been removed")
    {
        Some("video is private or unavailable on YouTube")
    } else {
        None
    }
}

/// Clean up `PlayerState` when an MPV process terminates, auto-advancing the queue if MPV
/// reached the end of the track or exited with a stream-load error on a queued playlist video.
pub(crate) fn handle_mpv_process_exit(
    state: &Arc<Mutex<AppState>>,
    audio_tx: &Sender<PlayerCommand>,
    ctx: &egui::Context,
    pipe_path: &str,
    exit_status: Option<std::process::ExitStatus>,
) {
    let exited_with_error = exit_status.is_some_and(|st| !st.success());
    let log_diagnosis = if exited_with_error {
        let log_path = lock_state(state).log_file.clone();
        diagnose_recent_mpv_log_error(&log_path)
    } else {
        None
    };
    let mut dispatch_next = false;
    let mut fallback_browser_url: Option<String> = None;
    let opener = lock_state(state).services.opener.clone();
    {
        let mut s = lock_state(state);
        if s.player_state.mpv_pipe_path.as_deref() == Some(pipe_path) {
            let pos = s.player_state.position_secs;
            let dur = s.player_state.duration_secs;
            let reached_end = dur > 0.0 && pos >= dur - 8.0;
            let failed_vid = s.player_state.current_video_id.clone();
            let pending_seek_secs = s
                .player_state
                .pending_mpv_seek
                .as_ref()
                .filter(|(v, _)| failed_vid.as_deref() == Some(v.as_str()))
                .map(|(_, sec)| *sec as f32);
            let playing_from_queue = failed_vid
                .as_deref()
                .is_some_and(|vid| s.queue.current().is_some_and(|q| q.video_id == vid));
            let has_next =
                !s.queue.is_empty() || s.queue.repeat_mode() != youtube_client_lib::RepeatMode::Off;
            let is_bot_or_cookie_err = log_diagnosis.is_some_and(|why| {
                let l = why.to_lowercase();
                l.contains("bot") || l.contains("cookie")
            });
            let failed_title = if s.player_state.current_title.is_empty() {
                "video".to_string()
            } else {
                s.player_state.current_title.clone()
            };
            let log_file = s.log_file.clone();

            s.save_playback_positions();
            s.player_state.active_backend = ActiveBackend::None;
            s.player_state.is_external_mpv = false;
            s.player_state.mpv_audio_only = false;
            if s.pro.mpv_is_docked {
                s.pro.mpv_is_docked = false;
                s.pro.stage_host.destroy_child();
            }
            s.player_state.mpv_pipe_path = None;
            s.player_state.external_child = None;
            s.player_state.playing = false;
            s.player_state.current_title.clear();
            s.player_state.current_video_id = None;
            s.player_state.position_secs = 0.0;
            s.player_state.duration_secs = 0.0;
            s.player_state.pending_mpv_seek = None;

            if reached_end && has_next && playing_from_queue {
                s.player_state.mpv_stream_failures = 0;
                dispatch_next = true;
            } else if exited_with_error {
                if let Some(ref vid) = failed_vid {
                    s.pro.resolved_streams.retain(|(k_vid, _), _| k_vid != vid);
                }
                s.player_state.mpv_stream_failures += 1;
                let reason_suffix = log_diagnosis
                    .map(|why| format!(" ({why})"))
                    .unwrap_or_default();
                if playing_from_queue
                    && has_next
                    && !is_bot_or_cookie_err
                    && s.player_state.mpv_stream_failures < 3
                {
                    append_to_log(
                        &log_file,
                        "WARN",
                        &format!(
                            "MPV failed to load '{failed_title}' (status: {exit_status:?}){reason_suffix}; skipping to next item in queue"
                        ),
                    );
                    s.set_toast(
                        format!(
                            "Skipped '{failed_title}'{reason_suffix} — playing next in queue..."
                        ),
                        true,
                    );
                    dispatch_next = true;
                } else {
                    s.player_state.mpv_stream_failures = 0;
                    append_to_log(
                        &log_file,
                        "ERROR",
                        &format!(
                            "MPV failed to open stream '{failed_title}' (status: {exit_status:?}){reason_suffix}"
                        ),
                    );
                    if is_bot_or_cookie_err {
                        if let Some(ref vid) = failed_vid {
                            if youtube_client_lib::utils::is_valid_video_id(vid) {
                                let resume_t = pending_seek_secs.unwrap_or(pos);
                                let url = if resume_t > 1.0 {
                                    format!(
                                        "https://www.youtube.com/watch?v={vid}&t={resume_t:.0}s"
                                    )
                                } else {
                                    format!("https://www.youtube.com/watch?v={vid}")
                                };
                                append_to_log(
                                    &log_file,
                                    "INFO",
                                    &format!(
                                        "Falling back to default browser after YouTube bot-check: {url}"
                                    ),
                                );
                                fallback_browser_url = Some(url);
                            }
                        }
                        if fallback_browser_url.is_some() {
                            s.set_toast(
                                format!(
                                    "YouTube bot-check blocked MPV — opened '{failed_title}' in your browser (add cookies.txt in Settings to play in MPV)."
                                ),
                                true,
                            );
                        } else {
                            s.set_toast(
                                format!(
                                    "YouTube bot-check blocked '{failed_title}' — configure browser cookies in Settings."
                                ),
                                true,
                            );
                        }
                    } else {
                        let fallback_hint = log_diagnosis
                            .map(|why| format!(": {why}"))
                            .unwrap_or_else(|| " (check youtube-client.log)".to_string());
                        s.set_toast(
                            format!("MPV failed to play '{failed_title}'{fallback_hint}"),
                            true,
                        );
                    }
                }
            } else {
                s.player_state.mpv_stream_failures = 0;
            }
            ctx.request_repaint();
        }
    }
    if let Some(url) = fallback_browser_url {
        let _ = opener.open(&url);
    }
    if dispatch_next {
        handle_playback_action(&PendingAction::PlayNextInQueue, state, audio_tx, ctx);
    }
}

/// Check whether a tracked child process has exited (`Some(Some(status))` on exit,
/// `Some(None)` on OS handle error, or `None` when the child process is still running).
pub(crate) fn poll_child_exit(
    child_arc: &Arc<Mutex<std::process::Child>>,
) -> Option<Option<std::process::ExitStatus>> {
    match child_arc.lock() {
        Ok(mut child) => match child.try_wait() {
            Ok(Some(status)) => Some(Some(status)),
            Ok(None) => None,
            Err(_) => Some(None),
        },
        Err(_) => Some(None),
    }
}

/// Prune temporary audio stream cache directory to keep at most `max_files` recent files
/// and remove any leftover `.part`, `.ytdl`, or 0-byte files.
pub(crate) fn prune_temp_audio_cache(cache_dir: &std::path::Path, max_files: usize) {
    let Ok(entries) = std::fs::read_dir(cache_dir) else {
        return;
    };

    let mut media_files: Vec<(std::path::PathBuf, std::time::SystemTime)> = Vec::new();
    for entry in entries.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_symlink() || !ft.is_file() {
            continue;
        }
        let path = entry.path();
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default();
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.len() == 0
            || ext.eq_ignore_ascii_case("part")
            || ext.eq_ignore_ascii_case("ytdl")
            || ext.eq_ignore_ascii_case("temp")
        {
            let _ = std::fs::remove_file(&path);
            continue;
        }
        if ext.eq_ignore_ascii_case("mp3") || ext.eq_ignore_ascii_case("m4a") {
            let mtime = meta.modified().unwrap_or(std::time::UNIX_EPOCH);
            media_files.push((path, mtime));
        }
    }

    if media_files.len() > max_files {
        media_files.sort_by_key(|(_, mtime)| *mtime);
        let to_remove = media_files.len() - max_files;
        for (old_path, _) in media_files.into_iter().take(to_remove) {
            let _ = std::fs::remove_file(old_path);
        }
    }
}
