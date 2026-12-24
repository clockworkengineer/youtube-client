use eframe::egui;
use std::sync::{Arc, Mutex, mpsc::Sender};
use youtube_client_lib::download::{
    DownloadFormat, DownloadOptions, DownloadStage, download_video_with_options,
};
use youtube_client_lib::utils::append_to_log;

use crate::types::{AppState, PendingAction, PlayerCommand, lock_state};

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
                append_to_log(&log_file, "INFO", &format!("Playing local audio: {path:?}"));
                let _ = audio_tx.send(PlayerCommand::Play {
                    path: path.clone(),
                    title: title.clone(),
                    video_id: vid,
                    start_secs: *start_secs,
                });
            } else {
                append_to_log(&log_file, "INFO", &format!("Opening local video: {path:?}"));
                let has_queue = {
                    let s = lock_state(state);
                    !s.queue.is_empty()
                        || s.queue.repeat_mode() != youtube_client_lib::RepeatMode::Off
                };
                let registry = youtube_client_lib::PlayerRegistry::with_defaults();
                let play_opts = youtube_client_lib::player::PlayOptions::new()
                    .with_start_secs(*start_secs)
                    .with_title(Some(title.clone()))
                    .with_log_file(Some(log_file.clone()))
                    .with_play_and_exit(has_queue);
                match registry.launch_child(path.as_os_str(), &play_opts) {
                    Ok(child) => {
                        let tracked_id = vid.unwrap_or_else(|| title.clone());
                        {
                            let mut s = lock_state(state);
                            s.player_state.is_external_mpv = false;
                            s.player_state.mpv_pipe_path = None;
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
                            child,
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
        } => {
            let pip_mode = matches!(action, PendingAction::StreamVideoPip { .. });
            let state_clone = state.clone();
            let audio_tx_clone = audio_tx.clone();
            let ctx_clone = ctx.clone();
            let vid = video_id.clone();
            let start = *start_secs;

            {
                let mut s = lock_state(state);
                s.set_toast(
                    if pip_mode {
                        "Opening floating Picture-in-Picture window..."
                    } else {
                        "Opening stream in external media player..."
                    },
                    false,
                );
            }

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
                            let existing = s.playback_positions.get(&vid);
                            (
                                existing.map(|p| p.duration_secs as f64).unwrap_or(0.0),
                                existing
                                    .and_then(|p| p.title.clone())
                                    .unwrap_or_else(|| format!("YouTube Video ({vid})")),
                                existing.and_then(|p| p.channel_title.clone()),
                                existing.and_then(|p| p.thumbnail_url.clone()),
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

                let mut target_uri = browser_url.clone();

                if sb_enabled {
                    let segments = if let Some(segs) = cached_segments {
                        segs
                    } else {
                        let http = youtube_client_lib::utils::default_http_client();
                        let cat_refs: Option<Vec<&str>> = config
                            .sponsorblock_categories
                            .as_ref()
                            .map(|v| v.iter().map(|s| s.as_str()).collect());
                        let fetched = youtube_client_lib::sponsorblock::fetch_skip_segments(
                            &http,
                            &vid,
                            cat_refs.as_deref(),
                        )
                        .await
                        .unwrap_or_default();
                        if !fetched.is_empty() {
                            let mut s = lock_state(&state_clone);
                            s.sponsor_segments.insert(vid.clone(), fetched.clone());
                        }
                        fetched
                    };

                    if !segments.is_empty() && is_mpv {
                        let effective_dur = if known_dur > 0.0 {
                            known_dur
                        } else {
                            segments
                                .iter()
                                .map(|seg| seg.end_secs)
                                .fold(0.0_f64, f64::max)
                                + 3600.0
                        };
                        if let Some(edl) = youtube_client_lib::sponsorblock::build_mpv_edl(
                            &base_url,
                            effective_dur,
                            &segments,
                        ) {
                            append_to_log(
                                &log_file,
                                "INFO",
                                &format!(
                                    "SponsorBlock active: launching MPV with EDL ({} segments)",
                                    segments.len()
                                ),
                            );
                            target_uri = edl;
                        }
                    }
                }

                // Reuse existing live MPV window via IPC if already running!
                let existing_pipe = {
                    let s = lock_state(&state_clone);
                    if s.player_state.is_external_mpv {
                        s.player_state.mpv_pipe_path.clone()
                    } else {
                        None
                    }
                };
                if is_mpv && !pip_mode {
                    if let Some(ref pipe) = existing_pipe {
                        let ipc = youtube_client_lib::MpvIpcClient::new(pipe.clone());
                        if ipc.loadfile(&target_uri, "replace").is_ok() {
                            let _ = ipc.set_pause(false);
                            let mut s = lock_state(&state_clone);
                            s.player_state.current_title = video_title.clone();
                            s.player_state.current_video_id = Some(vid.clone());
                            s.player_state.playing = true;
                            s.player_state.position_secs = start.unwrap_or(0.0);
                            s.player_state.duration_secs = known_dur as f32;
                            s.set_toast(format!("Now playing in MPV: {video_title}"), false);
                            ctx_clone.request_repaint();
                            return;
                        }
                    }
                }

                let has_more_in_queue = {
                    let s = lock_state(&state_clone);
                    !s.queue.is_empty()
                        || s.queue.repeat_mode() != youtube_client_lib::RepeatMode::Off
                };

                let ipc_pipe = if is_mpv {
                    Some(youtube_client_lib::MpvIpcClient::generate_pipe_path(
                        &format!("{vid}-{}", std::process::id()),
                    ))
                } else {
                    None
                };

                append_to_log(
                    &log_file,
                    "INFO",
                    &format!("Streaming video target: {target_uri}"),
                );

                let mut play_opts = youtube_client_lib::player::PlayOptions::new()
                    .with_start_secs(start)
                    .with_title(Some(video_title.clone()))
                    .with_log_file(Some(log_file.clone()))
                    .with_pip_mode(pip_mode)
                    .with_play_and_exit(!is_mpv && has_more_in_queue)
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
                        s.set_toast("Media player not found; opening in browser", true);
                        let _ = open::that(&browser_url);
                    }
                    Ok(_child) if ipc_pipe.is_some() => {
                        let pipe = ipc_pipe.unwrap();
                        {
                            let mut s = lock_state(&state_clone);
                            s.player_state.is_external_mpv = true;
                            s.player_state.mpv_pipe_path = Some(pipe.clone());
                            s.player_state.current_title = video_title.clone();
                            s.player_state.current_video_id = Some(vid.clone());
                            s.player_state.playing = true;
                            s.player_state.buffering = false;
                            s.player_state.position_secs = start.unwrap_or(0.0);
                            s.player_state.duration_secs = known_dur as f32;
                        }
                        ctx_clone.request_repaint();
                        spawn_mpv_ipc_sync_loop(
                            state_clone,
                            audio_tx_clone,
                            ctx_clone,
                            pipe,
                            vid,
                            video_title,
                            channel_title,
                            thumb_url,
                        );
                    }
                    Ok(child) => {
                        // Non-IPC external player (e.g. VLC, IINA): track process exit to auto-advance queue!
                        {
                            let mut s = lock_state(&state_clone);
                            s.player_state.is_external_mpv = false;
                            s.player_state.mpv_pipe_path = None;
                            s.player_state.current_title = video_title.clone();
                            s.player_state.current_video_id = Some(vid.clone());
                            s.player_state.playing = true;
                            s.player_state.buffering = false;
                            s.player_state.position_secs = start.unwrap_or(0.0);
                            s.player_state.duration_secs = known_dur as f32;
                        }
                        ctx_clone.request_repaint();
                        spawn_external_player_exit_watcher(
                            state_clone,
                            audio_tx_clone,
                            ctx_clone,
                            child,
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

            let cancel_token = tokio_util::sync::CancellationToken::new();
            let (log_file, chan_speed_opt) = {
                let mut s = lock_state(state);
                if let Some(old_token) = s.audio_cancel_token.take() {
                    old_token.cancel();
                }
                s.audio_cancel_token = Some(cancel_token.clone());
                s.set_toast(format!("Buffering audio: {title}..."), false);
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
            let first_to_play = {
                let mut s = lock_state(state);
                if *replace_queue {
                    s.queue.clear();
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
                res
            };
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
            true
        }
        PendingAction::ClearAbLoop => {
            let mut s = lock_state(state);
            s.player_state.ab_loop = None;
            s.set_toast("A–B loop cleared.", false);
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
    mut child: std::process::Child,
    video_id: String,
) {
    tokio::spawn(async move {
        let wait_res = tokio::task::spawn_blocking(move || child.wait()).await;
        let exited_ok = matches!(wait_res, Ok(Ok(status)) if status.success());
        let should_advance = {
            let mut s = lock_state(&state);
            if s.player_state.current_video_id.as_deref() == Some(video_id.as_str())
                && !s.player_state.is_external_mpv
            {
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

/// Background polling loop that syncs playback progress, pause state, and auto-next from a live MPV IPC pipe.
#[allow(clippy::too_many_arguments)]
fn spawn_mpv_ipc_sync_loop(
    state: Arc<Mutex<AppState>>,
    audio_tx: Sender<PlayerCommand>,
    ctx: egui::Context,
    pipe_path: String,
    video_id: String,
    title: String,
    channel_title: Option<String>,
    thumbnail_url: Option<String>,
) {
    tokio::spawn(async move {
        let ipc = youtube_client_lib::MpvIpcClient::new(pipe_path.clone());
        let mut connected_once = false;
        let mut failed_polls = 0u32;
        let mut last_save = std::time::Instant::now();
        let mut eof_dispatched_for_vid: Option<String> = None;

        // Give MPV up to ~10 seconds to create the IPC pipe on initial launch
        for _ in 0..20 {
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
            if ipc.get_time_pos().is_ok() {
                connected_once = true;
                break;
            }
            // Stop waiting if another player session replaced this pipe
            let still_active = lock_state(&state).player_state.mpv_pipe_path.as_deref()
                == Some(pipe_path.as_str());
            if !still_active {
                return;
            }
        }

        if !connected_once {
            return;
        }

        loop {
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;

            let still_active = lock_state(&state).player_state.mpv_pipe_path.as_deref()
                == Some(pipe_path.as_str());
            if !still_active {
                return;
            }

            match ipc.get_time_pos() {
                Ok(pos_opt) => {
                    failed_polls = 0;
                    let dur_opt = ipc.get_duration().ok().flatten();
                    let paused_opt = ipc.get_pause().ok().flatten();
                    let eof = ipc.get_eof_reached().ok().flatten().unwrap_or(false);

                    let mut s = lock_state(&state);
                    if let Some(pos) = pos_opt {
                        s.player_state.position_secs = pos as f32;
                    }
                    if let Some(dur) = dur_opt {
                        s.player_state.duration_secs = dur as f32;
                    }
                    if let Some(paused) = paused_opt {
                        s.player_state.playing = !paused;
                    }

                    let pos = s.player_state.position_secs;
                    let dur = s.player_state.duration_secs;
                    let active_vid = s
                        .player_state
                        .current_video_id
                        .clone()
                        .unwrap_or_else(|| video_id.clone());

                    s.record_playback_progress(
                        active_vid.clone(),
                        pos,
                        dur,
                        Some(title.clone()),
                        channel_title.clone(),
                        thumbnail_url.clone(),
                    );
                    if pos > 5.0 && last_save.elapsed() > std::time::Duration::from_secs(3) {
                        last_save = std::time::Instant::now();
                        s.save_playback_positions();
                    }

                    if !eof && eof_dispatched_for_vid.as_deref() != Some(active_vid.as_str()) {
                        eof_dispatched_for_vid = None;
                    }

                    let mut dispatch_next = false;
                    if eof
                        && eof_dispatched_for_vid.as_deref() != Some(active_vid.as_str())
                        && (!s.queue.is_empty()
                            || s.queue.repeat_mode() != youtube_client_lib::RepeatMode::Off)
                    {
                        eof_dispatched_for_vid = Some(active_vid);
                        dispatch_next = true;
                    }
                    drop(s);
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
                    failed_polls += 1;
                    if failed_polls >= 4 {
                        // MPV process exited; auto-advance if it reached near the end of the track
                        let mut dispatch_next = false;
                        {
                            let mut s = lock_state(&state);
                            if s.player_state.mpv_pipe_path.as_deref() == Some(pipe_path.as_str()) {
                                let pos = s.player_state.position_secs;
                                let dur = s.player_state.duration_secs;
                                let reached_end = dur > 0.0 && pos >= dur - 8.0;
                                let has_next = !s.queue.is_empty()
                                    || s.queue.repeat_mode() != youtube_client_lib::RepeatMode::Off;

                                s.save_playback_positions();
                                s.player_state.is_external_mpv = false;
                                s.player_state.mpv_pipe_path = None;
                                s.player_state.playing = false;
                                s.player_state.current_title.clear();
                                s.player_state.current_video_id = None;
                                s.player_state.position_secs = 0.0;
                                s.player_state.duration_secs = 0.0;
                                if reached_end && has_next {
                                    dispatch_next = true;
                                }
                                ctx.request_repaint();
                            }
                        }
                        if dispatch_next {
                            handle_playback_action(
                                &PendingAction::PlayNextInQueue,
                                &state,
                                &audio_tx,
                                &ctx,
                            );
                        }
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
