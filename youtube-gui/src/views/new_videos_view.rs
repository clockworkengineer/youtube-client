use eframe::egui;
use std::collections::HashSet;
use std::sync::{Arc, Mutex, mpsc::Sender};
use youtube_client_lib::Video;

use crate::types::{AppState, PendingAction, PlayerCommand, lock_state};
use crate::views::{draw_video_card_with_dismiss, render_error_banner};

#[derive(Clone, Copy, PartialEq, Eq)]
enum FeedStatusFilter {
    All,
    Unwatched,
    InProgress,
    Watched,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FeedSortOrder {
    Newest,
    Oldest,
    ChannelAsc,
}

pub fn render_new_videos_view(
    state: &Arc<Mutex<AppState>>,
    http_client: &reqwest::Client,
    audio_tx: &Sender<PlayerCommand>,
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    new_videos: &Option<Result<Arc<Vec<Video>>, String>>,
    cleared_video_count: usize,
) -> Option<PendingAction> {
    let mut action = None;
    let (has_undo, watched_ids, in_progress_ids) = {
        let s = lock_state(state);
        let in_prog: HashSet<String> = s
            .playback_positions
            .iter()
            .filter(|(_, p)| p.position_secs > 5.0)
            .map(|(k, _)| k.clone())
            .collect();
        (
            s.last_dismissed_video.is_some(),
            s.watched_video_ids.clone(),
            in_prog,
        )
    };
    let has_videos = matches!(new_videos, Some(Ok(v)) if !v.is_empty());

    let confirm_id = ui.make_persistent_id("confirm_clear_all_new_videos");
    let mut confirm_clear_all = ui
        .data_mut(|d| d.get_temp::<bool>(confirm_id))
        .unwrap_or(false);

    let status_filter_id = ui.make_persistent_id("new_videos_status_filter");
    let mut status_filter = ui
        .data_mut(|d| d.get_temp::<u8>(status_filter_id))
        .map(|v| match v {
            1 => FeedStatusFilter::Unwatched,
            2 => FeedStatusFilter::InProgress,
            3 => FeedStatusFilter::Watched,
            _ => FeedStatusFilter::All,
        })
        .unwrap_or(FeedStatusFilter::All);

    let sort_id = ui.make_persistent_id("new_videos_sort_order");
    let mut sort_order = ui
        .data_mut(|d| d.get_temp::<u8>(sort_id))
        .map(|v| match v {
            1 => FeedSortOrder::Oldest,
            2 => FeedSortOrder::ChannelAsc,
            _ => FeedSortOrder::Newest,
        })
        .unwrap_or(FeedSortOrder::Newest);

    let group_id = ui.make_persistent_id("new_videos_group_filter");
    let mut selected_group = ui
        .data_mut(|d| d.get_temp::<String>(group_id))
        .unwrap_or_default();

    let grid_id = ui.make_persistent_id("new_videos_grid_layout");
    let mut use_grid = ui
        .data_mut(|d| d.get_temp::<bool>(grid_id))
        .unwrap_or(false);

    let store = youtube_client_lib::LocalProfileStore::load_default();
    let groups = store.list_groups();

    ui.horizontal_wrapped(|ui| {
        ui.heading(
            egui::RichText::new("🆕 New Videos Feed")
                .size(22.0)
                .strong()
                .color(egui::Color32::WHITE),
        );
        if let Some(Ok(vids)) = new_videos {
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
            .on_hover_text("Fetch latest videos from your subscriptions (F5)")
            .clicked()
        {
            action = Some(PendingAction::LoadNewVideos);
        }

        if has_undo {
            ui.add_space(6.0);
            if ui
                .button(
                    egui::RichText::new("↩ Undo Dismiss")
                        .color(egui::Color32::from_rgb(130, 210, 255)),
                )
                .on_hover_text("Restore the most recently dismissed video")
                .clicked()
            {
                action = Some(PendingAction::UndoDismissVideo);
            }
        }

        ui.add_space(6.0);
        if confirm_clear_all {
            ui.label(
                egui::RichText::new("Clear all videos?")
                    .color(egui::Color32::from_rgb(255, 180, 100)),
            );
            if ui
                .button(
                    egui::RichText::new("✔ Yes, Clear All")
                        .color(egui::Color32::from_rgb(255, 100, 100))
                        .strong(),
                )
                .clicked()
            {
                confirm_clear_all = false;
                action = Some(PendingAction::ClearAllNewVideos);
            }
            if ui.button("Cancel").clicked() {
                confirm_clear_all = false;
            }
        } else if ui
            .add_enabled(has_videos, egui::Button::new("🗑 Clear All"))
            .on_hover_text("Dismiss all currently listed videos from the feed")
            .on_disabled_hover_text("Feed is already empty")
            .clicked()
        {
            confirm_clear_all = true;
        }

        if cleared_video_count > 0 {
            ui.add_space(6.0);
            if ui
                .button(format!("↺ Restore All ({cleared_video_count})"))
                .on_hover_text("Restore all previously dismissed videos back into the feed")
                .clicked()
            {
                action = Some(PendingAction::ResetClearedVideos);
            }
        }
    });

    ui.add_space(6.0);
    // Smart Feed Filter & Sort Bar
    ui.horizontal_wrapped(|ui| {
        ui.label(
            egui::RichText::new("Show:")
                .small()
                .color(egui::Color32::GRAY),
        );
        for (label, f) in [
            ("All", FeedStatusFilter::All),
            ("Unwatched", FeedStatusFilter::Unwatched),
            ("In Progress", FeedStatusFilter::InProgress),
            ("Watched", FeedStatusFilter::Watched),
        ] {
            if ui.selectable_label(status_filter == f, label).clicked() {
                status_filter = f;
            }
        }

        ui.separator();
        ui.label(
            egui::RichText::new("Sort:")
                .small()
                .color(egui::Color32::GRAY),
        );
        let sort_label = match sort_order {
            FeedSortOrder::Newest => "Newest",
            FeedSortOrder::Oldest => "Oldest",
            FeedSortOrder::ChannelAsc => "Channel A–Z",
        };
        egui::ComboBox::from_id_source("new_videos_sort_cb")
            .selected_text(sort_label)
            .width(100.0)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut sort_order, FeedSortOrder::Newest, "Newest");
                ui.selectable_value(&mut sort_order, FeedSortOrder::Oldest, "Oldest");
                ui.selectable_value(&mut sort_order, FeedSortOrder::ChannelAsc, "Channel A–Z");
            });

        if !groups.is_empty() {
            ui.separator();
            ui.label(
                egui::RichText::new("Group:")
                    .small()
                    .color(egui::Color32::GRAY),
            );
            if ui
                .selectable_label(selected_group.is_empty(), "All")
                .clicked()
            {
                selected_group.clear();
            }
            for g in &groups {
                if ui.selectable_label(selected_group == *g, g).clicked() {
                    selected_group = g.clone();
                }
            }
        }

        ui.separator();
        if ui.selectable_label(!use_grid, "☰ List").clicked() {
            use_grid = false;
        }
        if ui.selectable_label(use_grid, "⊞ Grid").clicked() {
            use_grid = true;
        }
    });

    ui.data_mut(|d| {
        d.insert_temp(confirm_id, confirm_clear_all);
        d.insert_temp(grid_id, use_grid);
        d.insert_temp(
            status_filter_id,
            match status_filter {
                FeedStatusFilter::All => 0u8,
                FeedStatusFilter::Unwatched => 1u8,
                FeedStatusFilter::InProgress => 2u8,
                FeedStatusFilter::Watched => 3u8,
            },
        );
        d.insert_temp(
            sort_id,
            match sort_order {
                FeedSortOrder::Newest => 0u8,
                FeedSortOrder::Oldest => 1u8,
                FeedSortOrder::ChannelAsc => 2u8,
            },
        );
        d.insert_temp(group_id, selected_group.clone());
    });

    ui.add_space(8.0);
    ui.separator();
    ui.add_space(8.0);

    match new_videos {
        None => {
            ui.vertical_centered(|ui| {
                ui.add_space(100.0);
                ui.spinner();
                ui.add_space(10.0);
                ui.label("Loading latest videos from your subscriptions...");
            });
        }
        Some(Err(err_msg)) => {
            let mut banner_action = PendingAction::None;
            render_error_banner(
                ui,
                "Failed to load new videos feed",
                err_msg,
                PendingAction::LoadNewVideos,
                &mut banner_action,
            );
            if !matches!(banner_action, PendingAction::None) {
                action = Some(banner_action);
            }
        }
        Some(Ok(vids)) => {
            let allowed_channels: Option<HashSet<String>> = if selected_group.is_empty() {
                None
            } else {
                Some(
                    store
                        .list_subscriptions(Some(&selected_group))
                        .into_iter()
                        .map(|s| s.title.to_lowercase())
                        .collect(),
                )
            };

            let mut filtered: Vec<&Video> = vids
                .iter()
                .filter(|v| match status_filter {
                    FeedStatusFilter::All => true,
                    FeedStatusFilter::Unwatched => !watched_ids.contains(&v.id),
                    FeedStatusFilter::InProgress => in_progress_ids.contains(&v.id),
                    FeedStatusFilter::Watched => watched_ids.contains(&v.id),
                })
                .filter(|v| match &allowed_channels {
                    None => true,
                    Some(set) => set.contains(&v.channel_title.to_lowercase()),
                })
                .collect();

            match sort_order {
                FeedSortOrder::Newest => {
                    filtered.sort_by(|a, b| b.published_at.cmp(&a.published_at));
                }
                FeedSortOrder::Oldest => {
                    filtered.sort_by(|a, b| a.published_at.cmp(&b.published_at));
                }
                FeedSortOrder::ChannelAsc => {
                    filtered.sort_by(|a, b| {
                        a.channel_title
                            .to_lowercase()
                            .cmp(&b.channel_title.to_lowercase())
                    });
                }
            }

            if filtered.is_empty() {
                ui.vertical_centered(|ui| {
                    ui.add_space(50.0);
                    if vids.is_empty() {
                        ui.label("You're all caught up! No new videos in your feed.");
                    } else {
                        ui.label("No videos match the active feed filters.");
                    }
                    if cleared_video_count > 0 {
                        ui.add_space(8.0);
                        if ui
                            .button(format!("↺ Restore {cleared_video_count} Dismissed Videos"))
                            .clicked()
                        {
                            action = Some(PendingAction::ResetClearedVideos);
                        }
                    }
                });
            } else {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if use_grid && ui.available_width() >= 760.0 {
                            let cols = 2;
                            for row in filtered.chunks(cols) {
                                ui.columns(cols, |columns| {
                                    for (idx, video) in row.iter().enumerate() {
                                        let mut card_action = PendingAction::None;
                                        draw_video_card_with_dismiss(
                                            state,
                                            http_client,
                                            audio_tx,
                                            &mut columns[idx],
                                            ctx,
                                            video,
                                            &mut card_action,
                                            true,
                                        );
                                        if !matches!(card_action, PendingAction::None) {
                                            action = Some(card_action);
                                        }
                                    }
                                });
                            }
                        } else {
                            for video in filtered {
                                let mut card_action = PendingAction::None;
                                draw_video_card_with_dismiss(
                                    state,
                                    http_client,
                                    audio_tx,
                                    ui,
                                    ctx,
                                    video,
                                    &mut card_action,
                                    true,
                                );
                                if !matches!(card_action, PendingAction::None) {
                                    action = Some(card_action);
                                }
                            }
                        }
                    });
            }
        }
    }

    action
}
