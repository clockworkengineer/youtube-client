use crate::theme::palette;
use crate::types::{AppState, PendingAction, SettingsUpdate};
use crate::ui::ConfirmModalRequest;
use crate::ui::design_system::{inline_field_error, view_header};
use crate::views::help_badge;
use eframe::egui;
use youtube_client_lib::UiComplexity;

pub const SETTINGS_TABS: &[(&str, &str)] = &[
    ("🎨", "General"),
    ("🎬", "Playback"),
    ("📥", "Downloads"),
    ("🛡", "Privacy & Filters"),
    ("🍪", "Accounts & Cookies"),
    ("📦", "Backup & Tools"),
];

/// Minimum [`UiComplexity`] tier required to display a given Settings tab index.
pub const fn settings_tab_min_complexity(tab_idx: usize) -> UiComplexity {
    match tab_idx {
        0 | 1 | 4 => UiComplexity::Basic,
        2 | 3 => UiComplexity::Moderate,
        _ => UiComplexity::Expert,
    }
}

pub struct SettingsFormState {
    pub player_path: String,
    pub downloads_dir: String,
    pub cookies_from_browser: String,
    pub cookies_file: String,
    pub import_file_path: String,
    pub preferred_resolution: String,
    pub preferred_audio_bitrate: String,
    pub sponsorblock_enabled: bool,
    pub sponsorblock_categories: Vec<String>,
    pub local_mode: bool,
    pub invidious_instance: String,
    pub invidious_instances_input: String,
    pub download_rate_limit: String,
    pub new_profile_name: String,
    pub backup_file_path: String,
    pub hide_shorts: bool,
    pub dearrow_enabled: bool,
    pub distraction_free_mode: bool,
    pub blocked_keywords_input: String,
    pub embed_subtitles: bool,
    pub embed_metadata: bool,
    pub sponsorblock_remove_downloads: bool,
    pub proxy_url: String,
    pub theme: String,
    pub ui_complexity: UiComplexity,
    pub active_tab: usize,
    pub filter_query: String,
    saved_snapshot: Option<SettingsUpdate>,
}

impl Default for SettingsFormState {
    fn default() -> Self {
        let config = youtube_client_lib::load_config();
        let default_cats = youtube_client_lib::sponsorblock::DEFAULT_CATEGORIES
            .iter()
            .map(|s| s.to_string())
            .collect();
        let mut s = Self {
            player_path: config.player_path.unwrap_or_default(),
            downloads_dir: config
                .downloads_dir
                .unwrap_or_else(|| "downloads".to_string()),
            cookies_from_browser: config.cookies_from_browser.unwrap_or_default(),
            cookies_file: config.cookies_file.unwrap_or_default(),
            import_file_path: String::new(),
            preferred_resolution: config
                .preferred_resolution
                .unwrap_or_else(|| "1080p".to_string()),
            preferred_audio_bitrate: config
                .preferred_audio_bitrate
                .unwrap_or_else(|| "320".to_string()),
            sponsorblock_enabled: config.sponsorblock_enabled.unwrap_or(true),
            sponsorblock_categories: config.sponsorblock_categories.unwrap_or(default_cats),
            local_mode: config.local_mode.unwrap_or(false),
            invidious_instance: config.invidious_instance.unwrap_or_default(),
            invidious_instances_input: config.invidious_instances.unwrap_or_default().join(", "),
            download_rate_limit: config.download_rate_limit.unwrap_or_default(),
            new_profile_name: String::new(),
            backup_file_path: String::new(),
            hide_shorts: config.hide_shorts.unwrap_or(false),
            dearrow_enabled: config.dearrow_enabled.unwrap_or(true),
            distraction_free_mode: config.distraction_free_mode.unwrap_or(false),
            blocked_keywords_input: config.blocked_keywords.unwrap_or_default().join(", "),
            embed_subtitles: config.embed_subtitles.unwrap_or(false),
            embed_metadata: config.embed_metadata.unwrap_or(true),
            sponsorblock_remove_downloads: config.sponsorblock_remove_downloads.unwrap_or(false),
            proxy_url: config.proxy_url.unwrap_or_default(),
            theme: config.theme.unwrap_or_else(|| "dark".to_string()),
            ui_complexity: config
                .ui_complexity
                .as_deref()
                .map(UiComplexity::parse)
                .unwrap_or_default(),
            active_tab: 0,
            filter_query: String::new(),
            saved_snapshot: None,
        };
        s.mark_saved();
        s
    }
}

impl SettingsFormState {
    pub fn to_settings_update(&self) -> SettingsUpdate {
        let non_empty = |s: &str| {
            let t = s.trim();
            (!t.is_empty()).then(|| t.to_string())
        };
        let blocked_keywords = self
            .blocked_keywords_input
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        let invidious_instances = self
            .invidious_instances_input
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();

        SettingsUpdate {
            player_path: non_empty(&self.player_path),
            downloads_dir: non_empty(&self.downloads_dir),
            cookies_file: non_empty(&self.cookies_file),
            cookies_from_browser: non_empty(&self.cookies_from_browser),
            preferred_resolution: non_empty(&self.preferred_resolution),
            preferred_audio_bitrate: non_empty(&self.preferred_audio_bitrate),
            sponsorblock_enabled: self.sponsorblock_enabled,
            sponsorblock_categories: self.sponsorblock_categories.clone(),
            local_mode: self.local_mode,
            invidious_instance: non_empty(&self.invidious_instance),
            invidious_instances,
            download_rate_limit: non_empty(&self.download_rate_limit),
            hide_shorts: self.hide_shorts,
            dearrow_enabled: self.dearrow_enabled,
            distraction_free_mode: self.distraction_free_mode,
            blocked_keywords,
            embed_subtitles: self.embed_subtitles,
            embed_metadata: self.embed_metadata,
            sponsorblock_remove_downloads: self.sponsorblock_remove_downloads,
            proxy_url: non_empty(&self.proxy_url),
            theme: self.theme.clone(),
            ui_complexity: self.ui_complexity,
        }
    }

