use eframe::egui;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use youtube_client_lib::Subscription;

use crate::theme::palette;
use crate::types::{AppState, PendingAction, lock_state};
use crate::views::{get_or_fetch_thumbnail, render_error_banner};
use youtube_client_lib::UiComplexity;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum SubsViewMode {
    #[default]
    List,
    Table,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum SubsSortColumn {
    #[default]
    Title,
    Group,
    ChannelId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
struct SubsTableSort {
    column: SubsSortColumn,
    descending: bool,
}

impl SubsTableSort {
    fn toggle(&mut self, column: SubsSortColumn) {
        if self.column == column {
            self.descending = !self.descending;
        } else {
            self.column = column;
            self.descending = false;
        }
    }

    fn indicator(&self, column: SubsSortColumn) -> &'static str {
        if self.column != column {
            ""
        } else if self.descending {
            " ▼"
        } else {
            " ▲"
        }
    }
}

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

    let view_mode_id = ui.make_persistent_id("subs_view_mode");
    let mut view_mode = ui
        .data_mut(|d| d.get_temp::<SubsViewMode>(view_mode_id))
        .unwrap_or_default();

    let table_sort_id = ui.make_persistent_id("subs_table_sort");
    let mut table_sort = ui
        .data_mut(|d| d.get_temp::<SubsTableSort>(table_sort_id))
        .unwrap_or_default();

    let pal = palette(ui);
    let complexity = lock_state(state).ui_complexity;
    if !complexity.at_least(UiComplexity::Moderate) {
        view_mode = SubsViewMode::List;
        selected_group.clear();
    }

    ui.horizontal(|ui| {
        ui.heading(
            egui::RichText::new("📺 Subscriptions")
                .size(22.0)
                .strong()
                .color(pal.text_primary),
        );
        if let Some(Ok(subs)) = subscriptions {
            ui.add_space(6.0);
            ui.label(
                egui::RichText::new(format!("({} channels)", subs.len()))
                    .size(13.0)
                    .color(pal.text_muted),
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
        if complexity.at_least(UiComplexity::Moderate) {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .selectable_label(view_mode == SubsViewMode::Table, "▦ Table")
                    .on_hover_text("Display subscriptions as a compact sortable table")
                    .clicked()
                {
                    view_mode = SubsViewMode::Table;
                }
                if ui
                    .selectable_label(view_mode == SubsViewMode::List, "☰ List")
                    .on_hover_text("Display subscriptions as detailed cards")
                    .clicked()
                {
                    view_mode = SubsViewMode::List;
                }
            });
        }
    });
    ui.add_space(8.0);

    if complexity.at_least(UiComplexity::Moderate) {
        ui.horizontal_wrapped(|ui| {
            ui.label("➕ Add Channel:");
            let resp = ui.add(
                egui::TextEdit::singleline(&mut sub_url_input)
                    .hint_text("Paste channel URL, @handle, or UC... ID...")
                    .desired_width(260.0),
            );
            let can_sub = !sub_url_input.trim().is_empty();
            let enter =
                resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && can_sub;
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
    }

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
        if complexity.at_least(UiComplexity::Moderate) {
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
        }
    });

    ui.data_mut(|d| {
        d.insert_temp(sel_group_id, selected_group.clone());
        d.insert_temp(new_group_id, new_group_input);
        d.insert_temp(sub_url_id, sub_url_input);
        d.insert_temp(view_mode_id, view_mode);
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
                match view_mode {
                    SubsViewMode::List => {
                        let visible_groups: &[String] =
                            if complexity.at_least(UiComplexity::Moderate) {
                                &groups
                            } else {
                                &[]
                            };
                        if let Some(act) = render_subscriptions_list(
                            state,
                            http_client,
                            ui,
                            ctx,
                            &filtered_subs,
                            visible_groups,
                        ) {
                            action = Some(act);
                        }
                    }
                    SubsViewMode::Table => {
                        let mut channel_groups: HashMap<String, Vec<String>> = HashMap::new();
                        for g in &groups {
                            for s in store.list_subscriptions(Some(g)) {
                                channel_groups
                                    .entry(s.channel_id)
                                    .or_default()
                                    .push(g.clone());
                            }
                        }
                        if let Some(act) = render_subscriptions_table(
                            state,
                            http_client,
                            ui,
                            ctx,
                            filtered_subs,
                            &groups,
                            &channel_groups,
                            &mut table_sort,
                        ) {
                            action = Some(act);
                        }
                        ui.data_mut(|d| {
                            d.insert_temp(table_sort_id, table_sort);
                        });
                    }
                }
            }
        }
    }

    action
}

