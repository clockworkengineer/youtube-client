use eframe::egui;
use std::sync::{Arc, Mutex, mpsc::Sender};
use youtube_client_lib::download::{
    DownloadFormat, DownloadOptions, DownloadStage, download_video_with_options,
};
use youtube_client_lib::utils::append_to_log;

use crate::playback_controller::terminate_external_session;
use crate::types::{ActiveBackend, AppState, PendingAction, PlayerCommand, lock_state};

/// Stop any active external video player (MPV / VLC) before starting in-app Rodio audio.
fn stop_external_before_audio(state: &Arc<Mutex<AppState>>) {
    let (pipe_opt, child_opt) = {
        let mut s = lock_state(state);
        s.player_state.is_external_mpv = false;
        (
            s.player_state.mpv_pipe_path.take(),
            s.player_state.external_child.take(),
        )
    };
    terminate_external_session(pipe_opt, child_opt, false);
}

/// Silence any active in-app Rodio audio stream before starting external video playback.
fn stop_audio_before_external_video(
    state: &Arc<Mutex<AppState>>,
    audio_tx: &Sender<PlayerCommand>,
) {
    let had_audio = {
        let mut s = lock_state(state);
        if let Some(token) = s.audio_cancel_token.take() {
            token.cancel();
        }
        let was_audio = s.player_state.active_backend == ActiveBackend::InternalAudio;
        if was_audio {
            s.player_state.active_backend = ActiveBackend::None;
            s.player_state.playing = false;
            s.player_state.buffering = false;
        }
        was_audio
    };
    if had_audio {
        let _ = audio_tx.send(PlayerCommand::Stop);
    }
}

