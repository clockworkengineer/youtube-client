use eframe::egui;
use std::sync::{Arc, Mutex, mpsc::Sender};
use youtube_client_lib::{ChannelDetails, Subscription, Video};

use crate::types::{AppState, PendingAction, PlayerCommand};
use crate::views::{draw_video_card, get_or_fetch_thumbnail, render_error_banner};

#[allow(clippy::too_many_arguments)]
pub fn render_channel_view(
    state: &Arc<Mutex<AppState>>,
    http_client: &reqwest::Client,
    audio_tx: &Sender<PlayerCommand>,
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    channel_id: &str,
    channel_title: &str,
    channel_description: &str,
    channel_details: &Option<Result<Arc<ChannelDetails>, String>>,
    videos: &Option<Result<Arc<Vec<Video>>, String>>,
    subscriptions: &Option<Result<Arc<Vec<Subscription>>, String>>,
) -> Option<PendingAction> {
    let mut action = None;

    let unsub_confirm_id = ui.make_persistent_id(format!("confirm_unsub_{channel_id}"));
    let mut confirm_unsub = ui
        .data_mut(|d| d.get_temp::<bool>(unsub_confirm_id))
        .unwrap_or(false);

    let filter_id = ui.make_persistent_id(format!("channel_upload_filter_{channel_id}"));
    let mut upload_filter = ui
        .data_mut(|d| d.get_temp::<String>(filter_id))
        .unwrap_or_default();

    let tab_id = ui.make_persistent_id(format!("channel_tab_{channel_id}"));
    // 0 = Videos, 1 = Shorts, 2 = Live, 3 = Playlists, 4 = About
    let mut active_tab = ui.data_mut(|d| d.get_temp::<u8>(tab_id)).unwrap_or(0);

    let (saved_speed, next_page_token, loading_more, channel_playlists, playlists_loaded_for) = {
        let s = crate::types::lock_state(state);
        (
            s.channel_speeds.get(channel_id).copied(),
            s.pro.channel_videos_next_page.clone(),
            s.pro.loading_more_channel_videos,
            s.pro.channel_playlists.clone(),
            s.pro.channel_playlists_for_id.clone(),
        )
    };

    ui.vertical(|ui| {
        ui.horizontal(|ui| {
            if ui
                .button("⬅ Back")
                .on_hover_text("Return to previous screen (Esc / Alt+Left)")
                .clicked()
            {
                action = Some(PendingAction::GoBack);
            }
            ui.add_space(12.0);

            if let Some(Ok(details)) = channel_details {
                if !details.thumbnail_url.is_empty() {
                    if let Some(tex) = get_or_fetch_thumbnail(
                        state,
                        http_client,
                        ctx,
                        &format!("chan_{channel_id}"),
                        &details.thumbnail_url,
                    ) {
                        ui.add(
                            egui::Image::from_texture(&tex)
                                .max_width(48.0)
                                .max_height(48.0)
                                .rounding(24.0),
                        );
                        ui.add_space(8.0);
                    }
                }
            }

            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.heading(
                        egui::RichText::new(format!("📺 {channel_title}"))
                            .size(22.0)
                            .strong()
                            .color(egui::Color32::WHITE),
                    )
                    .on_hover_text(format!("Channel ID: {channel_id}"));
                    if let Some(Ok(details)) = channel_details {
                        if let Some(ref handle) = details.custom_url {
                            ui.add_space(6.0);
                            ui.label(
                                egui::RichText::new(handle)
                                    .size(13.0)
                                    .color(egui::Color32::from_rgb(150, 180, 220)),
                            );
                        }
                    }
                });

                if let Some(Ok(details)) = channel_details {
                    ui.add_space(2.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(format!(
                                "👥 {} subscribers",
                                youtube_client_lib::utils::format_metric_compact(
                                    details.subscriber_count
                                )
                            ))
                            .size(12.0)
                            .strong()
                            .color(egui::Color32::from_rgb(200, 210, 225)),
                        );
                        ui.separator();
                        ui.label(
                            egui::RichText::new(format!(
                                "🎬 {} videos",
                                youtube_client_lib::utils::format_metric_compact(
                                    details.video_count
                                )
                            ))
                            .size(12.0)
                            .color(egui::Color32::from_rgb(190, 195, 210)),
                        );
                        ui.separator();
                        ui.label(
                            egui::RichText::new(format!(
                                "👁 {} total views",
                                youtube_client_lib::utils::format_metric_compact(
                                    details.view_count
                                )
                            ))
                            .size(12.0)
                            .color(egui::Color32::from_rgb(190, 195, 210)),
                        );
                    });
                }
            });

            ui.add_space(16.0);
            if let Some(sub_details) = if let Some(Ok(subs)) = subscriptions {
                subs.iter().find(|sub| sub.channel_id == channel_id)
            } else {
                None
            } {
                if confirm_unsub {
                    ui.label(
                        egui::RichText::new("Unsubscribe?")
                            .color(egui::Color32::from_rgb(255, 180, 100)),
                    );
                    if ui
                        .button(
                            egui::RichText::new("✔ Yes")
                                .color(egui::Color32::from_rgb(255, 100, 100))
                                .strong(),
                        )
                        .clicked()
                    {
                        confirm_unsub = false;
                        action = Some(PendingAction::Unsubscribe {
                            subscription_id: sub_details.id.clone(),
                        });
                    }
                    if ui.button("Cancel").clicked() {
                        confirm_unsub = false;
                    }
                } else if ui
                    .button("✓ Subscribed")
                    .on_hover_text("Click to unsubscribe from this channel")
                    .clicked()
                {
                    confirm_unsub = true;
                }
            } else if ui
                .button(
                    egui::RichText::new("➕ Subscribe")
                        .strong()
                        .color(egui::Color32::from_rgb(255, 110, 110)),
                )
                .on_hover_text("Subscribe to this channel")
                .clicked()
            {
                action = Some(PendingAction::Subscribe {
                    channel_id: channel_id.to_string(),
                });
            }

            if ui
                .button("🔄 Refresh")
                .on_hover_text("Reload channel uploads (F5)")
                .clicked()
            {
                action = Some(PendingAction::RetryVideos {
                    id: channel_id.to_string(),
                    title: channel_title.to_string(),
                    description: channel_description.to_string(),
                });
            }

            if ui
                .button("⬇ Sync Latest")
                .on_hover_text("Incrementally download the latest 5 uploads using yt-dlp archive")
                .clicked()
            {
                action = Some(PendingAction::SyncChannel {
                    channel_id: channel_id.to_string(),
                    is_audio: false,
                    limit: 5,
                });
            }

            if ui
                .button("🤖 Auto-Sync")
                .on_hover_text(
                    "Create a Smart Auto-Download rule for this channel (polls every 2h, skips Shorts, keeps latest 10)",
                )
                .clicked()
            {
                action = Some(PendingAction::AddAutoSyncRule {
                    channel_id: channel_id.to_string(),
                    channel_title: channel_title.to_string(),
                    is_audio: false,
                });
            }

            let speed_label = match saved_speed {
                Some(sp) => format!("⚡ {sp:.2}x"),
                None => "⚡ Speed: Default".to_string(),
            };
            egui::ComboBox::from_id_source(("channel_speed_cb", channel_id))
                .selected_text(speed_label)
                .width(120.0)
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(saved_speed.is_none(), "Default (Global)")
                        .clicked()
                    {
                        action = Some(PendingAction::SetChannelSpeed {
                            channel_id: channel_id.to_string(),
                            speed: None,
                        });
                    }
                    for &sp in crate::constants::PLAYBACK_SPEEDS {
                        let is_sel = saved_speed.is_some_and(|s| (s - sp).abs() < 0.01);
                        if ui.selectable_label(is_sel, format!("{sp:.2}x")).clicked() {
                            action = Some(PendingAction::SetChannelSpeed {
                                channel_id: channel_id.to_string(),
                                speed: Some(sp),
                            });
                        }
                    }
                });
        });

        // Channel Upload Filter + Play/Queue All Bar
        if let Some(Ok(vids)) = videos {
            if !vids.is_empty() {
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label("🔎 Filter uploads:");
                    ui.add(
                        egui::TextEdit::singleline(&mut upload_filter)
                            .hint_text("Search channel videos...")
                            .desired_width(200.0),
                    );
                    if !upload_filter.is_empty() && ui.small_button("✖").clicked() {
                        upload_filter.clear();
                    }
                    ui.separator();
                    if ui
                        .button("▶ Play All")
                        .on_hover_text("Queue all uploads on this channel and start playing")
                        .clicked()
                    {
                        action = Some(PendingAction::PlayPlaylist {
                            videos: vids.as_ref().clone(),
                            is_audio: false,
                            replace_queue: true,
                        });
                    }
                    if ui
                        .button("🎧 Play All (Audio)")
                        .on_hover_text("Queue all uploads as audio-only tracks and start playing")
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
                        .on_hover_text("Append all uploads to the Up Next queue")
                        .clicked()
                    {
                        action = Some(PendingAction::PlayPlaylist {
                            videos: vids.as_ref().clone(),
                            is_audio: false,
                            replace_queue: false,
                        });
                    }
                });
            }
        }

        let desc = channel_details
            .as_ref()
            .and_then(|r| r.as_ref().ok())
            .map(|d| d.description.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(channel_description);

        if !desc.is_empty() {
            ui.add_space(6.0);
            ui.label(
                egui::RichText::new(desc)
                    .size(13.0)
                    .color(egui::Color32::from_rgb(160, 160, 170)),
            );
        }
    });

    ui.data_mut(|d| {
        d.insert_temp(unsub_confirm_id, confirm_unsub);
        d.insert_temp(filter_id, upload_filter.clone());
        d.insert_temp(tab_id, active_tab);
    });

    ui.add_space(8.0);
    // Channel Explorer Tabs (Videos, Shorts, Live, Playlists, About)
    ui.horizontal(|ui| {
        for (idx, label) in [
            (0_u8, "🎬 Videos"),
            (1_u8, "⚡ Shorts"),
            (2_u8, "🔴 Live"),
            (3_u8, "📂 Playlists"),
            (4_u8, "ℹ About"),
        ] {
            if ui.selectable_label(active_tab == idx, label).clicked() {
                active_tab = idx;
                ui.data_mut(|d| d.insert_temp(tab_id, active_tab));
                if idx == 3 && playlists_loaded_for.as_deref() != Some(channel_id) {
                    action = Some(PendingAction::FetchChannelPlaylists {
                        channel_id: channel_id.to_string(),
                    });
                }
            }
        }
    });
    ui.add_space(6.0);
    ui.separator();
    ui.add_space(10.0);

    if active_tab == 4 {
        let full_desc = channel_details
            .as_ref()
            .and_then(|r| r.as_ref().ok())
            .map(|d| d.description.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(channel_description);
        let rss_url = format!("https://www.youtube.com/feeds/videos.xml?channel_id={channel_id}");
        ui.group(|ui| {
            ui.label(
                egui::RichText::new("📺 Channel Profile & Links")
                    .strong()
                    .size(15.0),
            );
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(format!("Channel ID: {channel_id}"));
                if ui.small_button("📋 Copy ID").clicked() {
                    ctx.copy_text(channel_id.to_string());
                }
                if ui.small_button("📡 Copy RSS URL").clicked() {
                    ctx.copy_text(rss_url);
                }
                if ui.small_button("🌐 Open on YouTube").clicked() {
                    action = Some(PendingAction::OpenInBrowser {
                        url: format!("https://www.youtube.com/channel/{channel_id}"),
                    });
                }
            });
            if !full_desc.is_empty() {
                ui.add_space(8.0);
                ui.separator();
                ui.add_space(6.0);
                ui.label(full_desc);
            }
        });
        return action;
    }

    if active_tab == 3 {
        match channel_playlists {
            None => {
                if playlists_loaded_for.as_deref() != Some(channel_id) && action.is_none() {
                    action = Some(PendingAction::FetchChannelPlaylists {
                        channel_id: channel_id.to_string(),
                    });
                }
                ui.vertical_centered(|ui| {
                    ui.add_space(60.0);
                    ui.spinner();
                    ui.label("Loading channel playlists...");
                });
            }
            Some(Err(e)) => {
                ui.colored_label(egui::Color32::from_rgb(255, 110, 110), e);
            }
            Some(Ok(pls)) => {
                if pls.is_empty() {
                    ui.vertical_centered(|ui| {
                        ui.add_space(50.0);
                        ui.label("No public playlists found for this channel.");
                    });
                } else {
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            for pl in pls.iter() {
                                ui.group(|ui| {
                                    ui.horizontal(|ui| {
                                        ui.label(egui::RichText::new("📂").size(24.0));
                                        ui.add_space(10.0);
                                        ui.vertical(|ui| {
                                            ui.label(
                                                egui::RichText::new(&pl.title)
                                                    .size(15.5)
                                                    .strong()
                                                    .color(egui::Color32::WHITE),
                                            );
                                            ui.label(
                                                egui::RichText::new(format!(
                                                    "🎬 {} videos",
                                                    pl.video_count
                                                ))
                                                .size(12.0)
                                                .color(egui::Color32::GRAY),
                                            );
                                        });
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if ui.button("📂 Open Playlist").clicked() {
                                                    action =
                                                        Some(PendingAction::LoadPlaylistVideos {
                                                            id: pl.id.clone(),
                                                            title: pl.title.clone(),
                                                        });
                                                }
                                            },
                                        );
                                    });
                                });
                                ui.add_space(6.0);
                            }
                        });
                }
            }
        }
        return action;
    }

    match videos {
        None => {
            ui.vertical_centered(|ui| {
                ui.add_space(100.0);
                ui.spinner();
                ui.add_space(10.0);
                ui.label("Loading recent uploads from channel...");
            });
        }
        Some(Err(err_msg)) => {
            let mut banner_action = PendingAction::None;
            render_error_banner(
                ui,
                "Failed to load channel videos",
                err_msg,
                PendingAction::RetryVideos {
                    id: channel_id.to_string(),
                    title: channel_title.to_string(),
                    description: channel_description.to_string(),
                },
                &mut banner_action,
            );
            if !matches!(banner_action, PendingAction::None) {
                action = Some(banner_action);
            }
        }
        Some(Ok(vids)) => {
            let q = upload_filter.trim().to_lowercase();
            let filtered: Vec<&Video> = vids
                .iter()
                .filter(|v| {
                    let tab_ok = match active_tab {
                        1 => v.is_short(),
                        2 => matches!(
                            v.live_status,
                            Some(
                                youtube_client_lib::LiveBroadcastStatus::Live
                                    | youtube_client_lib::LiveBroadcastStatus::Upcoming
                            )
                        ),
                        _ => !v.is_short(),
                    };
                    tab_ok
                        && (q.is_empty()
                            || v.title.to_lowercase().contains(&q)
                            || v.description.to_lowercase().contains(&q))
                })
                .collect();
            if filtered.is_empty() {
                ui.vertical_centered(|ui| {
                    ui.add_space(50.0);
                    ui.label(if vids.is_empty() {
                        "No uploads found on this channel."
                    } else {
                        "No items in this tab match your filter (try loading more below)."
                    });
                    if let Some(ref tok) = next_page_token {
                        ui.add_space(8.0);
                        if loading_more {
                            ui.spinner();
                        } else if ui.button("⬇ Load More Channel Uploads").clicked() {
                            action = Some(PendingAction::LoadMoreChannelVideos {
                                channel_id: channel_id.to_string(),
                                page_token: tok.clone(),
                            });
                        }
                    }
                });
            } else {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for video in filtered {
                            let mut card_action = PendingAction::None;
                            draw_video_card(
                                state,
                                http_client,
                                audio_tx,
                                ui,
                                ctx,
                                video,
                                &mut card_action,
                            );
                            if !matches!(card_action, PendingAction::None) {
                                action = Some(card_action);
                            }
                        }

                        if let Some(tok) = next_page_token {
                            ui.add_space(8.0);
                            ui.vertical_centered(|ui| {
                                if loading_more {
                                    ui.spinner();
                                    ui.label("Loading more uploads...");
                                } else if ui
                                    .button(
                                        egui::RichText::new("⬇ Load More Channel Uploads").strong(),
                                    )
                                    .clicked()
                                {
                                    action = Some(PendingAction::LoadMoreChannelVideos {
                                        channel_id: channel_id.to_string(),
                                        page_token: tok,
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