    pub fn to_save_action(&self) -> PendingAction {
        PendingAction::SaveSettings(Box::new(self.to_settings_update()))
    }

    pub fn mark_saved(&mut self) {
        self.saved_snapshot = Some(self.to_settings_update());
    }

    pub fn is_dirty(&self) -> bool {
        self.saved_snapshot
            .as_ref()
            .is_some_and(|snap| *snap != self.to_settings_update())
    }

    pub fn discard_changes(&mut self) {
        let Some(snap) = self.saved_snapshot.clone() else {
            return;
        };
        self.player_path = snap.player_path.unwrap_or_default();
        self.downloads_dir = snap
            .downloads_dir
            .unwrap_or_else(|| "downloads".to_string());
        self.cookies_from_browser = snap.cookies_from_browser.unwrap_or_default();
        self.cookies_file = snap.cookies_file.unwrap_or_default();
        self.preferred_resolution = snap
            .preferred_resolution
            .unwrap_or_else(|| "1080p".to_string());
        self.preferred_audio_bitrate = snap
            .preferred_audio_bitrate
            .unwrap_or_else(|| "320".to_string());
        self.sponsorblock_enabled = snap.sponsorblock_enabled;
        self.sponsorblock_categories = snap.sponsorblock_categories;
        self.local_mode = snap.local_mode;
        self.invidious_instance = snap.invidious_instance.unwrap_or_default();
        self.invidious_instances_input = snap.invidious_instances.join(", ");
        self.download_rate_limit = snap.download_rate_limit.unwrap_or_default();
        self.hide_shorts = snap.hide_shorts;
        self.dearrow_enabled = snap.dearrow_enabled;
        self.distraction_free_mode = snap.distraction_free_mode;
        self.blocked_keywords_input = snap.blocked_keywords.join(", ");
        self.embed_subtitles = snap.embed_subtitles;
        self.embed_metadata = snap.embed_metadata;
        self.sponsorblock_remove_downloads = snap.sponsorblock_remove_downloads;
        self.proxy_url = snap.proxy_url.unwrap_or_default();
        self.theme = snap.theme;
        self.ui_complexity = snap.ui_complexity;
    }

    pub fn validate(&self) -> Vec<(&'static str, String)> {
        let mut errs = Vec::new();
        let proxy = self.proxy_url.trim();
        if !proxy.is_empty()
            && !(proxy.starts_with("http://")
                || proxy.starts_with("https://")
                || proxy.starts_with("socks5://")
                || proxy.starts_with("socks5h://"))
        {
            errs.push((
                "proxy_url",
                "Proxy URL must start with http://, https://, socks5://, or socks5h://".to_string(),
            ));
        }
        let inv = self.invidious_instance.trim();
        if !inv.is_empty() && !(inv.starts_with("http://") || inv.starts_with("https://")) {
            errs.push((
                "invidious_instance",
                "Invidious instance must start with https:// or http://".to_string(),
            ));
        }
        let rl = self.download_rate_limit.trim();
        if !rl.is_empty() {
            let trimmed_num = rl.trim_end_matches(['k', 'K', 'm', 'M', 'g', 'G']);
            if trimmed_num.is_empty() || trimmed_num.parse::<f64>().is_err() {
                errs.push((
                    "download_rate_limit",
                    "Use a number with optional K, M, or G suffix (e.g. 5M or 500K)".to_string(),
                ));
            }
        }
        let pp = self.player_path.trim();
        if !pp.is_empty()
            && (pp.contains('\\') || pp.contains('/') || pp.to_lowercase().ends_with(".exe"))
            && !std::path::Path::new(pp).is_file()
        {
            errs.push((
                "player_path",
                "Custom player executable path does not exist on disk".to_string(),
            ));
        }
        errs
    }

    pub fn reset_to_defaults(&mut self) {
        self.player_path.clear();
        self.downloads_dir = "downloads".to_string();
        self.cookies_from_browser.clear();
        self.cookies_file.clear();
        self.preferred_resolution = "1080p".to_string();
        self.preferred_audio_bitrate = "320".to_string();
        self.sponsorblock_enabled = true;
        self.sponsorblock_categories = youtube_client_lib::sponsorblock::DEFAULT_CATEGORIES
            .iter()
            .map(|s| s.to_string())
            .collect();
        self.local_mode = false;
        self.invidious_instance.clear();
        self.invidious_instances_input.clear();
        self.download_rate_limit.clear();
        self.hide_shorts = false;
        self.dearrow_enabled = true;
        self.distraction_free_mode = false;
        self.blocked_keywords_input.clear();
        self.embed_subtitles = false;
        self.embed_metadata = true;
        self.sponsorblock_remove_downloads = false;
        self.proxy_url.clear();
        self.theme = "dark".to_string();
        self.ui_complexity = UiComplexity::Moderate;
    }
}