/// Handle media playback, streaming, and player launching actions (Single Responsibility Principle).
pub fn handle_playback_action(
    action: &PendingAction,
    state: &Arc<Mutex<AppState>>,
    audio_tx: &Sender<PlayerCommand>,
    ctx: &egui::Context,
) -> bool {
    match action {
        PendingAction::PlayLocal {
            path,
            title,
            video_id,
            start_secs,
        } => {
            let is_audio = path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
                e.eq_ignore_ascii_case("mp3")
                    || e.eq_ignore_ascii_case("m4a")
                    || e.eq_ignore_ascii_case("wav")
                    || e.eq_ignore_ascii_case("ogg")
                    || e.eq_ignore_ascii_case("flac")
            });
            let log_file = lock_state(state).log_file.clone();
            let vid = video_id
                .clone()
                .or_else(|| youtube_client_lib::utils::extract_video_id_from_path(path));

            if is_audio {
                stop_external_before_audio(state);
                {
                    let mut s = lock_state(state);
                    s.player_state.playback_generation =
                        s.player_state.playback_generation.wrapping_add(1);
                    s.player_state.active_backend = ActiveBackend::InternalAudio;
                }
                append_to_log(&log_file, "INFO", &format!("Playing local audio: {path:?}"));
                let _ = audio_tx.send(PlayerCommand::Play {
                    path: path.clone(),
                    title: title.clone(),
                    video_id: vid,
                    start_secs: *start_secs,
                });
            } else {
                stop_audio_before_external_video(state, audio_tx);
                append_to_log(&log_file, "INFO", &format!("Opening local video: {path:?}"));
                let tracked_id = vid.clone().unwrap_or_else(|| title.clone());
                let (existing_pipe, vol, speed) = {
                    let mut s = lock_state(state);
                    s.player_state.playback_generation =
                        s.player_state.playback_generation.wrapping_add(1);
                    let pipe = if s.player_state.active_backend == ActiveBackend::ExternalMpv
                        && !s.player_state.mpv_audio_only
                    {
                        s.player_state.mpv_pipe_path.clone()
                    } else {
                        None
                    };
                    (pipe, s.player_state.volume, s.player_state.playback_speed)
                };
                if let Some(ref pipe) = existing_pipe {
                    let ipc = youtube_client_lib::MpvIpcClient::new(pipe.clone());
                    let path_str = path.to_string_lossy();
                    let vol_pct = (vol as f64 * 100.0).clamp(0.0, 100.0);
                    if ipc
                        .replace_media(&path_str, Some(title), Some(vol_pct), Some(speed as f64))
                        .is_ok()
                    {
                        let mut s = lock_state(state);
                        s.player_state.active_backend = ActiveBackend::ExternalMpv;
                        s.player_state.is_external_mpv = true;
                        s.player_state.current_title = title.clone();
                        s.player_state.current_video_id = Some(tracked_id.clone());
                        s.player_state.playing = true;
                        s.player_state.buffering = false;
                        s.player_state.position_secs = start_secs.unwrap_or(0.0);
                        s.player_state.duration_secs = 0.0;
                        s.player_state.pending_mpv_seek = start_secs
                            .filter(|&sec| sec > 1.0)
                            .map(|sec| (tracked_id, sec as f64));
                        ctx.request_repaint();
                        return true;
                    }
                }

                // Close any previous non-IPC or unresponsive external player before spawning a fresh one
                let (old_pipe, old_child, has_queue) = {
                    let mut s = lock_state(state);
                    let has_q = !s.queue.is_empty()
                        || s.queue.repeat_mode() != youtube_client_lib::RepeatMode::Off;
                    (
                        s.player_state.mpv_pipe_path.take(),
                        s.player_state.external_child.take(),
                        has_q,
                    )
                };
                terminate_external_session(old_pipe, old_child, false);

                let registry = youtube_client_lib::PlayerRegistry::with_defaults();
                let is_mpv = registry.default_player().is_some_and(|p| {
                    p.id() == "mpv" || p.display_name().to_lowercase().contains("mpv")
                });
                let ipc_pipe = if is_mpv {
                    Some(youtube_client_lib::MpvIpcClient::generate_pipe_path(
                        &format!("local-{tracked_id}-{}", std::process::id()),
                    ))
                } else {
                    None
                };

                let mut play_opts = youtube_client_lib::player::PlayOptions::new()
                    .with_start_secs(*start_secs)
                    .with_title(Some(title.clone()))
                    .with_log_file(Some(log_file.clone()))
                    .with_play_and_exit(!is_mpv && has_queue)
                    .with_volume(Some(vol))
                    .with_speed(Some(speed));
                if let Some(ref pipe) = ipc_pipe {
                    play_opts = play_opts.with_ipc_pipe(pipe.clone());
                }

                match registry.launch_child(path.as_os_str(), &play_opts) {
                    Ok(child) if ipc_pipe.is_some() => {
                        let pipe = ipc_pipe.unwrap();
                        let child_arc = Arc::new(Mutex::new(child));
                        let expected_target = path.to_string_lossy().into_owned();
                        {
                            let mut s = lock_state(state);
                            s.player_state.active_backend = ActiveBackend::ExternalMpv;
                            s.player_state.is_external_mpv = true;
                            s.player_state.mpv_pipe_path = Some(pipe.clone());
                            s.player_state.external_child = Some(child_arc.clone());
                            s.player_state.current_title = title.clone();
                            s.player_state.current_video_id = Some(tracked_id.clone());
                            s.player_state.playing = true;
                            s.player_state.buffering = false;
                            s.player_state.position_secs = start_secs.unwrap_or(0.0);
                            s.player_state.duration_secs = 0.0;
                            s.player_state.pending_mpv_seek = None;
                        }
                        ctx.request_repaint();
                        spawn_mpv_ipc_sync_loop(
                            state.clone(),
                            audio_tx.clone(),
                            ctx.clone(),
                            child_arc,
                            pipe,
                            tracked_id,
                            expected_target,
                            title.clone(),
                            None,
                            None,
                        );
                    }
                    Ok(child) => {
                        let child_arc = Arc::new(Mutex::new(child));
                        {
                            let mut s = lock_state(state);
                            s.player_state.active_backend = ActiveBackend::ExternalPlayer;
                            s.player_state.is_external_mpv = false;
                            s.player_state.mpv_pipe_path = None;
                            s.player_state.external_child = Some(child_arc.clone());
                            s.player_state.current_title = title.clone();
                            s.player_state.current_video_id = Some(tracked_id.clone());
                            s.player_state.playing = true;
                            s.player_state.buffering = false;
                        }
                        ctx.request_repaint();
                        spawn_external_player_exit_watcher(
                            state.clone(),
                            audio_tx.clone(),
                            ctx.clone(),
                            child_arc,
                            tracked_id,
                        );
                    }
                    Err(e) => {
                        append_to_log(
                            &log_file,
                            "WARN",
                            &format!("{e} Falling back to default file opener."),
                        );
                        let _ = open::that(path);
                    }
                }
            }
            true
        }
        PendingAction::StreamVideo {
            video_id,
            start_secs,
        }
        | PendingAction::StreamVideoPip {
            video_id,
            start_secs,
        }
        | PendingAction::StreamVideoDocked {
            video_id,
            start_secs,
            ..
        } => {
            let pip_mode = matches!(action, PendingAction::StreamVideoPip { .. });
            let (docked_wid, docked_geom) = match action {
                PendingAction::StreamVideoDocked {
                    embed_wid,
                    geometry,
                    ..
                } => (*embed_wid, geometry.clone()),
                _ => (None, None),
            };
            let is_docked = matches!(action, PendingAction::StreamVideoDocked { .. });
            let state_clone = state.clone();
            let audio_tx_clone = audio_tx.clone();
            let ctx_clone = ctx.clone();
            let vid = video_id.clone();
            let start = *start_secs;

            stop_audio_before_external_video(state, audio_tx);
            let my_gen = {
                let mut s = lock_state(state);
                s.player_state.playback_generation =
                    s.player_state.playback_generation.wrapping_add(1);
                s.pro.mpv_tracks.clear();
                if pip_mode {
                    s.pro.docked_theater_mode = false;
                    s.pro.mpv_is_docked = false;
                    s.pro.stage_host.destroy_child();
                } else if is_docked {
                    s.pro.docked_theater_mode = true;
                    s.pro.mpv_is_docked = true;
                    s.player_state.active_backend = ActiveBackend::ExternalMpv;
                    s.player_state.is_external_mpv = true;
                    s.player_state.mpv_audio_only = false;
                    s.player_state.current_video_id = Some(vid.clone());
                    if s.player_state.current_title.is_empty() {
                        s.player_state.current_title = format!("Loading ({vid})...");
                    }
                    s.player_state.playing = true;
                    s.player_state.buffering = true;
                } else if s.pro.mpv_is_docked {
                    s.pro.mpv_is_docked = false;
                    s.pro.stage_host.destroy_child();
                }
                let ch_speed = match &s.current_view {
                    crate::types::View::ChannelVideos { channel_id, .. } => {
                        s.channel_speeds.get(channel_id).copied()
                    }
                    crate::types::View::VideoDetails {
                        details: Some(Ok(d)),
                        ..
                    } if d.id == vid => s.channel_speeds.get(&d.channel_id).copied(),
                    _ => None,
                };
                if let Some(sp) = ch_speed {
                    s.player_state.playback_speed = sp;
                }
                s.set_toast(
                    if pip_mode {
                        "Opening floating Picture-in-Picture window..."
                    } else if is_docked {
                        "Launching video in Docked Theater Stage..."
                    } else {
                        "Opening stream in external media player..."
                    },
                    false,
                );
                s.player_state.playback_generation
            };

            tokio::spawn(async move {
                if !youtube_client_lib::utils::is_valid_video_id(&vid) {
                    let mut s = lock_state(&state_clone);
                    s.set_toast(format!("Invalid video ID: {vid}"), true);
                    return;
                }
                let base_url = format!("https://www.youtube.com/watch?v={vid}");
                let browser_url = if let Some(s_sec) = start {
                    if s_sec > 1.0 {
                        format!("https://www.youtube.com/watch?v={vid}&t={s_sec:.0}s")
                    } else {
                        base_url.clone()
                    }
                } else {
                    base_url.clone()
                };

                let (log_file, cached_segments, known_dur, video_title, channel_title, thumb_url) = {
                    let s = lock_state(&state_clone);
                    let (dur, title, ch, thumb) = match &s.current_view {
                        crate::types::View::VideoDetails {
                            video,
                            details: Some(Ok(d)),
                            ..
                        } if video.id == vid => (
                            d.duration_seconds as f64,
                            d.title.clone(),
                            Some(d.channel_title.clone()),
                            Some(d.thumbnail_url.clone()),
                        ),
                        crate::types::View::VideoDetails { video, .. } if video.id == vid => (
                            0.0,
                            video.title.clone(),
                            Some(video.channel_title.clone()),
                            Some(video.thumbnail_url.clone()),
                        ),
                        _ => {
                            let queued = s.queue.current().filter(|q| q.video_id == vid);
                            let existing = s.playback_positions.get(&vid);
                            (
                                existing.map(|p| p.duration_secs as f64).unwrap_or(0.0),
                                queued
                                    .map(|q| q.title.clone())
                                    .filter(|t| !t.trim().is_empty())
                                    .or_else(|| existing.and_then(|p| p.title.clone()))
                                    .unwrap_or_else(|| format!("YouTube Video ({vid})")),
                                queued
                                    .map(|q| q.channel_title.clone())
                                    .filter(|c| !c.trim().is_empty())
                                    .or_else(|| existing.and_then(|p| p.channel_title.clone())),
                                queued
                                    .map(|q| q.thumbnail_url.clone())
                                    .filter(|t| !t.trim().is_empty())
                                    .or_else(|| existing.and_then(|p| p.thumbnail_url.clone())),
                            )
                        }
                    };
                    (
                        s.log_file.clone(),
                        s.sponsor_segments.get(&vid).cloned(),
                        dur,
                        title,
                        ch,
                        thumb,
                    )
                };

                let config = youtube_client_lib::load_config();
                let sb_enabled = config.sponsorblock_enabled.unwrap_or(true);
                let registry = youtube_client_lib::PlayerRegistry::with_defaults();
                let is_mpv = registry.default_player().is_some_and(|p| {
                    p.id() == "mpv" || p.display_name().to_lowercase().contains("mpv")
                });

                // Always pass the direct YouTube watch URL to MPV so `ytdl_hook` resolves the stream;
                // SponsorBlock segments are skipped dynamically over MPV IPC during playback.
                let target_uri = if is_mpv {
                    base_url.clone()
                } else {
                    browser_url.clone()
                };

                // Fetch SponsorBlock segments asynchronously so HTTP latency never delays MPV startup
                if sb_enabled && cached_segments.is_none() {
                    let sb_state = state_clone.clone();
                    let sb_log = log_file.clone();
                    let sb_vid = vid.clone();
                    let sb_cats = config.sponsorblock_categories.clone();
                    tokio::spawn(async move {
                        let http = youtube_client_lib::utils::default_http_client();
                        let cat_refs: Option<Vec<&str>> = sb_cats
                            .as_ref()
                            .map(|v| v.iter().map(|s| s.as_str()).collect());
                        let fetched = youtube_client_lib::sponsorblock::fetch_skip_segments(
                            &http,
                            &sb_vid,
                            cat_refs.as_deref(),
                        )
                        .await
                        .unwrap_or_default();
                        if !fetched.is_empty() {
                            append_to_log(
                                &sb_log,
                                "INFO",
                                &format!(
                                    "SponsorBlock loaded {} skip segment(s) for {sb_vid}",
                                    fetched.len()
                                ),
                            );
                            let mut s = lock_state(&sb_state);
                            s.sponsor_segments.insert(sb_vid, fetched);
                        }
                    });
                }

                // Abort if Stop or a newer playback command was issued
                let (existing_pipe, vol, speed) = {
                    let s = lock_state(&state_clone);
                    if s.player_state.playback_generation != my_gen {
                        return;
                    }
                    let pipe = if docked_wid.is_none()
                        && s.player_state.active_backend == ActiveBackend::ExternalMpv
                        && !s.player_state.mpv_audio_only
                        && s.pro.mpv_is_docked == is_docked
                    {
                        s.player_state.mpv_pipe_path.clone()
                    } else {
                        None
                    };
                    (pipe, s.player_state.volume, s.player_state.playback_speed)
                };

                // Reuse existing live MPV instance via single-connection batched IPC when mode matches!
                if is_mpv && !pip_mode {
                    if let Some(ref pipe) = existing_pipe {
                        let ipc = youtube_client_lib::MpvIpcClient::new(pipe.clone());
                        let vol_pct = (vol as f64 * 100.0).clamp(0.0, 100.0);
                        if ipc
                            .replace_media(
                                &target_uri,
                                Some(&video_title),
                                Some(vol_pct),
                                Some(speed as f64),
                            )
                            .is_ok()
                        {
                            append_to_log(
                                &log_file,
                                "INFO",
                                &format!("Loaded next stream in running MPV via IPC: {target_uri}"),
                            );
                            let mut s = lock_state(&state_clone);
                            if s.player_state.playback_generation == my_gen {
                                s.player_state.active_backend = ActiveBackend::ExternalMpv;
                                s.player_state.is_external_mpv = true;
                                s.player_state.current_title = video_title.clone();
                                s.player_state.current_video_id = Some(vid.clone());
                                s.player_state.playing = true;
                                s.player_state.position_secs = start.unwrap_or(0.0);
                                s.player_state.duration_secs = known_dur as f32;
                                s.player_state.pending_mpv_seek = start
                                    .filter(|&sec| sec > 1.0)
                                    .map(|sec| (vid.clone(), sec as f64));
                                s.set_toast(format!("Now playing in MPV: {video_title}"), false);
                                ctx_clone.request_repaint();
                            }
                            return;
                        }
                    }
                }

                // Close any stale/unresponsive external player process before launching a new window
                let (old_pipe, old_child, prev_terminating, has_more_in_queue) = {
                    let mut s = lock_state(&state_clone);
                    if s.player_state.playback_generation != my_gen {
                        return;
                    }
                    let has_q = !s.queue.is_empty()
                        || s.queue.repeat_mode() != youtube_client_lib::RepeatMode::Off;
                    (
                        s.player_state.mpv_pipe_path.take(),
                        s.player_state.external_child.take(),
                        s.player_state.terminating_child.take(),
                        has_q,
                    )
                };
                terminate_external_session(old_pipe, old_child, true);
                crate::playback_controller::wait_for_child_exit(prev_terminating);

                let ipc_pipe = if is_mpv {
                    Some(youtube_client_lib::MpvIpcClient::generate_pipe_path(
                        &format!("{vid}-{}-{my_gen}", std::process::id()),
                    ))
                } else {
                    None
                };

                append_to_log(
                    &log_file,
                    "INFO",
                    &format!("Streaming video target: {target_uri}"),
                );

                let (loudnorm, silence_trim, max_res_h) = {
                    let s = lock_state(&state_clone);
                    (
                        s.pro.audio_loudnorm,
                        s.pro.audio_silence_trim,
                        s.pro.stream_max_height,
                    )
                };
                let defer_seek_via_ipc =
                    is_mpv && ipc_pipe.is_some() && target_uri.starts_with("http");
                let cli_start = if defer_seek_via_ipc { None } else { start };
                let mut play_opts = youtube_client_lib::player::PlayOptions::new()
                    .with_start_secs(cli_start)
                    .with_title(Some(video_title.clone()))
                    .with_log_file(Some(log_file.clone()))
                    .with_pip_mode(pip_mode)
                    .with_embed_wid(docked_wid)
                    .with_window_geometry(docked_geom, is_docked && docked_wid.is_none())
                    .with_audio_dsp(loudnorm, silence_trim)
                    .with_max_resolution_height(max_res_h)
                    .with_play_and_exit(!is_mpv && has_more_in_queue)
                    .with_volume(Some(vol))
                    .with_speed(Some(speed))
                    .with_cookies_file(youtube_client_lib::config::resolve_cookies_file(None))
                    .with_cookies_from_browser(
                        youtube_client_lib::config::resolve_cookies_from_browser(None),
                    );
                if let Some(ref pipe) = ipc_pipe {
                    play_opts = play_opts.with_ipc_pipe(pipe.clone());
                }

                match registry.launch_child(std::ffi::OsStr::new(&target_uri), &play_opts) {
                    Err(e) => {
                        append_to_log(
                            &log_file,
                            "WARN",
                            &format!("{e} Falling back to default browser."),
                        );
                        let mut s = lock_state(&state_clone);
                        if s.player_state.playback_generation == my_gen {
                            s.pro.mpv_is_docked = false;
                            s.pro.stage_host.destroy_child();
                            s.player_state.active_backend = ActiveBackend::None;
                            s.player_state.is_external_mpv = false;
                            s.player_state.playing = false;
                            s.player_state.buffering = false;
                        }
                        s.set_toast("Media player not found; opening in browser", true);
                        let _ = open::that(&browser_url);
                    }
                    Ok(child) if ipc_pipe.is_some() => {
                        let pipe = ipc_pipe.unwrap();
                        let child_arc = Arc::new(Mutex::new(child));
                        let aborted = {
                            let mut s = lock_state(&state_clone);
                            if s.player_state.playback_generation != my_gen {
                                true
                            } else {
                                s.player_state.active_backend = ActiveBackend::ExternalMpv;
                                s.player_state.is_external_mpv = true;
                                s.player_state.mpv_audio_only = false;
                                s.pro.mpv_is_docked = is_docked;
                                s.player_state.mpv_pipe_path = Some(pipe.clone());
                                s.player_state.external_child = Some(child_arc.clone());
                                s.player_state.current_title = video_title.clone();
                                s.player_state.current_video_id = Some(vid.clone());
                                s.player_state.playing = true;
                                s.player_state.buffering = false;
                                s.player_state.position_secs = start.unwrap_or(0.0);
                                s.player_state.duration_secs = known_dur as f32;
                                s.player_state.pending_mpv_seek = if defer_seek_via_ipc {
                                    start
                                        .filter(|&sec| sec > 1.0)
                                        .map(|sec| (vid.clone(), sec as f64))
                                } else {
                                    None
                                };
                                false
                            }
                        };
                        if aborted {
                            terminate_external_session(Some(pipe), Some(child_arc), false);
                            return;
                        }
                        ctx_clone.request_repaint();
                        spawn_mpv_ipc_sync_loop(
                            state_clone,
                            audio_tx_clone,
                            ctx_clone,
                            child_arc,
                            pipe,
                            vid,
                            target_uri,
                            video_title,
                            channel_title,
                            thumb_url,
                        );
                    }
                    Ok(child) => {
                        // Non-IPC external player (e.g. VLC, IINA): track process exit to auto-advance queue!
                        let child_arc = Arc::new(Mutex::new(child));
                        let aborted = {
                            let mut s = lock_state(&state_clone);
                            if s.player_state.playback_generation != my_gen {
                                true
                            } else {
                                s.player_state.active_backend = ActiveBackend::ExternalPlayer;
                                s.player_state.is_external_mpv = false;
                                s.player_state.mpv_pipe_path = None;
                                s.player_state.external_child = Some(child_arc.clone());
                                s.player_state.current_title = video_title.clone();
                                s.player_state.current_video_id = Some(vid.clone());
                                s.player_state.playing = true;
                                s.player_state.buffering = false;
                                s.player_state.position_secs = start.unwrap_or(0.0);
                                s.player_state.duration_secs = known_dur as f32;
                                false
                            }
                        };
                        if aborted {
                            terminate_external_session(None, Some(child_arc), false);
                            return;
                        }
                        ctx_clone.request_repaint();
                        spawn_external_player_exit_watcher(
                            state_clone,
                            audio_tx_clone,
                            ctx_clone,
                            child_arc,
                            vid,
                        );
                    }
                }
            });
            true
        }
        PendingAction::StreamAudioDirect {
            video_id,
            title,
            start_secs,
        } => {
            let state_clone = state.clone();
            let audio_tx_clone = audio_tx.clone();
            let ctx_clone = ctx.clone();
            let vid = video_id.clone();
            let t = title.clone();
            let start = *start_secs;

            // Fast Path (<1.5s latency): Use headless MPV IPC (`--no-video --vid=no`) when MPV is installed!
            let mpv_player = youtube_client_lib::MpvPlayer::new();
            let can_use_headless_mpv = {
                use youtube_client_lib::MediaPlayer;
                let s = lock_state(state);
                s.mock_backend.is_none()
                    && mpv_player.is_available()
                    && youtube_client_lib::utils::is_valid_video_id(&vid)
            };
            if can_use_headless_mpv {
                stop_audio_before_external_video(state, audio_tx);
                let (my_gen, existing_audio_pipe, vol, speed, loudnorm, silence_trim, log_file) = {
                    let mut s = lock_state(state);
                    s.player_state.playback_generation =
                        s.player_state.playback_generation.wrapping_add(1);
                    s.pro.mpv_tracks.clear();
                    let ch_speed = match &s.current_view {
                        crate::types::View::ChannelVideos { channel_id, .. } => {
                            s.channel_speeds.get(channel_id).copied()
                        }
                        crate::types::View::VideoDetails {
                            details: Some(Ok(d)),
                            ..
                        } => s.channel_speeds.get(&d.channel_id).copied(),
                        _ => None,
                    };
                    if let Some(sp) = ch_speed {
                        s.player_state.playback_speed = sp;
                    }
                    let reuse = if s.player_state.active_backend == ActiveBackend::ExternalMpv
                        && s.player_state.mpv_audio_only
                    {
                        s.player_state.mpv_pipe_path.clone()
                    } else {
                        None
                    };
                    s.set_toast(format!("Streaming instant audio: {t}..."), false);
                    (
                        s.player_state.playback_generation,
                        reuse,
                        s.player_state.volume,
                        s.player_state.playback_speed,
                        s.pro.audio_loudnorm,
                        s.pro.audio_silence_trim,
                        s.log_file.clone(),
                    )
                };
                ctx.request_repaint();

                tokio::spawn(async move {
                    use youtube_client_lib::MediaPlayer;
                    let target_uri = format!("https://www.youtube.com/watch?v={vid}");
                    if let Some(ref pipe) = existing_audio_pipe {
                        let ipc = youtube_client_lib::MpvIpcClient::new(pipe.clone());
                        let vol_pct = (vol as f64 * 100.0).clamp(0.0, 100.0);
                        if ipc
                            .replace_media(&target_uri, Some(&t), Some(vol_pct), Some(speed as f64))
                            .is_ok()
                        {
                            let _ = ipc.set_audio_dsp(loudnorm, silence_trim);
                            let mut s = lock_state(&state_clone);
                            if s.player_state.playback_generation == my_gen {
                                s.player_state.active_backend = ActiveBackend::ExternalMpv;
                                s.player_state.is_external_mpv = true;
                                s.player_state.mpv_audio_only = true;
                                s.player_state.current_title = t.clone();
                                s.player_state.current_video_id = Some(vid.clone());
                                s.player_state.playing = true;
                                s.player_state.buffering = false;
                                s.player_state.position_secs = start.unwrap_or(0.0);
                                s.player_state.duration_secs = 0.0;
                                s.player_state.pending_mpv_seek =
                                    start.filter(|&sec| sec > 1.0).map(|sec| (vid, sec as f64));
                                ctx_clone.request_repaint();
                            }
                            return;
                        }
                    }

                    let (old_pipe, old_child) = {
                        let mut s = lock_state(&state_clone);
                        if s.player_state.playback_generation != my_gen {
                            return;
                        }
                        (
                            s.player_state.mpv_pipe_path.take(),
                            s.player_state.external_child.take(),
                        )
                    };
                    terminate_external_session(old_pipe, old_child, false);

                    let pipe = youtube_client_lib::MpvIpcClient::generate_pipe_path(&format!(
                        "aud-{vid}-{}-{my_gen}",
                        std::process::id()
                    ));
                    let play_opts = youtube_client_lib::player::PlayOptions::new()
                        .with_audio_only(true)
                        .with_audio_dsp(loudnorm, silence_trim)
                        .with_start_secs(start)
                        .with_title(Some(t.clone()))
                        .with_log_file(Some(log_file.clone()))
                        .with_ipc_pipe(pipe.clone())
                        .with_volume(Some(vol))
                        .with_speed(Some(speed))
                        .with_cookies_file(youtube_client_lib::config::resolve_cookies_file(None))
                        .with_cookies_from_browser(
                            youtube_client_lib::config::resolve_cookies_from_browser(None),
                        );

                    if let Ok(child) =
                        mpv_player.launch(std::ffi::OsStr::new(&target_uri), &play_opts)
                    {
                        let child_arc = Arc::new(Mutex::new(child));
                        let aborted = {
                            let mut s = lock_state(&state_clone);
                            if s.player_state.playback_generation != my_gen {
                                true
                            } else {
                                s.player_state.active_backend = ActiveBackend::ExternalMpv;
                                s.player_state.is_external_mpv = true;
                                s.player_state.mpv_audio_only = true;
                                s.player_state.mpv_pipe_path = Some(pipe.clone());
                                s.player_state.external_child = Some(child_arc.clone());
                                s.player_state.current_title = t.clone();
                                s.player_state.current_video_id = Some(vid.clone());
                                s.player_state.playing = true;
                                s.player_state.buffering = false;
                                s.player_state.position_secs = start.unwrap_or(0.0);
                                s.player_state.duration_secs = 0.0;
                                s.player_state.pending_mpv_seek = None;
                                false
                            }
                        };
                        if aborted {
                            terminate_external_session(Some(pipe), Some(child_arc), false);
                            return;
                        }
                        ctx_clone.request_repaint();
                        spawn_mpv_ipc_sync_loop(
                            state_clone,
                            audio_tx_clone,
                            ctx_clone,
                            child_arc,
                            pipe,
                            vid,
                            target_uri,
                            t,
                            None,
                            None,
                        );
                    }
                });
                return true;
            }

            stop_external_before_audio(state);
            let cancel_token = tokio_util::sync::CancellationToken::new();
            let (log_file, chan_speed_opt) = {
                let mut s = lock_state(state);
                s.player_state.playback_generation =
                    s.player_state.playback_generation.wrapping_add(1);
                if let Some(old_token) = s.audio_cancel_token.take() {
                    old_token.cancel();
                }
                s.audio_cancel_token = Some(cancel_token.clone());
                s.set_toast(format!("Buffering audio: {title}..."), false);
                s.player_state.active_backend = ActiveBackend::InternalAudio;
                s.player_state.is_external_mpv = false;
                s.player_state.current_title = format!("Buffering: {title}...");
                s.player_state.current_video_id = Some(vid.clone());
                s.player_state.playing = false;
                s.player_state.buffering = true;
                s.player_state.position_secs = 0.0;
                s.player_state.duration_secs = 0.0;
                let ch_speed = match &s.current_view {
                    crate::types::View::ChannelVideos { channel_id, .. } => {
                        s.channel_speeds.get(channel_id).copied()
                    }
                    crate::types::View::VideoDetails {
                        details: Some(Ok(d)),
                        ..
                    } => s.channel_speeds.get(&d.channel_id).copied(),
                    _ => None,
                };
                if let Some(sp) = ch_speed {
                    s.player_state.playback_speed = sp;
                }
                (s.log_file.clone(), ch_speed)
            };
            if let Some(sp) = chan_speed_opt {
                let _ = audio_tx.send(PlayerCommand::SetSpeed(sp));
            }
            ctx.request_repaint();

            tokio::spawn(async move {
                let safe_vid = youtube_client_lib::utils::sanitize_identifier(&vid);
                let cache_dir = std::env::temp_dir().join("youtube-client-audio");
                let _ = std::fs::create_dir_all(&cache_dir);
                prune_temp_audio_cache(&cache_dir, 25);

                let mp3_path = cache_dir.join(format!("{safe_vid}.mp3"));
                let m4a_path = cache_dir.join(format!("{safe_vid}.m4a"));

                // Reuse cached audio stream file if already downloaded and non-empty
                if mp3_path.metadata().map(|m| m.len() > 1024).unwrap_or(false) {
                    if !cancel_token.is_cancelled() {
                        let _ = audio_tx_clone.send(PlayerCommand::Play {
                            path: mp3_path,
                            title: t,
                            video_id: Some(vid),
                            start_secs: start,
                        });
                    }
                    return;
                }
                if m4a_path.metadata().map(|m| m.len() > 1024).unwrap_or(false) {
                    if !cancel_token.is_cancelled() {
                        let _ = audio_tx_clone.send(PlayerCommand::Play {
                            path: m4a_path,
                            title: t,
                            video_id: Some(vid),
                            start_secs: start,
                        });
                    }
                    return;
                }

                // Attempt 1: Download & extract MP3 (works with all YouTube audio codecs including Opus via ffmpeg)
                let mp3_opts = DownloadOptions::new(DownloadFormat::Mp3)
                    .with_log_file(log_file.clone())
                    .with_cancellation_token(cancel_token.clone());

                let state_prog = state_clone.clone();
                let ctx_prog = ctx_clone.clone();
                let title_prog = t.clone();
                let mp3_res =
                    download_video_with_options(&vid, &mp3_path, &mp3_opts, move |prog| {
                        let mut s = lock_state(&state_prog);
                        if s.player_state.buffering {
                            if prog.stage == DownloadStage::ExtractingAudio {
                                s.player_state.current_title =
                                    format!("Preparing audio: {title_prog}...");
                            } else if let Some(pct) = prog.percent {
                                s.player_state.current_title =
                                    format!("Buffering ({pct:.0}%): {title_prog}");
                            }
                            ctx_prog.request_repaint();
                        }
                    })
                    .await;

                if cancel_token.is_cancelled() {
                    return;
                }

                if mp3_res.is_ok() && mp3_path.exists() {
                    let _ = audio_tx_clone.send(PlayerCommand::Play {
                        path: mp3_path,
                        title: t,
                        video_id: Some(vid),
                        start_secs: start,
                    });
                    return;
                }

                // Attempt 2: Fallback to direct M4A/AAC stream (no ffmpeg required, supported by rodio's symphonia decoder)
                append_to_log(
                    &log_file,
                    "WARN",
                    &format!(
                        "MP3 audio extraction failed ({mp3_res:?}); falling back to direct M4A stream for {vid}"
                    ),
                );
                let m4a_opts = DownloadOptions::new(DownloadFormat::Custom(
                    "ba[ext=m4a]/b[ext=mp4]".to_string(),
                ))
                .with_log_file(log_file.clone())
                .with_cancellation_token(cancel_token.clone());

                let state_prog2 = state_clone.clone();
                let ctx_prog2 = ctx_clone.clone();
                let title_prog2 = t.clone();
                let m4a_res =
                    download_video_with_options(&vid, &m4a_path, &m4a_opts, move |prog| {
                        let mut s = lock_state(&state_prog2);
                        if s.player_state.buffering {
                            if let Some(pct) = prog.percent {
                                s.player_state.current_title =
                                    format!("Buffering ({pct:.0}%): {title_prog2}");
                            }
                            ctx_prog2.request_repaint();
                        }
                    })
                    .await;

                if cancel_token.is_cancelled() {
                    return;
                }

                match m4a_res {
                    Ok(()) if m4a_path.exists() => {
                        let _ = audio_tx_clone.send(PlayerCommand::Play {
                            path: m4a_path,
                            title: t,
                            video_id: Some(vid),
                            start_secs: start,
                        });
                    }
                    Ok(()) => {
                        let mut s = lock_state(&state_clone);
                        s.set_toast("Failed to stream audio: output file was not created", true);
                        s.player_state.playing = false;
                        s.player_state.buffering = false;
                        s.player_state.current_title.clear();
                        ctx_clone.request_repaint();
                    }
                    Err(e) => {
                        let err_msg = mp3_res
                            .err()
                            .map(|first_err| format!("{first_err}"))
                            .unwrap_or_else(|| format!("{e}"));
                        append_to_log(
                            &log_file,
                            "ERROR",
                            &format!("Audio streaming failed for {vid}: {err_msg}"),
                        );
                        let should_skip = {
                            let mut s = lock_state(&state_clone);
                            s.set_toast(format!("Failed to stream audio: {err_msg}"), true);
                            s.player_state.playing = false;
                            s.player_state.buffering = false;
                            s.player_state.current_title.clear();
                            !s.queue.is_empty()
                        };
                        ctx_clone.request_repaint();
                        if should_skip {
                            handle_playback_action(
                                &PendingAction::PlayNextInQueue,
                                &state_clone,
                                &audio_tx_clone,
                                &ctx_clone,
                            );
                        }
                    }
                }
            });
            true
        }
        PendingAction::OpenInBrowser { url } => {
            let log_file = {
                let mut s = lock_state(state);
                s.set_toast("Opening in web browser...", false);
                s.log_file.clone()
            };
            append_to_log(&log_file, "INFO", &format!("Opening in web browser: {url}"));
            let _ = open::that(url);
            true
        }
        PendingAction::EnqueueVideo { item, play_next } => {
            let mut s = lock_state(state);
            let title = item.title.clone();
            if *play_next {
                s.queue.push_front(item.clone());
                s.set_toast(format!("Playing next: {title}"), false);
            } else {
                s.queue.push_back(item.clone());
                let count = s.queue.len();
                s.set_toast(format!("Added to queue ({count}): {title}"), false);
            }
            true
        }
        PendingAction::PlayPlaylist {
            videos,
            is_audio,
            replace_queue,
        } => {
            if videos.is_empty() {
                return true;
            }
            let (first_to_play, stale_mpv_pipe, stale_child, stop_rodio) = {
                let mut s = lock_state(state);
                let mut mpv_to_quit = None;
                let mut child_to_kill = None;
                let mut should_stop_rodio = false;
                if *replace_queue {
                    s.queue.clear();
                    s.player_state.mpv_stream_failures = 0;
                    if *is_audio && s.player_state.is_video_active() {
                        s.player_state.active_backend = ActiveBackend::None;
                        s.player_state.is_external_mpv = false;
                        mpv_to_quit = s.player_state.mpv_pipe_path.take();
                        child_to_kill = s.player_state.external_child.take();
                    } else if !*is_audio
                        && s.player_state.active_backend == ActiveBackend::InternalAudio
                    {
                        should_stop_rodio = s.player_state.playing || s.player_state.buffering;
                    }
                }
                for v in videos {
                    let local_path = match s.downloads.get(&v.id) {
                        Some(youtube_client_lib::utils::DownloadStatus::Finished(p))
                            if p.exists() =>
                        {
                            let is_mp3 = p
                                .extension()
                                .and_then(|e| e.to_str())
                                .is_some_and(|e| e.eq_ignore_ascii_case("mp3"));
                            if *is_audio == is_mp3 {
                                Some(p.clone())
                            } else {
                                None
                            }
                        }
                        _ => None,
                    };
                    let mut item = youtube_client_lib::QueueItem::from_video(v, *is_audio);
                    item.local_path = local_path;
                    s.queue.push_back(item);
                }
                let res = if *replace_queue {
                    let total = s.queue.len();
                    s.show_queue_drawer = true;
                    s.set_toast(
                        format!(
                            "Playing playlist ({total} {} queued)",
                            if *is_audio { "tracks" } else { "videos" }
                        ),
                        false,
                    );
                    s.queue.pop_next()
                } else {
                    let added = videos.len();
                    let total = s.queue.len();
                    s.set_toast(
                        format!("Added {added} videos to queue (total: {total})"),
                        false,
                    );
                    None
                };
                s.save_queue();
                (res, mpv_to_quit, child_to_kill, should_stop_rodio)
            };
            if stop_rodio {
                stop_audio_before_external_video(state, audio_tx);
            }
            terminate_external_session(stale_mpv_pipe, stale_child, false);
            if let Some(first) = first_to_play {
                play_queue_item(first, state, audio_tx, ctx);
            }
            true
        }
        PendingAction::PlayNextInQueue => {
            let next_opt = {
                let mut s = lock_state(state);
                s.queue.pop_next()
            };
            if let Some(item) = next_opt {
                play_queue_item(item, state, audio_tx, ctx);
            } else {
                let mut s = lock_state(state);
                s.set_toast("Queue is empty.", false);
            }
            true
        }
        PendingAction::PlayPrevInQueue => {
            let prev_opt = {
                let mut s = lock_state(state);
                s.queue.pop_previous()
            };
            if let Some(item) = prev_opt {
                play_queue_item(item, state, audio_tx, ctx);
            } else {
                let mut s = lock_state(state);
                s.set_toast("No previous track in queue history.", false);
            }
            true
        }
        PendingAction::RemoveFromQueue { index } => {
            let mut s = lock_state(state);
            s.queue.remove_at(*index);
            s.save_queue();
            true
        }
        PendingAction::MoveQueueItem { index, up } => {
            let mut s = lock_state(state);
            if *up {
                s.queue.move_up(*index);
            } else {
                s.queue.move_down(*index);
            }
            s.save_queue();
            true
        }
        PendingAction::ClearQueue => {
            let mut s = lock_state(state);
            s.queue.clear();
            s.save_queue();
            s.set_toast("Playback queue cleared.", false);
            true
        }
        PendingAction::ShuffleQueue => {
            let mut s = lock_state(state);
            s.queue.shuffle();
            s.save_queue();
            s.set_toast("Shuffled playback queue.", false);
            true
        }
        PendingAction::SaveQueueAsPlaylist { title } => {
            let items: Vec<youtube_client_lib::QueueItem> = {
                let s = lock_state(state);
                s.queue.items().iter().cloned().collect()
            };
            if !items.is_empty() {
                let store = youtube_client_lib::LocalProfileStore::load_default();
                if let Ok(pl) = store.create_playlist(title, Some("Saved from Up Next queue")) {
                    for it in &items {
                        let v = youtube_client_lib::Video::new(
                            it.video_id.clone(),
                            it.title.clone(),
                            "",
                            "",
                            it.thumbnail_url.clone(),
                            it.channel_title.clone(),
                        );
                        let _ = store.add_video_to_playlist(&pl.id, v);
                    }
                    let mut s = lock_state(state);
                    s.set_toast(
                        format!("Saved {} queued items to playlist '{title}'.", items.len()),
                        false,
                    );
                }
            }
            true
        }
        PendingAction::SetSleepTimer { minutes } => {
            let mut s = lock_state(state);
            match minutes {
                Some(m) if *m > 0 => {
                    s.sleep_timer_deadline =
                        Some(std::time::Instant::now() + std::time::Duration::from_secs(m * 60));
                    s.set_toast(format!("Sleep timer set for {m} minutes."), false);
                }
                _ => {
                    s.sleep_timer_deadline = None;
                    s.set_toast("Sleep timer disabled.", false);
                }
            }
            true
        }
        PendingAction::AddBookmark {
            video_id,
            position_secs,
            label,
        } => {
            let mut s = lock_state(state);
            s.bookmarks
                .add(video_id.clone(), *position_secs, label.clone());
            s.save_bookmarks();
            s.set_toast(
                format!(
                    "Saved bookmark at {}",
                    youtube_client_lib::utils::format_time_mmss(*position_secs)
                ),
                false,
            );
            true
        }
        PendingAction::RemoveBookmark { video_id, index } => {
            let mut s = lock_state(state);
            s.bookmarks.remove(video_id, *index);
            s.save_bookmarks();
            true
        }
        PendingAction::ToggleQueueDrawer => {
            let mut s = lock_state(state);
            s.show_queue_drawer = !s.show_queue_drawer;
            true
        }
        PendingAction::SetPlaybackSpeed { speed } => {
            use crate::playback_controller::{HybridPlaybackController, PlaybackController};
            HybridPlaybackController::new(state.clone(), audio_tx.clone()).set_speed(*speed);
            true
        }
        PendingAction::CycleRepeatMode => {
            let mut s = lock_state(state);
            let mode = s.queue.cycle_repeat_mode();
            s.set_toast(format!("Repeat mode: {}", mode.label()), false);
            true
        }
        PendingAction::MpvTogglePause => {
            use crate::playback_controller::{HybridPlaybackController, PlaybackController};
            HybridPlaybackController::new(state.clone(), audio_tx.clone()).toggle_pause(ctx);
            true
        }
        PendingAction::MpvSeekRelative { secs } => {
            use crate::playback_controller::{HybridPlaybackController, PlaybackController};
            HybridPlaybackController::new(state.clone(), audio_tx.clone()).seek_relative(*secs);
            true
        }
        PendingAction::MpvSeekAbsolute { secs } => {
            use crate::playback_controller::{HybridPlaybackController, PlaybackController};
            HybridPlaybackController::new(state.clone(), audio_tx.clone()).seek_absolute(*secs);
            true
        }
        PendingAction::MpvSetVolume { volume } => {
            use crate::playback_controller::{HybridPlaybackController, PlaybackController};
            HybridPlaybackController::new(state.clone(), audio_tx.clone()).set_volume(*volume);
            true
        }
        PendingAction::MpvQuit => {
            use crate::playback_controller::{HybridPlaybackController, PlaybackController};
            HybridPlaybackController::new(state.clone(), audio_tx.clone()).stop();
            true
        }
        PendingAction::ToggleAbLoop => {
            let mut s = lock_state(state);
            let pos = s.player_state.position_secs;
            match s.player_state.ab_loop {
                None => {
                    s.player_state.ab_loop = Some((pos, 0.0));
                    s.set_toast(
                        format!(
                            "🔁 Loop point A set at {}",
                            youtube_client_lib::utils::format_time_mmss(pos)
                        ),
                        false,
                    );
                }
                Some((a, b)) if b <= a => {
                    if pos > a + 0.5 {
                        s.player_state.ab_loop = Some((a, pos));
                        s.set_toast(
                            format!(
                                "🔁 Looping {} – {}",
                                youtube_client_lib::utils::format_time_mmss(a),
                                youtube_client_lib::utils::format_time_mmss(pos)
                            ),
                            false,
                        );
                    } else {
                        s.player_state.ab_loop = None;
                        s.set_toast("A–B loop cleared.", false);
                    }
                }
                Some(_) => {
                    s.player_state.ab_loop = None;
                    s.set_toast("A–B loop cleared.", false);
                }
            }
            let (pipe_opt, ab_now) = (
                if s.player_state.active_backend == ActiveBackend::ExternalMpv {
                    s.player_state.mpv_pipe_path.clone()
                } else {
                    None
                },
                s.player_state.ab_loop,
            );
            drop(s);
            if let Some(pipe) = pipe_opt {
                tokio::spawn(async move {
                    let ipc = youtube_client_lib::MpvIpcClient::new(pipe);
                    match ab_now {
                        None => {
                            let _ = ipc.set_ab_loop(None, None);
                        }
                        Some((a, b)) if b <= a => {
                            let _ = ipc.set_ab_loop(Some(a as f64), None);
                        }
                        Some((a, b)) => {
                            let _ = ipc.set_ab_loop(Some(a as f64), Some(b as f64));
                        }
                    }
                });
            }
            true
        }
        PendingAction::ClearAbLoop => {
            let pipe_opt = {
                let mut s = lock_state(state);
                s.player_state.ab_loop = None;
                s.set_toast("A–B loop cleared.", false);
                if s.player_state.active_backend == ActiveBackend::ExternalMpv {
                    s.player_state.mpv_pipe_path.clone()
                } else {
                    None
                }
            };
            if let Some(pipe) = pipe_opt {
                tokio::spawn(async move {
                    let _ = youtube_client_lib::MpvIpcClient::new(pipe).set_ab_loop(None, None);
                });
            }
            true
        }
        PendingAction::ToggleDockedTheater => {
            let should_stop_embedded = {
                let mut s = lock_state(state);
                s.pro.docked_theater_mode = !s.pro.docked_theater_mode;
                let on = s.pro.docked_theater_mode;
                s.set_toast(
                    if on {
                        "Docked Theater Stage opened — click Play to watch directly inside the stage."
                    } else {
                        "Docked Theater Stage closed."
                    },
                    false,
                );
                !on && s.pro.mpv_is_docked
            };
            if should_stop_embedded {
                use crate::playback_controller::PlaybackController;
                crate::playback_controller::HybridPlaybackController::new(
                    state.clone(),
                    audio_tx.clone(),
                )
                .stop();
            }
            ctx.request_repaint();
            true
        }
        PendingAction::UndockMpvToWindow {
            video_id,
            start_secs,
        } => {
            let resume_pos = {
                let mut s = lock_state(state);
                let live_pos = (s.player_state.current_video_id.as_deref()
                    == Some(video_id.as_str())
                    && s.player_state.position_secs > 1.0)
                    .then_some(s.player_state.position_secs);
                s.pro.mpv_is_docked = false;
                s.pro.docked_theater_mode = false;
                s.pro.stage_host.destroy_child();
                s.set_toast("Popping video out into standalone MPV window...", false);
                live_pos.or(*start_secs)
            };
            ctx.request_repaint();
            handle_playback_action(
                &PendingAction::StreamVideo {
                    video_id: video_id.clone(),
                    start_secs: resume_pos.filter(|&p| p > 1.0),
                },
                state,
                audio_tx,
                ctx,
            );
            true
        }
        PendingAction::ToggleAudioLoudnorm | PendingAction::ToggleAudioSilenceTrim => {
            let is_ln = matches!(action, PendingAction::ToggleAudioLoudnorm);
            let (pipe_opt, ln, st) = {
                let mut s = lock_state(state);
                if is_ln {
                    s.pro.audio_loudnorm = !s.pro.audio_loudnorm;
                } else {
                    s.pro.audio_silence_trim = !s.pro.audio_silence_trim;
                }
                let ln = s.pro.audio_loudnorm;
                let st = s.pro.audio_silence_trim;
                s.set_toast(
                    format!(
                        "Audio DSP — Loudness Norm: {} • Silence Trim: {}",
                        if ln { "ON" } else { "OFF" },
                        if st { "ON" } else { "OFF" }
                    ),
                    false,
                );
                let pipe = if s.player_state.active_backend == ActiveBackend::ExternalMpv {
                    s.player_state.mpv_pipe_path.clone()
                } else {
                    None
                };
                (pipe, ln, st)
            };
            if let Some(pipe) = pipe_opt {
                tokio::spawn(async move {
                    let _ = youtube_client_lib::MpvIpcClient::new(pipe).set_audio_dsp(ln, st);
                });
            }
            ctx.request_repaint();
            true
        }
        PendingAction::RefreshMpvTracks => {
            let pipe_opt = {
                let s = lock_state(state);
                if s.player_state.active_backend == ActiveBackend::ExternalMpv {
                    s.player_state.mpv_pipe_path.clone()
                } else {
                    None
                }
            };
            if let Some(pipe) = pipe_opt {
                let state_clone = state.clone();
                let ctx_clone = ctx.clone();
                tokio::spawn(async move {
                    if let Ok(tracks) = youtube_client_lib::MpvIpcClient::new(pipe).list_tracks() {
                        let count = tracks.len();
                        let mut s = lock_state(&state_clone);
                        s.pro.mpv_tracks = tracks;
                        s.set_toast(format!("Detected {count} MPV media track(s)."), false);
                        ctx_clone.request_repaint();
                    }
                });
            }
            true
        }
        PendingAction::SelectMpvAudioTrack { track_id } => {
            let tid = *track_id;
            let pipe_opt = {
                let mut s = lock_state(state);
                for tr in &mut s.pro.mpv_tracks {
                    if tr.track_type == "audio" {
                        tr.selected = tr.id == tid;
                    }
                }
                s.set_toast(format!("Switched audio track to #{tid}."), false);
                s.player_state.mpv_pipe_path.clone()
            };
            if let Some(pipe) = pipe_opt {
                tokio::spawn(async move {
                    let _ = youtube_client_lib::MpvIpcClient::new(pipe).set_audio_track(tid);
                });
            }
            ctx.request_repaint();
            true
        }
        PendingAction::SelectMpvSubtitleTrack { track_id } => {
            let tid = *track_id;
            let pipe_opt = {
                let mut s = lock_state(state);
                for tr in &mut s.pro.mpv_tracks {
                    if tr.track_type == "sub" {
                        tr.selected = Some(tr.id) == tid;
                    }
                }
                s.set_toast(
                    match tid {
                        Some(id) => format!("Enabled subtitle track #{id}."),
                        None => "Subtitles disabled.".to_string(),
                    },
                    false,
                );
                s.player_state.mpv_pipe_path.clone()
            };
            if let Some(pipe) = pipe_opt {
                tokio::spawn(async move {
                    let _ = youtube_client_lib::MpvIpcClient::new(pipe).set_subtitle_track(tid);
                });
            }
            ctx.request_repaint();
            true
        }
        PendingAction::SetStreamMaxHeight { max_height } => {
            let mut s = lock_state(state);
            s.pro.stream_max_height = *max_height;
            s.set_toast(
                match max_height {
                    Some(h) => {
                        format!("Stream resolution cap set to {h}p (applies to next stream).")
                    }
                    None => "Stream resolution cap set to Auto (Best Available).".to_string(),
                },
                false,
            );
            ctx.request_repaint();
            true
        }
        PendingAction::PlayOfflineLibrary { items, shuffle } => {
            if items.is_empty() {
                return true;
            }
            let first = {
                let mut s = lock_state(state);
                s.queue.clear();
                for it in items {
                    s.queue.push_back(youtube_client_lib::QueueItem {
                        video_id: it.video_id.clone().unwrap_or_else(|| it.file_name.clone()),
                        title: it.file_name.clone(),
                        channel_title: "Offline Library".to_string(),
                        thumbnail_url: String::new(),
                        is_audio: it.is_audio,
                        local_path: Some(it.path.clone()),
                    });
                }
                if *shuffle {
                    s.queue.shuffle();
                }
                let total = s.queue.len();
                s.show_queue_drawer = true;
                s.set_toast(
                    format!(
                        "{} {total} offline file(s).",
                        if *shuffle { "Shuffling" } else { "Playing" }
                    ),
                    false,
                );
                let next = s.queue.pop_next();
                s.save_queue();
                next
            };
            if let Some(item) = first {
                play_queue_item(item, state, audio_tx, ctx);
            }
            true
        }
        _ => false,
    }
}

