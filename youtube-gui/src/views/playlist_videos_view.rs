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
                let filter_id =
                    ui.make_persistent_id(format!("playlist_videos_filter_{playlist_id}"));
                let mut filter_text = ui
                    .data_mut(|d| d.get_temp::<String>(filter_id))
                    .unwrap_or_default();

                let (next_tok, loading_more) = {
                    let s = crate::types::lock_state(state);
                    (
                        s.pro.playlist_videos_next_page.clone(),
                        s.pro.loading_more_playlist_videos,
                    )
                };

                let sort_id = ui.make_persistent_id(format!("playlist_videos_sort_{playlist_id}"));
                // 0 = Default, 1 = Shortest, 2 = Longest, 3 = Title A-Z, 4 = Channel A-Z
                let mut sort_mode = ui.data_mut(|d| d.get_temp::<u8>(sort_id)).unwrap_or(0);

                ui.horizontal_wrapped(|ui| {
                    ui.label("🔎 Filter playlist:");
                    ui.add(
                        egui::TextEdit::singleline(&mut filter_text)
                            .hint_text("Search title or channel inside playlist...")
                            .desired_width(220.0),
                    );
                    if !filter_text.is_empty() && ui.small_button("✖").clicked() {
                        filter_text.clear();
                    }
                    ui.separator();
                    let sort_label = match sort_mode {
                        1 => "Sort: Shortest",
                        2 => "Sort: Longest",
                        3 => "Sort: Title A–Z",
                        4 => "Sort: Channel A–Z",
                        _ => "Sort: Playlist Order",
                    };
                    egui::ComboBox::from_id_source(("pl_vids_sort_cb", playlist_id))
                        .selected_text(sort_label)
                        .width(145.0)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut sort_mode, 0, "Playlist Order");
                            ui.selectable_value(&mut sort_mode, 1, "Shortest First");
                            ui.selectable_value(&mut sort_mode, 2, "Longest First");
                            ui.selectable_value(&mut sort_mode, 3, "Title A–Z");
                            ui.selectable_value(&mut sort_mode, 4, "Channel A–Z");
                        });
                    if ui
                        .button("🧹 Deduplicate")
                        .on_hover_text("Remove duplicate or empty video entries from this playlist")
                        .clicked()
                    {
                        action = Some(PendingAction::DeduplicatePlaylist {
                            playlist_id: playlist_id.to_string(),
                        });
                    }
                    if next_tok.is_some() {
                        ui.separator();
                        if loading_more {
                            ui.spinner();
                            ui.label("Loading remaining items...");
                        } else if ui
                            .button("⬇ Load All Items")
                            .on_hover_text(
                                "Fetch all remaining pages of this playlist (up to 1,000 items)",
                            )
                            .clicked()
                        {
                            action = Some(PendingAction::LoadAllPlaylistVideos {
                                playlist_id: playlist_id.to_string(),
                            });
                        }
                    }
                });
                ui.data_mut(|d| {
                    d.insert_temp(filter_id, filter_text.clone());
                    d.insert_temp(sort_id, sort_mode);
                });
                ui.add_space(6.0);

                let q = filter_text.trim().to_lowercase();
                let mut visible: Vec<&Video> = vids
                    .iter()
                    .filter(|v| {
                        q.is_empty()
                            || v.title.to_lowercase().contains(&q)
                            || v.channel_title.to_lowercase().contains(&q)
                    })
                    .collect();
                match sort_mode {
                    1 => visible.sort_by_key(|v| v.duration_seconds.unwrap_or(u64::MAX)),
                    2 => {
                        visible.sort_by_key(|v| std::cmp::Reverse(v.duration_seconds.unwrap_or(0)))
                    }
                    3 => visible.sort_by_key(|a| a.title.to_lowercase()),
                    4 => visible.sort_by_key(|a| a.channel_title.to_lowercase()),
                    _ => {}
                }

                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for video in visible {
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

                        if let Some(tok) = next_tok {
                            ui.add_space(8.0);
                            ui.vertical_centered(|ui| {
                                if loading_more {
                                    ui.spinner();
                                    ui.label("Loading more playlist videos...");
                                } else {
                                    ui.horizontal(|ui| {
                                        if ui
                                            .button(egui::RichText::new("⬇ Load Next 50").strong())
                                            .clicked()
                                        {
                                            action = Some(PendingAction::LoadMorePlaylistVideos {
                                                playlist_id: playlist_id.to_string(),
                                                page_token: tok,
                                            });
                                        }
                                        if ui.button("⬇ Load All Remaining").clicked() {
                                            action = Some(PendingAction::LoadAllPlaylistVideos {
                                                playlist_id: playlist_id.to_string(),
                                            });
                                        }
                                    });
                                }
                            });
                            ui.add_space(12.0);
                        }
                    });
            }
        }
    }

    action
}
