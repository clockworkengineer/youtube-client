#![windows_subsystem = "windows"]
#![allow(
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::large_enum_variant
)]
//! # YouTube GUI Application Entry Point
//!
//! Initializes the eframe window, manages application lifecycle state, audio worker spawning,
//! keyboard accelerators, and event dispatching.

mod actions;
mod handlers;
mod player;
mod types;
mod views;

use actions::*;
use handlers::dispatch_pending_action;
use types::*;
use views::*;

use eframe::egui;
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use youtube_client_lib::utils::{
    load_playback_positions_from_file, load_string_set_from_file, scan_downloads_dir,
};

struct YoutubeGuiApp {
    state: Arc<Mutex<AppState>>,
    http_client: reqwest::Client,
    client_id_input: String,
    client_secret_input: String,
    search_input: String,
    comment_input: String,
    playlist_title_input: String,
    playlist_desc_input: String,
    subscription_filter: String,
    settings_form: SettingsFormState,
    library_state: LibraryViewState,
    history_state: HistoryViewState,
    search_filter_state: SearchFilterState,
    volume: f32,
    muted: bool,
    audio_tx: std::sync::mpsc::Sender<PlayerCommand>,
    window_pos: Option<[f32; 2]>,
    window_size: Option<[f32; 2]>,
    window_maximized: Option<bool>,
    window_dirty: bool,
    last_window_change: Option<std::time::Instant>,
    applied_theme: String,
    command_palette_open: bool,
    command_palette_query: String,
}

fn apply_theme(ctx: &egui::Context, theme: &str) {
    let mut visuals = match theme {
        "light" => egui::Visuals::light(),
        "oled" => {
            let mut v = egui::Visuals::dark();
            v.panel_fill = egui::Color32::BLACK;
            v.window_fill = egui::Color32::from_rgb(8, 8, 10);
            v.widgets.noninteractive.bg_fill = egui::Color32::from_rgb(10, 10, 12);
            v.widgets.inactive.bg_fill = egui::Color32::from_rgb(20, 20, 24);
            v.widgets.hovered.bg_fill = egui::Color32::from_rgb(32, 34, 40);
            v
        }
        "catppuccin" => {
            let mut v = egui::Visuals::dark();
            v.panel_fill = egui::Color32::from_rgb(30, 30, 46); // Mocha Base
            v.window_fill = egui::Color32::from_rgb(24, 24, 37); // Mocha Mantle
            v.widgets.noninteractive.bg_fill = egui::Color32::from_rgb(30, 30, 46);
            v.widgets.inactive.bg_fill = egui::Color32::from_rgb(49, 50, 68); // Surface0
            v.widgets.hovered.bg_fill = egui::Color32::from_rgb(69, 71, 90); // Surface1
            v.selection.bg_fill = egui::Color32::from_rgb(137, 180, 250); // Blue
            v
        }
        _ => {
            let mut v = egui::Visuals::dark();
            v.widgets.noninteractive.bg_fill = egui::Color32::from_rgb(26, 27, 30);
            v.widgets.inactive.bg_fill = egui::Color32::from_rgb(33, 37, 43);
            v.widgets.hovered.bg_fill = egui::Color32::from_rgb(41, 46, 54);
            v
        }
    };
    visuals.window_rounding = egui::Rounding::same(8.0);
    ctx.set_visuals(visuals);
}

impl YoutubeGuiApp {
    fn save_window_state(&mut self) {
        {
            let s_lock = lock_state(&self.state);
            s_lock.save_playback_positions();
        }

        if !self.window_dirty {
            return;
        }
        let mut config = youtube_client_lib::load_config();
        config.window_pos = self.window_pos;
        config.window_size = self.window_size;
        config.window_maximized = self.window_maximized;
        config.volume = Some(self.volume);
        if youtube_client_lib::save_config(&config).is_ok() {
            self.window_dirty = false;
        }
    }

    fn new(cc: &eframe::CreationContext<'_>, log_file: PathBuf) -> Self {
        let config = youtube_client_lib::load_config();
        let initial_theme = config.theme.clone().unwrap_or_else(|| "dark".to_string());
        apply_theme(&cc.egui_ctx, &initial_theme);
        let dep_health = youtube_client_lib::utils::check_dependency_health();

        let client_id_input = config.client_id.unwrap_or_default();
        let client_secret_input = config.client_secret.unwrap_or_default();
        let downloads_dir = PathBuf::from(
            config
                .downloads_dir
                .unwrap_or_else(|| "downloads".to_string()),
        );

        youtube_client_lib::utils::append_to_log(&log_file, "INFO", "youtube-gui started");

        // Scan downloads directory for pre-existing media files
        let downloads = HashMap::new();
        let cleared_videos_path = youtube_client_lib::resolve_app_data_path("cleared_videos.json");
        let cleared_video_ids = load_string_set_from_file(&cleared_videos_path);
        let playback_positions_path =
            youtube_client_lib::resolve_app_data_path("playback_positions.json");
        let playback_positions = load_playback_positions_from_file(&playback_positions_path);
        let quota_path = youtube_client_lib::resolve_app_data_path("api_quota.json");
        let quota_tracker = Arc::new(youtube_client_lib::QuotaTracker::load_from_file_or_new(
            &quota_path,
        ));

        let state = Arc::new(Mutex::new(AppState {
            subscriptions: None,
            new_videos: None,
            cleared_video_ids,
            thumbnails: HashMap::new(),
            thumbnail_lru: VecDeque::new(),
            current_view: View::Subscriptions,
            view_history: Vec::new(),
            logging_in: false,
            login_error: None,
            downloads,
            download_cancel_tokens: HashMap::new(),
            download_semaphore: Arc::new(tokio::sync::Semaphore::new(2)),
            library_items: Vec::new(),
            player_state: PlayerState::default(),
            playlists: None,
            playlist_action_status: None,
            downloads_dir: downloads_dir.clone(),
            log_file: log_file.clone(),
            cleared_videos_path,
            playback_positions_path,
            playback_positions,
            quota_tracker,
            quota_path,
            mock_backend: None,
            cached_backend: None,
            toast: None,
            sponsor_segments: HashMap::new(),
            dearrow_titles: HashMap::new(),
            recent_searches: VecDeque::new(),
            last_dismissed_video: None,
            audio_cancel_token: None,
            queue: youtube_client_lib::PlaybackQueue::new(),
            show_queue_drawer: false,
            pending_auto_action: None,
            active_theme: initial_theme.clone(),
            dep_health,
        }));

        let http_client = youtube_client_lib::utils::default_http_client();

        // Spawn Rodio background audio thread and channel listener
        let (audio_tx, audio_rx) = std::sync::mpsc::channel::<PlayerCommand>();
        player::spawn_audio_worker(state.clone(), audio_rx, cc.egui_ctx.clone());

        // Trigger background initial fetch of user's subscriptions
        spawn_fetch_subscriptions(state.clone(), cc.egui_ctx.clone());

        // Background scan of downloads directory to keep startup latency sub-16ms
        let bg_state = state.clone();
        let bg_ctx = cc.egui_ctx.clone();
        let bg_downloads_dir = downloads_dir.clone();
        tokio::spawn(async move {
            if bg_downloads_dir.exists() {
                let mut scanned = HashMap::new();
                scan_downloads_dir(&bg_downloads_dir, &mut scanned);
                let items = youtube_client_lib::utils::scan_downloaded_items(&bg_downloads_dir);
                let mut s = lock_state(&bg_state);
                s.downloads.extend(scanned);
                s.library_items = items;
                bg_ctx.request_repaint();
            }
        });

        Self {
            state,
            http_client,
            client_id_input,
            client_secret_input,
            search_input: String::new(),
            comment_input: String::new(),
            playlist_title_input: String::new(),
            playlist_desc_input: String::new(),
            subscription_filter: String::new(),
            settings_form: SettingsFormState::default(),
            library_state: LibraryViewState::default(),
            history_state: HistoryViewState::default(),
            search_filter_state: SearchFilterState::default(),
            volume: config.volume.unwrap_or(1.0),
            muted: false,
            audio_tx,
            window_pos: config.window_pos,
            window_size: config.window_size,
            window_maximized: config.window_maximized,
            window_dirty: false,
            last_window_change: None,
            applied_theme: initial_theme,
            command_palette_open: false,
            command_palette_query: String::new(),
        }
    }

