//! # Background Audio Playback Worker
//!
//! Manages the Rodio audio mixer thread loop, device output initialization,
//! playback control commands, SponsorBlock auto-skip, and UI repaint triggers upon track completion.

use crate::types::{ActiveBackend, AppState, PlayerCommand, lock_state};
use eframe::egui;
use std::sync::{Arc, Mutex};
use youtube_client_lib::utils::append_to_log;

fn ensure_audio_sink(
    stream_opt: &mut Option<rodio::MixerDeviceSink>,
    sink_opt: &mut Option<rodio::Player>,
    state: &Arc<Mutex<AppState>>,
) {
    if stream_opt.is_some() {
        return;
    }
    match rodio::DeviceSinkBuilder::open_default_sink() {
        Ok(stream) => {
            let sink = rodio::Player::connect_new(stream.mixer());
            *stream_opt = Some(stream);
            *sink_opt = Some(sink);
        }
        Err(e) => {
            let mut s = lock_state(state);
            append_to_log(
                &s.log_file,
                "ERROR",
                &format!("Failed to open default audio device: {e}"),
            );
            s.set_toast(format!("Could not open audio output device: {e}"), true);
            if s.player_state.active_backend == ActiveBackend::InternalAudio {
                s.player_state.active_backend = ActiveBackend::None;
                s.player_state.playing = false;
                s.player_state.buffering = false;
                s.player_state.current_title.clear();
            }
        }
    }
}

fn start_decoded_source<R>(
    sink: &rodio::Player,
    reader: R,
    source_desc: &str,
    title: String,
    video_id: Option<String>,
    start_secs: Option<f32>,
    state: &Arc<Mutex<AppState>>,
    has_active_track: &mut bool,
) where
    R: std::io::Read + std::io::Seek + Send + Sync + 'static,
{
    match rodio::Decoder::new(reader) {
        Ok(source) => {
            use rodio::Source;
            let duration_secs = source
                .total_duration()
                .map(|d| d.as_secs_f32())
                .unwrap_or(0.0);
            let mut s = lock_state(state);
            sink.set_volume(s.player_state.volume);
            sink.set_speed(s.player_state.playback_speed.clamp(0.25, 3.0));
            sink.append(source);
            sink.play();
            *has_active_track = true;
            s.player_state.active_backend = ActiveBackend::InternalAudio;
            s.player_state.is_external_mpv = false;
            s.player_state.mpv_pipe_path = None;
            s.player_state.external_child = None;
            s.player_state.current_title = title.clone();
            s.player_state.current_video_id = video_id;
            s.player_state.playing = true;
            s.player_state.buffering = false;
            s.player_state.duration_secs = duration_secs;
            s.player_state.position_secs = 0.0;
            s.player_state.ab_loop = None;
            s.set_toast(format!("Playing: {title}"), false);

            if let Some(start) = start_secs {
                if start > 1.0 && (duration_secs == 0.0 || start < duration_secs - 3.0) {
                    let _ = sink.try_seek(std::time::Duration::from_secs_f32(start));
                    s.player_state.position_secs = start;
                }
            }
        }
        Err(e) => {
            let mut s = lock_state(state);
            append_to_log(
                &s.log_file,
                "ERROR",
                &format!("Failed to decode {source_desc}: {e}"),
            );
            s.set_toast(format!("Failed to decode audio stream: {e}"), true);
            if s.player_state.active_backend == ActiveBackend::InternalAudio {
                s.player_state.active_backend = ActiveBackend::None;
                s.player_state.playing = false;
                s.player_state.buffering = false;
                s.player_state.current_title.clear();
            }
        }
    }
}

