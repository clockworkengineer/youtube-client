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
                        (
                            "🎨 Settings: Appearance & Profiles",
                            PendingAction::GoToSettingsTab { tab: 0 },
                        ),
                        (
                            "🎬 Settings: Video Playback",
                            PendingAction::GoToSettingsTab { tab: 1 },
                        ),
                        (
                            "📥 Settings: Downloads & Storage",
                            PendingAction::GoToSettingsTab { tab: 2 },
                        ),
                        (
                            "🛡 Settings: Privacy & SponsorBlock",
                            PendingAction::GoToSettingsTab { tab: 3 },
                        ),
                        (
                            "🍪 Settings: Accounts, Cookies & Quota",
                            PendingAction::GoToSettingsTab { tab: 4 },
                        ),
                        (
                            "📦 Settings: Backup, Sync & Tools",
                            PendingAction::GoToSettingsTab { tab: 5 },
                        ),
                        ("ℹ Help, Shortcuts & Diagnostics", PendingAction::GoToAbout),
                        ("📄 Open Diagnostic Log File", PendingAction::OpenLogFile),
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
                        let (
                            matching_subs,
                            matching_library,
                            matching_history,
                            matching_bookmarks,
                            active_profile,
                        ) = {
                            let s = lock_state(state);
                            let subs: Vec<youtube_client_lib::Subscription> = match &s.subscriptions
                            {
                                Some(Ok(subs)) => subs
                                    .iter()
                                    .filter(|c| c.title.to_lowercase().contains(&q_lower))
                                    .take(6)
                                    .cloned()
                                    .collect(),
                                _ => Vec::new(),
                            };
                            let lib: Vec<youtube_client_lib::utils::DownloadedItem> = s
                                .library_items
                                .iter()
                                .filter(|it| {
                                    it.file_name.to_lowercase().contains(&q_lower)
                                        || it
                                            .video_id
                                            .as_deref()
                                            .unwrap_or_default()
                                            .to_lowercase()
                                            .contains(&q_lower)
                                })
                                .take(5)
                                .cloned()
                                .collect();
                            let hist: Vec<(String, youtube_client_lib::utils::PlaybackProgress)> =
                                s.playback_positions
                                    .iter()
                                    .filter(|(vid, p)| {
                                        vid.to_lowercase().contains(&q_lower)
                                            || p.title
                                                .as_deref()
                                                .unwrap_or_default()
                                                .to_lowercase()
                                                .contains(&q_lower)
                                    })
                                    .take(5)
                                    .map(|(k, v)| (k.clone(), v.clone()))
                                    .collect();
                            let bms: Vec<(String, youtube_client_lib::VideoBookmark)> = s
                                .bookmarks
                                .entries
                                .iter()
                                .flat_map(|(vid, list)| {
                                    list.iter()
                                        .filter(|b| {
                                            b.label.to_lowercase().contains(&q_lower)
                                                || vid.to_lowercase().contains(&q_lower)
                                        })
                                        .map(move |b| (vid.clone(), b.clone()))
                                })
                                .take(5)
                                .collect();
                            (subs, lib, hist, bms, s.active_profile.clone())
                        };

                        let profiles: Vec<String> =
                            youtube_client_lib::LocalProfileStore::list_profiles()
                                .into_iter()
                                .filter(|p| {
                                    p.to_lowercase().contains(&q_lower) && *p != active_profile
                                })
                                .take(4)
                                .collect();
                        if !profiles.is_empty() {
                            ui.separator();
                            ui.label(
                                egui::RichText::new("Switch Profile")
                                    .small()
                                    .color(egui::Color32::GRAY),
                            );
                            for prof in profiles {
                                if ui
                                    .selectable_label(
                                        false,
                                        format!("👤 Switch to Profile: {prof}"),
                                    )
                                    .clicked()
                                {
                                    action = Some(PendingAction::SwitchProfile { name: prof });
                                    *open = false;
                                }
                            }
                        }

                        if !matching_subs.is_empty() {
                            ui.separator();
                            ui.label(
                                egui::RichText::new("Channels")
                                    .small()
                                    .color(egui::Color32::GRAY),
                            );
                            for sub in matching_subs {
                                if ui
                                    .selectable_label(false, format!("📺 {}", sub.title))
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

                        if !matching_library.is_empty() {
                            ui.separator();
                            ui.label(
                                egui::RichText::new("Offline Library")
                                    .small()
                                    .color(egui::Color32::GRAY),
                            );
                            for item in matching_library {
                                let icon = if item.is_audio { "🎵" } else { "🎬" };
                                if ui
                                    .selectable_label(false, format!("{icon} {}", item.file_name))
                                    .clicked()
                                {
                                    action = Some(PendingAction::PlayLocal {
                                        path: item.path,
                                        title: item.file_name,
                                        video_id: item.video_id,
                                        start_secs: None,
                                    });
                                    *open = false;
                                }
                            }
                        }

                        if !matching_history.is_empty() {
                            ui.separator();
                            ui.label(
                                egui::RichText::new("Watch History (Resume)")
                                    .small()
                                    .color(egui::Color32::GRAY),
                            );
                            for (vid_id, prog) in matching_history {
                                let label = prog
                                    .title
                                    .clone()
                                    .unwrap_or_else(|| format!("Video ({vid_id})"));
                                let ts =
                                    youtube_client_lib::utils::format_time_mmss(prog.position_secs);
                                if ui
                                    .selectable_label(false, format!("⏱ {label} ({ts})"))
                                    .clicked()
                                {
                                    action = Some(PendingAction::StreamVideo {
                                        video_id: vid_id,
                                        start_secs: Some(prog.position_secs),
                                    });
                                    *open = false;
                                }
                            }
                        }

                        if !matching_bookmarks.is_empty() {
                            ui.separator();
                            ui.label(
                                egui::RichText::new("Timestamp Bookmarks")
                                    .small()
                                    .color(egui::Color32::GRAY),
                            );
                            for (vid_id, bm) in matching_bookmarks {
                                let ts =
                                    youtube_client_lib::utils::format_time_mmss(bm.position_secs);
                                if ui
                                    .selectable_label(
                                        false,
                                        format!("🔖 {ts} — {} ({vid_id})", bm.label),
                                    )
                                    .clicked()
                                {
                                    action = Some(PendingAction::StreamVideo {
                                        video_id: vid_id,
                                        start_secs: Some(bm.position_secs),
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