    fn refresh_action_for_view(&self, current_view: &View) -> PendingAction {
        match current_view {
            View::Subscriptions => PendingAction::RetrySubscriptions,
            View::NewVideos => PendingAction::LoadNewVideos,
            View::ChannelVideos {
                channel_id,
                channel_title,
                channel_description,
                ..
            } => PendingAction::RetryVideos {
                id: channel_id.clone(),
                title: channel_title.clone(),
                description: channel_description.clone(),
            },
            View::SearchResults { query, .. } => PendingAction::RetrySearch {
                query: query.clone(),
                filter: Some(self.search_filter_state.to_search_filter()),
            },
            View::Playlists { .. } => PendingAction::RetryPlaylists,
            View::PlaylistVideos {
                playlist_id,
                playlist_title,
                ..
            } => PendingAction::RetryPlaylistVideos {
                id: playlist_id.clone(),
                title: playlist_title.clone(),
            },
            View::VideoDetails { video, .. } => PendingAction::RetryVideoDetails {
                video: video.clone(),
            },
            View::Library => PendingAction::RefreshLibrary,
            _ => PendingAction::None,
        }
    }
}

impl Drop for YoutubeGuiApp {
    fn drop(&mut self) {
        self.save_window_state();
    }
}

impl eframe::App for YoutubeGuiApp {
    fn save(&mut self, _storage: &mut dyn eframe::Storage) {
        self.save_window_state();
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Track window position, size, and maximized status for session restoration
        let (vp_pos, vp_size, vp_maximized, vp_minimized, close_requested) = ctx.input(|i| {
            let vp = i.viewport();
            (
                vp.outer_rect.map(|r| [r.min.x, r.min.y]),
                vp.inner_rect
                    .map(|r| [r.width(), r.height()])
                    .or_else(|| vp.outer_rect.map(|r| [r.width(), r.height()])),
                vp.maximized.unwrap_or(false),
                vp.minimized.unwrap_or(false),
                vp.close_requested(),
            )
        });

        if !vp_minimized {
            if vp_maximized {
                if self.window_maximized != Some(true) {
                    self.window_maximized = Some(true);
                    self.window_dirty = true;
                    self.last_window_change = Some(std::time::Instant::now());
                }
            } else {
                if self.window_maximized != Some(false) {
                    self.window_maximized = Some(false);
                    self.window_dirty = true;
                    self.last_window_change = Some(std::time::Instant::now());
                }
                if let Some(pos) = vp_pos {
                    if pos[0] > -10000.0
                        && pos[1] > -10000.0
                        && pos[0] < 50000.0
                        && pos[1] < 50000.0
                    {
                        if self.window_pos != Some(pos) {
                            self.window_pos = Some(pos);
                            self.window_dirty = true;
                            self.last_window_change = Some(std::time::Instant::now());
                        }
                    }
                }
                if let Some(size) = vp_size {
                    if size[0] >= 400.0 && size[1] >= 400.0 {
                        if self.window_size != Some(size) {
                            self.window_size = Some(size);
                            self.window_dirty = true;
                            self.last_window_change = Some(std::time::Instant::now());
                        }
                    }
                }
            }
        }

        // Periodically debounce save 2 seconds after window moves or resizes settle
        if self.window_dirty
            && self
                .last_window_change
                .is_some_and(|t| t.elapsed() > std::time::Duration::from_secs(2))
        {
            self.save_window_state();
        }

        if close_requested && self.window_dirty {
            self.save_window_state();
        }

        // Apply live theme changes immediately
        let desired_theme = lock_state(&self.state).active_theme.clone();
        if desired_theme != self.applied_theme {
            apply_theme(ctx, &desired_theme);
            self.applied_theme = desired_theme;
        }

        // Drain any background auto-triggered action (e.g. auto-advance queue on track/MPV finish)
        let auto_action = {
            let mut s = lock_state(&self.state);
            s.pending_auto_action.take()
        };
        if let Some(auto_act) = auto_action {
            dispatch_pending_action(auto_act, &self.state, &self.audio_tx, ctx);
        }

        let (
            current_view,
            has_history,
            is_login,
            player_title,
            player_playing,
            player_buffering,
            player_pos,
            player_dur,
            player_speed,
            is_external_mpv,
            queue_len,
            has_prev_queue,
            repeat_mode,
            show_queue_drawer,
        ) = {
            let s = lock_state(&self.state);
            (
                s.current_view.clone(),
                !s.view_history.is_empty(),
                matches!(s.current_view, View::Login),
                s.player_state.current_title.clone(),
                s.player_state.playing,
                s.player_state.buffering,
                s.player_state.position_secs,
                s.player_state.duration_secs,
                s.player_state.playback_speed,
                s.player_state.is_external_mpv,
                s.queue.len(),
                s.queue.has_previous(),
                s.queue.repeat_mode(),
                s.show_queue_drawer,
            )
        };
        let mut action = PendingAction::None;
        let top_search_id = egui::Id::new("global_top_search_input");
        let mut focus_top_search = false;

        // Global keyboard shortcuts & accelerators (Heuristic 7: Flexibility & Efficiency of Use)
        if !is_login {
            let wants_kb = ctx.wants_keyboard_input();
            ctx.input(|i| {
                // Ctrl+S saves settings when in Settings view (even if a text input has focus)
                if matches!(current_view, View::Settings)
                    && i.modifiers.command
                    && i.key_pressed(egui::Key::S)
                {
                    let player = if self.settings_form.player_path.trim().is_empty() {
                        None
                    } else {
                        Some(self.settings_form.player_path.trim().to_string())
                    };
                    let dir = if self.settings_form.downloads_dir.trim().is_empty() {
                        None
                    } else {
                        Some(self.settings_form.downloads_dir.trim().to_string())
                    };
                    let cookies = if self.settings_form.cookies_from_browser.trim().is_empty() {
                        None
                    } else {
                        Some(self.settings_form.cookies_from_browser.trim().to_string())
                    };
                    let res = if self.settings_form.preferred_resolution.trim().is_empty() {
                        None
                    } else {
                        Some(self.settings_form.preferred_resolution.trim().to_string())
                    };
                    let bitrate = if self.settings_form.preferred_audio_bitrate.trim().is_empty() {
                        None
                    } else {
                        Some(
                            self.settings_form
                                .preferred_audio_bitrate
                                .trim()
                                .to_string(),
                        )
                    };
                    let invidious = if self.settings_form.invidious_instance.trim().is_empty() {
                        None
                    } else {
                        Some(self.settings_form.invidious_instance.trim().to_string())
                    };
                    let blocked_keywords: Vec<String> = self
                        .settings_form
                        .blocked_keywords_input
                        .split(',')
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect();
                    let proxy_url = if self.settings_form.proxy_url.trim().is_empty() {
                        None
                    } else {
                        Some(self.settings_form.proxy_url.trim().to_string())
                    };
                    action = PendingAction::SaveSettings {
                        player_path: player,
                        downloads_dir: dir,
                        cookies_from_browser: cookies,
                        preferred_resolution: res,
                        preferred_audio_bitrate: bitrate,
                        sponsorblock_enabled: self.settings_form.sponsorblock_enabled,
                        sponsorblock_categories: self.settings_form.sponsorblock_categories.clone(),
                        local_mode: self.settings_form.local_mode,
                        invidious_instance: invidious,
                        hide_shorts: self.settings_form.hide_shorts,
                        dearrow_enabled: self.settings_form.dearrow_enabled,
                        distraction_free_mode: self.settings_form.distraction_free_mode,
                        blocked_keywords,
                        embed_subtitles: self.settings_form.embed_subtitles,
                        embed_metadata: self.settings_form.embed_metadata,
                        sponsorblock_remove_downloads: self
                            .settings_form
                            .sponsorblock_remove_downloads,
                        proxy_url,
                        theme: self.settings_form.theme.clone(),
                    };
                }

                // Ctrl+K toggles the quick Command Palette
                if i.modifiers.command && i.key_pressed(egui::Key::K) {
                    self.command_palette_open = !self.command_palette_open;
                    if self.command_palette_open {
                        self.command_palette_query.clear();
                    }
                }

                // Ctrl+F focuses top search bar
                if i.modifiers.command && i.key_pressed(egui::Key::F) {
                    focus_top_search = true;
                }

                // F5 or Ctrl+R refreshes current view
                if i.key_pressed(egui::Key::F5)
                    || (i.modifiers.command && i.key_pressed(egui::Key::R))
                {
                    let ref_act = self.refresh_action_for_view(&current_view);
                    if !matches!(ref_act, PendingAction::None) {
                        action = ref_act;
                    }
                }

                // Alt+Left or Escape (when not typing in a text field) navigates Back
                if (i.modifiers.alt && i.key_pressed(egui::Key::ArrowLeft))
                    || (!wants_kb && i.key_pressed(egui::Key::Escape))
                {
                    if has_history
                        || matches!(
                            current_view,
                            View::ChannelVideos { .. }
                                | View::PlaylistVideos { .. }
                                | View::VideoDetails { .. }
                        )
                    {
                        action = PendingAction::GoBack;
                    }
                }

                if !wants_kb {
                    // Slash (/) focuses search bar
                    if i.key_pressed(egui::Key::Slash) {
                        focus_top_search = true;
                    }

                    // Space toggles pause/resume when media is loaded
                    if i.key_pressed(egui::Key::Space) && !player_title.is_empty() {
                        if is_external_mpv {
                            action = PendingAction::MpvTogglePause;
                        } else if player_playing {
                            let _ = self.audio_tx.send(PlayerCommand::Pause);
                        } else {
                            let _ = self.audio_tx.send(PlayerCommand::Resume);
                        }
                    }

                    // Alt+1..7 switches top navigation tabs
                    if i.modifiers.alt {
                        if i.key_pressed(egui::Key::Num1) {
                            action = PendingAction::GoToSubscriptions;
                        } else if i.key_pressed(egui::Key::Num2) {
                            action = PendingAction::GoToNewVideos;
                        } else if i.key_pressed(egui::Key::Num3) {
                            action = PendingAction::LoadPlaylists;
                        } else if i.key_pressed(egui::Key::Num4) {
                            action = PendingAction::GoToLibrary;
                        } else if i.key_pressed(egui::Key::Num5) {
                            action = PendingAction::GoToHistory;
                        } else if i.key_pressed(egui::Key::Num6) {
                            action = PendingAction::GoToSettings;
                        } else if i.key_pressed(egui::Key::Num7) {
                            action = PendingAction::GoToAbout;
                        }
                    }
                }
            });
        }

        if !is_login && (!player_title.is_empty() || queue_len > 0) {
            if player_playing || player_buffering {
                ctx.request_repaint_after(std::time::Duration::from_millis(250));
            }

            if show_queue_drawer {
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
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui.small_button("✖").on_hover_text("Close Queue").clicked()
                                    {
                                        action = PendingAction::ToggleQueueDrawer;
                                    }
                                    if queue_len > 0
                                        && ui
                                            .small_button("🗑 Clear")
                                            .on_hover_text("Clear upcoming queue")
                                            .clicked()
                                    {
                                        action = PendingAction::ClearQueue;
                                    }
                                },
                            );
                        });
                        ui.separator();
                        let queue_items: Vec<youtube_client_lib::QueueItem> = {
                            let s = lock_state(&self.state);
                            s.queue.items().iter().cloned().collect()
                        };
                        if queue_items.is_empty() {
                            ui.vertical_centered(|ui| {
                                ui.add_space(30.0);
                                ui.label(
                                    egui::RichText::new("Queue is empty.")
                                        .color(egui::Color32::GRAY),
                                );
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
                                                ui.label(
                                                    egui::RichText::new(&item.title)
                                                        .strong()
                                                        .small(),
                                                );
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
                                                action = PendingAction::MoveQueueItem {
                                                    index: idx,
                                                    up: true,
                                                };
                                            }
                                            if idx + 1 < queue_items.len()
                                                && ui.small_button("⬇").clicked()
                                            {
                                                action = PendingAction::MoveQueueItem {
                                                    index: idx,
                                                    up: false,
                                                };
                                            }
                                            if ui
                                                .small_button("✖ Remove")
                                                .on_hover_text("Remove from queue")
                                                .clicked()
                                            {
                                                action =
                                                    PendingAction::RemoveFromQueue { index: idx };
                                            }
                                        });
                                    });
                                    ui.add_space(3.0);
                                }
                            });
                        }
                    });
            }

            egui::TopBottomPanel::bottom("audio_player").show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if player_buffering {
                        ui.spinner();
                        ui.label(egui::RichText::new("⏳ Audio:").strong());
                    } else if is_external_mpv {
                        ui.label(
                            egui::RichText::new("🎬 MPV:")
                                .strong()
                                .color(egui::Color32::from_rgb(130, 200, 255)),
                        );
                    } else if !player_title.is_empty() {
                        ui.label(egui::RichText::new("🎵 Audio:").strong());
                    } else {
                        ui.label(egui::RichText::new("📋 Queue Ready:").strong());
                    }
                    if !player_title.is_empty() {
                        ui.label(&player_title);
                    }

                    ui.add_space(10.0);

                    if ui
                        .add_enabled(has_prev_queue, egui::Button::new("⏮"))
                        .on_hover_text("Previous item in queue history")
                        .clicked()
                    {
                        action = PendingAction::PlayPrevInQueue;
                    }

                    if ui
                        .add_enabled(
                            !player_buffering && !player_title.is_empty(),
                            egui::Button::new("⏪ 10s"),
                        )
                        .on_hover_text("Rewind 10 seconds")
                        .clicked()
                    {
                        if is_external_mpv {
                            action = PendingAction::MpvSeekRelative { secs: -10.0 };
                        } else {
                            let _ = self.audio_tx.send(PlayerCommand::Skip(-10));
                        }
                    }

                    if player_playing {
                        if ui
                            .button("⏸ Pause")
                            .on_hover_text("Pause playback (Space)")
                            .clicked()
                        {
                            if is_external_mpv {
                                action = PendingAction::MpvTogglePause;
                            } else {
                                let _ = self.audio_tx.send(PlayerCommand::Pause);
                            }
                        }
                    } else if ui
                        .add_enabled(
                            !player_buffering && !player_title.is_empty(),
                            egui::Button::new("▶ Resume"),
                        )
                        .on_hover_text("Resume playback (Space)")
                        .clicked()
                    {
                        if is_external_mpv {
                            action = PendingAction::MpvTogglePause;
                        } else {
                            let _ = self.audio_tx.send(PlayerCommand::Resume);
                        }
                    }

                    if ui
                        .add_enabled(
                            !player_buffering && !player_title.is_empty(),
                            egui::Button::new("⏩ 10s"),
                        )
                        .on_hover_text("Fast-forward 10 seconds")
                        .clicked()
                    {
                        if is_external_mpv {
                            action = PendingAction::MpvSeekRelative { secs: 10.0 };
                        } else {
                            let _ = self.audio_tx.send(PlayerCommand::Skip(10));
                        }
                    }

                    if ui
                        .add_enabled(
                            queue_len > 0 || repeat_mode != youtube_client_lib::RepeatMode::Off,
                            egui::Button::new("⏭"),
                        )
                        .on_hover_text("Play next item in queue")
                        .clicked()
                    {
                        action = PendingAction::PlayNextInQueue;
                    }

                    if !player_title.is_empty()
                        && ui
                            .button("⏹ Stop")
                            .on_hover_text("Stop playback or close MPV")
                            .clicked()
                    {
                        if is_external_mpv {
                            action = PendingAction::MpvQuit;
                        } else {
                            let _ = self.audio_tx.send(PlayerCommand::Stop);
                        }
                    }

                    ui.add_space(8.0);

                    // Speed selector (0.5x .. 2.0x)
                    egui::ComboBox::from_id_source("playback_speed_cb")
                        .selected_text(format!("{player_speed:.2}x"))
                        .width(64.0)
                        .show_ui(ui, |ui| {
                            for spd in [0.5_f32, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0] {
                                if ui
                                    .selectable_label(
                                        (player_speed - spd).abs() < 0.01,
                                        format!("{spd:.2}x"),
                                    )
                                    .clicked()
                                {
                                    action = PendingAction::SetPlaybackSpeed { speed: spd };
                                }
                            }
                        });

                    if ui
                        .button(repeat_mode.label())
                        .on_hover_text("Cycle queue repeat mode (Off / All / One)")
                        .clicked()
                    {
                        action = PendingAction::CycleRepeatMode;
                    }

                    if ui
                        .selectable_label(show_queue_drawer, format!("📋 Queue ({queue_len})"))
                        .on_hover_text("Toggle Up Next queue panel")
                        .clicked()
                    {
                        action = PendingAction::ToggleQueueDrawer;
                    }

                    if !player_title.is_empty() {
                        ui.add_space(10.0);

                        // Scrubber and time
                        let format_time = |secs: f32| -> String {
                            let total = secs.max(0.0) as u32;
                            let m = total / 60;
                            let s = total % 60;
                            format!("{m:02}:{s:02}")
                        };

                        let time_label = if player_dur > 0.0 {
                            format!("{} / {}", format_time(player_pos), format_time(player_dur))
                        } else {
                            format_time(player_pos)
                        };
                        ui.label(egui::RichText::new(time_label).monospace());

                        if player_dur > 0.0 {
                            let mut seek_pos = player_pos.clamp(0.0, player_dur);
                            let slider = ui.add(
                                egui::Slider::new(&mut seek_pos, 0.0..=player_dur)
                                    .show_value(false),
                            );
                            if slider.drag_released() || (slider.changed() && !slider.dragged()) {
                                if is_external_mpv {
                                    action = PendingAction::MpvSeekAbsolute {
                                        secs: seek_pos as f64,
                                    };
                                } else {
                                    let _ = self.audio_tx.send(PlayerCommand::Seek(
                                        std::time::Duration::from_secs_f32(seek_pos),
                                    ));
                                }
                            }
                        }

                        ui.add_space(10.0);
                        ui.label("🔊");
                        let mut vol = self.volume;
                        if ui
                            .add(egui::Slider::new(&mut vol, 0.0..=1.0).show_value(false))
                            .on_hover_text(format!("Volume: {:.0}%", vol * 100.0))
                            .changed()
                        {
                            self.volume = vol;
                            self.muted = false;
                            if is_external_mpv {
                                action = PendingAction::MpvSetVolume { volume: vol };
                            } else {
                                let _ = self.audio_tx.send(PlayerCommand::SetVolume(vol));
                            }
                        }
                        let mute_text = if self.muted {
                            "🔇 Unmute"
                        } else {
                            "🔈 Mute"
                        };
                        if ui.button(mute_text).clicked() {
                            self.muted = !self.muted;
                            let target_vol = if self.muted { 0.0 } else { self.volume };
                            if is_external_mpv {
                                action = PendingAction::MpvSetVolume { volume: target_vol };
                            } else {
                                let _ = self.audio_tx.send(PlayerCommand::SetVolume(target_vol));
                            }
                        }
                    }
                });
            });
        }

        egui::CentralPanel::default().show(ctx, |ui| {
            if !matches!(current_view, View::Login) {
                ui.horizontal(|ui| {
                    ui.label("🔍 Search YouTube:");
                    let response = ui.add(
                        egui::TextEdit::singleline(&mut self.search_input)
                            .id(top_search_id)
                            .hint_text("Search videos or channels (Ctrl+F / /)...")
                            .desired_width(260.0),
                    );
                    if focus_top_search {
                        response.request_focus();
                    }
                    if response.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        response.surrender_focus();
                    }
                    if !self.search_input.is_empty()
                        && ui.button("✖").on_hover_text("Clear search box").clicked()
                    {
                        self.search_input.clear();
                    }
                    let can_search = !self.search_input.trim().is_empty();
                    let enter_pressed = response.lost_focus()
                        && ui.input(|i| i.key_pressed(egui::Key::Enter))
                        && can_search;
                    let search_clicked = ui
                        .add_enabled(can_search, egui::Button::new("Search"))
                        .on_hover_text("Search YouTube (Enter)")
                        .on_disabled_hover_text("Enter a search term first")
                        .clicked();
                    if enter_pressed || search_clicked {
                        let q = self.search_input.trim().to_string();
                        if let Some(vid_id) = youtube_client_lib::extract_video_id_from_url(&q) {
                            let video = youtube_client_lib::Video::new(
                                vid_id.clone(),
                                format!("YouTube Video ({vid_id})"),
                                "",
                                "",
                                format!("https://i.ytimg.com/vi/{vid_id}/hqdefault.jpg"),
                                "",
                            );
                            action = PendingAction::LoadVideoDetails { video };
                        } else {
                            action = PendingAction::Search {
                                query: q,
                                filter: Some(self.search_filter_state.to_search_filter()),
                            };
                        }
                    }
                    if ui
                        .button("⚡ Cmd")
                        .on_hover_text("Open Command Palette (Ctrl+K)")
                        .clicked()
                    {
                        self.command_palette_open = true;
                        self.command_palette_query.clear();
                    }
                });
                ui.add_space(5.0);

                // Navigation Tabs
                ui.horizontal_wrapped(|ui| {
                    let on_subs = matches!(
                        current_view,
                        View::Subscriptions | View::ChannelVideos { .. }
                    );
                    if ui
                        .selectable_label(on_subs, "📺 Subscriptions")
                        .on_hover_text("View your subscribed YouTube channels (Alt+1)")
                        .clicked()
                    {
                        action = PendingAction::GoToSubscriptions;
                    }
                    ui.add_space(8.0);
                    let on_new = matches!(current_view, View::NewVideos);
                    if ui
                        .selectable_label(on_new, "🆕 New Videos")
                        .on_hover_text("Latest uploads from your subscriptions (Alt+2)")
                        .clicked()
                    {
                        action = PendingAction::GoToNewVideos;
                    }
                    ui.add_space(8.0);
                    let on_playlists = matches!(
                        current_view,
                        View::Playlists { .. } | View::PlaylistVideos { .. }
                    );
                    if ui
                        .selectable_label(on_playlists, "📂 Playlists")
                        .on_hover_text("Manage your YouTube playlists (Alt+3)")
                        .clicked()
                    {
                        action = PendingAction::LoadPlaylists;
                    }
                    ui.add_space(8.0);
                    let on_library = matches!(current_view, View::Library);
                    if ui
                        .selectable_label(on_library, "📁 Library")
                        .on_hover_text("Browse downloaded offline MP4 & MP3 files (Alt+4)")
                        .clicked()
                    {
                        action = PendingAction::GoToLibrary;
                    }
                    ui.add_space(8.0);
                    let on_history = matches!(current_view, View::History);
                    if ui
                        .selectable_label(on_history, "⏱ History")
                        .on_hover_text("View & resume watched videos (Alt+5)")
                        .clicked()
                    {
                        action = PendingAction::GoToHistory;
                    }
                    ui.add_space(8.0);
                    let on_settings = matches!(current_view, View::Settings);
                    if ui
                        .selectable_label(on_settings, "⚙ Settings")
                        .on_hover_text("Configure player, downloads, SponsorBlock & quota (Alt+6)")
                        .clicked()
                    {
                        action = PendingAction::GoToSettings;
                    }
                    ui.add_space(8.0);
                    let on_about = matches!(current_view, View::About);
                    if ui
                        .selectable_label(on_about, "ℹ About & Help")
                        .on_hover_text("App info, keyboard shortcuts & troubleshooting (Alt+7)")
                        .clicked()
                    {
                        action = PendingAction::GoToAbout;
                    }
                });
                ui.add_space(5.0);
                ui.separator();
                ui.add_space(5.0);

                // Toast notification banner
                let toast_data = {
                    let mut s = lock_state(&self.state);
                    if let Some((msg, time, is_err)) = &s.toast {
                        if time.elapsed().as_secs() < 5 {
                            Some((msg.clone(), *is_err))
                        } else {
                            s.toast = None;
                            None
                        }
                    } else {
                        None
                    }
                };

                if let Some((msg, is_err)) = toast_data {
                    ui.horizontal(|ui| {
                        let (bg, fg) = if is_err {
                            (
                                egui::Color32::from_rgb(85, 25, 25),
                                egui::Color32::from_rgb(255, 180, 180),
                            )
                        } else {
                            (
                                egui::Color32::from_rgb(25, 75, 45),
                                egui::Color32::from_rgb(180, 255, 200),
                            )
                        };
                        egui::Frame::none()
                            .fill(bg)
                            .rounding(egui::Rounding::same(4.0))
                            .inner_margin(egui::Margin::symmetric(10.0, 4.0))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(egui::RichText::new(&msg).color(fg).small());
                                    if ui
                                        .small_button("✖")
                                        .on_hover_text("Dismiss notification")
                                        .clicked()
                                    {
                                        let mut s = lock_state(&self.state);
                                        s.toast = None;
                                    }
                                });
                            });
                    });
                    ui.add_space(3.0);
                }
            }

            match current_view {
                View::Login => {
                    let s_lock = lock_state(&self.state);
                    if let Some(act) = render_login_view(
                        ui,
                        &mut self.client_id_input,
                        &mut self.client_secret_input,
                        &s_lock,
                    ) {
                        action = act;
                    }
                }
                View::Subscriptions => {
                    let subs = {
                        let s = lock_state(&self.state);
                        s.subscriptions.clone()
                    };
                    if let Some(act) = render_subscriptions_view(
                        &self.state,
                        &self.http_client,
                        ui,
                        ctx,
                        &subs,
                        &mut self.subscription_filter,
                    ) {
                        action = act;
                    }
                }
                View::NewVideos => {
                    let (vids, cleared_count) = {
                        let s = lock_state(&self.state);
                        (s.new_videos.clone(), s.cleared_video_ids.len())
                    };
                    if let Some(act) = render_new_videos_view(
                        &self.state,
                        &self.http_client,
                        &self.audio_tx,
                        ui,
                        ctx,
                        &vids,
                        cleared_count,
                    ) {
                        action = act;
                    }
                }
                View::ChannelVideos {
                    channel_id,
                    channel_title,
                    channel_description,
                    channel_details,
                    videos,
                } => {
                    let subs = {
                        let s = lock_state(&self.state);
                        s.subscriptions.clone()
                    };
                    if let Some(act) = render_channel_view(
                        &self.state,
                        &self.http_client,
                        &self.audio_tx,
                        ui,
                        ctx,
                        &channel_id,
                        &channel_title,
                        &channel_description,
                        &channel_details,
                        &videos,
                        &subs,
                    ) {
                        action = act;
                    }
                }
                View::SearchResults { query: _, videos } => {
                    if let Some(act) = render_search_view(
                        &self.state,
                        &self.http_client,
                        &self.audio_tx,
                        ui,
                        ctx,
                        &mut self.search_input,
                        &mut self.search_filter_state,
                        &videos,
                    ) {
                        action = act;
                    }
                }
                View::Playlists { playlists } => {
                    if let Some(act) = render_playlists_view(
                        &self.state,
                        &self.http_client,
                        ui,
                        ctx,
                        &playlists,
                        &mut self.playlist_title_input,
                        &mut self.playlist_desc_input,
                    ) {
                        action = act;
                    }
                }
                View::PlaylistVideos {
                    playlist_id,
                    playlist_title,
                    videos,
                } => {
                    if let Some(act) = render_playlist_videos_view(
                        &self.state,
                        &self.http_client,
                        &self.audio_tx,
                        ui,
                        ctx,
                        &playlist_id,
                        &playlist_title,
                        &videos,
                    ) {
                        action = act;
                    }
                }
                View::VideoDetails {
                    video,
                    details,
                    comments,
                    comments_next_page_token,
                    loading_more_comments,
                } => {
                    let (p_state, pls, status) = {
                        let s = lock_state(&self.state);
                        (
                            s.player_state.clone(),
                            s.playlists.clone(),
                            s.playlist_action_status.clone(),
                        )
                    };
                    let vctx = views::details_view::VideoDetailsContext {
                        video: &video,
                        details: &details,
                        comments: &comments,
                        comments_next_page_token: &comments_next_page_token,
                        loading_more_comments,
                        player_state: &p_state,
                        playlists: &pls,
                        playlist_action_status: &status,
                        comment_input: &mut self.comment_input,
                    };
                    if let Some(act) = render_details_view(
                        &self.state,
                        &self.http_client,
                        &self.audio_tx,
                        ui,
                        ctx,
                        vctx,
                    ) {
                        action = act;
                    }
                }
                View::Library => {
                    if let Some(act) = render_library_view(&self.state, ui, &mut self.library_state)
                    {
                        action = act;
                    }
                }
                View::History => {
                    if let Some(act) = render_history_view(&self.state, ui, &mut self.history_state)
                    {
                        action = act;
                    }
                }
                View::Settings => {
                    let s = lock_state(&self.state);
                    if let Some(act) = render_settings_view(ui, &mut self.settings_form, &s) {
                        action = act;
                    }
                }
                View::About => {
                    render_about_view(ui);
                }
            }
        });

        if self.command_palette_open && !is_login {
            let mut keep_open = true;
            egui::Window::new("⚡ Command Palette (Ctrl+K)")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 60.0))
                .default_width(460.0)
                .open(&mut keep_open)
                .show(ctx, |ui| {
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut self.command_palette_query)
                            .hint_text(
                                "Type a view, channel, playlist, or paste any YouTube URL...",
                            )
                            .desired_width(440.0),
                    );
                    resp.request_focus();
                    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        self.command_palette_open = false;
                    }
                    ui.add_space(6.0);
                    ui.separator();
                    ui.add_space(4.0);

                    let q = self.command_palette_query.trim().to_string();
                    let q_lower = q.to_lowercase();

                    // Direct YouTube URL / Video ID quick actions (0 quota)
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
                                action = PendingAction::LoadVideoDetails { video };
                                self.command_palette_open = false;
                            }
                            if ui.button("▶ Stream in MPV").clicked() {
                                action = PendingAction::StreamVideo {
                                    video_id: vid_id.clone(),
                                    start_secs: None,
                                };
                                self.command_palette_open = false;
                            }
                            if ui.button("🎧 Listen Audio").clicked() {
                                action = PendingAction::StreamAudioDirect {
                                    video_id: vid_id.clone(),
                                    title: format!("YouTube Video ({vid_id})"),
                                    start_secs: None,
                                };
                                self.command_palette_open = false;
                            }
                        });
                        ui.separator();
                    }

                    egui::ScrollArea::vertical()
                        .max_height(260.0)
                        .show(ui, |ui| {
                            // Quick navigation commands
                            let nav_items = [
                                ("📺 Go to Subscriptions", PendingAction::GoToSubscriptions),
                                ("🆕 Go to New Videos Feed", PendingAction::GoToNewVideos),
                                ("📂 Go to Playlists", PendingAction::LoadPlaylists),
                                ("📁 Go to Offline Library", PendingAction::GoToLibrary),
                                ("⏱ Go to Watch History", PendingAction::GoToHistory),
                                ("⚙ Go to Settings", PendingAction::GoToSettings),
                                ("📋 Toggle Up Next Queue", PendingAction::ToggleQueueDrawer),
                            ];
                            for (label, act) in nav_items {
                                if q_lower.is_empty() || label.to_lowercase().contains(&q_lower) {
                                    if ui.selectable_label(false, label).clicked() {
                                        action = act;
                                        self.command_palette_open = false;
                                    }
                                }
                            }

                            // Matching subscribed channels
                            if !q_lower.is_empty() {
                                let matching_subs: Vec<youtube_client_lib::Subscription> = {
                                    let s = lock_state(&self.state);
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
                                            action = PendingAction::LoadChannel {
                                                id: sub.channel_id,
                                                title: sub.title,
                                                description: sub.description,
                                            };
                                            self.command_palette_open = false;
                                        }
                                    }
                                }
                            }
                        });
                });
            if !keep_open {
                self.command_palette_open = false;
            }
        }

        dispatch_pending_action(action, &self.state, &self.audio_tx, ctx);
    }
}

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let mut cli_log_file = None;
    let mut i = 1;
    while i < args.len() {
        if (args[i] == "--log-file" || args[i] == "-l") && i + 1 < args.len() {
            cli_log_file = Some(PathBuf::from(&args[i + 1]));
            i += 2;
        } else if let Some(stripped) = args[i].strip_prefix("--log-file=") {
            cli_log_file = Some(PathBuf::from(stripped));
            i += 1;
        } else {
            i += 1;
        }
    }
    let log_file = youtube_client_lib::resolve_log_file_path(cli_log_file.as_deref());

    let rt = tokio::runtime::Runtime::new().expect("Failed to create Tokio runtime");
    let _guard = rt.enter();

    let config = youtube_client_lib::load_config();

    let (width, height) = match config.window_size {
        Some([w, h]) if w >= 400.0 && h >= 400.0 => (w, h),
        _ => (700.0, 700.0),
    };

    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([width, height])
        .with_min_inner_size([400.0, 400.0]);

    if let Some([x, y]) = config.window_pos {
        if x > -10000.0 && y >= 0.0 && x < 50000.0 && y < 50000.0 {
            viewport = viewport.with_position([x, y]);
        }
    }

    if config.window_maximized == Some(true) {
        viewport = viewport.with_maximized(true);
    }

    if let Ok(img) = image::load_from_memory(include_bytes!("../assets/icon.png")) {
        let rgba = img.to_rgba8();
        let (width, height) = rgba.dimensions();
        viewport = viewport.with_icon(egui::IconData {
            rgba: rgba.into_raw(),
            width,
            height,
        });
    }

    let native_options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    let log_file_clone = log_file.clone();
    eframe::run_native(
        "YouTube Premium Subscriptions Client",
        native_options,
        Box::new(move |cc| Box::new(YoutubeGuiApp::new(cc, log_file_clone))),
    )
}