/// Dispatch playback for a queued item (local file, direct Rodio audio, or MPV video stream).
fn play_queue_item(
    item: youtube_client_lib::QueueItem,
    state: &Arc<Mutex<AppState>>,
    audio_tx: &Sender<PlayerCommand>,
    ctx: &egui::Context,
) {
    let act = if let Some(path) = item.local_path {
        PendingAction::PlayLocal {
            path,
            title: item.title,
            video_id: Some(item.video_id),
            start_secs: None,
        }
    } else if item.is_audio {
        PendingAction::StreamAudioDirect {
            video_id: item.video_id,
            title: item.title,
            start_secs: None,
        }
    } else {
        PendingAction::StreamVideo {
            video_id: item.video_id,
            start_secs: None,
        }
    };
    handle_playback_action(&act, state, audio_tx, ctx);
}

/// Watch a non-IPC external media player child process (e.g. VLC / IINA) and auto-advance
/// the queue as soon as the player finishes playing and exits cleanly.
fn spawn_external_player_exit_watcher(
    state: Arc<Mutex<AppState>>,
    audio_tx: Sender<PlayerCommand>,
    ctx: egui::Context,
    child_arc: Arc<Mutex<std::process::Child>>,
    video_id: String,
) {
    tokio::spawn(async move {
        let status_opt = loop {
            tokio::time::sleep(std::time::Duration::from_millis(400)).await;
            let still_tracked = {
                let s = lock_state(&state);
                s.player_state.active_backend == ActiveBackend::ExternalPlayer
                    && s.player_state.current_video_id.as_deref() == Some(video_id.as_str())
            };
            if !still_tracked {
                return;
            }
            let polled = child_arc.lock().ok().and_then(|mut c| match c.try_wait() {
                Ok(Some(st)) => Some(Some(st)),
                Ok(None) => None,
                Err(_) => Some(None),
            });
            if let Some(done) = polled {
                break done;
            }
        };
        let exited_ok = status_opt.is_some_and(|status| status.success());
        let should_advance = {
            let mut s = lock_state(&state);
            if s.player_state.active_backend == ActiveBackend::ExternalPlayer
                && s.player_state.current_video_id.as_deref() == Some(video_id.as_str())
            {
                s.player_state.active_backend = ActiveBackend::None;
                s.player_state.external_child = None;
                s.player_state.playing = false;
                s.player_state.current_title.clear();
                s.player_state.current_video_id = None;
                s.player_state.position_secs = 0.0;
                s.player_state.duration_secs = 0.0;
                exited_ok
                    && (!s.queue.is_empty()
                        || s.queue.repeat_mode() != youtube_client_lib::RepeatMode::Off)
            } else {
                false
            }
        };
        ctx.request_repaint();
        if should_advance {
            handle_playback_action(&PendingAction::PlayNextInQueue, &state, &audio_tx, &ctx);
        }
    });
}

