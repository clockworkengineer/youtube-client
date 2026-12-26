use eframe::egui;
use std::sync::{Arc, Mutex};

use crate::actions::{spawn_download, spawn_download_with_custom_format};
use crate::types::{AppState, PendingAction, lock_state};

/// Handle media download actions (Single Responsibility Principle).
pub fn handle_download_action(
    action: &PendingAction,
    state: &Arc<Mutex<AppState>>,
    ctx: &egui::Context,
) -> bool {
    match action {
        PendingAction::SpawnCustomFormatDownload {
            video,
            format_selector,
            is_audio,
        } => {
            spawn_download_with_custom_format(
                state.clone(),
                ctx.clone(),
                video.clone(),
                *is_audio,
                None,
                None,
                Some(format_selector.clone()),
            );
            true
        }
        PendingAction::InspectVideoFormats { video_id } => {
            let vid = video_id.clone();
            {
                let mut s = lock_state(state);
                s.pro.inspecting_formats_for = Some(vid.clone());
                s.pro.inspected_formats = None;
                s.set_toast("Inspecting available codecs, dubs & subtitles...", false);
            }
            ctx.request_repaint();
            let state_clone = state.clone();
            let ctx_clone = ctx.clone();
            tokio::spawn(async move {
                let res = youtube_client_lib::YtDlpMetadataClient::inspect_video_formats(&vid)
                    .await
                    .map_err(|e| e.to_string());
                let mut s = lock_state(&state_clone);
                if s.pro.inspecting_formats_for.as_deref() == Some(vid.as_str()) {
                    s.pro.inspected_formats = Some(res);
                    ctx_clone.request_repaint();
                }
            });
            true
        }
        PendingAction::ResumePausedDownload { video_id } => {
            let entry_opt = {
                let s = lock_state(state);
                s.pro
                    .persistent_downloads
                    .entries
                    .iter()
                    .find(|e| e.video_id == *video_id)
                    .cloned()
            };
            if let Some(entry) = entry_opt {
                let video = youtube_client_lib::Video::new(
                    entry.video_id,
                    entry.title,
                    "",
                    "",
                    "",
                    entry.channel_title,
                );
                spawn_download_with_custom_format(
                    state.clone(),
                    ctx.clone(),
                    video,
                    entry.is_audio,
                    None,
                    None,
                    entry.custom_format,
                );
            }
            true
        }
        PendingAction::ResumeAllPausedDownloads => {
            let entries = lock_state(state)
                .pro
                .persistent_downloads
                .resumable_entries();
            let count = entries.len();
            for entry in entries {
                let video = youtube_client_lib::Video::new(
                    entry.video_id,
                    entry.title,
                    "",
                    "",
                    "",
                    entry.channel_title,
                );
                spawn_download_with_custom_format(
                    state.clone(),
                    ctx.clone(),
                    video,
                    entry.is_audio,
                    None,
                    None,
                    entry.custom_format,
                );
            }
            if count > 0 {
                lock_state(state).set_toast(format!("Resumed {count} paused download(s)."), false);
            }
            true
        }
        PendingAction::AddAutoSyncRule {
            channel_id,
            channel_title,
            is_audio,
        } => {
            let mut s = lock_state(state);
            let rule = youtube_client_lib::AutoSyncRule {
                id: format!("sync_{channel_id}"),
                channel_id: channel_id.clone(),
                channel_title: channel_title.clone(),
                enabled: true,
                interval_mins: 120,
                include_keyword: String::new(),
                exclude_keyword: String::new(),
                min_duration_secs: Some(65),
                max_duration_secs: None,
                is_audio: *is_audio,
                keep_latest_n: Some(10),
                last_checked_unix: 0,
            };
            s.pro.auto_sync_store.add_or_replace(rule);
            if !s.pro.auto_sync_path.as_os_str().is_empty() {
                let _ = s.pro.auto_sync_store.save_to_file(&s.pro.auto_sync_path);
            }
            s.set_toast(
                format!("Added Smart Auto-Download rule for '{channel_title}' (every 2h, skips Shorts, keeps latest 10)."),
                false,
            );
            ctx.request_repaint();
            true
        }
        PendingAction::RemoveAutoSyncRule { rule_id } => {
            let mut s = lock_state(state);
            s.pro.auto_sync_store.remove(rule_id);
            if !s.pro.auto_sync_path.as_os_str().is_empty() {
                let _ = s.pro.auto_sync_store.save_to_file(&s.pro.auto_sync_path);
            }
            s.set_toast("Removed Auto-Sync rule.", false);
            ctx.request_repaint();
            true
        }
        PendingAction::ToggleAutoSyncRule { rule_id } => {
            let mut s = lock_state(state);
            if let Some(r) = s
                .pro
                .auto_sync_store
                .rules
                .iter_mut()
                .find(|r| r.id == *rule_id)
            {
                r.enabled = !r.enabled;
            }
            if !s.pro.auto_sync_path.as_os_str().is_empty() {
                let _ = s.pro.auto_sync_store.save_to_file(&s.pro.auto_sync_path);
            }
            ctx.request_repaint();
            true
        }
        PendingAction::RunDueAutoSyncRules => {
            let (rules, base_dir) = {
                let mut s = lock_state(state);
                let enabled: Vec<youtube_client_lib::AutoSyncRule> = s
                    .pro
                    .auto_sync_store
                    .rules
                    .iter()
                    .filter(|r| r.enabled)
                    .cloned()
                    .collect();
                for r in &enabled {
                    s.pro.auto_sync_store.mark_checked(&r.id);
                }
                if !s.pro.auto_sync_path.as_os_str().is_empty() {
                    let _ = s.pro.auto_sync_store.save_to_file(&s.pro.auto_sync_path);
                }
                s.set_toast(
                    format!("Running {} Smart Auto-Sync rule(s)...", enabled.len()),
                    false,
                );
                (enabled, s.downloads_dir.clone())
            };
            ctx.request_repaint();
            let state_clone = state.clone();
            let ctx_clone = ctx.clone();
            tokio::spawn(async move {
                let http = youtube_client_lib::utils::default_http_client();
                let mut queued_total = 0usize;
                for rule in rules {
                    if let Ok(vids) =
                        youtube_client_lib::fetch_channel_videos_via_rss(&http, &rule.channel_id)
                            .await
                    {
                        let keep_limit = rule.keep_latest_n.unwrap_or(5);
                        for v in vids
                            .into_iter()
                            .filter(|v| rule.matches_video(v))
                            .take(keep_limit.min(5))
                        {
                            let out = youtube_client_lib::utils::get_download_path(
                                &base_dir,
                                &v.channel_title,
                                &v.title,
                                &v.id,
                                rule.is_audio,
                            );
                            if !out.exists() {
                                spawn_download(
                                    state_clone.clone(),
                                    ctx_clone.clone(),
                                    v,
                                    rule.is_audio,
                                    None,
                                    None,
                                );
                                queued_total += 1;
                            }
                        }
                    }
                    if let Some(keep_n) = rule.keep_latest_n {
                        let _ = youtube_client_lib::enforce_channel_retention(
                            &base_dir,
                            &rule.channel_title,
                            keep_n,
                        );
                    }
                }
                let mut s = lock_state(&state_clone);
                s.set_toast(
                    format!("Smart Auto-Sync checked — {queued_total} new episode(s) queued."),
                    false,
                );
                ctx_clone.request_repaint();
            });
            true
        }
        PendingAction::SpawnDownload {
            video,
            is_audio,
            resolution,
            audio_bitrate,
        } => {
            spawn_download(
                state.clone(),
                ctx.clone(),
                video.clone(),
                *is_audio,
                *resolution,
                *audio_bitrate,
            );
            true
        }
        PendingAction::CancelDownload { video_id } => {
            let mut s = lock_state(state);
            if let Some(token) = s.download_cancel_tokens.remove(video_id) {
                token.cancel();
            }
            s.downloads.remove(video_id);
            s.set_toast("Cancelling download...", false);
            ctx.request_repaint();
            true
        }
        PendingAction::DownloadPlaylist { videos, is_audio } => {
            let mut queued = 0usize;
            for video in videos {
                let already_busy_or_done = {
                    let s = lock_state(state);
                    matches!(
                        s.downloads.get(&video.id),
                        Some(
                            youtube_client_lib::utils::DownloadStatus::Downloading { .. }
                                | youtube_client_lib::utils::DownloadStatus::Finished(_)
                        )
                    )
                };
                if !already_busy_or_done {
                    spawn_download(
                        state.clone(),
                        ctx.clone(),
                        video.clone(),
                        *is_audio,
                        None,
                        None,
                    );
                    queued += 1;
                }
            }
            let mut s = lock_state(state);
            if queued > 0 {
                let kind = if *is_audio { "MP3 audio" } else { "MP4 video" };
                s.set_toast(
                    format!(
                        "Queued {queued} playlist items for {kind} download (max 2 concurrent)."
                    ),
                    false,
                );
            } else {
                s.set_toast(
                    "All playlist videos are already downloaded or queued.",
                    false,
                );
            }
            true
        }
        PendingAction::BatchDownloadUrls {
            raw_input,
            is_audio,
        } => {
            let ids = youtube_client_lib::extract_batch_video_ids(raw_input);
            if ids.is_empty() {
                let mut s = lock_state(state);
                s.set_toast(
                    "No valid YouTube URLs or Video IDs found in pasted text.",
                    true,
                );
                return true;
            }
            for vid in &ids {
                let video = youtube_client_lib::Video::new(
                    vid.clone(),
                    format!("YouTube Video ({vid})"),
                    "",
                    "",
                    format!("https://i.ytimg.com/vi/{vid}/hqdefault.jpg"),
                    "",
                );
                spawn_download(state.clone(), ctx.clone(), video, *is_audio, None, None);
            }
            let mut s = lock_state(state);
            let kind = if *is_audio { "MP3 audio" } else { "MP4 video" };
            s.set_toast(
                format!("Queued {} pasted URL(s) for {kind} download.", ids.len()),
                false,
            );
            true
        }
        PendingAction::RetryFailedDownload { video_id } => {
            let (title, is_audio) = {
                let s = lock_state(state);
                s.download_metadata
                    .get(video_id)
                    .cloned()
                    .unwrap_or_else(|| (format!("YouTube Video ({video_id})"), false))
            };
            let video = youtube_client_lib::Video::new(
                video_id.clone(),
                title,
                "",
                "",
                format!("https://i.ytimg.com/vi/{video_id}/hqdefault.jpg"),
                "",
            );
            spawn_download(state.clone(), ctx.clone(), video, is_audio, None, None);
            true
        }
        PendingAction::RetryAllFailedDownloads => {
            let failed_items: Vec<(String, String, bool)> = {
                let s = lock_state(state);
                s.downloads
                    .iter()
                    .filter_map(|(vid, st)| {
                        if matches!(st, youtube_client_lib::utils::DownloadStatus::Failed(_)) {
                            let (title, is_audio) = s
                                .download_metadata
                                .get(vid)
                                .cloned()
                                .unwrap_or_else(|| (format!("YouTube Video ({vid})"), false));
                            Some((vid.clone(), title, is_audio))
                        } else {
                            None
                        }
                    })
                    .collect()
            };
            let count = failed_items.len();
            for (vid, title, is_audio) in failed_items {
                let video = youtube_client_lib::Video::new(
                    vid.clone(),
                    title,
                    "",
                    "",
                    format!("https://i.ytimg.com/vi/{vid}/hqdefault.jpg"),
                    "",
                );
                spawn_download(state.clone(), ctx.clone(), video, is_audio, None, None);
            }
            let mut s = lock_state(state);
            s.set_toast(format!("Retrying {count} failed download(s)..."), false);
            true
        }
        PendingAction::ClearCompletedDownloads => {
            let mut s = lock_state(state);
            s.downloads.retain(|_, st| {
                !matches!(st, youtube_client_lib::utils::DownloadStatus::Finished(_))
            });
            s.set_toast("Cleared completed downloads from session list.", false);
            ctx.request_repaint();
            true
        }
        PendingAction::ClearFailedDownloads => {
            let mut s = lock_state(state);
            s.downloads.retain(|_, st| {
                !matches!(st, youtube_client_lib::utils::DownloadStatus::Failed(_))
            });
            s.set_toast("Cleared failed downloads from session list.", false);
            ctx.request_repaint();
            true
        }
        _ => false,
    }
}