#[cfg(test)]
mod gui_coverage_tests {
    use super::*;
    use youtube_client_lib::{
        ChannelDetails, Comment, MockYoutubeClient, Playlist, QueueItem, SegmentCategory,
        SkipSegment, Subscription, Video, VideoDetails,
    };

    fn make_test_state() -> Arc<Mutex<AppState>> {
        let tmp = std::env::temp_dir().join(format!("yt_gui_test_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&tmp);
        let mock = MockYoutubeClient::new();
        Arc::new(Mutex::new(AppState {
            subscriptions: None,
            new_videos: None,
            cleared_video_ids: std::collections::HashSet::new(),
            thumbnails: HashMap::new(),
            thumbnail_lru: VecDeque::new(),
            current_view: View::Subscriptions,
            view_history: Vec::new(),
            logging_in: false,
            login_error: None,
            downloads: HashMap::new(),
            download_cancel_tokens: HashMap::new(),
            download_semaphore: Arc::new(tokio::sync::Semaphore::new(2)),
            library_items: vec![
                youtube_client_lib::utils::DownloadedItem {
                    video_id: Some("dQw4w9WgXcQ".into()),
                    file_name: "Song [dQw4w9WgXcQ].mp3".into(),
                    path: tmp.join("Song [dQw4w9WgXcQ].mp3"),
                    size_bytes: 4_500_000,
                    is_audio: true,
                    modified_secs: Some(1720000000),
                },
                youtube_client_lib::utils::DownloadedItem {
                    video_id: Some("abc123xyz89".into()),
                    file_name: "Clip [abc123xyz89].mp4".into(),
                    path: tmp.join("Clip [abc123xyz89].mp4"),
                    size_bytes: 25_000_000,
                    is_audio: false,
                    modified_secs: Some(1720000500),
                },
            ],
            player_state: PlayerState::default(),
            playlists: None,
            playlist_action_status: None,
            downloads_dir: tmp.clone(),
            log_file: tmp.join("test.log"),
            cleared_videos_path: tmp.join("cleared.json"),
            playback_positions_path: tmp.join("positions.json"),
            playback_positions: HashMap::from([(
                "dQw4w9WgXcQ".to_string(),
                youtube_client_lib::utils::PlaybackProgress {
                    position_secs: 65.0,
                    duration_secs: 212.0,
                    updated_at: 1720000000,
                    title: Some("Never Gonna Give You Up".into()),
                    channel_title: Some("Rick Astley".into()),
                    channel_id: Some("UCuAXFkgsw1L7xaCfnd5JJOw".into()),
                    thumbnail_url: None,
                },
            )]),
            quota_tracker: Arc::new(youtube_client_lib::QuotaTracker::new()),
            quota_path: tmp.join("quota.json"),
            mock_backend: Some(mock),
            cached_backend: None,
            toast: None,
            sponsor_segments: HashMap::from([(
                "dQw4w9WgXcQ".to_string(),
                vec![SkipSegment {
                    category: SegmentCategory::Sponsor,
                    action_type: "skip".into(),
                    start_secs: 30.0,
                    end_secs: 60.0,
                    uuid: "sb1".into(),
                }],
            )]),
            dearrow_titles: HashMap::from([(
                "dQw4w9WgXcQ".to_string(),
                "Clean DeArrow Title".to_string(),
            )]),
            recent_searches: VecDeque::from(["rust async".to_string()]),
            last_dismissed_video: Some("old_vid".to_string()),
            audio_cancel_token: None,
            queue: youtube_client_lib::PlaybackQueue::new(),
            show_queue_drawer: false,
            pending_auto_action: None,
            active_theme: "dark".to_string(),
            dep_health: youtube_client_lib::utils::DependencyHealth::default(),
        }))
    }

    fn sample_video() -> Video {
        Video::new(
            "dQw4w9WgXcQ",
            "Rust Async Deep Dive",
            "0:00 Intro\n01:30 Architecture\n05:00 Benchmarks",
            "2026-04-01T12:00:00Z",
            "",
            "Rust Channel",
        )
    }

    #[test]
    fn test_app_state_methods_and_themes() {
        let state = make_test_state();
        {
            let mut s = lock_state(&state);
            s.record_search("  ");
            s.record_search("tokio");
            s.record_search("TOKIO");
            for i in 0..10 {
                s.record_search(&format!("query_{i}"));
            }
            assert!(s.recent_searches.len() <= 8);

            s.set_toast("Hello", false);
            assert!(s.toast.is_some());

            // Thumbnail LRU eviction beyond MAX_THUMBNAILS
            for i in 0..(AppState::MAX_THUMBNAILS + 5) {
                s.insert_thumbnail(
                    format!("k_{i}"),
                    Thumbnail {
                        texture: None,
                        loading: false,
                    },
                );
            }
            assert_eq!(s.thumbnails.len(), AppState::MAX_THUMBNAILS);

            s.navigate_to(View::Settings);
            assert!(matches!(s.current_view, View::Settings));
            s.go_back();
            assert!(matches!(s.current_view, View::Subscriptions));
            s.go_back();
            assert!(matches!(s.current_view, View::Subscriptions));
            s.navigate_clear_history(View::About);
            assert!(s.view_history.is_empty());
        }

        let ctx = egui::Context::default();
        for theme in ["dark", "light", "oled", "catppuccin"] {
            apply_theme(&ctx, theme);
        }
    }

    #[test]
    fn test_headless_render_all_12_views() {
        let state = make_test_state();
        let http = youtube_client_lib::utils::default_http_client();
        let (audio_tx, _audio_rx) = std::sync::mpsc::channel::<PlayerCommand>();
        let ctx = egui::Context::default();

        let sub = Subscription {
            id: "sub1".into(),
            title: "Rust Channel".into(),
            description: "All about Rust programming".into(),
            channel_id: "UC_rust_12345678901234".into(),
            thumbnail_url: String::new(),
        };
        let vid = sample_video();
        let pl = Playlist {
            id: "pl1".into(),
            title: "Watch Later".into(),
            description: "Local queue".into(),
            thumbnail_url: String::new(),
            video_count: 1,
        };
        let details = VideoDetails {
            id: vid.id.clone(),
            title: vid.title.clone(),
            description: vid.description.clone(),
            published_at: vid.published_at.clone(),
            channel_id: sub.channel_id.clone(),
            channel_title: sub.title.clone(),
            thumbnail_url: String::new(),
            view_count: 1_500_000,
            like_count: 45_000,
            comment_count: 1_200,
            duration_seconds: 600,
            duration_formatted: "10:00".into(),
            tags: vec!["rust".into(), "async".into()],
            dislike_count: Some(320),
        };
        let ch_details = ChannelDetails {
            id: sub.channel_id.clone(),
            title: sub.title.clone(),
            description: sub.description.clone(),
            custom_url: Some("@rustlang".into()),
            thumbnail_url: String::new(),
            subscriber_count: 250_000,
            video_count: 120,
            view_count: 10_000_000,
        };
        let comment = Comment {
            author_name: "Alice".into(),
            author_thumbnail: String::new(),
            text_display: "Great breakdown at 01:30 and 05:00!".into(),
            like_count: 99,
            published_at: "2026-04-02T10:00:00Z".into(),
        };

        let mut client_id = String::new();
        let mut client_secret = String::new();
        let mut sub_filter = String::new();
        let mut search_q = "rust".to_string();
        let mut search_filter = SearchFilterState::default();
        let mut pl_title = String::new();
        let mut pl_desc = String::new();
        let mut comment_input = String::new();
        let mut lib_state = LibraryViewState::default();
        let mut hist_state = HistoryViewState::default();
        let mut settings_form = SettingsFormState::default();
        settings_form.reset_to_defaults();

        let subs_ok = Some(Ok(Arc::new(vec![sub.clone()])));
        let vids_ok = Some(Ok(Arc::new(vec![vid.clone()])));
        let pls_ok = Some(Ok(Arc::new(vec![pl.clone()])));
        let details_ok = Some(Ok(Arc::new(details)));
        let ch_ok = Some(Ok(Arc::new(ch_details)));
        let comments_ok = Some(Ok(Arc::new(vec![comment])));

        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                // 1. Login View
                {
                    let s = lock_state(&state);
                    let _ = render_login_view(ui, &mut client_id, &mut client_secret, &s);
                }
                // 2. Subscriptions View (loading, err, populated)
                let _ = render_subscriptions_view(&state, &http, ui, ctx, &None, &mut sub_filter);
                let _ = render_subscriptions_view(
                    &state,
                    &http,
                    ui,
                    ctx,
                    &Some(Err("quota exceeded".into())),
                    &mut sub_filter,
                );
                let _ =
                    render_subscriptions_view(&state, &http, ui, ctx, &subs_ok, &mut sub_filter);
                // 3. New Videos View
                let _ = render_new_videos_view(&state, &http, &audio_tx, ui, ctx, &None, 0);
                let _ = render_new_videos_view(&state, &http, &audio_tx, ui, ctx, &vids_ok, 2);
                // 4. Channel View
                let _ = render_channel_view(
                    &state,
                    &http,
                    &audio_tx,
                    ui,
                    ctx,
                    &sub.channel_id,
                    &sub.title,
                    &sub.description,
                    &ch_ok,
                    &vids_ok,
                    &subs_ok,
                );
                // 5. Search View
                let _ = render_search_view(
                    &state,
                    &http,
                    &audio_tx,
                    ui,
                    ctx,
                    &mut search_q,
                    &mut search_filter,
                    &vids_ok,
                );
                // 6. Playlists View
                let _ = render_playlists_view(
                    &state,
                    &http,
                    ui,
                    ctx,
                    &pls_ok,
                    &mut pl_title,
                    &mut pl_desc,
                );
                // 7. Playlist Videos View
                let _ = render_playlist_videos_view(
                    &state, &http, &audio_tx, ui, ctx, &pl.id, &pl.title, &vids_ok,
                );
                // 8. Details View (with DeArrow, SponsorBlock, Chapters, Comments w/ timestamps)
                let p_state = PlayerState::default();
                let vctx = views::details_view::VideoDetailsContext {
                    video: &vid,
                    details: &details_ok,
                    comments: &comments_ok,
                    comments_next_page_token: &Some("next_tok".into()),
                    loading_more_comments: false,
                    player_state: &p_state,
                    playlists: &pls_ok,
                    playlist_action_status: &Some(Ok("Added!".into())),
                    comment_input: &mut comment_input,
                };
                let _ = render_details_view(&state, &http, &audio_tx, ui, ctx, vctx);
                // 9. Library View
                let _ = render_library_view(&state, ui, &mut lib_state);
                // 10. History View
                let _ = render_history_view(&state, ui, &mut hist_state);
                // 11. Settings View
                {
                    let s = lock_state(&state);
                    let _ = render_settings_view(ui, &mut settings_form, &s);
                }
                // 12. About View
                render_about_view(ui);
            });
        });
    }

    #[tokio::test]
    async fn test_domain_handlers_dispatch() {
        let state = make_test_state();
        let (audio_tx, _audio_rx) = std::sync::mpsc::channel::<PlayerCommand>();
        let ctx = egui::Context::default();

        // Navigation handlers
        dispatch_pending_action(PendingAction::GoToSettings, &state, &audio_tx, &ctx);
        assert!(matches!(lock_state(&state).current_view, View::Settings));
        dispatch_pending_action(PendingAction::GoToAbout, &state, &audio_tx, &ctx);
        assert!(matches!(lock_state(&state).current_view, View::About));
        dispatch_pending_action(PendingAction::GoToHistory, &state, &audio_tx, &ctx);
        assert!(matches!(lock_state(&state).current_view, View::History));
        dispatch_pending_action(PendingAction::GoToSubscriptions, &state, &audio_tx, &ctx);
        assert!(matches!(
            lock_state(&state).current_view,
            View::Subscriptions
        ));
        dispatch_pending_action(PendingAction::GoBack, &state, &audio_tx, &ctx);

        // Queue & playback control handlers
        let item = QueueItem::from_video(&sample_video(), true);
        dispatch_pending_action(
            PendingAction::EnqueueVideo {
                item: item.clone(),
                play_next: false,
            },
            &state,
            &audio_tx,
            &ctx,
        );
        dispatch_pending_action(
            PendingAction::EnqueueVideo {
                item,
                play_next: true,
            },
            &state,
            &audio_tx,
            &ctx,
        );
        assert_eq!(lock_state(&state).queue.len(), 2);

        dispatch_pending_action(
            PendingAction::MoveQueueItem { index: 1, up: true },
            &state,
            &audio_tx,
            &ctx,
        );
        dispatch_pending_action(
            PendingAction::RemoveFromQueue { index: 0 },
            &state,
            &audio_tx,
            &ctx,
        );
        assert_eq!(lock_state(&state).queue.len(), 1);
        dispatch_pending_action(PendingAction::ToggleQueueDrawer, &state, &audio_tx, &ctx);
        assert!(lock_state(&state).show_queue_drawer);
        dispatch_pending_action(PendingAction::CycleRepeatMode, &state, &audio_tx, &ctx);
        dispatch_pending_action(
            PendingAction::SetPlaybackSpeed { speed: 1.5 },
            &state,
            &audio_tx,
            &ctx,
        );
        assert!((lock_state(&state).player_state.playback_speed - 1.5).abs() < 0.01);
        dispatch_pending_action(PendingAction::ClearQueue, &state, &audio_tx, &ctx);
        assert!(lock_state(&state).queue.is_empty());

        // Auth & library handlers
        dispatch_pending_action(PendingAction::CancelLogin, &state, &audio_tx, &ctx);
        dispatch_pending_action(PendingAction::ClearRecentSearches, &state, &audio_tx, &ctx);
        assert!(lock_state(&state).recent_searches.is_empty());
        dispatch_pending_action(
            PendingAction::CancelDownload {
                video_id: "dQw4w9WgXcQ".into(),
            },
            &state,
            &audio_tx,
            &ctx,
        );
        dispatch_pending_action(
            PendingAction::RemoveHistoryItem {
                video_id: "dQw4w9WgXcQ".into(),
            },
            &state,
            &audio_tx,
            &ctx,
        );
        dispatch_pending_action(PendingAction::ClearHistory, &state, &audio_tx, &ctx);
    }
}