/// Inspect the recent tail of `youtube-client.log` to surface an actionable plain-language
/// diagnosis when MPV's `ytdl_hook` fails to open a YouTube stream.
fn diagnose_recent_mpv_log_error(log_file: &std::path::Path) -> Option<&'static str> {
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
fn handle_mpv_process_exit(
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
        #[cfg(not(test))]
        {
            let _ = open::that(&url);
        }
        #[cfg(test)]
        {
            let _ = url;
        }
    }
    if dispatch_next {
        handle_playback_action(&PendingAction::PlayNextInQueue, state, audio_tx, ctx);
    }
}

/// Check whether a tracked child process has exited (`Some(Some(status))` on exit,
/// `Some(None)` on OS handle error, or `None` when the child process is still running).
fn poll_child_exit(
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

/// Background polling loop that syncs playback progress, pause state, SponsorBlock auto-skip,
/// and auto-next from a live MPV IPC pipe. Never tears down GUI transport controls while the
/// MPV OS process is still running.
#[allow(clippy::too_many_arguments)]
fn spawn_mpv_ipc_sync_loop(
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
                    // Only tear down the session if the OS confirms the MPV process actually exited;
                    // never close the GUI transport dock on transient pipe hiccups while MPV is still alive!
                    if let Some(exit_opt) = poll_child_exit(&child_arc) {
                        handle_mpv_process_exit(&state, &audio_tx, &ctx, &pipe_path, exit_opt);
                        return;
                    }
                }
            }
        }
    });
}