fn render_subscriptions_list(
    state: &Arc<Mutex<AppState>>,
    http_client: &reqwest::Client,
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    filtered_subs: &[&Subscription],
    groups: &[String],
) -> Option<PendingAction> {
    let mut action = None;
    let pal = palette(ui);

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
                                            .color(pal.text_primary),
                                    );
                                    ui.add_space(2.0);
                                    let snippet = truncate_one_line(&sub.description, 110);
                                    if !snippet.is_empty() {
                                        ui.label(
                                            egui::RichText::new(snippet)
                                                .size(12.0)
                                                .color(pal.text_secondary),
                                        );
                                    } else {
                                        ui.label(
                                            egui::RichText::new(
                                                "Click to view channel uploads & stats",
                                            )
                                            .size(11.5)
                                            .color(pal.text_muted),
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
                                            for g in groups {
                                                if ui.button(g).clicked() {
                                                    action =
                                                        Some(PendingAction::AssignChannelGroup {
                                                            channel_id: sub.channel_id.clone(),
                                                            group: g.clone(),
                                                        });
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

    action
}

#[allow(clippy::too_many_arguments)]
fn render_subscriptions_table(
    state: &Arc<Mutex<AppState>>,
    http_client: &reqwest::Client,
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    mut filtered_subs: Vec<&Subscription>,
    groups: &[String],
    channel_groups: &HashMap<String, Vec<String>>,
    sort: &mut SubsTableSort,
) -> Option<PendingAction> {
    let mut action = None;
    let pal = palette(ui);

    filtered_subs.sort_by(|a, b| {
        let ord = match sort.column {
            SubsSortColumn::Title => a.title.to_lowercase().cmp(&b.title.to_lowercase()),
            SubsSortColumn::Group => {
                let ga = channel_groups
                    .get(&a.channel_id)
                    .map(|v| v.join(", ").to_lowercase())
                    .unwrap_or_default();
                let gb = channel_groups
                    .get(&b.channel_id)
                    .map(|v| v.join(", ").to_lowercase())
                    .unwrap_or_default();
                ga.cmp(&gb)
                    .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
            }
            SubsSortColumn::ChannelId => a
                .channel_id
                .to_lowercase()
                .cmp(&b.channel_id.to_lowercase()),
        };
        if sort.descending { ord.reverse() } else { ord }
    });

    egui::ScrollArea::both()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            egui::Grid::new("subscriptions_table_grid")
                .striped(true)
                .num_columns(5)
                .spacing([14.0, 6.0])
                .min_col_width(70.0)
                .show(ui, |ui| {
                    // Header row
                    let title_hdr = format!("Channel{}", sort.indicator(SubsSortColumn::Title));
                    if ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new(title_hdr)
                                    .strong()
                                    .color(pal.text_primary),
                            )
                            .frame(false),
                        )
                        .on_hover_text("Sort by channel name")
                        .clicked()
                    {
                        sort.toggle(SubsSortColumn::Title);
                    }

                    ui.label(
                        egui::RichText::new("Description")
                            .strong()
                            .color(pal.text_primary),
                    );

                    let group_hdr = format!("Group{}", sort.indicator(SubsSortColumn::Group));
                    if ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new(group_hdr)
                                    .strong()
                                    .color(pal.text_primary),
                            )
                            .frame(false),
                        )
                        .on_hover_text("Sort by assigned group")
                        .clicked()
                    {
                        sort.toggle(SubsSortColumn::Group);
                    }

                    let id_hdr = format!("Channel ID{}", sort.indicator(SubsSortColumn::ChannelId));
                    if ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new(id_hdr).strong().color(pal.text_primary),
                            )
                            .frame(false),
                        )
                        .on_hover_text("Sort by channel ID")
                        .clicked()
                    {
                        sort.toggle(SubsSortColumn::ChannelId);
                    }

                    ui.label(
                        egui::RichText::new("Actions")
                            .strong()
                            .color(pal.text_primary),
                    );
                    ui.end_row();

                    // Data rows
                    for sub in filtered_subs {
                        let texture = get_or_fetch_thumbnail(
                            state,
                            http_client,
                            ctx,
                            &sub.channel_id,
                            &sub.thumbnail_url,
                        );

                        // Column 1: Avatar + clickable channel title
                        ui.horizontal(|ui| {
                            if let Some(tex) = &texture {
                                ui.add(
                                    egui::Image::from_texture(tex)
                                        .max_width(24.0)
                                        .max_height(24.0)
                                        .rounding(12.0),
                                );
                            } else {
                                let (rect, _) = ui.allocate_exact_size(
                                    egui::vec2(24.0, 24.0),
                                    egui::Sense::hover(),
                                );
                                ui.painter().rect_filled(
                                    rect,
                                    12.0,
                                    egui::Color32::from_rgb(50, 53, 60),
                                );
                                ui.painter().text(
                                    rect.center(),
                                    egui::Align2::CENTER_CENTER,
                                    "📺",
                                    egui::FontId::proportional(11.0),
                                    egui::Color32::LIGHT_GRAY,
                                );
                            }

                            let title_resp = ui
                                .add(
                                    egui::Label::new(
                                        egui::RichText::new(&sub.title)
                                            .strong()
                                            .color(pal.text_primary),
                                    )
                                    .sense(egui::Sense::click()),
                                )
                                .on_hover_text(format!("Open {}", sub.title));
                            if title_resp.hovered() {
                                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            if title_resp.clicked() {
                                action = Some(PendingAction::LoadChannel {
                                    id: sub.channel_id.clone(),
                                    title: sub.title.clone(),
                                    description: sub.description.clone(),
                                });
                            }
                        });

                        // Column 2: Description snippet
                        let snippet = truncate_one_line(&sub.description, 72);
                        if snippet.is_empty() {
                            ui.label(egui::RichText::new("—").color(pal.text_muted));
                        } else {
                            ui.label(
                                egui::RichText::new(snippet)
                                    .size(12.0)
                                    .color(pal.text_secondary),
                            );
                        }

                        // Column 3: Assigned group(s)
                        let group_text = channel_groups
                            .get(&sub.channel_id)
                            .filter(|v| !v.is_empty())
                            .map(|v| v.join(", "))
                            .unwrap_or_else(|| "—".to_string());
                        ui.label(egui::RichText::new(group_text).size(12.0).color(
                            if channel_groups.contains_key(&sub.channel_id) {
                                pal.accent
                            } else {
                                pal.text_muted
                            },
                        ));

                        // Column 4: Channel ID (click to copy)
                        let id_resp = ui
                            .add(
                                egui::Label::new(
                                    egui::RichText::new(&sub.channel_id)
                                        .monospace()
                                        .size(11.5)
                                        .color(pal.text_muted),
                                )
                                .sense(egui::Sense::click()),
                            )
                            .on_hover_text("Click to copy Channel ID");
                        if id_resp.hovered() {
                            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        if id_resp.clicked() {
                            ui.output_mut(|o| o.copied_text = sub.channel_id.clone());
                        }

                        // Column 5: Actions
                        ui.push_id(&sub.channel_id, |ui| {
                            ui.horizontal(|ui| {
                                if ui
                                    .small_button("Open")
                                    .on_hover_text(format!("View uploads for {}", sub.title))
                                    .clicked()
                                {
                                    action = Some(PendingAction::LoadChannel {
                                        id: sub.channel_id.clone(),
                                        title: sub.title.clone(),
                                        description: sub.description.clone(),
                                    });
                                }
                                if !groups.is_empty() {
                                    ui.menu_button("📁", |ui| {
                                        for g in groups {
                                            if ui.button(g).clicked() {
                                                action = Some(PendingAction::AssignChannelGroup {
                                                    channel_id: sub.channel_id.clone(),
                                                    group: g.clone(),
                                                });
                                                ui.close_menu();
                                            }
                                        }
                                    });
                                }
                            });
                        });

                        ui.end_row();
                    }
                });
        });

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_subs_table_sort_toggle_and_indicators() {
        let mut sort = SubsTableSort::default();
        assert_eq!(sort.column, SubsSortColumn::Title);
        assert!(!sort.descending);
        assert_eq!(sort.indicator(SubsSortColumn::Title), " ▲");
        assert_eq!(sort.indicator(SubsSortColumn::ChannelId), "");

        sort.toggle(SubsSortColumn::Title);
        assert!(sort.descending);
        assert_eq!(sort.indicator(SubsSortColumn::Title), " ▼");

        sort.toggle(SubsSortColumn::ChannelId);
        assert_eq!(sort.column, SubsSortColumn::ChannelId);
        assert!(!sort.descending);
        assert_eq!(sort.indicator(SubsSortColumn::ChannelId), " ▲");
        assert_eq!(sort.indicator(SubsSortColumn::Title), "");
    }

    #[test]
    fn test_render_subscriptions_table_mode_headless() {
        let state = AppState::new_test(std::env::temp_dir().join("youtube_gui_subs_table_test"));
        let http = reqwest::Client::new();
        let ctx = egui::Context::default();
        let subs = Some(Ok(Arc::new(vec![
            Subscription {
                id: "sub1".into(),
                title: "Beta Channel".into(),
                description: "Second alphabetically".into(),
                channel_id: "UC_BETA".into(),
                thumbnail_url: String::new(),
            },
            Subscription {
                id: "sub2".into(),
                title: "Alpha Channel".into(),
                description: String::new(),
                channel_id: "UC_ALPHA".into(),
                thumbnail_url: String::new(),
            },
        ])));
        let mut filter = String::new();

        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let view_mode_id = ui.make_persistent_id("subs_view_mode");
                ui.data_mut(|d| d.insert_temp(view_mode_id, SubsViewMode::Table));
                let _ = render_subscriptions_view(&state, &http, ui, ctx, &subs, &mut filter);
            });
        });
    }
}
