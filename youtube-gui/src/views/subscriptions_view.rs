use eframe::egui;
use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use youtube_client_lib::Subscription;

use crate::types::{AppState, PendingAction};
use crate::views::{get_or_fetch_thumbnail, render_error_banner};

pub fn render_subscriptions_view(
    state: &Arc<Mutex<AppState>>,
    http_client: &reqwest::Client,
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    subscriptions: &Option<Result<Arc<Vec<Subscription>>, String>>,
    filter_input: &mut String,
) -> Option<PendingAction> {
    let mut action = None;

    let store = youtube_client_lib::LocalProfileStore::load_default();
    let groups = store.list_groups();

    let sel_group_id = ui.make_persistent_id("subs_selected_group");
    let mut selected_group = ui
        .data_mut(|d| d.get_temp::<String>(sel_group_id))
        .unwrap_or_default();

    let new_group_id = ui.make_persistent_id("subs_new_group_input");
    let mut new_group_input = ui
        .data_mut(|d| d.get_temp::<String>(new_group_id))
        .unwrap_or_default();

    let sub_url_id = ui.make_persistent_id("subs_add_channel_url_input");
    let mut sub_url_input = ui
        .data_mut(|d| d.get_temp::<String>(sub_url_id))
        .unwrap_or_default();

    ui.horizontal(|ui| {
        ui.heading(
            egui::RichText::new("📺 Subscriptions")
                .size(22.0)
                .strong()
                .color(egui::Color32::WHITE),
        );
        if let Some(Ok(subs)) = subscriptions {
            ui.add_space(6.0);
            ui.label(
                egui::RichText::new(format!("({} channels)", subs.len()))
                    .size(13.0)
                    .color(egui::Color32::GRAY),
            );
        }
        ui.add_space(15.0);
        if ui
            .button("🔄 Refresh")
            .on_hover_text("Reload your YouTube subscriptions (F5)")
            .clicked()
        {
            action = Some(PendingAction::RetrySubscriptions);
        }
    });
    ui.add_space(8.0);

    ui.horizontal_wrapped(|ui| {
        ui.label("➕ Add Channel:");
        let resp = ui.add(
            egui::TextEdit::singleline(&mut sub_url_input)
                .hint_text("Paste channel URL, @handle, or UC... ID...")
                .desired_width(260.0),
        );
        let can_sub = !sub_url_input.trim().is_empty();
        let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && can_sub;
        if (ui
            .add_enabled(can_sub, egui::Button::new("➕ Subscribe"))
            .on_hover_text("Subscribe by YouTube channel URL, @handle, or Channel ID")
            .clicked()
            || enter)
            && can_sub
        {
            action = Some(PendingAction::SubscribeByUrl {
                input: sub_url_input.trim().to_string(),
            });
            sub_url_input.clear();
        }
    });
    ui.add_space(6.0);

    ui.horizontal_wrapped(|ui| {
        ui.label("🔎 Filter:");
        ui.add(
            egui::TextEdit::singleline(filter_input)
                .hint_text("Filter subscribed channels by name or description...")
                .desired_width(240.0),
        );
        if !filter_input.is_empty()
            && ui
                .button("✖ Clear")
                .on_hover_text("Clear filter text")
                .clicked()
        {
            filter_input.clear();
        }
        ui.separator();
        ui.label("📁 Group:");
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
        ui.add(
            egui::TextEdit::singleline(&mut new_group_input)
                .hint_text("New group...")
                .desired_width(100.0),
        );
        if !new_group_input.trim().is_empty() && ui.small_button("+ Add").clicked() {
            action = Some(PendingAction::CreateChannelGroup {
                name: new_group_input.trim().to_string(),
            });
            new_group_input.clear();
        }
    });

    ui.data_mut(|d| {
        d.insert_temp(sel_group_id, selected_group.clone());
        d.insert_temp(new_group_id, new_group_input);
        d.insert_temp(sub_url_id, sub_url_input);
    });

    ui.add_space(8.0);
    ui.separator();
    ui.add_space(8.0);

    match subscriptions {
        None => {
            ui.vertical_centered(|ui| {
                ui.add_space(80.0);
                ui.spinner();
                ui.add_space(10.0);
                ui.label("Connecting to YouTube and loading your subscriptions...");
            });
        }
        Some(Err(err_msg)) => {
            let mut banner_action = PendingAction::None;
            render_error_banner(
                ui,
                "Could not load subscriptions",
                err_msg,
                PendingAction::RetrySubscriptions,
                &mut banner_action,
            );
            if !matches!(banner_action, PendingAction::None) {
                action = Some(banner_action);
            }
        }
        Some(Ok(subs)) => {
            let group_channel_ids: Option<HashSet<String>> = if selected_group.is_empty() {
                None
            } else {
                Some(
                    store
                        .list_subscriptions(Some(&selected_group))
                        .into_iter()
                        .map(|s| s.channel_id)
                        .collect(),
                )
            };

            let filter = filter_input.trim().to_lowercase();
            let filtered_subs: Vec<&Subscription> = subs
                .iter()
                .filter(|s| match &group_channel_ids {
                    None => true,
                    Some(ids) => ids.contains(&s.channel_id),
                })
                .filter(|s| {
                    filter.is_empty()
                        || s.title.to_lowercase().contains(&filter)
                        || s.description.to_lowercase().contains(&filter)
                        || s.channel_id.to_lowercase().contains(&filter)
                })
                .collect();

            if subs.is_empty() {
                ui.vertical_centered(|ui| {
                    ui.add_space(50.0);
                    ui.label("No subscriptions found on your YouTube account.");
                });
            } else if filtered_subs.is_empty() {
                ui.vertical_centered(|ui| {
                    ui.add_space(50.0);
                    ui.label("No subscriptions match the active filter or group.");
                });
            } else {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for sub in filtered_subs {
                            ui.push_id(&sub.channel_id, |ui| {
                                let texture = get_or_fetch_thumbnail(
                                    state,
                                    http_client,
                                    ctx,
                                    &sub.channel_id,
                                    &sub.thumbnail_url,
                                );

                                let mut open_channel = false;
                                ui.group(|ui| {
                                    ui.horizontal(|ui| {
                                        let left = ui.horizontal(|ui| {
                                            if let Some(tex) = &texture {
                                                ui.add(
                                                    egui::Image::from_texture(tex)
                                                        .max_width(50.0)
                                                        .max_height(50.0)
                                                        .rounding(25.0),
                                                );
                                            } else {
                                                let (rect, _response) = ui.allocate_exact_size(
                                                    egui::vec2(50.0, 50.0),
                                                    egui::Sense::hover(),
                                                );
                                                ui.painter().rect_filled(
                                                    rect,
                                                    25.0,
                                                    egui::Color32::from_rgb(50, 53, 60),
                                                );
                                                ui.painter().text(
                                                    rect.center(),
                                                    egui::Align2::CENTER_CENTER,
                                                    "📺",
                                                    egui::FontId::proportional(20.0),
                                                    egui::Color32::LIGHT_GRAY,
                                                );
                                            }

                                            ui.add_space(12.0);

                                            ui.vertical(|ui| {
                                                ui.label(
                                                    egui::RichText::new(&sub.title)
                                                        .size(16.0)
                                                        .strong()
                                                        .color(egui::Color32::WHITE),
                                                );
                                                ui.add_space(2.0);
                                                let snippet =
                                                    truncate_one_line(&sub.description, 110);
                                                if !snippet.is_empty() {
                                                    ui.label(
                                                        egui::RichText::new(snippet)
                                                            .size(12.0)
                                                            .color(egui::Color32::from_rgb(
                                                                160, 165, 175,
                                                            )),
                                                    );
                                                } else {
                                                    ui.label(
                                                        egui::RichText::new(
                                                            "Click to view channel uploads & stats",
                                                        )
                                                        .size(11.5)
                                                        .color(egui::Color32::from_rgb(
                                                            130, 135, 145,
                                                        )),
                                                    );
                                                }
                                            });
                                        });

                                        let left_resp = ui
                                            .interact(
                                                left.response.rect,
                                                left.response.id,
                                                egui::Sense::click(),
                                            )
                                            .on_hover_text(format!(
                                                "Open {} (Channel ID: {})",
                                                sub.title, sub.channel_id
                                            ));
                                        if left_resp.clicked() {
                                            open_channel = true;
                                        }
                                        if left_resp.hovered() {
                                            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                                        }

                                        if !groups.is_empty() {
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    ui.menu_button("📁 Group", |ui| {
                                                        for g in &groups {
                                                            if ui.button(g).clicked() {
                                                                action = Some(
                                                                    PendingAction::AssignChannelGroup {
                                                                        channel_id: sub
                                                                            .channel_id
                                                                            .clone(),
                                                                        group: g.clone(),
                                                                    },
                                                                );
                                                                ui.close_menu();
                                                            }
                                                        }
                                                    });
                                                },
                                            );
                                        }
                                    });
                                });

                                if open_channel {
                                    action = Some(PendingAction::LoadChannel {
                                        id: sub.channel_id.clone(),
                                        title: sub.title.clone(),
                                        description: sub.description.clone(),
                                    });
                                }

                                ui.add_space(6.0);
                            });
                        }
                    });
            }
        }
    }

    action
}

fn truncate_one_line(text: &str, max_chars: usize) -> String {
    let single_line = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if single_line.chars().count() <= max_chars {
        single_line
    } else {
        let truncated: String = single_line.chars().take(max_chars).collect();
        format!("{truncated}…")
    }
}