#[cfg(test)]
mod gui_actions_and_branches_tests {
    use super::*;
    use youtube_client_lib::{
        Comment, Playlist, SearchFilter, Subscription, Video, utils::DownloadStatus,
    };

    fn make_populated_mock_state() -> (Arc<Mutex<AppState>>, youtube_client_lib::MockYoutubeClient)
    {
        let tmp = std::env::temp_dir().join(format!("yt_gui_act_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&tmp);
        let mock = youtube_client_lib::MockYoutubeClient::new();
        {
            let mut subs = mock.subscriptions.lock().unwrap();
            subs.push(Subscription {
                id: "sub_1".into(),
                title: "Rust Channel".into(),
                description: "Systems programming".into(),
                channel_id: "UC_rust_12345678901234".into(),
                thumbnail_url: String::new(),
            });
        }
        {
            let mut vids = mock.videos_by_channel.lock().unwrap();
            vids.insert(
                "UC_rust_12345678901234".into(),
                vec![Video::new(
                    "dQw4w9WgXcQ",
                    "Rust Async Deep Dive",
                    "0:00 Intro\n01:30 Main",
                    "2026-04-01T12:00:00Z",
                    "",
                    "Rust Channel",
                )],
            );
        }
        {
            let mut pls = mock.playlists.lock().unwrap();
            pls.push(Playlist {
                id: "pl_1".into(),
                title: "Favorites".into(),
                description: "My favorites".into(),
                thumbnail_url: String::new(),
                video_count: 1,
            });
        }
        {
            let mut cmts = mock.comments_by_video.lock().unwrap();
            cmts.insert(
                "dQw4w9WgXcQ".into(),
                vec![Comment {
                    author_name: "Bob".into(),
                    author_thumbnail: String::new(),
                    text_display: "Awesome at 01:30!".into(),
                    like_count: 5,
                    published_at: "2026-04-02".into(),
                }],
            );
        }

        let state = Arc::new(Mutex::new(AppState {
            subscriptions: None,
            new_videos: None,
            cleared_video_ids: std::collections::HashSet::new(),
            thumbnails: HashMap::new(),
            thumbnail_lru: VecDeque::new(),
            current_view: View::Subscriptions,
            view_history: Vec::new(),
            logging_in: false,
            login_error: None,
            downloads: HashMap::new(),
            download_cancel_tokens: HashMap::new(),
            download_semaphore: Arc::new(tokio::sync::Semaphore::new(2)),
            library_items: Vec::new(),
            player_state: PlayerState::default(),
            playlists: None,
            playlist_action_status: None,
            downloads_dir: tmp.clone(),
            log_file: tmp.join("test.log"),
            cleared_videos_path: tmp.join("cleared.json"),
            playback_positions_path: tmp.join("positions.json"),
            playback_positions: HashMap::new(),
            quota_tracker: Arc::new(youtube_client_lib::QuotaTracker::new()),
            quota_path: tmp.join("quota.json"),
            mock_backend: Some(mock.clone()),
            cached_backend: None,
            toast: None,
            sponsor_segments: HashMap::new(),
            dearrow_titles: HashMap::new(),
            recent_searches: VecDeque::new(),
            last_dismissed_video: None,
            audio_cancel_token: None,
            queue: youtube_client_lib::PlaybackQueue::new(),
            show_queue_drawer: false,
            pending_auto_action: None,
            active_theme: "dark".into(),
            dep_health: youtube_client_lib::utils::DependencyHealth::default(),
        }));
        (state, mock)
    }

    #[tokio::test]
    async fn test_all_gui_async_actions_and_library_handlers_with_mock() {
        let (state, _mock) = make_populated_mock_state();
        let (audio_tx, _audio_rx) = std::sync::mpsc::channel::<PlayerCommand>();
        let ctx = egui::Context::default();

        // 1. Subscriptions & New Videos & Dismiss / Undo / Clear / Restore
        dispatch_pending_action(PendingAction::RetrySubscriptions, &state, &audio_tx, &ctx);
        dispatch_pending_action(PendingAction::GoToNewVideos, &state, &audio_tx, &ctx);
        tokio::time::sleep(std::time::Duration::from_millis(120)).await;
        assert!(matches!(lock_state(&state).subscriptions, Some(Ok(_))));

        dispatch_pending_action(
            PendingAction::DismissNewVideo {
                video_id: "dQw4w9WgXcQ".into(),
            },
            &state,
            &audio_tx,
            &ctx,
        );
        dispatch_pending_action(PendingAction::UndoDismissVideo, &state, &audio_tx, &ctx);
        dispatch_pending_action(PendingAction::ClearAllNewVideos, &state, &audio_tx, &ctx);
        dispatch_pending_action(PendingAction::ResetClearedVideos, &state, &audio_tx, &ctx);

        // 2. Channel, Search, Playlists, PlaylistVideos, VideoDetails
        dispatch_pending_action(
            PendingAction::LoadChannel {
                id: "UC_rust_12345678901234".into(),
                title: "Rust Channel".into(),
                description: "Desc".into(),
            },
            &state,
            &audio_tx,
            &ctx,
        );
        dispatch_pending_action(
            PendingAction::RetryVideos {
                id: "UC_rust_12345678901234".into(),
                title: "Rust Channel".into(),
                description: "Desc".into(),
            },
            &state,
            &audio_tx,
            &ctx,
        );
        dispatch_pending_action(
            PendingAction::Search {
                query: "Rust".into(),
                filter: Some(SearchFilter::default()),
            },
            &state,
            &audio_tx,
            &ctx,
        );
        dispatch_pending_action(
            PendingAction::RetrySearch {
                query: "Rust".into(),
                filter: None,
            },
            &state,
            &audio_tx,
            &ctx,
        );
        dispatch_pending_action(PendingAction::LoadPlaylists, &state, &audio_tx, &ctx);
        dispatch_pending_action(PendingAction::RetryPlaylists, &state, &audio_tx, &ctx);
        dispatch_pending_action(
            PendingAction::LoadPlaylistVideos {
                id: "pl_1".into(),
                title: "Favorites".into(),
            },
            &state,
            &audio_tx,
            &ctx,
        );
        dispatch_pending_action(
            PendingAction::RetryPlaylistVideos {
                id: "pl_1".into(),
                title: "Favorites".into(),
            },
            &state,
            &audio_tx,
            &ctx,
        );

        let vid = Video::new(
            "dQw4w9WgXcQ",
            "Rust Async Deep Dive",
            "Desc",
            "2026-04-01",
            "",
            "Rust Channel",
        );
        dispatch_pending_action(
            PendingAction::LoadVideoDetails { video: vid.clone() },
            &state,
            &audio_tx,
            &ctx,
        );
        dispatch_pending_action(
            PendingAction::RetryVideoDetails { video: vid.clone() },
            &state,
            &audio_tx,
            &ctx,
        );

        // 3. Mutations: PostComment, CreatePlaylist, AddToPlaylist, Rate, Subscribe, Unsubscribe, DeletePlaylist
        dispatch_pending_action(
            PendingAction::PostComment {
                video_id: "dQw4w9WgXcQ".into(),
                text: "Nice!".into(),
            },
            &state,
            &audio_tx,
            &ctx,
        );
        dispatch_pending_action(
            PendingAction::LoadMoreComments {
                video_id: "dQw4w9WgXcQ".into(),
                page_token: "tok".into(),
            },
            &state,
            &audio_tx,
            &ctx,
        );
        dispatch_pending_action(
            PendingAction::CreatePlaylist {
                title: "New PL".into(),
                description: Some("Test".into()),
            },
            &state,
            &audio_tx,
            &ctx,
        );
        dispatch_pending_action(
            PendingAction::AddToPlaylist {
                playlist_id: "pl_1".into(),
                playlist_title: "Favorites".into(),
                video_id: "dQw4w9WgXcQ".into(),
            },
            &state,
            &audio_tx,
            &ctx,
        );
        dispatch_pending_action(
            PendingAction::RemoveFromPlaylist {
                playlist_id: "pl_1".into(),
                playlist_title: "Favorites".into(),
                playlist_item_id: "item_1".into(),
                video_id: "dQw4w9WgXcQ".into(),
            },
            &state,
            &audio_tx,
            &ctx,
        );
        dispatch_pending_action(
            PendingAction::DeletePlaylist {
                playlist_id: "pl_1".into(),
            },
            &state,
            &audio_tx,
            &ctx,
        );
        dispatch_pending_action(
            PendingAction::RateVideo {
                video_id: "dQw4w9WgXcQ".into(),
                rating: "like".into(),
            },
            &state,
            &audio_tx,
            &ctx,
        );
        dispatch_pending_action(
            PendingAction::Subscribe {
                channel_id: "UC_new_chan_1234567890".into(),
            },
            &state,
            &audio_tx,
            &ctx,
        );
        dispatch_pending_action(
            PendingAction::Unsubscribe {
                subscription_id: "sub_1".into(),
            },
            &state,
            &audio_tx,
            &ctx,
        );

        // 4. Download & Library Refresh & OPML Export/Import & DeleteDownloadedFile
        dispatch_pending_action(
            PendingAction::SpawnDownload {
                video: vid.clone(),
                is_audio: false,
                resolution: Some(youtube_client_lib::VideoResolution::Res720p),
                audio_bitrate: Some(youtube_client_lib::AudioBitrate::Kbps192),
            },
            &state,
            &audio_tx,
            &ctx,
        );
        dispatch_pending_action(
            PendingAction::DownloadPlaylist {
                videos: vec![vid.clone()],
                is_audio: true,
            },
            &state,
            &audio_tx,
            &ctx,
        );
        dispatch_pending_action(PendingAction::GoToLibrary, &state, &audio_tx, &ctx);
        dispatch_pending_action(PendingAction::RefreshLibrary, &state, &audio_tx, &ctx);
        dispatch_pending_action(
            PendingAction::ExportSubscriptionsOpml,
            &state,
            &audio_tx,
            &ctx,
        );

        let dl_dir = lock_state(&state).downloads_dir.clone();
        let opml_path = dl_dir.join("youtube_subscriptions.opml");
        if opml_path.exists() {
            dispatch_pending_action(
                PendingAction::ImportSubscriptionsFile { path: opml_path },
                &state,
                &audio_tx,
                &ctx,
            );
        }
        let dummy_file = dl_dir.join("del_me.mp3");
        std::fs::write(&dummy_file, b"x").unwrap();
        dispatch_pending_action(
            PendingAction::DeleteDownloadedFile {
                path: dummy_file,
                video_id: Some("dQw4w9WgXcQ".into()),
            },
            &state,
            &audio_tx,
            &ctx,
        );

        // Wait briefly for spawned mock tasks to complete
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;

        // 5. Render video cards in all DownloadStatus variants headlessly
        let http = youtube_client_lib::utils::default_http_client();
        for status in [
            DownloadStatus::Downloading {
                progress: "42.0% • 5.0 MB/s • ETA 00:15".into(),
            },
            DownloadStatus::Finished(dl_dir.join("song.mp3")),
            DownloadStatus::Finished(dl_dir.join("clip.mp4")),
            DownloadStatus::Failed("network error".into()),
        ] {
            lock_state(&state).downloads.insert(vid.id.clone(), status);
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let mut act = PendingAction::None;
                    draw_video_card_with_dismiss(
                        &state, &http, &audio_tx, ui, ctx, &vid, &mut act, true,
                    );
                });
            });
        }
    }
}
