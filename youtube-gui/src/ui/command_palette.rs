//! `Ctrl+K` Command Palette modal renderer (SRP).

use std::sync::{Arc, Mutex};

use eframe::egui;

use crate::types::{AppState, PendingAction, lock_state};

/// Render the Command Palette modal and return any selected action.
pub fn render_command_palette(
    ctx: &egui::Context,
    state: &Arc<Mutex<AppState>>,
    open: &mut bool,
    query: &mut String,
) -> Option<PendingAction> {
    let mut action = None;
    let mut keep_open = true;

    egui::Window::new("⚡ Command Palette (Ctrl+K)")
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 60.0))
        .default_width(460.0)
        .open(&mut keep_open)
        .show(ctx, |ui| {
            let resp = ui.add(
                egui::TextEdit::singleline(query)
                    .hint_text("Type a view, channel, playlist, or paste any YouTube URL...")
                    .desired_width(440.0),
            );
            resp.request_focus();
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                *open = false;
            }
            ui.add_space(6.0);
            ui.separator();
            ui.add_space(4.0);

            let q = query.trim().to_string();
            let q_lower = q.to_lowercase();

            if let Some(vid_id) = youtube_client_lib::extract_video_id_from_url(&q) {
                ui.label(
                    egui::RichText::new(format!("🎬 Detected Video ID: {vid_id}"))
                        .strong()
                        .color(egui::Color32::from_rgb(130, 220, 170)),
                );
                ui.horizontal(|ui| {
                    if ui.button("📄 Open Details").clicked() {
                        let video = youtube_client_lib::Video::new(
                            vid_id.clone(),
                            format!("YouTube Video ({vid_id})"),
                            "",
                            "",
                            format!("https://i.ytimg.com/vi/{vid_id}/hqdefault.jpg"),
                            "",
                        );
                        action = Some(PendingAction::LoadVideoDetails { video });
                        *open = false;
                    }
                    if ui.button("▶ Stream in MPV").clicked() {
                        action = Some(PendingAction::StreamVideo {
                            video_id: vid_id.clone(),
                            start_secs: None,
                        });
                        *open = false;
                    }
                    if ui.button("🎧 Listen Audio").clicked() {
                        action = Some(PendingAction::StreamAudioDirect {
                            video_id: vid_id.clone(),
                            title: format!("YouTube Video ({vid_id})"),
                            start_secs: None,
                        });
                        *open = false;
                    }
                });
                ui.separator();
            }

            egui::ScrollArea::vertical()
                .max_height(260.0)
                .show(ui, |ui| {
                    let nav_items = [
                        ("📺 Go to Subscriptions", PendingAction::GoToSubscriptions),
                        ("🆕 Go to New Videos Feed", PendingAction::GoToNewVideos),
                        ("📂 Go to Playlists", PendingAction::LoadPlaylists),
                        ("📁 Go to Offline Library", PendingAction::GoToLibrary),
                        ("⬇ Go to Downloads Manager", PendingAction::GoToDownloads),
                        ("⏱ Go to Watch History", PendingAction::GoToHistory),
                        ("⚙ Go to Settings", PendingAction::GoToSettings),
                        ("📋 Toggle Up Next Queue", PendingAction::ToggleQueueDrawer),
                    ];
                    for (label, act) in nav_items {
                        if q_lower.is_empty() || label.to_lowercase().contains(&q_lower) {
                            if ui.selectable_label(false, label).clicked() {
                                action = Some(act);
                                *open = false;
                            }
                        }
                    }

                    if !q_lower.is_empty() {
                        let matching_subs: Vec<youtube_client_lib::Subscription> = {
                            let s = lock_state(state);
                            match &s.subscriptions {
                                Some(Ok(subs)) => subs
                                    .iter()
                                    .filter(|c| c.title.to_lowercase().contains(&q_lower))
                                    .take(8)
                                    .cloned()
                                    .collect(),
                                _ => Vec::new(),
                            }
                        };
                        if !matching_subs.is_empty() {
                            ui.separator();
                            ui.label(
                                egui::RichText::new("Channels")
                                    .small()
                                    .color(egui::Color32::GRAY),
                            );
                            for sub in matching_subs {
                                if ui
                                    .selectable_label(false, format!("👤 {}", sub.title))
                                    .clicked()
                                {
                                    action = Some(PendingAction::LoadChannel {
                                        id: sub.channel_id,
                                        title: sub.title,
                                        description: sub.description,
                                    });
                                    *open = false;
                                }
                            }
                        }
                    }
                });
        });

    if !keep_open {
        *open = false;
    }

    action
}
