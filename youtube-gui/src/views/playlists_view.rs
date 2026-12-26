use eframe::egui;
use std::sync::{Arc, Mutex};
use youtube_client_lib::Playlist;

use crate::types::{AppState, PendingAction};
use crate::views::{get_or_fetch_thumbnail, render_error_banner};

pub fn render_playlists_view(
    state: &Arc<Mutex<AppState>>,
    http_client: &reqwest::Client,
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    playlists: &Option<Result<Arc<Vec<Playlist>>, String>>,
    title_input: &mut String,
    desc_input: &mut String,
) -> Option<PendingAction> {
    let mut action = None;

    let confirm_del_id = ui.make_persistent_id("confirm_delete_playlist_id");
    let mut pending_delete_id: Option<String> = ui
        .data_mut(|d| d.get_temp::<Option<String>>(confirm_del_id))
        .flatten();

    let edit_pl_id = ui.make_persistent_id("edit_playlist_id");
    let edit_title_id = ui.make_persistent_id("edit_playlist_title");
    let edit_focus_id = ui.make_persistent_id("edit_playlist_focus_pending");
    let mut editing_id: Option<String> = ui
        .data_mut(|d| d.get_temp::<Option<String>>(edit_pl_id))
        .flatten();
    let mut editing_title = ui
        .data_mut(|d| d.get_temp::<String>(edit_title_id))
        .unwrap_or_default();
    let mut focus_edit_input = ui
        .data_mut(|d| d.get_temp::<bool>(edit_focus_id))
        .unwrap_or(false);

    ui.horizontal(|ui| {
        ui.heading(
            egui::RichText::new("📂 Your Playlists")
                .size(22.0)
                .strong()
                .color(egui::Color32::WHITE),
        );
        if let Some(Ok(lists)) = playlists {
            ui.add_space(6.0);
            ui.label(
                egui::RichText::new(format!("({} playlists)", lists.len()))
                    .size(13.0)
                    .color(egui::Color32::GRAY),
            );
        }
        ui.add_space(16.0);
        if ui
            .button("🔄 Refresh")
            .on_hover_text("Reload your YouTube playlists (F5)")
            .clicked()
        {
            action = Some(PendingAction::RetryPlaylists);
        }
    });
    ui.add_space(10.0);

    // Create New Playlist Form
    ui.group(|ui| {
        ui.label(
            egui::RichText::new("➕ Create New Playlist")
                .strong()
                .size(14.0),
        );
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label("Title:");
            ui.add(
                egui::TextEdit::singleline(title_input)
                    .hint_text("Required playlist title...")
                    .desired_width(180.0),
            );
            ui.label("Description:");
            ui.add(
                egui::TextEdit::singleline(desc_input)
                    .hint_text("Optional description...")
                    .desired_width(200.0),
            );
            let can_create = !title_input.trim().is_empty();
            if ui
                .add_enabled(
                    can_create,
                    egui::Button::new(
                        egui::RichText::new("➕ Create")
                            .strong()
                            .color(egui::Color32::from_rgb(100, 220, 100)),
                    ),
                )
                .on_hover_text("Create a new private playlist on your YouTube account")
                .on_disabled_hover_text("Enter a playlist title first")
                .clicked()
            {
                let t = title_input.trim().to_string();
                let d = desc_input.trim().to_string();
                let desc = if d.is_empty() { None } else { Some(d) };
                action = Some(PendingAction::CreatePlaylist {
                    title: t,
                    description: desc,
                });
                title_input.clear();
                desc_input.clear();
            }
        });
    });
    ui.add_space(12.0);
    ui.separator();
    ui.add_space(10.0);

    // Hybrid Smart & Local Playlists Section (available simultaneously in both Cloud OAuth & Local Modes!)
    {
        let (active_profile, is_local_only) = {
            let s = crate::types::lock_state(state);
            let local = s.cached_backend.as_ref().is_some_and(|b| b.is_local());
            (s.active_profile.clone(), local)
        };
        let store = youtube_client_lib::LocalProfileStore::load_profile(&active_profile);
        let smart_rules = store.list_smart_playlists();
        let local_pls = if is_local_only {
            Vec::new()
        } else {
            store.list_playlists()
        };

        ui.collapsing(
            format!(
                "⚡ Smart & Local Vault Playlists ({} smart • {} local)",
                smart_rules.len(),
                local_pls.len()
            ),
            |ui| {
                ui.horizontal_wrapped(|ui| {
                    for sr in &smart_rules {
                        if ui
                            .button(
                                egui::RichText::new(&sr.title)
                                    .color(egui::Color32::from_rgb(135, 215, 255)),
                            )
                            .on_hover_text("Auto-populated dynamic Smart Playlist (0 API quota)")
                            .clicked()
                        {
                            action = Some(PendingAction::OpenLocalOrSmartPlaylist {
                                id: sr.id.clone(),
                                title: sr.title.clone(),
                                is_smart: true,
                            });
                        }
                    }
                    for lpl in &local_pls {
                        if ui
                            .button(format!("🔒 {} ({})", lpl.title, lpl.video_count))
                            .on_hover_text("Zero-quota Local Vault Playlist")
                            .clicked()
                        {
                            action = Some(PendingAction::OpenLocalOrSmartPlaylist {
                                id: lpl.id.clone(),
                                title: lpl.title.clone(),
                                is_smart: false,
                            });
                        }
                    }
                });
            },
        );
        ui.add_space(8.0);
    }

    match playlists {
        None => {
            ui.vertical_centered(|ui| {
                ui.add_space(50.0);
                ui.spinner();
                ui.label("Loading your playlists...");
            });
        }
        Some(Err(err_msg)) => {
            let mut banner_action = PendingAction::None;
            render_error_banner(
                ui,
                "Failed to load playlists",
                err_msg,
                PendingAction::RetryPlaylists,
                &mut banner_action,
            );
            if !matches!(banner_action, PendingAction::None) {
                action = Some(banner_action);
            }
        }
        Some(Ok(lists)) => {
            if lists.is_empty() {
                ui.vertical_centered(|ui| {
                    ui.add_space(50.0);
                    ui.label("No playlists found on your account. Create one above!");
                });
            } else {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for list in lists.iter() {
                            ui.push_id(&list.id, |ui| {
                                let texture = get_or_fetch_thumbnail(
                                    state,
                                    http_client,
                                    ctx,
                                    &list.id,
                                    &list.thumbnail_url,
                                );
                                let is_editing = editing_id.as_deref() == Some(list.id.as_str());
                                let is_confirming =
                                    pending_delete_id.as_deref() == Some(list.id.as_str());
                                let mut open_playlist = false;

                                ui.group(|ui| {
                                    ui.horizontal(|ui| {
                                        let max_title_width =
                                            (ui.available_width() - 350.0).max(120.0);
                                        let left_response = ui.horizontal(|ui| {
                                            if let Some(tex) = &texture {
                                                ui.add(
                                                    egui::Image::from_texture(tex)
                                                        .max_width(80.0)
                                                        .max_height(80.0),
                                                );
                                            } else {
                                                let (rect, _response) = ui.allocate_exact_size(
                                                    egui::vec2(80.0, 60.0),
                                                    egui::Sense::hover(),
                                                );
                                                ui.painter().rect_filled(
                                                    rect,
                                                    4.0,
                                                    egui::Color32::from_rgb(50, 53, 60),
                                                );
                                                ui.painter().text(
                                                    rect.center(),
                                                    egui::Align2::CENTER_CENTER,
                                                    "📂",
                                                    egui::FontId::proportional(28.0),
                                                    egui::Color32::LIGHT_GRAY,
                                                );
                                            }

                                            ui.add_space(15.0);

                                            ui.vertical(|ui| {
                                                ui.set_max_width(max_title_width);
                                                ui.label(
                                                    egui::RichText::new(&list.title)
                                                        .size(16.0)
                                                        .strong()
                                                        .color(egui::Color32::WHITE),
                                                );
                                                ui.add_space(4.0);
                                                ui.label(
                                                    egui::RichText::new(format!(
                                                        "🎬 {} videos",
                                                        list.video_count
                                                    ))
                                                    .size(12.0)
                                                    .color(egui::Color32::from_rgb(160, 160, 170)),
                                                );
                                            });
                                        });

                                        #[cfg(test)]
                                        ui.ctx().data_mut(|d| {
                                            d.insert_temp(
                                                egui::Id::new(("pl_left_rect", &list.id)),
                                                left_response.response.rect,
                                            );
                                        });

                                        if !is_editing && !is_confirming {
                                            let click_resp = ui
                                                .interact(
                                                    left_response.response.rect,
                                                    left_response.response.id.with("open_pl"),
                                                    egui::Sense::click(),
                                                )
                                                .on_hover_text(format!(
                                                    "Open playlist '{}' (ID: {})",
                                                    list.title, list.id
                                                ));
                                            if click_resp.clicked() {
                                                open_playlist = true;
                                            }
                                            if click_resp.hovered() {
                                                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                                            }
                                        }

                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if is_editing {
                                                    if ui.button("Cancel").clicked() {
                                                        editing_id = None;
                                                        ctx.request_repaint();
                                                    }
                                                    let can_save = !editing_title.trim().is_empty();
                                                    let save_resp = ui.add_enabled(
                                                        can_save,
                                                        egui::Button::new("✔ Save"),
                                                    );
                                                    #[cfg(test)]
                                                    ui.ctx().data_mut(|d| {
                                                        d.insert_temp(
                                                            egui::Id::new((
                                                                "pl_save_rect",
                                                                &list.id,
                                                            )),
                                                            save_resp.rect,
                                                        );
                                                    });
                                                    let save_clicked = save_resp.clicked();
                                                    let edit_resp = ui.add(
                                                        egui::TextEdit::singleline(
                                                            &mut editing_title,
                                                        )
                                                        .desired_width(180.0),
                                                    );
                                                    if focus_edit_input {
                                                        edit_resp.request_focus();
                                                        focus_edit_input = false;
                                                    }
                                                    let escape_pressed = (edit_resp.has_focus()
                                                        || edit_resp.lost_focus())
                                                        && ui.input(|i| {
                                                            i.key_pressed(egui::Key::Escape)
                                                        });
                                                    let enter_pressed = edit_resp.lost_focus()
                                                        && ui.input(|i| {
                                                            i.key_pressed(egui::Key::Enter)
                                                        })
                                                        && can_save;
                                                    if escape_pressed {
                                                        editing_id = None;
                                                        ctx.request_repaint();
                                                    } else if save_clicked || enter_pressed {
                                                        action =
                                                            Some(PendingAction::UpdatePlaylist {
                                                                playlist_id: list.id.clone(),
                                                                title: editing_title
                                                                    .trim()
                                                                    .to_string(),
                                                                description: if list
                                                                    .description
                                                                    .is_empty()
                                                                {
                                                                    None
                                                                } else {
                                                                    Some(list.description.clone())
                                                                },
                                                            });
                                                        editing_id = None;
                                                    }
                                                } else if is_confirming {
                                                    if ui.button("Cancel").clicked() {
                                                        pending_delete_id = None;
                                                        ctx.request_repaint();
                                                    }
                                                    let confirm_resp = ui.button(
                                                        egui::RichText::new("✔ Confirm Delete")
                                                            .color(egui::Color32::from_rgb(
                                                                255, 90, 90,
                                                            ))
                                                            .strong(),
                                                    );
                                                    #[cfg(test)]
                                                    ui.ctx().data_mut(|d| {
                                                        d.insert_temp(
                                                            egui::Id::new((
                                                                "pl_confirm_delete_rect",
                                                                &list.id,
                                                            )),
                                                            confirm_resp.rect,
                                                        );
                                                    });
                                                    if confirm_resp.clicked() {
                                                        pending_delete_id = None;
                                                        action =
                                                            Some(PendingAction::DeletePlaylist {
                                                                playlist_id: list.id.clone(),
                                                            });
                                                    }
                                                    ui.label(
                                                        egui::RichText::new("Delete playlist?")
                                                            .size(12.0)
                                                            .color(egui::Color32::from_rgb(
                                                                255, 180, 100,
                                                            )),
                                                    );
                                                } else {
                                                    let del_resp = ui
                                                        .button(egui::RichText::new("🗑 Delete").color(
                                                            egui::Color32::from_rgb(255, 110, 110),
                                                        ))
                                                        .on_hover_text(
                                                            "Delete this playlist from YouTube",
                                                        );
                                                    #[cfg(test)]
                                                    ui.ctx().data_mut(|d| {
                                                        d.insert_temp(
                                                            egui::Id::new((
                                                                "pl_delete_rect",
                                                                &list.id,
                                                            )),
                                                            del_resp.rect,
                                                        );
                                                    });
                                                    if del_resp.clicked() {
                                                        pending_delete_id = Some(list.id.clone());
                                                        editing_id = None;
                                                        ctx.request_repaint();
                                                    }
                                                    let rename_resp = ui
                                                        .button("✏ Rename")
                                                        .on_hover_text("Rename this playlist");
                                                    #[cfg(test)]
                                                    ui.ctx().data_mut(|d| {
                                                        d.insert_temp(
                                                            egui::Id::new((
                                                                "pl_rename_rect",
                                                                &list.id,
                                                            )),
                                                            rename_resp.rect,
                                                        );
                                                    });
                                                    if rename_resp.clicked() {
                                                        editing_id = Some(list.id.clone());
                                                        editing_title = list.title.clone();
                                                        focus_edit_input = true;
                                                        pending_delete_id = None;
                                                        ctx.request_repaint();
                                                    }
                                                    if ui
                                                        .button("📤 M3U8")
                                                        .on_hover_text(
                                                            "Export playlist to .m3u8 file (VLC / MPV)",
                                                        )
                                                        .clicked()
                                                    {
                                                        action = Some(
                                                            PendingAction::ExportPlaylistM3u8 {
                                                                playlist_id: list.id.clone(),
                                                                title: list.title.clone(),
                                                            },
                                                        );
                                                    }
                                                    if !list.id.starts_with("local_")
                                                        && ui
                                                            .button("📥 Backup Local")
                                                            .on_hover_text(
                                                                "Clone a snapshot of this YouTube playlist into your zero-quota Local Playlists",
                                                            )
                                                            .clicked()
                                                    {
                                                        action = Some(
                                                            PendingAction::ClonePlaylistToLocal {
                                                                playlist_id: list.id.clone(),
                                                                title: list.title.clone(),
                                                            },
                                                        );
                                                    }
                                                }
                                            },
                                        );
                                    });
                                });

                                if open_playlist && action.is_none() {
                                    action = Some(PendingAction::LoadPlaylistVideos {
                                        id: list.id.clone(),
                                        title: list.title.clone(),
                                    });
                                }

                                ui.add_space(8.0);
                            });
                        }

                        let (next_tok, loading_more) = {
                            let s = crate::types::lock_state(state);
                            (
                                s.pro.playlists_next_page.clone(),
                                s.pro.loading_more_playlists,
                            )
                        };
                        if let Some(tok) = next_tok {
                            ui.add_space(6.0);
                            ui.vertical_centered(|ui| {
                                if loading_more {
                                    ui.spinner();
                                    ui.label("Loading more playlists...");
                                } else if ui
                                    .button(egui::RichText::new("⬇ Load More Playlists").strong())
                                    .clicked()
                                {
                                    action = Some(PendingAction::LoadMorePlaylists {
                                        page_token: tok,
                                    });
                                }
                            });
                            ui.add_space(10.0);
                        }
                    });
            }
        }
    }

    ui.data_mut(|d| {
        d.insert_temp(confirm_del_id, pending_delete_id);
        d.insert_temp(edit_pl_id, editing_id);
        d.insert_temp(edit_title_id, editing_title);
        d.insert_temp(edit_focus_id, focus_edit_input);
    });

    action
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{HashMap, HashSet, VecDeque};

    fn make_dummy_state() -> Arc<Mutex<AppState>> {
        let tmp = std::env::temp_dir().join("yt_gui_playlists_view_test");
        let _ = std::fs::create_dir_all(&tmp);
        Arc::new(Mutex::new(AppState {
            subscriptions: None,
            new_videos: None,
            cleared_video_ids: HashSet::new(),
            watched_video_ids: HashSet::new(),
            thumbnails: HashMap::new(),
            thumbnail_lru: VecDeque::new(),
            current_view: crate::types::View::Subscriptions,
            view_history: Vec::new(),
            logging_in: false,
            login_error: None,
            downloads: HashMap::new(),
            download_metadata: HashMap::new(),
            download_cancel_tokens: HashMap::new(),
            download_semaphore: Arc::new(tokio::sync::Semaphore::new(2)),
            library_items: Vec::new(),
            player_state: crate::types::PlayerState::default(),
            playlists: None,
            playlist_action_status: None,
            downloads_dir: tmp.clone(),
            log_file: tmp.join("test.log"),
            cleared_videos_path: tmp.join("cleared.json"),
            watched_videos_path: tmp.join("watched.json"),
            playback_positions_path: tmp.join("positions.json"),
            playback_positions: HashMap::new(),
            quota_tracker: Arc::new(youtube_client_lib::QuotaTracker::new()),
            quota_path: tmp.join("quota.json"),
            mock_backend: None,
            cached_backend: None,
            toast: None,
            sponsor_segments: HashMap::new(),
            dearrow_titles: HashMap::new(),
            transcripts: HashMap::new(),
            related_videos: HashMap::new(),
            recent_searches: VecDeque::new(),
            last_dismissed_video: None,
            audio_cancel_token: None,
            queue: youtube_client_lib::PlaybackQueue::new(),
            queue_path: tmp.join("queue.json"),
            bookmarks: youtube_client_lib::BookmarkStore::default(),
            bookmarks_path: tmp.join("bookmarks.json"),
            sleep_timer_deadline: None,
            show_queue_drawer: false,
            pending_auto_action: None,
            active_theme: "dark".into(),
            active_profile: "default".into(),
            channel_speeds: HashMap::new(),
            last_feed_refresh: None,
            distraction_free_mode: false,
            dep_health: youtube_client_lib::utils::DependencyHealth::default(),
            pro: crate::types::ProClientState::default(),
        }))
    }

    fn simulate_click(
        ctx: &egui::Context,
        state: &Arc<Mutex<AppState>>,
        http: &reqwest::Client,
        pls: &Option<Result<Arc<Vec<Playlist>>, String>>,
        pos: egui::Pos2,
    ) -> Option<PendingAction> {
        let screen = Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(900.0, 600.0),
        ));
        let mut title_in = String::new();
        let mut desc_in = String::new();

        // Frame 1: pointer move + primary button press
        let press_input = egui::RawInput {
            screen_rect: screen,
            events: vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            ..Default::default()
        };
        let _ = ctx.run(press_input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let _ =
                    render_playlists_view(state, http, ui, ctx, pls, &mut title_in, &mut desc_in);
            });
        });

        // Frame 2: primary button release (triggers .clicked())
        let mut out_action = None;
        let release_input = egui::RawInput {
            screen_rect: screen,
            events: vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        let _ = ctx.run(release_input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                out_action =
                    render_playlists_view(state, http, ui, ctx, pls, &mut title_in, &mut desc_in);
            });
        });

        // Frame 3: repaint frame so state transitions triggered on release render new widgets
        let settle_input = egui::RawInput {
            screen_rect: screen,
            ..Default::default()
        };
        let _ = ctx.run(settle_input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let _ =
                    render_playlists_view(state, http, ui, ctx, pls, &mut title_in, &mut desc_in);
            });
        });
        out_action
    }

    fn get_test_rect(ctx: &egui::Context, tag: &'static str, id: &str) -> egui::Rect {
        ctx.data_mut(|d| d.get_temp::<egui::Rect>(egui::Id::new((tag, id))))
            .unwrap_or_else(|| panic!("missing test rect for ({tag}, {id})"))
    }

    #[test]
    fn test_playlist_delete_and_rename_buttons_not_swallowed_by_card_click() {
        let ctx = egui::Context::default();
        let state = make_dummy_state();
        let http = youtube_client_lib::utils::default_http_client();
        let pls = Some(Ok(Arc::new(vec![Playlist {
            id: "PL_test_1".to_string(),
            title: "Classical Favorites".to_string(),
            description: "Desc".to_string(),
            thumbnail_url: String::new(),
            video_count: 12,
        }])));

        // Initial layout frame to populate widget positions (screen width = 900.0)
        let screen = Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(900.0, 600.0),
        ));
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: screen,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let mut t = String::new();
                    let mut d = String::new();
                    let _ = render_playlists_view(&state, &http, ui, ctx, &pls, &mut t, &mut d);
                });
            },
        );

        let left_rect = get_test_rect(&ctx, "pl_left_rect", "PL_test_1");
        let delete_rect = get_test_rect(&ctx, "pl_delete_rect", "PL_test_1");
        let rename_rect = get_test_rect(&ctx, "pl_rename_rect", "PL_test_1");
        assert!(
            !left_rect.intersects(delete_rect),
            "Clickable playlist left area ({left_rect:?}) must not overlap Delete button ({delete_rect:?})"
        );
        assert!(
            !left_rect.intersects(rename_rect),
            "Clickable playlist left area ({left_rect:?}) must not overlap Rename button ({rename_rect:?})"
        );

        // 1. Click "🗑 Delete" button -> enters confirmation state (must NOT emit LoadPlaylistVideos!)
        let act1 = simulate_click(&ctx, &state, &http, &pls, delete_rect.center());
        assert_eq!(
            act1, None,
            "Delete button click must enter confirmation state, not open playlist"
        );

        // Click "✔ Confirm Delete" -> emits DeletePlaylist
        let confirm_del_rect = get_test_rect(&ctx, "pl_confirm_delete_rect", "PL_test_1");
        let act2 = simulate_click(&ctx, &state, &http, &pls, confirm_del_rect.center());
        assert_eq!(
            act2,
            Some(PendingAction::DeletePlaylist {
                playlist_id: "PL_test_1".to_string()
            })
        );

        // 2. Click "✏ Rename" button -> enters edit state, type text, then click "✔ Save" -> emits UpdatePlaylist
        let rename_rect = get_test_rect(&ctx, "pl_rename_rect", "PL_test_1");
        let act3 = simulate_click(&ctx, &state, &http, &pls, rename_rect.center());
        assert_eq!(
            act3, None,
            "Clicking Rename should enter inline edit mode without opening playlist"
        );

        // Run one frame so request_focus() takes effect, then click "✔ Save"
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: screen,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let mut t = String::new();
                    let mut d = String::new();
                    let _ = render_playlists_view(&state, &http, ui, ctx, &pls, &mut t, &mut d);
                });
            },
        );
        let save_rect = get_test_rect(&ctx, "pl_save_rect", "PL_test_1");
        let act4 = simulate_click(&ctx, &state, &http, &pls, save_rect.center());
        assert_eq!(
            act4,
            Some(PendingAction::UpdatePlaylist {
                playlist_id: "PL_test_1".to_string(),
                title: "Classical Favorites".to_string(),
                description: Some("Desc".to_string()),
            })
        );

        // 3. Clicking the left thumbnail/title column still opens the playlist
        let left_rect = get_test_rect(&ctx, "pl_left_rect", "PL_test_1");
        let act5 = simulate_click(&ctx, &state, &http, &pls, left_rect.center());
        assert_eq!(
            act5,
            Some(PendingAction::LoadPlaylistVideos {
                id: "PL_test_1".to_string(),
                title: "Classical Favorites".to_string(),
            })
        );
    }
}
