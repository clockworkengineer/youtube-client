use crate::constants::SHORTCUTS;
use crate::theme::palette;
use crate::types::PendingAction;
use eframe::egui;

struct HelpFaqItem {
    category: &'static str,
    question: &'static str,
    steps: &'static [&'static str],
}

const HELP_FAQ_ITEMS: &[HelpFaqItem] = &[
    HelpFaqItem {
        category: "Playback",
        question: "How do I watch videos directly inside the app (Theater Stage)?",
        steps: &[
            "1. Open any video's Details page and click '🎬 Theater Stage' to open the embedded 16:9 stage.",
            "2. Click '▶ Play Inside Stage' to stream directly inside the window, or use '📺 Window' / '🪟 PiP' in the stage header to pop out.",
            "3. Watch progress is saved automatically and resumes cleanly from History or Video Details.",
        ],
    },
    HelpFaqItem {
        category: "Playback",
        question: "How do I install yt-dlp, ffmpeg, and mpv?",
        steps: &[
            "Windows (winget): winget install yt-dlp.yt-dlp Gyan.FFmpeg shinchiro.mpv",
            "macOS (Homebrew): brew install yt-dlp ffmpeg mpv",
            "Or click 'Install Portable yt-dlp' in Settings → Backup & Tools for zero-PATH setup.",
        ],
    },
    HelpFaqItem {
        category: "Downloads & Cookies",
        question: "Why did a stream or download say 'Sign in to confirm you're not a bot'?",
        steps: &[
            "1. Open Settings → Accounts & Cookies.",
            "2. On Windows, Chrome/Edge/Brave lock live cookie databases while open — export a Netscape cookies.txt file (e.g. via 'Get cookies.txt LOCALLY') or use Firefox cookies.",
            "3. Run `powershell -ExecutionPolicy Bypass -File .\\scripts\\setup-cookies.ps1` or select the file under Cookies.txt File Path and click '🩺 Test Stream Auth'.",
        ],
    },
    HelpFaqItem {
        category: "Quota & Privacy",
        question: "What should I do if I hit the daily YouTube API quota?",
        steps: &[
            "Each YouTube search costs 100 units out of 10,000 daily units; Subscriptions and Channel feeds cost 1 unit (and fall back to zero-quota RSS).",
            "Enable Account-Free Local Privacy Mode in Settings → Privacy & Filters to browse and manage playlists with zero Google API quota.",
            "Alternatively, supply your own Google Cloud OAuth Client ID on the Sign-In screen.",
        ],
    },
    HelpFaqItem {
        category: "Library & Queue",
        question: "How do I play offline files or build an Up Next queue?",
        steps: &[
            "Click '+ Queue' on any video card or '▶ Play All' inside a Playlist or Offline Library.",
            "Click '📋 Queue' in the bottom playback dock to reorder, shuffle, or save your queue as a local playlist.",
        ],
    },
    HelpFaqItem {
        category: "Troubleshooting",
        question: "Where can I find diagnostic logs if something goes wrong?",
        steps: &[
            "Click '📄 Open Log File' below (or in any error banner) to inspect youtube-client.log.",
            "Visit Settings → Backup & Tools to check tool health (yt-dlp, ffmpeg, mpv) and test stream authentication.",
        ],
    },
];