/// Prune temporary audio stream cache directory to keep at most `max_files` recent files
/// and remove any leftover `.part`, `.ytdl`, or 0-byte files.
fn prune_temp_audio_cache(cache_dir: &std::path::Path, max_files: usize) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{HashMap, HashSet, VecDeque};

    fn make_test_state() -> Arc<Mutex<AppState>> {
        let tmp = std::env::temp_dir().join(format!(
            "yt_gui_playback_test_{}_{}",
            std::process::id(),
            youtube_client_lib::utils::now_unix_secs()
        ));
        let _ = std::fs::create_dir_all(&tmp);
        Arc::new(Mutex::new(AppState {
            subscriptions: None,
            new_videos: None,
            cleared_video_ids: HashSet::new(),
            watched_video_ids: HashSet::new(),
            thumbnails: HashMap::new(),
            thumbnail_lru: VecDeque::new(),
            current_view: crate::types::View::Subscriptions,
            view_history: Vec::new(),
            logging_in: false,
            login_error: None,
            downloads: HashMap::new(),
            download_metadata: HashMap::new(),
            download_cancel_tokens: HashMap::new(),
            download_semaphore: Arc::new(tokio::sync::Semaphore::new(2)),
            library_items: Vec::new(),
            player_state: crate::types::PlayerState::default(),
            playlists: None,
            playlist_action_status: None,
            downloads_dir: tmp.clone(),
            log_file: tmp.join("test.log"),
            cleared_videos_path: tmp.join("cleared.json"),
            watched_videos_path: tmp.join("watched.json"),
            playback_positions_path: tmp.join("positions.json"),
            playback_positions: HashMap::new(),
            quota_tracker: Arc::new(youtube_client_lib::QuotaTracker::new()),
            quota_path: tmp.join("quota.json"),
            mock_backend: None,
            cached_backend: None,
            toast: None,
            sponsor_segments: HashMap::new(),
            dearrow_titles: HashMap::new(),
            transcripts: HashMap::new(),
            related_videos: HashMap::new(),
            recent_searches: VecDeque::new(),
            last_dismissed_video: None,
            audio_cancel_token: None,
            queue: youtube_client_lib::PlaybackQueue::new(),
            queue_path: tmp.join("queue.json"),
            bookmarks: youtube_client_lib::BookmarkStore::default(),
            bookmarks_path: tmp.join("bookmarks.json"),
            sleep_timer_deadline: None,
            show_queue_drawer: false,
            pending_auto_action: None,
            active_theme: "dark".into(),
            active_profile: "default".into(),
            channel_speeds: HashMap::new(),
            last_feed_refresh: None,
            distraction_free_mode: false,
            dep_health: youtube_client_lib::utils::DependencyHealth::default(),
            pro: crate::types::ProClientState::default(),
        }))
    }

    fn exit_status_with_code(code: i32) -> std::process::ExitStatus {
        #[cfg(windows)]
        {
            std::process::Command::new("cmd")
                .args(["/C", &format!("exit {code}")])
                .status()
                .unwrap()
        }
        #[cfg(not(windows))]
        {
            std::process::Command::new("sh")
                .args(["-c", &format!("exit {code}")])
                .status()
                .unwrap()
        }
    }

    #[test]
    fn test_mpv_error_exit_skips_to_next_in_playlist_and_caps_retries() {
        let state = make_test_state();
        let (audio_tx, audio_rx) = std::sync::mpsc::channel::<PlayerCommand>();
        let ctx = egui::Context::default();
        let dummy_mp3 = lock_state(&state).downloads_dir.join("fallback_next.mp3");
        std::fs::write(&dummy_mp3, b"dummy").unwrap();

        {
            let mut s = lock_state(&state);
            s.queue.push_back(youtube_client_lib::QueueItem {
                video_id: "CsioM3GaAAY".into(),
                title: "Broken Video 1".into(),
                channel_title: "Chan".into(),
                thumbnail_url: String::new(),
                is_audio: false,
                local_path: None,
            });
            s.queue.push_back(youtube_client_lib::QueueItem {
                video_id: "b_YHE4Sx-08".into(),
                title: "Next Track".into(),
                channel_title: "Chan".into(),
                thumbnail_url: String::new(),
                is_audio: true,
                local_path: Some(dummy_mp3.clone()),
            });
            let _ = s.queue.pop_next(); // sets queue.current() to CsioM3GaAAY
            s.player_state.is_external_mpv = true;
            s.player_state.mpv_pipe_path = Some("pipe-1".into());
            s.player_state.current_title = "Broken Video 1".into();
            s.player_state.current_video_id = Some("CsioM3GaAAY".into());
            s.player_state.playing = true;
        }

        // Non-zero exit code on a playlist track advances to the next track in the queue
        handle_mpv_process_exit(
            &state,
            &audio_tx,
            &ctx,
            "pipe-1",
            Some(exit_status_with_code(2)),
        );

        assert_eq!(lock_state(&state).player_state.mpv_stream_failures, 1);
        assert!(lock_state(&state).queue.is_empty());
        assert!(matches!(
            audio_rx.try_recv(),
            Ok(PlayerCommand::Play { .. })
        ));

        // Standalone video (NOT queue.current()) must NEVER hijack playback by jumping to a leftover playlist item
        {
            let mut s = lock_state(&state);
            s.player_state.is_external_mpv = true;
            s.player_state.mpv_pipe_path = Some("pipe-standalone".into());
            s.player_state.current_title = "Standalone Video".into();
            s.player_state.current_video_id = Some("cbLWZzLTRjY".into());
            s.queue.push_back(youtube_client_lib::QueueItem {
                video_id: "Im6wqgSjV74".into(),
                title: "Leftover Playlist Track".into(),
                channel_title: "Chan".into(),
                thumbnail_url: String::new(),
                is_audio: true,
                local_path: Some(dummy_mp3.clone()),
            });
        }
        handle_mpv_process_exit(
            &state,
            &audio_tx,
            &ctx,
            "pipe-standalone",
            Some(exit_status_with_code(2)),
        );
        assert_eq!(lock_state(&state).queue.len(), 1);
        assert!(audio_rx.try_recv().is_err());

        // Clean exit code 0 mid-video (user closed MPV window) does NOT advance the queue
        {
            let mut s = lock_state(&state);
            s.player_state.is_external_mpv = true;
            s.player_state.mpv_pipe_path = Some("pipe-2".into());
            s.player_state.current_title = "User Closed Video".into();
            s.player_state.position_secs = 20.0;
            s.player_state.duration_secs = 300.0;
            s.queue.push_back(youtube_client_lib::QueueItem {
                video_id: "Im6wqgSjV74".into(),
                title: "Should Stay Queued".into(),
                channel_title: "Chan".into(),
                thumbnail_url: String::new(),
                is_audio: true,
                local_path: Some(dummy_mp3),
            });
        }
        handle_mpv_process_exit(
            &state,
            &audio_tx,
            &ctx,
            "pipe-2",
            Some(exit_status_with_code(0)),
        );
        assert_eq!(lock_state(&state).player_state.mpv_stream_failures, 0);
        assert_eq!(lock_state(&state).queue.len(), 2);
        assert!(audio_rx.try_recv().is_err());

        // Bot-check error (with UTF-8 curly apostrophe) stops cleanly and falls back to browser instead of skipping
        {
            let mut s = lock_state(&state);
            std::fs::write(
                &s.log_file,
                "[ytdl_hook] ERROR: [youtube] rtFyKlbXAdE: Sign in to confirm you\u{2019}re not a bot.\n",
            )
            .unwrap();
            s.player_state.is_external_mpv = true;
            s.player_state.mpv_pipe_path = Some("pipe-bot".into());
            s.player_state.current_title = "Bot Checked Video".into();
            s.player_state.current_video_id = Some("rtFyKlbXAdE".into());
            s.player_state.pending_mpv_seek = Some(("rtFyKlbXAdE".into(), 42.0));
        }
        handle_mpv_process_exit(
            &state,
            &audio_tx,
            &ctx,
            "pipe-bot",
            Some(exit_status_with_code(2)),
        );
        let toast_msg = lock_state(&state)
            .toast
            .as_ref()
            .map(|(m, _, _)| m.clone())
            .unwrap_or_default();
        assert!(
            toast_msg.contains("opened 'Bot Checked Video' in your browser"),
            "Expected browser fallback toast, got: {toast_msg}"
        );
        assert!(audio_rx.try_recv().is_err());
    }

    #[test]
    fn test_stop_controller_terminates_live_external_child_and_separates_audio_vs_video() {
        use crate::playback_controller::{HybridPlaybackController, PlaybackController};

        let state = make_test_state();
        let (audio_tx, _audio_rx) = std::sync::mpsc::channel::<PlayerCommand>();

        // Spawn a long-lived dummy child process representing an MPV window whose IPC pipe isn't ready yet
        #[cfg(windows)]
        let child = std::process::Command::new("powershell")
            .args(["-NoProfile", "-Command", "Start-Sleep -Seconds 30"])
            .spawn()
            .unwrap();
        #[cfg(not(windows))]
        let child = std::process::Command::new("sleep")
            .arg("30")
            .spawn()
            .unwrap();

        let child_arc = Arc::new(Mutex::new(child));
        {
            let mut s = lock_state(&state);
            s.player_state.active_backend = ActiveBackend::ExternalMpv;
            s.player_state.is_external_mpv = true;
            s.player_state.mpv_pipe_path = Some(r"\\.\pipe\nonexistent-stop-test".into());
            s.player_state.external_child = Some(child_arc.clone());
            s.player_state.current_title = "Playlist Video 1".into();
            s.player_state.current_video_id = Some("3c-iBn73dDE".into());
            s.player_state.playing = true;

            // While video is active in MPV, it must report video active and NOT audio loaded
            assert!(s.player_state.is_video_active());
            assert!(!s.player_state.is_audio_loaded());
            assert!(s.player_state.matches_video("3c-iBn73dDE", "Other Title"));
            assert!(!s.player_state.matches_video("other_id", "Playlist Video 1"));
        }

        // Stopping via PlaybackController::stop() must reset PlayerState AND force-terminate the child process
        let ctrl = HybridPlaybackController::new(state.clone(), audio_tx);
        ctrl.stop();

        {
            let s = lock_state(&state);
            assert_eq!(s.player_state.active_backend, ActiveBackend::None);
            assert!(!s.player_state.is_video_active());
            assert!(!s.player_state.is_audio_loaded());
            assert!(s.player_state.current_title.is_empty());
            assert!(s.player_state.external_child.is_none());
            assert!(!s.player_state.matches_video("3c-iBn73dDE", ""));
        }

        // Wait briefly for async termination thread to kill the unresponsive child
        let mut exited = false;
        for _ in 0..20 {
            if child_arc.lock().unwrap().try_wait().unwrap().is_some() {
                exited = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert!(
            exited,
            "External player child process should be terminated on stop"
        );
    }
}
