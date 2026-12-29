//! Up Next playback queue side panel renderer (SRP).

use std::sync::{Arc, Mutex};

use eframe::egui;

use crate::types::{AppState, PendingAction, lock_state};

/// Render the collapsible Up Next queue side panel and return any triggered action.
pub fn render_queue_drawer(
    ctx: &egui::Context,
    state: &Arc<Mutex<AppState>>,
    queue_len: usize,
) -> Option<PendingAction> {
    let mut action = None;

    egui::SidePanel::right("queue_drawer")
        .resizable(true)
        .default_width(280.0)
        .min_width(220.0)
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading(
                    egui::RichText::new(format!("📋 Up Next ({queue_len})"))
                        .size(16.0)
                        .strong(),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("✖").on_hover_text("Close Queue").clicked() {
                        action = Some(PendingAction::ToggleQueueDrawer);
                    }
                    if queue_len > 1
                        && ui
                            .small_button("🔀")
                            .on_hover_text("Shuffle upcoming queue")
                            .clicked()
                    {
                        action = Some(PendingAction::ShuffleQueue);
                    }
                    if queue_len > 0
                        && ui
                            .small_button("💾")
                            .on_hover_text("Save queue as a local playlist")
                            .clicked()
                    {
                        action = Some(PendingAction::SaveQueueAsPlaylist {
                            title: format!(
                                "Saved Queue ({})",
                                youtube_client_lib::utils::format_unix_to_rfc3339(
                                    youtube_client_lib::utils::now_unix_secs()
                                )
                                .get(..10)
                                .unwrap_or("Playlist")
                            ),
                        });
                    }
                    if queue_len > 0
                        && ui
                            .small_button("🗑 Clear")
                            .on_hover_text("Clear upcoming queue")
                            .clicked()
                    {
                        action = Some(PendingAction::RequestConfirm(Box::new(
                            crate::ui::ConfirmModalRequest {
                                title: "Clear Playback Queue".to_string(),
                                message: format!(
                                    "Remove all {queue_len} upcoming item(s) from your Up Next queue?"
                                ),
                                confirm_label: "🗑 Clear Queue".to_string(),
                                is_danger: true,
                                action: PendingAction::ClearQueue,
                            },
                        )));
                    }
                });
            });
            ui.separator();

            let queue_items: Vec<youtube_client_lib::QueueItem> = {
                let s = lock_state(state);
                s.queue.items().iter().cloned().collect()
            };

            if queue_items.is_empty() {
                ui.vertical_centered(|ui| {
                    ui.add_space(30.0);
                    ui.label(egui::RichText::new("Queue is empty.").color(egui::Color32::GRAY));
                    ui.label(
                        egui::RichText::new(
                            "Click '+ Queue' on any video card to build a playlist.",
                        )
                        .small()
                        .color(egui::Color32::GRAY),
                    );
                });
            } else {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for (idx, item) in queue_items.iter().enumerate() {
                        ui.group(|ui| {
                            ui.horizontal(|ui| {
                                let badge = if item.is_audio { "🎧" } else { "🎬" };
                                ui.label(badge);
                                ui.vertical(|ui| {
                                    ui.label(egui::RichText::new(&item.title).strong().small());
                                    if !item.channel_title.is_empty() {
                                        ui.label(
                                            egui::RichText::new(&item.channel_title)
                                                .small()
                                                .color(egui::Color32::GRAY),
                                        );
                                    }
                                });
                            });
                            ui.horizontal(|ui| {
                                if idx > 0 && ui.small_button("⬆").clicked() {
                                    action = Some(PendingAction::MoveQueueItem {
                                        index: idx,
                                        up: true,
                                    });
                                }
                                if idx + 1 < queue_items.len() && ui.small_button("⬇").clicked() {
                                    action = Some(PendingAction::MoveQueueItem {
                                        index: idx,
                                        up: false,
                                    });
                                }
                                if ui
                                    .small_button("✖ Remove")
                                    .on_hover_text("Remove from queue")
                                    .clicked()
                                {
                                    action = Some(PendingAction::RemoveFromQueue { index: idx });
                                }
                            });
                        });
                        ui.add_space(3.0);
                    }
                });
            }
        });

    action
}