/// Spawn the background Rodio audio thread for local audio decoding and playback.
pub fn spawn_audio_worker(
    state: Arc<Mutex<AppState>>,
    audio_tx: std::sync::mpsc::Sender<PlayerCommand>,
    audio_rx: std::sync::mpsc::Receiver<PlayerCommand>,
    ctx: egui::Context,
) {
    let rt_handle = tokio::runtime::Handle::try_current().ok();
    std::thread::spawn(move || {
        let mut stream_opt: Option<rodio::MixerDeviceSink> = None;
        let mut sink_opt: Option<rodio::Player> = None;
        let mut has_active_track = false;
        let mut last_save = std::time::Instant::now();

        loop {
            match audio_rx.recv_timeout(std::time::Duration::from_millis(200)) {
                Ok(cmd) => {
                    match cmd {
                        PlayerCommand::Play {
                            path,
                            title,
                            video_id,
                            start_secs,
                        } => {
                            if let Some(sink) = &sink_opt {
                                sink.stop();
                            }
                            has_active_track = false;
                            ensure_audio_sink(&mut stream_opt, &mut sink_opt, &state);
                            if let Some(sink) = &sink_opt {
                                match std::fs::File::open(&path) {
                                    Ok(file) => start_decoded_source(
                                        sink,
                                        std::io::BufReader::new(file),
                                        &format!("audio file {path:?}"),
                                        title,
                                        video_id,
                                        start_secs,
                                        &state,
                                        &mut has_active_track,
                                    ),
                                    Err(e) => {
                                        let mut s = lock_state(&state);
                                        append_to_log(
                                            &s.log_file,
                                            "ERROR",
                                            &format!("Failed to open audio file {path:?}: {e}"),
                                        );
                                        s.set_toast(
                                            format!("Failed to open audio file: {e}"),
                                            true,
                                        );
                                        if s.player_state.active_backend
                                            == ActiveBackend::InternalAudio
                                        {
                                            s.player_state.active_backend = ActiveBackend::None;
                                            s.player_state.playing = false;
                                            s.player_state.buffering = false;
                                            s.player_state.current_title.clear();
                                        }
                                    }
                                }
                            }
                        }
                        PlayerCommand::Pause => {
                            if let Some(sink) = &sink_opt {
                                sink.pause();
                                let mut s = lock_state(&state);
                                if s.player_state.active_backend == ActiveBackend::InternalAudio {
                                    s.player_state.playing = false;
                                    s.save_playback_positions();
                                }
                            }
                        }
                        PlayerCommand::Resume => {
                            if let Some(sink) = &sink_opt {
                                sink.play();
                                let mut s = lock_state(&state);
                                if s.player_state.active_backend == ActiveBackend::InternalAudio {
                                    s.player_state.playing = true;
                                }
                            }
                        }
                        PlayerCommand::Stop => {
                            has_active_track = false;
                            if let Some(sink) = &sink_opt {
                                sink.stop();
                            }
                            let mut s = lock_state(&state);
                            if let Some(token) = s.audio_cancel_token.take() {
                                token.cancel();
                            }
                            // Only clear shared PlayerState if InternalAudio currently owns playback;
                            // never clobber an active external MPV / VLC video session!
                            if s.player_state.active_backend == ActiveBackend::InternalAudio {
                                s.player_state.active_backend = ActiveBackend::None;
                                s.player_state.playing = false;
                                s.player_state.buffering = false;
                                if let Some(vid) = s.player_state.current_video_id.take() {
                                    let pos = s.player_state.position_secs;
                                    let dur = s.player_state.duration_secs;
                                    let title = Some(s.player_state.current_title.clone());
                                    s.record_playback_progress(vid, pos, dur, title, None, None);
                                    s.save_playback_positions();
                                }
                                s.player_state.current_title.clear();
                                s.player_state.position_secs = 0.0;
                                s.player_state.duration_secs = 0.0;
                                s.player_state.ab_loop = None;
                            }
                        }
                        PlayerCommand::SetVolume(vol) => {
                            if let Some(sink) = &sink_opt {
                                sink.set_volume(vol);
                            }
                            let mut s = lock_state(&state);
                            s.player_state.volume = vol;
                        }
                        PlayerCommand::SetSpeed(speed) => {
                            let clamped = speed.clamp(0.25, 3.0);
                            if let Some(sink) = &sink_opt {
                                sink.set_speed(clamped);
                            }
                            let mut s = lock_state(&state);
                            s.player_state.playback_speed = clamped;
                        }
                        PlayerCommand::Seek(dest) => {
                            if let Some(sink) = &sink_opt {
                                let _ = sink.try_seek(dest);
                                let mut s = lock_state(&state);
                                if s.player_state.active_backend == ActiveBackend::InternalAudio {
                                    s.player_state.position_secs = dest.as_secs_f32();
                                }
                            }
                        }
                    }
                    ctx.request_repaint();
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                    if let Some(sink) = &sink_opt {
                        if has_active_track && sink.empty() {
                            has_active_track = false;
                            let mut updated = false;
                            let mut auto_next = false;
                            {
                                let mut s = lock_state(&state);
                                if s.player_state.active_backend == ActiveBackend::InternalAudio
                                    && !s.player_state.buffering
                                {
                                    s.player_state.active_backend = ActiveBackend::None;
                                    s.player_state.playing = false;
                                    if let Some(vid) = s.player_state.current_video_id.take() {
                                        s.playback_positions.remove(&vid);
                                        s.save_playback_positions();
                                    }
                                    s.player_state.current_title.clear();
                                    s.player_state.position_secs = 0.0;
                                    s.player_state.duration_secs = 0.0;
                                    if !s.queue.is_empty()
                                        || s.queue.repeat_mode()
                                            != youtube_client_lib::RepeatMode::Off
                                    {
                                        auto_next = true;
                                        if rt_handle.is_none() {
                                            s.pending_auto_action =
                                                Some(crate::types::PendingAction::PlayNextInQueue);
                                        }
                                    }
                                    updated = true;
                                }
                            }
                            if auto_next {
                                if let Some(ref handle) = rt_handle {
                                    let st = state.clone();
                                    let tx = audio_tx.clone();
                                    let c = ctx.clone();
                                    handle.spawn(async move {
                                        crate::handlers::playback::handle_playback_action(
                                            &crate::types::PendingAction::PlayNextInQueue,
                                            &st,
                                            &tx,
                                            &c,
                                        );
                                    });
                                }
                            }
                            if updated {
                                ctx.request_repaint();
                            }
                        } else if has_active_track {
                            let pos = sink.get_pos().as_secs_f32();
                            let mut s = lock_state(&state);
                            if s.player_state.active_backend == ActiveBackend::InternalAudio
                                && s.player_state.playing
                                && !s.player_state.buffering
                            {
                                s.player_state.position_secs = pos;
                                // A–B segment loop enforcement during in-app Rodio playback
                                if let Some((a, b)) = s.player_state.ab_loop {
                                    if b > a && pos >= b {
                                        let dest = std::time::Duration::from_secs_f32(a);
                                        if sink.try_seek(dest).is_ok() {
                                            s.player_state.position_secs = a;
                                        }
                                    }
                                }
                                let dur = s.player_state.duration_secs;
                                if let Some(vid) = s.player_state.current_video_id.clone() {
                                    // SponsorBlock auto-skip during in-app Rodio audio playback
                                    let sb_skip_target =
                                        s.sponsor_segments.get(&vid).and_then(|segs| {
                                            segs.iter()
                                                .find(|seg| {
                                                    (pos as f64) >= seg.start_secs
                                                        && (pos as f64) < (seg.end_secs - 0.5)
                                                        && seg.end_secs > seg.start_secs
                                                })
                                                .map(|seg| {
                                                    (
                                                        seg.category.display_name().to_string(),
                                                        seg.end_secs,
                                                    )
                                                })
                                        });
                                    if let Some((cat_name, end_secs)) = sb_skip_target {
                                        let dest = std::time::Duration::from_secs_f64(end_secs);
                                        if sink.try_seek(dest).is_ok() {
                                            s.player_state.position_secs = end_secs as f32;
                                            s.set_toast(
                                                format!("🛡 SponsorBlock skipped {cat_name}"),
                                                false,
                                            );
                                        }
                                    }
                                    let title = Some(s.player_state.current_title.clone());
                                    s.record_playback_progress(vid, pos, dur, title, None, None);
                                    if last_save.elapsed() > std::time::Duration::from_secs(3) {
                                        last_save = std::time::Instant::now();
                                        s.save_playback_positions();
                                    }
                                }
                                ctx.request_repaint();
                            }
                        }
                    }
                }
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
    });
}
