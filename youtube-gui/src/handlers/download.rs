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
        _ => false,
    }
}