pub fn render_settings_view(
    ui: &mut egui::Ui,
    form_state: &mut SettingsFormState,
    state: &AppState,
) -> Option<PendingAction> {
    let mut action = None;
    let pal = palette(ui);

    let confirm_signout_id = ui.make_persistent_id("confirm_signout_toggle");
    let mut confirm_signout = ui
        .data_mut(|d| d.get_temp::<bool>(confirm_signout_id))
        .unwrap_or(false);
    let confirm_reset_id = ui.make_persistent_id("confirm_reset_defaults_toggle");
    let mut confirm_reset = ui
        .data_mut(|d| d.get_temp::<bool>(confirm_reset_id))
        .unwrap_or(false);

    let validation_errors = form_state.validate();
    let is_valid = validation_errors.is_empty();
    let is_dirty = form_state.is_dirty();

    view_header(
        ui,
        "⚙",
        "Settings",
        Some("Preferences & configuration"),
        |ui| {
            if ui
                .add_enabled(
                    is_valid && is_dirty,
                    egui::Button::new(egui::RichText::new("💾 Save Settings").strong().color(
                        if is_valid && is_dirty {
                            pal.success
                        } else {
                            pal.text_muted
                        },
                    )),
                )
                .on_hover_text("Save configuration changes to disk (Ctrl+S)")
                .on_disabled_hover_text(if !is_valid {
                    "Fix the highlighted validation errors before saving"
                } else {
                    "No unsaved changes"
                })
                .clicked()
            {
                action = Some(form_state.to_save_action());
            }
            if is_dirty
                && ui
                    .button("↩ Discard")
                    .on_hover_text("Revert all unsaved edits")
                    .clicked()
            {
                form_state.discard_changes();
            }
            if confirm_reset {
                ui.label(egui::RichText::new("Reset all?").small().color(pal.warning));
                if ui
                    .button(
                        egui::RichText::new("✔ Yes, Reset")
                            .strong()
                            .color(pal.danger),
                    )
                    .clicked()
                {
                    form_state.reset_to_defaults();
                    confirm_reset = false;
                }
                if ui.button("Cancel").clicked() {
                    confirm_reset = false;
                }
            } else if ui
                .button("↺ Reset Defaults")
                .on_hover_text("Restore recommended default settings")
                .clicked()
            {
                confirm_reset = true;
            }
        },
    );

    if is_dirty || !is_valid {
        ui.add_space(4.0);
        let (bg, fg, msg) = if !is_valid {
            (
                pal.banner_err_bg,
                pal.banner_err_fg,
                format!(
                    "⚠ {} validation issue(s) — fix highlighted fields before saving.",
                    validation_errors.len()
                ),
            )
        } else {
            (
                pal.banner_warn_bg,
                pal.banner_warn_fg,
                "● You have unsaved changes — click Save Settings (Ctrl+S) or Discard.".to_string(),
            )
        };
        egui::Frame::none()
            .fill(bg)
            .rounding(egui::Rounding::same(5.0))
            .inner_margin(egui::Margin::symmetric(10.0, 4.0))
            .show(ui, |ui| {
                ui.label(egui::RichText::new(msg).small().color(fg));
            });
    }

    ui.add_space(8.0);

    let complexity = state.ui_complexity;
    if form_state.ui_complexity != complexity
        && form_state
            .saved_snapshot
            .as_ref()
            .is_none_or(|s| s.ui_complexity == form_state.ui_complexity)
    {
        form_state.ui_complexity = complexity;
        form_state.mark_saved();
    }
    if !complexity.at_least(settings_tab_min_complexity(form_state.active_tab)) {
        form_state.active_tab = 0;
    }

    ui.horizontal_wrapped(|ui| {
        for (idx, (icon, label)) in SETTINGS_TABS.iter().enumerate() {
            if !complexity.at_least(settings_tab_min_complexity(idx)) {
                continue;
            }
            let selected =
                form_state.filter_query.trim().is_empty() && form_state.active_tab == idx;
            if ui
                .selectable_label(selected, format!("{icon} {label}"))
                .clicked()
            {
                form_state.active_tab = idx;
                form_state.filter_query.clear();
            }
        }
        if complexity.at_least(UiComplexity::Moderate) {
            ui.add_space(10.0);
            ui.add(
                egui::TextEdit::singleline(&mut form_state.filter_query)
                    .hint_text("🔍 Filter settings...")
                    .desired_width(160.0),
            );
            if !form_state.filter_query.is_empty() && ui.small_button("✖").clicked() {
                form_state.filter_query.clear();
            }
        }
    });

    ui.add_space(6.0);
    ui.separator();
    ui.add_space(8.0);

    let fq = form_state.filter_query.trim().to_lowercase();
    let active_tab = form_state.active_tab;
    let show_section = |tab_idx: usize, keywords: &str| -> bool {
        if !complexity.at_least(settings_tab_min_complexity(tab_idx)) {
            return false;
        }
        if fq.is_empty() {
            active_tab == tab_idx
        } else {
            keywords.to_lowercase().contains(&fq)
        }
    };
    let field_err = |key: &str| -> Option<&str> {
        validation_errors
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, m)| m.as_str())
    };

    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if show_section(0, "interface complexity basic moderate expert simple advanced ui mode") {
                ui.group(|ui| {
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new("🎚 Interface Complexity")
                                    .strong()
                                    .size(15.0),
                            );
                            help_badge(
                                ui,
                                "Control how many tabs, toolbars, and advanced options are shown across the app. Changes apply immediately.",
                            );
                        });
                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            for tier in UiComplexity::ALL {
                                let selected = form_state.ui_complexity == tier;
                                if ui
                                    .selectable_label(selected, tier.badge())
                                    .on_hover_text(tier.description())
                                    .clicked()
                                    && !selected
                                {
                                    form_state.ui_complexity = tier;
                                    form_state.mark_saved();
                                    action = Some(PendingAction::SetUiComplexity(tier));
                                }
                            }
                        });
                        ui.add_space(4.0);
                        ui.label(
                            egui::RichText::new(form_state.ui_complexity.description())
                                .size(12.0)
                                .color(pal.text_secondary),
                        );
                        if !complexity.at_least(UiComplexity::Expert) {
                            ui.label(
                                egui::RichText::new(
                                    "Tip: Switch to Expert at any time to reveal all tabs and power-user tools.",
                                )
                                .small()
                                .color(pal.text_muted),
                            );
                        }
                    });
                });
                ui.add_space(12.0);
            }

            if complexity.at_least(UiComplexity::Expert)
                && show_section(0, "profile workspace switch create delete account")
            {
            ui.group(|ui| {
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("👤 Multi-Profile Workspaces")
                                .strong()
                                .size(15.0),
                        );
                        help_badge(
                            ui,
                            "Maintain separate subscription feeds, channel groups, and local playlists for Work, Music, Kids, or Study.",
                        );
                    });
                    ui.add_space(6.0);
                    let profiles = youtube_client_lib::LocalProfileStore::list_profiles();
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Active Profile:");
                        for prof in &profiles {
                            let is_active = state.active_profile == *prof;
                            if ui.selectable_label(is_active, format!("👤 {prof}")).clicked()
                                && !is_active
                            {
                                action = Some(PendingAction::SwitchProfile {
                                    name: prof.clone(),
                                });
                            }
                            if prof != "default" && !is_active {
                                if ui
                                    .small_button("✖")
                                    .on_hover_text(format!("Delete profile '{prof}'"))
                                    .clicked()
                                {
                                    action = Some(PendingAction::RequestConfirm(Box::new(
                                        ConfirmModalRequest {
                                            title: format!("Delete Profile '{prof}'"),
                                            message: format!(
                                                "Permanently delete local profile '{prof}' and its saved subscriptions, groups, and playlists?"
                                            ),
                                            confirm_label: "🗑 Delete Profile".to_string(),
                                            is_danger: true,
                                            action: PendingAction::DeleteProfile {
                                                name: prof.clone(),
                                            },
                                        },
                                    )));
                                }
                            }
                        }
                    });
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label("New Profile:");
                        ui.add(
                            egui::TextEdit::singleline(&mut form_state.new_profile_name)
                                .hint_text("e.g. Work, Music, Study...")
                                .desired_width(180.0),
                        );
                        let can_create = !form_state.new_profile_name.trim().is_empty();
                        if ui
                            .add_enabled(can_create, egui::Button::new("+ Create & Switch"))
                            .clicked()
                        {
                            let name = form_state.new_profile_name.trim().to_string();
                            form_state.new_profile_name.clear();
                            action = Some(PendingAction::CreateProfile { name });
                        }
                    });
                });
            });

            ui.add_space(12.0);
            }

            if show_section(0, "appearance theme dark light oled catppuccin color") {
            ui.group(|ui| {
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("🎨 Appearance & Theme").strong().size(15.0));
                        help_badge(
                            ui,
                            "Choose your preferred color palette. Click Save Settings (Ctrl+S) to apply immediately.",
                        );
                    });
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Theme Preset:");
                        for preset in crate::theme::THEME_PRESETS {
                            if ui
                                .selectable_label(form_state.theme == preset.id, preset.label)
                                .clicked()
                            {
                                form_state.theme = preset.id.to_string();
                            }
                        }
                    });
                });
            });

            ui.add_space(12.0);
            }

            if show_section(5, "dependencies health yt-dlp ffmpeg mpv vlc tools") {
            ui.group(|ui| {
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("🩺 System Dependencies Health")
                                .strong()
                                .size(15.0),
                        );
                        help_badge(
                            ui,
                            "Checks PATH for external media tools used for streaming, downloading, and audio extraction.",
                        );
                    });
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        let tools = [
                            ("yt-dlp", &state.dep_health.yt_dlp, "Required for downloads & Local Mode"),
                            ("ffmpeg", &state.dep_health.ffmpeg, "Required for MP3 extraction & merging"),
                            ("mpv", &state.dep_health.mpv, "Recommended player (SponsorBlock + IPC)"),
                            ("vlc", &state.dep_health.vlc, "Optional fallback media player"),
                        ];
                        for (name, path_opt, desc) in tools {
                            let (badge, color, tip) = match path_opt {
                                Some(p) => (
                                    format!("✔ {name}"),
                                    egui::Color32::from_rgb(100, 225, 130),
                                    format!("{desc}\nDetected: {}", p.display()),
                                ),
                                None => (
                                    format!("⚠ {name} (missing)"),
                                    egui::Color32::from_rgb(245, 185, 85),
                                    format!("{desc}\nNot found in PATH"),
                                ),
                            };
                            ui.label(egui::RichText::new(badge).color(color).strong())
                                .on_hover_text(tip);
                            ui.add_space(10.0);
                        }
                    });
                });
            });

            ui.add_space(12.0);
            }

            if show_section(1, "video playback player mpv vlc browser custom path") {
            ui.group(|ui| {
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("🎬 Video Playback").strong().size(15.0));
                        help_badge(
                            ui,
                            "MPV is recommended because it supports direct YouTube streaming, timestamp resume, and automatic SponsorBlock segment skipping.",
                        );
                    });
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new(
                            "Select or specify the external media player used for high-definition video streaming.",
                        )
                        .size(12.0)
                        .color(egui::Color32::LIGHT_GRAY),
                    );
                    ui.add_space(8.0);

                    ui.horizontal(|ui| {
                        ui.label("Preferred Player:");
                        if ui
                            .selectable_label(
                                form_state.player_path.is_empty(),
                                "Auto (MPV / VLC / Browser)",
                            )
                            .clicked()
                        {
                            form_state.player_path.clear();
                        }
                        if ui
                            .selectable_label(form_state.player_path == "mpv", "MPV")
                            .clicked()
                        {
                            form_state.player_path = "mpv".to_string();
                        }
                        if ui
                            .selectable_label(form_state.player_path == "vlc", "VLC")
                            .clicked()
                        {
                            form_state.player_path = "vlc".to_string();
                        }
                    });

                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label("Custom Player Path:");
                        ui.add(
                            egui::TextEdit::singleline(&mut form_state.player_path)
                                .hint_text("Leave empty for automatic detection")
                                .desired_width(250.0),
                        );
                        if ui
                            .button("📁 Browse...")
                            .on_hover_text("Select player executable using native OS file dialog")
                            .clicked()
                        {
                            action = Some(PendingAction::PickNativePath {
                                target: crate::types::FilePickerTarget::PlayerPath,
                            });
                        }
                    });
                    if let Some(err) = field_err("player_path") {
                        inline_field_error(ui, err);
                    }
                });
            });
            ui.add_space(12.0);
            }

            if show_section(2, "downloads storage directory resolution quality bitrate subtitles metadata speed rate limit") {
            ui.group(|ui| {
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("📥 Media Downloads & Quality Defaults")
                                .strong()
                                .size(15.0),
                        );
                        help_badge(
                            ui,
                            "Downloads are powered by yt-dlp and organized into Channel subfolders inside your Downloads Directory.",
                        );
                    });
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new(
                            "Directory and default quality constraints for downloaded MP4 videos and MP3 audio tracks.",
                        )
                        .size(12.0)
                        .color(egui::Color32::LIGHT_GRAY),
                    );
                    ui.add_space(8.0);

                    ui.horizontal(|ui| {
                        ui.label("Downloads Directory:");
                        ui.add(
                            egui::TextEdit::singleline(&mut form_state.downloads_dir)
                                .desired_width(230.0),
                        );
                        if ui
                            .button("📁 Browse...")
                            .on_hover_text("Choose downloads directory using native OS folder dialog")
                            .clicked()
                        {
                            action = Some(PendingAction::PickNativePath {
                                target: crate::types::FilePickerTarget::DownloadsDir,
                            });
                        }
                        if ui
                            .button("📂 Open")
                            .on_hover_text("Open downloads folder")
                            .clicked()
                        {
                            action = Some(PendingAction::OpenFolder {
                                path: state.downloads_dir.clone(),
                            });
                        }
                    });

                    ui.add_space(8.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Default Video Resolution:");
                        let resolutions =
                            ["best", "2160p", "1440p", "1080p", "720p", "480p", "360p"];
                        for &res in &resolutions {
                            let label = match res {
                                "best" => "Best",
                                r => r,
                            };
                            if ui
                                .selectable_label(form_state.preferred_resolution == res, label)
                                .clicked()
                            {
                                form_state.preferred_resolution = res.to_string();
                            }
                        }
                    });

                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Default Audio Bitrate:");
                        let bitrates = ["best", "320", "256", "192", "128"];
                        for &br in &bitrates {
                            let label = match br {
                                "best" => "Best",
                                "320" => "320 kbps",
                                "256" => "256 kbps",
                                "192" => "192 kbps",
                                "128" => "128 kbps",
                                _ => br,
                            };
                            if ui
                                .selectable_label(form_state.preferred_audio_bitrate == br, label)
                                .clicked()
                            {
                                form_state.preferred_audio_bitrate = br.to_string();
                            }
                        }
                    });

                    ui.add_space(8.0);
                    ui.checkbox(
                        &mut form_state.embed_subtitles,
                        "Embed English subtitles (--embed-subs) in downloaded videos",
                    );
                    ui.checkbox(
                        &mut form_state.embed_metadata,
                        "Embed metadata, chapters & cover thumbnail in downloads",
                    );
                    ui.checkbox(
                        &mut form_state.sponsorblock_remove_downloads,
                        "Permanently cut SponsorBlock segments out of downloaded files",
                    );
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label("Download Speed Limit (optional):");
                        ui.add(
                            egui::TextEdit::singleline(&mut form_state.download_rate_limit)
                                .hint_text("e.g. 5M or 500K (blank = unlimited)")
                                .desired_width(190.0),
                        );
                    });
                    if let Some(err) = field_err("download_rate_limit") {
                        inline_field_error(ui, err);
                    }
                });
            });
            ui.add_space(12.0);
            }

            if show_section(3, "sponsorblock skip sponsor intro outro segment") {
            ui.group(|ui| {
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("🛡 SponsorBlock Integration")
                                .strong()
                                .size(15.0),
                        );
                        help_badge(
                            ui,
                            "Queries the public SponsorBlock API (sponsor.ajay.app) to skip sponsored segments, intros, and outros automatically.",
                        );
                    });
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new(
                            "Automatically skip sponsored segments, intros, outros, and reminders in MPV streams and highlight them on the timeline.",
                        )
                        .size(12.0)
                        .color(egui::Color32::LIGHT_GRAY),
                    );
                    ui.add_space(8.0);

                    ui.checkbox(
                        &mut form_state.sponsorblock_enabled,
                        "Enable SponsorBlock automatic skipping & segment markers",
                    );

                    if form_state.sponsorblock_enabled {
                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.label("Categories to skip:");
                            let available_categories = [
                                ("sponsor", "🟩 Sponsor"),
                                ("selfpromo", "🟨 Self-Promotion"),
                                ("interaction", "🟪 Interaction Reminder"),
                                ("intro", "🟦 Intro / Intermission"),
                                ("outro", "🟦 Endcards / Credits"),
                                ("preview", "🟦 Preview / Recap"),
                                ("music_offtopic", "🟧 Non-Music Section"),
                            ];
                            for (cat_id, label) in available_categories {
                                let mut is_checked = form_state
                                    .sponsorblock_categories
                                    .iter()
                                    .any(|c| c == cat_id);
                                if ui.checkbox(&mut is_checked, label).changed() {
                                    if is_checked {
                                        if !form_state
                                            .sponsorblock_categories
                                            .iter()
                                            .any(|c| c == cat_id)
                                        {
                                            form_state
                                                .sponsorblock_categories
                                                .push(cat_id.to_string());
                                        }
                                    } else {
                                        form_state
                                            .sponsorblock_categories
                                            .retain(|c| c != cat_id);
                                    }
                                }
                            }
                        });
                    }
                });
            });

            ui.add_space(12.0);
            }

            if show_section(3, "privacy local mode shorts dearrow clickbait distraction free keywords invidious proxy") {
            ui.group(|ui| {
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("🛡 Privacy, Local Mode & Feed Filters")
                                .strong()
                                .size(15.0),
                        );
                        help_badge(
                            ui,
                            "Local Privacy Mode stores subscriptions, groups, and Watch Later playlists locally and fetches feeds via RSS + yt-dlp/Invidious with zero Google API quota.",
                        );
                    });
                    ui.add_space(4.0);
                    ui.checkbox(
                        &mut form_state.local_mode,
                        "Account-Free Local Privacy Mode (0 Google OAuth / 0 API quota)",
                    );
                    ui.checkbox(
                        &mut form_state.hide_shorts,
                        "Hide YouTube Shorts (#shorts) from New Videos & Search",
                    );
                    ui.checkbox(
                        &mut form_state.dearrow_enabled,
                        "Enable DeArrow anti-clickbait titles (crowdsourced clean titles)",
                    );
                    ui.checkbox(
                        &mut form_state.distraction_free_mode,
                        "Distraction-Free Mode (hide comments & engagement counters in Video Details)",
                    );
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label("Blocked Keywords (comma-separated):");
                        ui.add(
                            egui::TextEdit::singleline(&mut form_state.blocked_keywords_input)
                                .hint_text("e.g. clickbait, spoilers, drama")
                                .desired_width(260.0),
                        );
                    });
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label("Invidious Instance URL (optional):");
                        ui.add(
                            egui::TextEdit::singleline(&mut form_state.invidious_instance)
                                .hint_text("e.g. https://inv.nadeko.net (blank = yt-dlp fallback)")
                                .desired_width(280.0),
                        );
                    });
                    if let Some(err) = field_err("invidious_instance") {
                        inline_field_error(ui, err);
                    }
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label("Invidious Failover Mirrors (comma-separated):");
                        ui.add(
                            egui::TextEdit::singleline(&mut form_state.invidious_instances_input)
                                .hint_text("e.g. https://inv.nadeko.net, https://yewtu.be")
                                .desired_width(280.0),
                        );
                    });
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label("HTTP / SOCKS5 Proxy (optional):");
                        ui.add(
                            egui::TextEdit::singleline(&mut form_state.proxy_url)
                                .hint_text("e.g. socks5://127.0.0.1:9050")
                                .desired_width(280.0),
                        );
                    });
                    if let Some(err) = field_err("proxy_url") {
                        inline_field_error(ui, err);
                    }
                });
            });
            ui.add_space(12.0);
            }

            if show_section(4, "cookies browser chrome firefox edge brave bot authentication") {
            ui.group(|ui| {
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("🍪 YouTube Cookie Authentication")
                                .strong()
                                .size(15.0),
                        );
                        help_badge(
                            ui,
                            "Passing browser cookies allows yt-dlp to download age-restricted or member-only streams and avoid 'Sign in to confirm you're not a bot' errors.",
                        );
                    });
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new(
                            "Optional: Pass cookies to yt-dlp to access member-only videos or bypass bot verification.",
                        )
                        .size(12.0)
                        .color(egui::Color32::LIGHT_GRAY),
                    );
                    ui.add_space(8.0);

                    ui.horizontal(|ui| {
                        ui.label("Browser:");
                        let browsers = ["", "chrome", "firefox", "edge", "brave"];
                        for b in browsers {
                            let label = if b.is_empty() { "None" } else { b };
                            if ui
                                .selectable_label(form_state.cookies_from_browser == b, label)
                                .clicked()
                            {
                                form_state.cookies_from_browser = b.to_string();
                            }
                        }
                    });
                    if cfg!(target_os = "windows")
                        && matches!(
                            form_state.cookies_from_browser.as_str(),
                            "chrome" | "edge" | "brave"
                        )
                    {
                        ui.add_space(4.0);
                        ui.colored_label(
                            egui::Color32::from_rgb(245, 190, 90),
                            "⚠ Windows Note: Chrome, Edge, and Brave lock or DPAPI-encrypt live cookie databases while open. Export a Netscape cookies.txt file (e.g. via 'Get cookies.txt LOCALLY') and set Cookies.txt File Path below instead.",
                        );
                    }

                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label("Cookies.txt File Path:");
                        ui.add(
                            egui::TextEdit::singleline(&mut form_state.cookies_file)
                                .hint_text("Optional Netscape cookies.txt path...")
                                .desired_width(240.0),
                        );
                        if ui
                            .button("📁 Browse...")
                            .on_hover_text("Select cookies.txt file")
                            .clicked()
                        {
                            action = Some(PendingAction::PickNativePath {
                                target: crate::types::FilePickerTarget::CookiesFile,
                            });
                        }
                    });
                });
            });

            ui.add_space(12.0);
            }

            if complexity.at_least(UiComplexity::Moderate)
                && show_section(4, "quota api budget google cloud daily limit")
            {
            ui.group(|ui| {
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("📊 YouTube Data API Quota Budget")
                                .strong()
                                .size(15.0),
                        );
                        help_badge(
                            ui,
                            "Google Cloud grants 10,000 units/day by default. List/Read calls cost 1 unit, Write actions cost 50 units, and Searches cost 100 units.",
                        );
                    });
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new(
                            "Daily quota allocated by Google Cloud Console (tracked per UTC day).",
                        )
                        .size(12.0)
                        .color(egui::Color32::LIGHT_GRAY),
                    );
                    ui.add_space(8.0);

                    let quota = state.quota_tracker.status();
                    let pct = quota.percentage_used();
                    let gauge_color = if pct > 0.9 {
                        egui::Color32::from_rgb(255, 80, 80)
                    } else if pct > 0.75 {
                        egui::Color32::from_rgb(255, 180, 50)
                    } else {
                        egui::Color32::from_rgb(80, 220, 120)
                    };

                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(format!("Consumed Today ({} UTC):", quota.date))
                                .strong(),
                        );
                        ui.label(
                            egui::RichText::new(format!(
                                "{} / {} units ({:.1}%)",
                                quota.units_used,
                                quota.daily_limit,
                                pct * 100.0
                            ))
                            .color(gauge_color)
                            .strong(),
                        );
                    });

                    ui.add_space(4.0);
                    ui.add(
                        egui::ProgressBar::new(pct)
                            .fill(gauge_color)
                            .desired_width(260.0),
                    );

                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new(format!(
                            "Breakdown: {} searches (100u each) • {} list/read queries (1u each) • {} write actions (50u each)",
                            quota.search_count, quota.read_count, quota.write_count
                        ))
                        .size(11.0)
                        .color(egui::Color32::GRAY),
                    );
                });
            });

            ui.add_space(12.0);
            }

            if show_section(5, "backup migration opml csv newpipe restore sync encrypted portable") {
            ui.group(|ui| {
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("📦 Subscriptions Backup & Migration")
                                .strong()
                                .size(15.0),
                        );
                        help_badge(
                            ui,
                            "Supports OPML XML files, Google Takeout CSVs, and NewPipe JSON exports.",
                        );
                    });
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new(
                            "Export your subscriptions to standard OPML format or import from OPML, CSV, or NewPipe JSON.",
                        )
                        .size(12.0)
                        .color(egui::Color32::LIGHT_GRAY),
                    );
                    ui.add_space(8.0);

                    ui.horizontal(|ui| {
                        if ui
                            .button(
                                egui::RichText::new("📤 Export Subscriptions to OPML")
                                    .color(egui::Color32::from_rgb(100, 200, 255))
                                    .strong(),
                            )
                            .on_hover_text(
                                "Save youtube_subscriptions.opml into your Downloads directory",
                            )
                            .clicked()
                        {
                            action = Some(PendingAction::ExportSubscriptionsOpml);
                        }
                    });

                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.label("Import File (OPML / CSV / JSON):");
                        ui.add(
                            egui::TextEdit::singleline(&mut form_state.import_file_path)
                                .hint_text("Path to subscriptions file...")
                                .desired_width(210.0),
                        );
                        if ui.button("📁 Browse...").clicked() {
                            action = Some(PendingAction::PickNativePath {
                                target: crate::types::FilePickerTarget::ImportSubscriptions,
                            });
                        }
                        let can_import = !form_state.import_file_path.trim().is_empty();
                        if ui
                            .add_enabled(
                                can_import,
                                egui::Button::new(
                                    egui::RichText::new("📥 Import")
                                        .color(egui::Color32::from_rgb(100, 255, 150))
                                        .strong(),
                                ),
                            )
                            .on_hover_text("Import channels from file into your Subscriptions list")
                            .on_disabled_hover_text("Enter a file path to import first")
                            .clicked()
                        {
                            let trimmed = form_state.import_file_path.trim();
                            action = Some(PendingAction::ImportSubscriptionsFile {
                                path: std::path::PathBuf::from(trimmed),
                            });
                        }
                    });

                    ui.add_space(10.0);
                    ui.separator();
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new(
                            "Full Portable Workspace Backup (Config, Local Profile, Queue, Bookmarks, Watched State — secrets redacted)",
                        )
                        .size(12.0)
                        .color(egui::Color32::LIGHT_GRAY),
                    );
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui
                            .button("📦 Export Workspace Backup (.json)")
                            .on_hover_text(
                                "Save youtube_workspace_backup.json into your Downloads directory",
                            )
                            .clicked()
                        {
                            action = Some(PendingAction::ExportWorkspaceBackup {
                                path: state.downloads_dir.join("youtube_workspace_backup.json"),
                            });
                        }
                    });
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label("Restore Backup JSON:");
                        ui.add(
                            egui::TextEdit::singleline(&mut form_state.backup_file_path)
                                .hint_text("Path to youtube_workspace_backup.json...")
                                .desired_width(210.0),
                        );
                        if ui.button("📁 Browse...").clicked() {
                            action = Some(PendingAction::PickNativePath {
                                target: crate::types::FilePickerTarget::RestoreBackup,
                            });
                        }
                        let can_restore = !form_state.backup_file_path.trim().is_empty();
                        if ui
                            .add_enabled(can_restore, egui::Button::new("♻ Restore"))
                            .clicked()
                        {
                            action = Some(PendingAction::RestoreWorkspaceBackup {
                                path: std::path::PathBuf::from(form_state.backup_file_path.trim()),
                            });
                        }
                        if ui
                            .add_enabled(can_restore, egui::Button::new("🔄 Merge Sync"))
                            .on_hover_text(
                                "Conflict-free CRDT merge of watched videos, timestamps, bookmarks & playlists from another device",
                            )
                            .clicked()
                        {
                            let pw_id = ui.make_persistent_id("sync_passphrase_temp");
                            let pw = ui.data_mut(|d| d.get_temp::<String>(pw_id)).unwrap_or_default();
                            action = Some(PendingAction::MergeWorkspaceSyncFile {
                                path: std::path::PathBuf::from(form_state.backup_file_path.trim()),
                                passphrase: (!pw.trim().is_empty()).then_some(pw),
                            });
                        }
                    });

                    ui.add_space(6.0);
                    let pw_id = ui.make_persistent_id("sync_passphrase_temp");
                    let mut sync_pw = ui
                        .data_mut(|d| d.get_temp::<String>(pw_id))
                        .unwrap_or_default();
                    ui.horizontal_wrapped(|ui| {
                        ui.label("🔒 E2EE Sync Passphrase:");
                        ui.add(
                            egui::TextEdit::singleline(&mut sync_pw)
                                .password(true)
                                .hint_text("Passphrase for encrypted Dropbox/Syncthing sync...")
                                .desired_width(220.0),
                        );
                        let has_pw = !sync_pw.trim().is_empty();
                        if ui
                            .add_enabled(
                                has_pw,
                                egui::Button::new("🔐 Export Encrypted Sync (.enc.json)"),
                            )
                            .on_hover_text(
                                "Save authenticated encrypted workspace snapshot to youtube_workspace.enc.json",
                            )
                            .clicked()
                        {
                            action = Some(PendingAction::ExportEncryptedWorkspaceBackup {
                                path: state.downloads_dir.join("youtube_workspace.enc.json"),
                                passphrase: sync_pw.trim().to_string(),
                            });
                        }
                        if youtube_client_lib::is_portable_mode() {
                            ui.colored_label(
                                egui::Color32::from_rgb(130, 235, 160),
                                "🎒 Portable Mode Active",
                            );
                        }
                    });
                    ui.data_mut(|d| d.insert_temp(pw_id, sync_pw));
                });
            });

            ui.add_space(12.0);
            }

            if show_section(4, "account sign out oauth google") || show_section(5, "account sign out yt-dlp portable test stream auth log diagnostic") {
            ui.group(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        egui::RichText::new("🔐 Account & Diagnostic Storage")
                            .strong()
                            .size(15.0),
                    );
                    ui.add_space(6.0);

                    ui.horizontal(|ui| {
                        if confirm_signout {
                            ui.label(
                                egui::RichText::new("Disconnect Google account?")
                                    .color(egui::Color32::from_rgb(255, 180, 100)),
                            );
                            if ui
                                .button(
                                    egui::RichText::new("✔ Yes, Sign Out")
                                        .color(egui::Color32::from_rgb(255, 100, 100))
                                        .strong(),
                                )
                                .clicked()
                            {
                                confirm_signout = false;
                                action = Some(PendingAction::SignOut);
                            }
                            if ui.button("Cancel").clicked() {
                                confirm_signout = false;
                            }
                        } else if ui
                            .button(
                                egui::RichText::new("🚪 Sign Out & Disconnect Account")
                                    .color(egui::Color32::from_rgb(255, 120, 120)),
                            )
                            .on_hover_text("Remove cached OAuth token and return to Sign-In screen")
                            .clicked()
                        {
                            confirm_signout = true;
                        }

                        if ui
                            .button("🔄 Update yt-dlp")
                            .on_hover_text("Run `yt-dlp -U` in the background to update yt-dlp")
                            .clicked()
                        {
                            action = Some(PendingAction::UpdateYtDlp);
                        }

                        if ui
                            .button(
                                egui::RichText::new("⬇ Install Portable yt-dlp")
                                    .color(egui::Color32::from_rgb(130, 235, 165))
                                    .strong(),
                            )
                            .on_hover_text(
                                "Download standalone portable yt-dlp directly into <app_data>/bin (zero system PATH setup required)",
                            )
                            .clicked()
                        {
                            action = Some(PendingAction::InstallPortableYtDlp);
                        }

                        if ui
                            .button("🩺 Test Stream Auth")
                            .on_hover_text(
                                "Verify YouTube stream extraction & cookie configuration using yt-dlp --simulate",
                            )
                            .clicked()
                        {
                            action = Some(PendingAction::TestStreamAuth);
                        }

                        if ui
                            .button("📄 Open Log File")
                            .on_hover_text("Open the diagnostic client log file in your default text editor")
                            .clicked()
                        {
                            action = Some(PendingAction::OpenFile {
                                path: state.log_file.clone(),
                            });
                        }

                        if ui
                            .button("📂 Open Log Folder")
                            .on_hover_text("Open folder containing diagnostic logs and state files")
                            .clicked()
                        {
                            action = Some(PendingAction::OpenFolder {
                                path: state.log_file.clone(),
                            });
                        }
                    });

                    ui.add_space(6.0);
                    if youtube_client_lib::detect_firefox_available()
                        && form_state.cookies_from_browser != "firefox"
                    {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(
                                    "💡 Firefox detected on this system (recommended for DPAPI-free YouTube cookies):",
                                )
                                .size(11.5)
                                .color(egui::Color32::from_rgb(140, 210, 255)),
                            );
                            if ui.small_button("Use Firefox Cookies").clicked() {
                                form_state.cookies_from_browser = "firefox".to_string();
                            }
                        });
                    }
                    if let Some(ref auth_res) = state.pro.stream_auth_status {
                        match auth_res {
                            Ok(ok_msg) => {
                                ui.colored_label(
                                    egui::Color32::from_rgb(110, 235, 145),
                                    format!("✔ {ok_msg}"),
                                );
                            }
                            Err(err_msg) => {
                                ui.colored_label(
                                    egui::Color32::from_rgb(255, 120, 120),
                                    format!("⚠ {err_msg}"),
                                );
                            }
                        }
                    }

                    ui.collapsing("Diagnostic File Paths", |ui| {
                        let token_path = youtube_client_lib::resolve_token_cache_path();
                        ui.label(
                            egui::RichText::new(format!("Token Cache: {}", token_path.display()))
                                .monospace()
                                .size(11.0),
                        );
                        ui.label(
                            egui::RichText::new(format!(
                                "Client Log File: {}",
                                state.log_file.display()
                            ))
                            .monospace()
                            .size(11.0),
                        );
                        ui.label(
                            egui::RichText::new(format!(
                                "Cleared Videos State: {}",
                                state.cleared_videos_path.display()
                            ))
                            .monospace()
                            .size(11.0),
                        );
                        ui.label(
                            egui::RichText::new(format!(
                                "Quota Tracking State: {}",
                                state.quota_path.display()
                            ))
                            .monospace()
                            .size(11.0),
                        );
                    });
                });
            });
            ui.add_space(12.0);
            }

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        is_valid && is_dirty,
                        egui::Button::new(
                            egui::RichText::new("💾 Save Settings")
                                .size(14.5)
                                .strong(),
                        ),
                    )
                    .on_hover_text("Save configuration changes to disk (Ctrl+S)")
                    .clicked()
                {
                    action = Some(form_state.to_save_action());
                }
            });
            ui.add_space(12.0);
        });

    ui.data_mut(|d| {
        d.insert_temp(confirm_signout_id, confirm_signout);
        d.insert_temp(confirm_reset_id, confirm_reset);
    });

    action
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::lock_state;

    #[test]
    fn test_settings_tab_complexity_gating_and_set_ui_complexity_action() {
        assert_eq!(settings_tab_min_complexity(0), UiComplexity::Basic);
        assert_eq!(settings_tab_min_complexity(1), UiComplexity::Basic);
        assert_eq!(settings_tab_min_complexity(2), UiComplexity::Moderate);
        assert_eq!(settings_tab_min_complexity(3), UiComplexity::Moderate);
        assert_eq!(settings_tab_min_complexity(4), UiComplexity::Basic);
        assert_eq!(settings_tab_min_complexity(5), UiComplexity::Expert);

        let state = AppState::new_test(std::env::temp_dir().join("youtube_gui_complexity_test"));
        {
            let mut s = lock_state(&state);
            s.pro.show_sidebar = true;
            s.show_queue_drawer = true;
        }
        let ctx = egui::Context::default();

        assert!(crate::handlers::settings::handle_settings_action(
            &PendingAction::SetUiComplexity(UiComplexity::Basic),
            &state,
        ));
        {
            let s = lock_state(&state);
            assert_eq!(s.ui_complexity, UiComplexity::Basic);
            assert!(!s.pro.show_sidebar);
            assert!(!s.show_queue_drawer);
            assert_eq!(
                s.services.config_store.load().ui_complexity.as_deref(),
                Some("basic")
            );
        }

        // Switching to Basic while on Expert tab (5) should snap active_tab back to General (0)
        let mut form = SettingsFormState {
            active_tab: 5,
            ..Default::default()
        };
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let s = lock_state(&state);
                let _ = render_settings_view(ui, &mut form, &s);
            });
        });
        assert_eq!(form.active_tab, 0);
    }
}
