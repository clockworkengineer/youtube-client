use eframe::egui;
use std::sync::{Arc, Mutex, mpsc::Sender};
use youtube_client_lib::Video;

use crate::types::{AppState, PendingAction, PlayerCommand};
use crate::views::{draw_video_card_in_playlist, render_error_banner};

#[allow(clippy::too_many_arguments)]
pub fn render_playlist_videos_view(
    state: &Arc<Mutex<AppState>>,
    http_client: &reqwest::Client,
    audio_tx: &Sender<PlayerCommand>,
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    playlist_id: &str,
    playlist_title: &str,
    videos: &Option<Result<Arc<Vec<Video>>, String>>,
) -> Option<PendingAction> {
    let mut action = None;

    ui.horizontal_wrapped(|ui| {
        if ui
            .button("⬅ Back")
            .on_hover_text("Return to Playlists (Esc / Alt+Left)")
            .clicked()
        {
            action = Some(PendingAction::GoBack);
        }
        ui.add_space(10.0);
        ui.heading(
            egui::RichText::new(format!("📂 {playlist_title}"))
                .size(22.0)
                .strong()
                .color(egui::Color32::WHITE),
        )
        .on_hover_text(format!("Playlist ID: {playlist_id}"));
        if let Some(Ok(vids)) = videos {
            ui.add_space(6.0);
            ui.label(
                egui::RichText::new(format!("({} videos)", vids.len()))
                    .size(13.0)
                    .color(egui::Color32::GRAY),
            );
        }
        ui.add_space(16.0);
        if ui
            .button("🔄 Refresh")
            .on_hover_text("Reload videos in this playlist (F5)")
            .clicked()
        {
            action = Some(PendingAction::RetryPlaylistVideos {
                id: playlist_id.to_string(),
                title: playlist_title.to_string(),
            });
        }
        if let Some(Ok(vids)) = videos {
            if !vids.is_empty() {
                if ui
                    .button(
                        egui::RichText::new("▶ Play All")
                            .strong()
                            .color(egui::Color32::from_rgb(120, 235, 140)),
                    )
                    .on_hover_text(
                        "Queue all videos in this playlist and start playing immediately (auto-plays next)",
                    )
                    .clicked()
                {
                    action = Some(PendingAction::PlayPlaylist {
                        videos: vids.as_ref().clone(),
                        is_audio: false,
                        replace_queue: true,
                    });
                }
                if ui
                    .button(
                        egui::RichText::new("🎧 Play All (Audio)")
                            .strong()
                            .color(egui::Color32::from_rgb(130, 200, 255)),
                    )
                    .on_hover_text(
                        "Queue all tracks as background audio and start listening immediately (auto-plays next)",
                    )
                    .clicked()
                {
                    action = Some(PendingAction::PlayPlaylist {
                        videos: vids.as_ref().clone(),
                        is_audio: true,
                        replace_queue: true,
                    });
                }
                if ui
                    .button("+ Queue All")
                    .on_hover_text("Append all videos in this playlist to the Up Next queue")
                    .clicked()
                {
                    action = Some(PendingAction::PlayPlaylist {
                        videos: vids.as_ref().clone(),
                        is_audio: false,
                        replace_queue: false,
                    });
                }
                if ui
                    .button("📥 Download All (MP4)")
                    .on_hover_text(
                        "Queue all videos in this playlist for MP4 download (max 2 concurrent)",
                    )
                    .clicked()
                {
                    action = Some(PendingAction::DownloadPlaylist {
                        videos: vids.as_ref().clone(),
                        is_audio: false,
                    });
                }
                if ui
                    .button("🎧 Download All (MP3)")
                    .on_hover_text("Queue all videos in this playlist for MP3 audio download")
                    .clicked()
                {
                    action = Some(PendingAction::DownloadPlaylist {
                        videos: vids.as_ref().clone(),
                        is_audio: true,
                    });
                }
            }
        }
    });
    ui.add_space(10.0);
    ui.separator();
    ui.add_space(10.0);

    match videos {
        None => {
            ui.vertical_centered(|ui| {
                ui.add_space(50.0);
                ui.spinner();
                ui.label("Loading playlist videos...");
            });
        }
        Some(Err(err_msg)) => {
            let mut banner_action = PendingAction::None;
            render_error_banner(
                ui,
                "Failed to load playlist videos",
                err_msg,
                PendingAction::RetryPlaylistVideos {
                    id: playlist_id.to_string(),
                    title: playlist_title.to_string(),
                },
                &mut banner_action,
            );
            if !matches!(banner_action, PendingAction::None) {
                action = Some(banner_action);
            }
        }
        Some(Ok(vids)) => {
            if vids.is_empty() {
                ui.vertical_centered(|ui| {
                    ui.add_space(50.0);
                    ui.label("No videos found in this playlist.");
                });
            } else {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for video in vids.iter() {
                            let mut card_action = PendingAction::None;
                            draw_video_card_in_playlist(
                                state,
                                http_client,
                                audio_tx,
                                ui,
                                ctx,
                                video,
                                &mut card_action,
                                false,
                                Some((playlist_id, playlist_title)),
                            );
                            if !matches!(card_action, PendingAction::None) {
                                action = Some(card_action);
                            }
                        }
                    });
            }
        }
    }

    action
}