pub fn render_about_view(ui: &mut egui::Ui) -> Option<PendingAction> {
    let mut action = None;
    let pal = palette(ui);

    let help_q_id = ui.make_persistent_id("help_center_search_query");
    let mut help_query = ui
        .data_mut(|d| d.get_temp::<String>(help_q_id))
        .unwrap_or_default();

    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(12.0);
                ui.heading(
                    egui::RichText::new("📺 YouTube Client — Help & About")
                        .size(23.0)
                        .strong()
                        .color(pal.text_primary),
                );
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(format!(
                        "Version {} — Native Desktop Client (Rust + egui + MPV)",
                        env!("CARGO_PKG_VERSION")
                    ))
                    .size(13.5)
                    .color(pal.text_muted),
                );
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.add_space((ui.available_width() - 360.0).max(0.0) * 0.5);
                    ui.add(
                        egui::TextEdit::singleline(&mut help_query)
                            .hint_text("🔍 Search help topics & keyboard shortcuts...")
                            .desired_width(310.0),
                    );
                    if !help_query.is_empty() && ui.small_button("✖").clicked() {
                        help_query.clear();
                    }
                });
                ui.add_space(12.0);
            });

            let fq = help_query.trim().to_lowercase();

            ui.group(|ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        egui::RichText::new("🩺 Quick Diagnostics:")
                            .strong()
                            .color(pal.text_primary),
                    );
                    if ui
                        .button("📄 Open Log File")
                        .on_hover_text("Open youtube-client.log in your default text editor")
                        .clicked()
                    {
                        action = Some(PendingAction::OpenLogFile);
                    }
                    if ui
                        .button("⚙ Check Tool Health")
                        .on_hover_text("Inspect yt-dlp, ffmpeg, and mpv detection in Settings")
                        .clicked()
                    {
                        action = Some(PendingAction::GoToSettingsTab { tab: 5 });
                    }
                    if ui
                        .button("🍪 Configure Cookies")
                        .on_hover_text("Set up browser cookies or cookies.txt for bot-check")
                        .clicked()
                    {
                        action = Some(PendingAction::GoToSettingsTab { tab: 4 });
                    }
                });
            });

            ui.add_space(10.0);

            let matching_faqs: Vec<&HelpFaqItem> = HELP_FAQ_ITEMS
                .iter()
                .filter(|item| {
                    fq.is_empty()
                        || item.category.to_lowercase().contains(&fq)
                        || item.question.to_lowercase().contains(&fq)
                        || item.steps.iter().any(|s| s.to_lowercase().contains(&fq))
                })
                .collect();

            ui.group(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        egui::RichText::new(format!(
                            "❓ Task Guides & Troubleshooting ({})",
                            matching_faqs.len()
                        ))
                        .strong()
                        .size(15.0)
                        .color(pal.text_primary),
                    );
                    ui.add_space(6.0);
                    if matching_faqs.is_empty() {
                        ui.label(
                            egui::RichText::new("No help topics match your search.")
                                .color(pal.text_muted),
                        );
                    } else {
                        for item in matching_faqs {
                            let header = format!("[{}] {}", item.category, item.question);
                            egui::CollapsingHeader::new(header)
                                .default_open(!fq.is_empty())
                                .show(ui, |ui| {
                                    for step in item.steps {
                                        ui.label(
                                            egui::RichText::new(format!("• {step}"))
                                                .size(12.5)
                                                .color(pal.text_secondary),
                                        );
                                    }
                                });
                        }
                    }
                });
            });

            ui.add_space(10.0);

            let matching_shortcuts: Vec<_> = SHORTCUTS
                .iter()
                .filter(|s| {
                    fq.is_empty()
                        || s.keys.to_lowercase().contains(&fq)
                        || s.description.to_lowercase().contains(&fq)
                })
                .collect();

            ui.group(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        egui::RichText::new(format!(
                            "⌨ Keyboard Shortcuts & Accelerators ({})",
                            matching_shortcuts.len()
                        ))
                        .strong()
                        .size(15.0)
                        .color(pal.text_primary),
                    );
                    ui.add_space(6.0);
                    if matching_shortcuts.is_empty() {
                        ui.label(
                            egui::RichText::new("No shortcuts match your search.")
                                .color(pal.text_muted),
                        );
                    } else {
                        egui::Grid::new("about_shortcuts_grid")
                            .num_columns(2)
                            .spacing([24.0, 6.0])
                            .striped(true)
                            .show(ui, |ui| {
                                for entry in matching_shortcuts {
                                    ui.label(
                                        egui::RichText::new(entry.keys)
                                            .monospace()
                                            .strong()
                                            .color(pal.accent),
                                    );
                                    ui.label(entry.description);
                                    ui.end_row();
                                }
                            });
                    }
                });
            });

            ui.add_space(10.0);

            ui.horizontal(|ui| {
                if ui.button("☕ Support on Buy Me a Coffee").clicked() {
                    action = Some(PendingAction::OpenInBrowser {
                        url: "https://buymeacoffee.com/roberttizz1".to_string(),
                    });
                }
                ui.add_space(12.0);
                if ui.button("🌐 Google Cloud Console").clicked() {
                    action = Some(PendingAction::OpenInBrowser {
                        url: "https://console.cloud.google.com/".to_string(),
                    });
                }
            });
            ui.add_space(12.0);
        });

    ui.data_mut(|d| d.insert_temp(help_q_id, help_query));
    action
}
