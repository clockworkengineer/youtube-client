use eframe::egui;
use std::sync::{Arc, Mutex};

use crate::actions::spawn_download;
use crate::types::{AppState, PendingAction, lock_state};

/// Handle media download actions (Single Responsibility Principle).
pub fn handle_download_action(
    action: &PendingAction,
    state: &Arc<Mutex<AppState>>,
    ctx: &egui::Context,
) -> bool {
    match action {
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
