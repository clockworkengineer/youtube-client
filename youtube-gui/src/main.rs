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
mod constants;
mod embedded_mpv;
mod handlers;
mod os_integration;
mod playback_controller;
mod player;
mod services;
mod theme;
mod types;
mod ui;
mod views;

use actions::*;
use handlers::dispatch_pending_action;
use playback_controller::HybridPlaybackController;
use theme::apply_theme;
use types::*;
use ui::{
    PlayerDockParams, render_command_palette, render_confirm_dialog, render_player_dock,
    render_queue_drawer,
};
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
    shortcuts_modal_open: bool,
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
        let watched_videos_path = youtube_client_lib::resolve_app_data_path("watched_videos.json");
        let watched_video_ids = load_string_set_from_file(&watched_videos_path);
        let playback_positions_path =
            youtube_client_lib::resolve_app_data_path("playback_positions.json");
        let playback_positions = load_playback_positions_from_file(&playback_positions_path);
        let queue_path = youtube_client_lib::resolve_app_data_path("playback_queue.json");
        let queue = youtube_client_lib::PlaybackQueue::load_from_file(&queue_path);
        let bookmarks_path = youtube_client_lib::resolve_app_data_path("bookmarks.json");
        let bookmarks = youtube_client_lib::BookmarkStore::load_from_file(&bookmarks_path);
        let quota_path = youtube_client_lib::resolve_app_data_path("api_quota.json");
        let quota_tracker = Arc::new(youtube_client_lib::QuotaTracker::load_from_file_or_new(
            &quota_path,
        ));

        let state = Arc::new(Mutex::new(AppState {
            subscriptions: None,
            new_videos: None,
            cleared_video_ids,
            watched_video_ids,
            thumbnails: HashMap::new(),
            thumbnail_lru: VecDeque::new(),
            current_view: View::Subscriptions,
            view_history: Vec::new(),
            logging_in: false,
            login_error: None,
            downloads,
            download_metadata: HashMap::new(),
            download_cancel_tokens: HashMap::new(),
            download_semaphore: Arc::new(tokio::sync::Semaphore::new(2)),
            library_items: Vec::new(),
            player_state: PlayerState::default(),
            playlists: None,
            playlist_action_status: None,
            downloads_dir: downloads_dir.clone(),
            log_file: log_file.clone(),
            cleared_videos_path,
            watched_videos_path,
            playback_positions_path,
            playback_positions,
            quota_tracker,
            quota_path,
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
            queue,
            queue_path,
            bookmarks,
            bookmarks_path,
            sleep_timer_deadline: None,
            show_queue_drawer: false,
            pending_auto_action: None,
            active_theme: initial_theme.clone(),
            ui_complexity: config
                .ui_complexity
                .as_deref()
                .map(youtube_client_lib::UiComplexity::parse)
                .unwrap_or_default(),
            active_profile: config
                .active_profile
                .clone()
                .unwrap_or_else(|| "default".to_string()),
            channel_speeds: config.channel_speeds.clone().unwrap_or_default(),
            last_feed_refresh: None,
            distraction_free_mode: config.distraction_free_mode.unwrap_or(false),
            dep_health,
            services: services::GuiServices::production(),
            pro: ProClientState {
                persistent_downloads: youtube_client_lib::PersistentDownloadQueue::load_from_file(
                    &youtube_client_lib::resolve_app_data_path("download_queue.json"),
                ),
                persistent_downloads_path: youtube_client_lib::resolve_app_data_path(
                    "download_queue.json",
                ),
                auto_sync_store: youtube_client_lib::AutoSyncStore::load_from_file(
                    &youtube_client_lib::resolve_app_data_path("auto_sync_rules.json"),
                ),
                auto_sync_path: youtube_client_lib::resolve_app_data_path("auto_sync_rules.json"),
                ..Default::default()
            },
        }));

        let http_client = youtube_client_lib::utils::default_http_client();

        // Spawn Rodio background audio thread and channel listener
        let (audio_tx, audio_rx) = std::sync::mpsc::channel::<PlayerCommand>();
        player::spawn_audio_worker(
            state.clone(),
            audio_tx.clone(),
            audio_rx,
            cc.egui_ctx.clone(),
        );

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
            shortcuts_modal_open: false,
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
        HybridPlaybackController::new(self.state.clone(), self.audio_tx.clone()).stop_on_exit();
        self.save_window_state();
    }
}

impl eframe::App for YoutubeGuiApp {
    fn save(&mut self, _storage: &mut dyn eframe::Storage) {
        self.save_window_state();
    }

    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        {
            let host = lock_state(&self.state).pro.stage_host.clone();
            #[cfg(target_os = "windows")]
            {
                use raw_window_handle::{HasWindowHandle, RawWindowHandle};
                if let Ok(wh) = frame.window_handle() {
                    if let RawWindowHandle::Win32(h) = wh.as_raw() {
                        host.set_parent_hwnd(h.hwnd.get());
                    }
                }
            }
            #[cfg(not(target_os = "windows"))]
            let _ = frame;
            host.set_last_canvas_rect(None);
        }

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

        if close_requested {
            HybridPlaybackController::new(self.state.clone(), self.audio_tx.clone()).stop_on_exit();
            if self.window_dirty {
                self.save_window_state();
            }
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

        // Background RSS feed auto-refresh every 30 minutes
        let should_auto_refresh_feed = {
            let mut s = lock_state(&self.state);
            let has_subs = matches!(&s.subscriptions, Some(Ok(subs)) if !subs.is_empty());
            let is_due = s
                .last_feed_refresh
                .is_some_and(|t| t.elapsed() >= std::time::Duration::from_secs(30 * 60));
            if has_subs && is_due && !matches!(s.current_view, View::Login) {
                s.last_feed_refresh = Some(std::time::Instant::now());
                true
            } else {
                false
            }
        };
        if should_auto_refresh_feed {
            spawn_fetch_new_videos(self.state.clone(), ctx.clone());
        }

        let (
            current_view,
            has_history,
            is_login,
            player_active_backend,
            player_title,
            player_video_id,
            player_playing,
            player_buffering,
            player_pos,
            player_dur,
            player_speed,
            player_ab_loop,
            player_sponsor_segments,
            queue_len,
            has_prev_queue,
            repeat_mode,
            show_queue_drawer,
            unwatched_new_count,
            active_profile,
        ) = {
            let s = lock_state(&self.state);
            let unwatched = match &s.new_videos {
                Some(Ok(vids)) => vids
                    .iter()
                    .filter(|v| !s.watched_video_ids.contains(&v.id))
                    .count(),
                _ => 0,
            };
            (
                s.current_view.clone(),
                !s.view_history.is_empty(),
                matches!(s.current_view, View::Login),
                s.player_state.active_backend,
                s.player_state.current_title.clone(),
                s.player_state.current_video_id.clone(),
                s.player_state.playing,
                s.player_state.buffering,
                s.player_state.position_secs,
                s.player_state.duration_secs,
                s.player_state.playback_speed,
                s.player_state.ab_loop,
                s.player_state
                    .current_video_id
                    .as_ref()
                    .and_then(|vid| s.sponsor_segments.get(vid))
                    .cloned()
                    .unwrap_or_default(),
                s.queue.len(),
                s.queue.has_previous(),
                s.queue.repeat_mode(),
                s.show_queue_drawer,
                unwatched,
                s.active_profile.clone(),
            )
        };
        {
            let mut s = lock_state(&self.state);
            if !s.pro.picked_paths.is_empty() {
                for (target, path) in s.pro.picked_paths.drain() {
                    let s_path = path.to_string_lossy().to_string();
                    match target {
                        FilePickerTarget::DownloadsDir => self.settings_form.downloads_dir = s_path,
                        FilePickerTarget::PlayerPath => self.settings_form.player_path = s_path,
                        FilePickerTarget::CookiesFile => self.settings_form.cookies_file = s_path,
                        FilePickerTarget::ImportSubscriptions => {
                            self.settings_form.import_file_path = s_path
                        }
                        FilePickerTarget::RestoreBackup => {
                            self.settings_form.backup_file_path = s_path
                        }
                    }
                }
            }
        }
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
                    action = self.settings_form.to_save_action();
                }

                // Ctrl+K toggles the quick Command Palette
                if i.modifiers.command && i.key_pressed(egui::Key::K) {
                    self.command_palette_open = !self.command_palette_open;
                    if self.command_palette_open {
                        self.command_palette_query.clear();
                    }
                }

                // Ctrl+F focuses top search bar; Ctrl+B toggles left navigation sidebar
                if i.modifiers.command && i.key_pressed(egui::Key::F) {
                    focus_top_search = true;
                }
                if i.modifiers.command && i.key_pressed(egui::Key::B) {
                    action = PendingAction::ToggleSidebar;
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
                    // Slash (/) focuses search bar; Shift+? opens Keyboard Shortcuts Cheat-Sheet
                    if i.key_pressed(egui::Key::Slash) {
                        if i.modifiers.shift {
                            self.shortcuts_modal_open = !self.shortcuts_modal_open;
                        } else {
                            focus_top_search = true;
                        }
                    }

                    // Space toggles pause/resume when media is loaded
                    if i.key_pressed(egui::Key::Space) && !player_title.is_empty() {
                        use crate::playback_controller::PlaybackController;
                        HybridPlaybackController::new(self.state.clone(), self.audio_tx.clone())
                            .toggle_pause(ctx);
                    }

                    // YouTube-style transport shortcuts when no text field is focused
                    if !player_title.is_empty() && !i.modifiers.any() {
                        use crate::playback_controller::PlaybackController;
                        let ctrl = HybridPlaybackController::new(
                            self.state.clone(),
                            self.audio_tx.clone(),
                        );
                        if i.key_pressed(egui::Key::J) {
                            ctrl.seek_relative(-10.0);
                        } else if i.key_pressed(egui::Key::K) {
                            ctrl.toggle_pause(ctx);
                        } else if i.key_pressed(egui::Key::L) {
                            ctrl.seek_relative(10.0);
                        } else if i.key_pressed(egui::Key::M) {
                            self.muted = !self.muted;
                            ctrl.set_volume(if self.muted { 0.0 } else { self.volume });
                        } else if i.key_pressed(egui::Key::OpenBracket) {
                            ctrl.set_speed((player_speed - 0.25).clamp(0.5, 2.0));
                        } else if i.key_pressed(egui::Key::CloseBracket) {
                            ctrl.set_speed((player_speed + 0.25).clamp(0.5, 2.0));
                        }
                    }

                    // Alt+1..8 switches top navigation tabs; F7/F8/F9 global media transport keys
                    if i.key_pressed(egui::Key::F7) {
                        action = PendingAction::PlayPrevInQueue;
                    } else if i.key_pressed(egui::Key::F8) && !player_title.is_empty() {
                        use crate::playback_controller::PlaybackController;
                        HybridPlaybackController::new(self.state.clone(), self.audio_tx.clone())
                            .toggle_pause(ctx);
                    } else if i.key_pressed(egui::Key::F9) {
                        action = PendingAction::PlayNextInQueue;
                    }

                    if i.modifiers.command && i.modifiers.shift && i.key_pressed(egui::Key::M) {
                        action = PendingAction::ToggleMiniPlayerMode;
                    }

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
                        } else if i.key_pressed(egui::Key::Num8) {
                            action = PendingAction::GoToDownloads;
                        }
                    }
                }
            });
        }

        // Check sleep timer deadline
        let sleep_remaining_secs = {
            let mut s = lock_state(&self.state);
            if let Some(deadline) = s.sleep_timer_deadline {
                let now = std::time::Instant::now();
                if now >= deadline {
                    s.sleep_timer_deadline = None;
                    s.set_toast("🌙 Sleep timer expired — playback paused.", false);
                    drop(s);
                    use crate::playback_controller::PlaybackController;
                    HybridPlaybackController::new(self.state.clone(), self.audio_tx.clone()).stop();
                    None
                } else {
                    Some(deadline.saturating_duration_since(now).as_secs())
                }
            } else {
                None
            }
        };

        if !is_login && (!player_title.is_empty() || queue_len > 0) {
            if player_playing || player_buffering || sleep_remaining_secs.is_some() {
                ctx.request_repaint_after(std::time::Duration::from_millis(250));
            }

            if show_queue_drawer {
                if let Some(a) = render_queue_drawer(ctx, &self.state, queue_len) {
                    action = a;
                }
            }

            let (mpv_audio_only, audio_loudnorm, audio_silence_trim, stream_max_height, mpv_tracks) = {
                let s = lock_state(&self.state);
                (
                    s.player_state.mpv_audio_only,
                    s.pro.audio_loudnorm,
                    s.pro.audio_silence_trim,
                    s.pro.stream_max_height,
                    s.pro.mpv_tracks.clone(),
                )
            };
            let controller =
                HybridPlaybackController::new(self.state.clone(), self.audio_tx.clone());
            let dock_params = PlayerDockParams {
                active_backend: player_active_backend,
                mpv_audio_only,
                title: &player_title,
                video_id: player_video_id.as_deref(),
                playing: player_playing,
                buffering: player_buffering,
                pos: player_pos,
                dur: player_dur,
                speed: player_speed,
                queue_len,
                has_prev_queue,
                repeat_mode,
                show_queue_drawer,
                sleep_remaining_secs,
                ab_loop: player_ab_loop,
                sponsor_segments: &player_sponsor_segments,
                audio_loudnorm,
                audio_silence_trim,
                stream_max_height,
                mpv_tracks: &mpv_tracks,
            };
            if let Some(a) = render_player_dock(
                ctx,
                &dock_params,
                &mut self.volume,
                &mut self.muted,
                &controller,
            ) {
                action = a;
            }
        }

        // Optional Collapsible Left Navigation Sidebar (`Ctrl+B` or `☰` button)
        let (show_sidebar, active_dl_count, ui_complexity) = {
            let s = lock_state(&self.state);
            let active_dls = s
                .downloads
                .values()
                .filter(|st| {
                    matches!(
                        st,
                        youtube_client_lib::utils::DownloadStatus::Downloading { .. }
                    )
                })
                .count();
            (
                s.pro.show_sidebar
                    && s.ui_complexity
                        .at_least(youtube_client_lib::UiComplexity::Moderate),
                active_dls,
                s.ui_complexity,
            )
        };
        if !is_login && show_sidebar {
            egui::SidePanel::left("pro_left_nav_sidebar")
                .resizable(false)
                .exact_width(185.0)
                .show(ctx, |ui| {
                    if ui_complexity.at_least(youtube_client_lib::UiComplexity::Expert) {
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(format!("👤 {active_profile}"))
                                    .strong()
                                    .color(egui::Color32::from_rgb(135, 205, 255)),
                            );
                            if youtube_client_lib::is_portable_mode() {
                                ui.label(
                                    egui::RichText::new("🎒 Portable")
                                        .small()
                                        .color(egui::Color32::from_rgb(130, 235, 160)),
                                );
                            }
                        });
                        ui.separator();
                    } else {
                        ui.add_space(6.0);
                    }
                    let nav_rows = [
                        (
                            matches!(
                                current_view,
                                View::Subscriptions | View::ChannelVideos { .. }
                            ),
                            "📺 Subscriptions".to_string(),
                            PendingAction::GoToSubscriptions,
                        ),
                        (
                            matches!(current_view, View::NewVideos),
                            if unwatched_new_count > 0 {
                                format!("🆕 New Videos ({unwatched_new_count})")
                            } else {
                                "🆕 New Videos".to_string()
                            },
                            PendingAction::GoToNewVideos,
                        ),
                        (
                            matches!(
                                current_view,
                                View::Playlists { .. } | View::PlaylistVideos { .. }
                            ),
                            "📂 Playlists".to_string(),
                            PendingAction::LoadPlaylists,
                        ),
                        (
                            matches!(current_view, View::Downloads),
                            if active_dl_count > 0 {
                                format!("⬇ Downloads ({active_dl_count})")
                            } else {
                                "⬇ Downloads".to_string()
                            },
                            PendingAction::GoToDownloads,
                        ),
                        (
                            matches!(current_view, View::Library),
                            "📁 Library".to_string(),
                            PendingAction::GoToLibrary,
                        ),
                        (
                            matches!(current_view, View::History),
                            "⏱ History".to_string(),
                            PendingAction::GoToHistory,
                        ),
                        (
                            matches!(current_view, View::Settings),
                            "⚙ Settings".to_string(),
                            PendingAction::GoToSettings,
                        ),
                        (
                            matches!(current_view, View::About),
                            "ℹ Help & About".to_string(),
                            PendingAction::GoToAbout,
                        ),
                    ];
                    for (selected, label, nav_act) in nav_rows {
                        if ui
                            .add_sized([168.0, 26.0], egui::SelectableLabel::new(selected, label))
                            .clicked()
                        {
                            action = nav_act;
                        }
                        ui.add_space(2.0);
                    }
                    if ui_complexity.at_least(youtube_client_lib::UiComplexity::Expert) {
                        ui.separator();
                        if ui.button("🪟 Toggle Mini-Player").clicked() {
                            action = PendingAction::ToggleMiniPlayerMode;
                        }
                    }
                });
        }

        egui::CentralPanel::default().show(ctx, |ui| {
            if !matches!(current_view, View::Login) {
                ui.horizontal(|ui| {
                    if ui_complexity.at_least(youtube_client_lib::UiComplexity::Moderate)
                        && ui
                            .selectable_label(show_sidebar, "☰")
                            .on_hover_text("Toggle Left Navigation Sidebar (Ctrl+B)")
                            .clicked()
                    {
                        action = PendingAction::ToggleSidebar;
                    }
                    ui.label("🔍 Search YouTube:");
                    let response = ui.add(
                        egui::TextEdit::singleline(&mut self.search_input)
                            .id(top_search_id)
                            .hint_text("Search videos or channels (Ctrl+F / /)...")
                            .desired_width(260.0),
                    );
                    if response.changed() {
                        let q = self.search_input.trim().to_string();
                        if q.len() >= 2 {
                            spawn_request_search_suggestions(self.state.clone(), ctx.clone(), q);
                        }
                    }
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
                    if ui_complexity.at_least(youtube_client_lib::UiComplexity::Expert) {
                        if ui
                            .button("⚡ Commands")
                            .on_hover_text("Open Quick Commands Palette (Ctrl+K)")
                            .clicked()
                        {
                            self.command_palette_open = true;
                            self.command_palette_query.clear();
                        }
                        if ui
                            .button("❓")
                            .on_hover_text("Keyboard Shortcuts Cheat-Sheet (?)")
                            .clicked()
                        {
                            self.shortcuts_modal_open = !self.shortcuts_modal_open;
                        }
                    }

                    // Global live status pills (Heuristic 1: Visibility of System Status)
                    let pal = crate::theme::palette(ui);
                    if active_dl_count > 0 {
                        if ui
                            .small_button(
                                egui::RichText::new(format!("⬇ {active_dl_count} active"))
                                    .color(pal.accent)
                                    .strong(),
                            )
                            .on_hover_text("View active downloads")
                            .clicked()
                        {
                            action = PendingAction::GoToDownloads;
                        }
                    }
                    if self.settings_form.is_dirty() && !matches!(current_view, View::Settings) {
                        if ui
                            .small_button(
                                egui::RichText::new("● Unsaved Settings")
                                    .color(pal.warning)
                                    .strong(),
                            )
                            .on_hover_text("You have unsaved changes in Settings — click to review")
                            .clicked()
                        {
                            action = PendingAction::GoToSettings;
                        }
                    }

                    // Quick UI complexity tier switcher (Basic / Moderate / Expert)
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.menu_button(
                            egui::RichText::new(format!("{} ▾", ui_complexity.badge()))
                                .small()
                                .color(pal.text_secondary),
                            |ui| {
                                ui.label(
                                    egui::RichText::new("Interface Complexity")
                                        .small()
                                        .strong()
                                        .color(pal.text_muted),
                                );
                                ui.separator();
                                for tier in youtube_client_lib::UiComplexity::ALL {
                                    let selected = ui_complexity == tier;
                                    if ui
                                        .selectable_label(selected, tier.badge())
                                        .on_hover_text(tier.description())
                                        .clicked()
                                    {
                                        if !selected {
                                            action = PendingAction::SetUiComplexity(tier);
                                        }
                                        ui.close_menu();
                                    }
                                }
                            },
                        )
                        .response
                        .on_hover_text(format!(
                            "Interface mode: {} — click to switch between Basic, Moderate, and Expert",
                            ui_complexity.label()
                        ));
                    });

                    // Inline Search Suggestions & Recent Searches Popover (Heuristic 6: Recognition)
                    if response.has_focus() {
                        let (recent_q, sug_q) = {
                            let s = lock_state(&self.state);
                            (
                                s.recent_searches.iter().take(5).cloned().collect::<Vec<_>>(),
                                s.pro
                                    .search_suggestions
                                    .iter()
                                    .take(5)
                                    .cloned()
                                    .collect::<Vec<_>>(),
                            )
                        };
                        let trimmed = self.search_input.trim();
                        let show_suggestions = trimmed.len() >= 2 && !sug_q.is_empty();
                        let show_recent = !recent_q.is_empty();
                        if show_suggestions || show_recent {
                            let anchor = response.rect.left_bottom() + egui::vec2(0.0, 2.0);
                            egui::Area::new(egui::Id::new("top_search_popover"))
                                .order(egui::Order::Foreground)
                                .fixed_pos(anchor)
                                .show(ctx, |ui| {
                                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                                        ui.set_min_width(270.0);
                                        if show_suggestions {
                                            ui.label(
                                                egui::RichText::new("Suggestions")
                                                    .small()
                                                    .color(pal.text_muted),
                                            );
                                            for s_item in &sug_q {
                                                if ui
                                                    .selectable_label(false, format!("🔍 {s_item}"))
                                                    .clicked()
                                                {
                                                    self.search_input = s_item.clone();
                                                    action = PendingAction::Search {
                                                        query: s_item.clone(),
                                                        filter: Some(
                                                            self.search_filter_state
                                                                .to_search_filter(),
                                                        ),
                                                    };
                                                }
                                            }
                                            if show_recent {
                                                ui.separator();
                                            }
                                        }
                                        if show_recent {
                                            ui.label(
                                                egui::RichText::new("Recent Searches")
                                                    .small()
                                                    .color(pal.text_muted),
                                            );
                                            for r_item in &recent_q {
                                                ui.horizontal(|ui| {
                                                    if ui
                                                        .selectable_label(
                                                            false,
                                                            format!("⏱ {r_item}"),
                                                        )
                                                        .clicked()
                                                    {
                                                        self.search_input = r_item.clone();
                                                        action = PendingAction::Search {
                                                            query: r_item.clone(),
                                                            filter: Some(
                                                                self.search_filter_state
                                                                    .to_search_filter(),
                                                            ),
                                                        };
                                                    }
                                                    ui.with_layout(
                                                        egui::Layout::right_to_left(
                                                            egui::Align::Center,
                                                        ),
                                                        |ui| {
                                                            if ui
                                                                .small_button("✖")
                                                                .on_hover_text(
                                                                    "Remove recent search",
                                                                )
                                                                .clicked()
                                                            {
                                                                action =
                                                                    PendingAction::RemoveRecentSearch {
                                                                        query: r_item.clone(),
                                                                    };
                                                            }
                                                        },
                                                    );
                                                });
                                            }
                                        }
                                    });
                                });
                        }
                    }
                });
                ui.add_space(5.0);

                // Navigation Tabs (hidden when Left Sidebar is expanded to prevent duplicate chrome)
                if !show_sidebar {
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
                    let new_label = if unwatched_new_count > 0 {
                        format!("🆕 New Videos ({unwatched_new_count})")
                    } else {
                        "🆕 New Videos".to_string()
                    };
                    if ui
                        .selectable_label(on_new, new_label)
                        .on_hover_text("Latest uploads from your subscriptions (Alt+2)")
                        .clicked()
                    {
                        action = PendingAction::GoToNewVideos;
                    }
                    if active_profile != "default"
                        && ui_complexity.at_least(youtube_client_lib::UiComplexity::Expert)
                    {
                        ui.add_space(6.0);
                        ui.label(
                            egui::RichText::new(format!("👤 {active_profile}"))
                                .small()
                                .color(egui::Color32::from_rgb(130, 210, 255)),
                        );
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
                    if ui_complexity.at_least(youtube_client_lib::UiComplexity::Moderate) {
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
                        let on_downloads = matches!(current_view, View::Downloads);
                        if ui
                            .selectable_label(on_downloads, "⬇ Downloads")
                            .on_hover_text("Manage active, failed, and completed downloads (Alt+8)")
                            .clicked()
                        {
                            action = PendingAction::GoToDownloads;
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
                        .selectable_label(on_about, "ℹ Help & About")
                        .on_hover_text("Searchable help, keyboard shortcuts & diagnostics (Alt+7)")
                        .clicked()
                    {
                        action = PendingAction::GoToAbout;
                    }
                });
                }
                ui.add_space(4.0);
                ui.separator();
                ui.add_space(4.0);

                // Contextual Breadcrumb & Back Bar on drill-down screens (Heuristics 3 & 6)
                let breadcrumb_opt: Option<(String, String)> = match &current_view {
                    View::ChannelVideos { channel_title, .. } => {
                        Some(("Subscriptions".to_string(), channel_title.clone()))
                    }
                    View::PlaylistVideos { playlist_title, .. } => {
                        Some(("Playlists".to_string(), playlist_title.clone()))
                    }
                    View::VideoDetails { video, .. } => {
                        let parent_lbl = {
                            let s = lock_state(&self.state);
                            match s.view_history.last() {
                                Some(View::ChannelVideos { channel_title, .. }) => {
                                    format!("Subscriptions › {channel_title}")
                                }
                                Some(View::PlaylistVideos { playlist_title, .. }) => {
                                    format!("Playlists › {playlist_title}")
                                }
                                Some(View::SearchResults { query, .. }) => {
                                    format!("Search \"{query}\"")
                                }
                                Some(View::NewVideos) => "New Videos".to_string(),
                                Some(View::History) => "History".to_string(),
                                _ => "Videos".to_string(),
                            }
                        };
                        Some((
                            parent_lbl,
                            youtube_client_lib::utils::truncate(&video.title, 60).into_owned(),
                        ))
                    }
                    View::SearchResults { query, .. } => {
                        Some(("Search".to_string(), format!("\"{query}\"")))
                    }
                    _ => None,
                };
                if let Some((parent_crumb, leaf_crumb)) = breadcrumb_opt {
                    let pal = crate::theme::palette(ui);
                    ui.horizontal(|ui| {
                        if ui
                            .small_button("← Back")
                            .on_hover_text("Return to previous screen (Esc / Alt+Left)")
                            .clicked()
                        {
                            action = PendingAction::GoBack;
                        }
                        ui.label(
                            egui::RichText::new(format!("{parent_crumb}  › "))
                                .small()
                                .color(pal.text_muted),
                        );
                        ui.label(
                            egui::RichText::new(leaf_crumb)
                                .small()
                                .strong()
                                .color(pal.text_primary),
                        );
                    });
                    ui.add_space(4.0);
                }

                // Theme-adaptive Toast Notification Banner with Undo / Recovery Action (Heuristics 1, 3, 9)
                let toast_data = {
                    let mut s = lock_state(&self.state);
                    if let Some((msg, time, is_err)) = &s.toast {
                        let ttl_secs = if *is_err { 12 } else { 6 };
                        if time.elapsed().as_secs() < ttl_secs {
                            Some((msg.clone(), *is_err, s.pro.toast_action.clone()))
                        } else {
                            s.toast = None;
                            s.pro.toast_action = None;
                            None
                        }
                    } else {
                        None
                    }
                };

                if let Some((msg, is_err, toast_act)) = toast_data {
                    let pal = crate::theme::palette(ui);
                    ui.horizontal(|ui| {
                        let (bg, fg, icon) = if is_err {
                            (pal.banner_err_bg, pal.banner_err_fg, "⚠")
                        } else {
                            (pal.banner_ok_bg, pal.banner_ok_fg, "✔")
                        };
                        egui::Frame::none()
                            .fill(bg)
                            .rounding(egui::Rounding::same(6.0))
                            .inner_margin(egui::Margin::symmetric(10.0, 5.0))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new(format!("{icon} {msg}"))
                                            .color(fg)
                                            .small(),
                                    );
                                    if let Some((act_label, act_payload)) = toast_act {
                                        if ui
                                            .small_button(
                                                egui::RichText::new(&act_label)
                                                    .strong()
                                                    .color(fg),
                                            )
                                            .clicked()
                                        {
                                            action = act_payload;
                                            let mut s = lock_state(&self.state);
                                            s.toast = None;
                                            s.pro.toast_action = None;
                                        }
                                    } else if is_err {
                                        if ui
                                            .small_button(
                                                egui::RichText::new("📄 View Log").color(fg),
                                            )
                                            .on_hover_text("Open youtube-client.log for details")
                                            .clicked()
                                        {
                                            action = PendingAction::OpenLogFile;
                                        }
                                    }
                                    if ui
                                        .small_button(egui::RichText::new("✖").color(fg))
                                        .on_hover_text("Dismiss notification")
                                        .clicked()
                                    {
                                        let mut s = lock_state(&self.state);
                                        s.toast = None;
                                        s.pro.toast_action = None;
                                    }
                                });
                            });
                    });
                    ui.add_space(4.0);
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
                View::Downloads => {
                    if let Some(act) = render_downloads_view(&self.state, ui) {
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
                    let (target_tab, s_active_theme) = {
                        let s = lock_state(&self.state);
                        (s.pro.settings_tab, s.active_theme.clone())
                    };
                    if target_tab < views::settings_view::SETTINGS_TABS.len()
                        && self.settings_form.filter_query.is_empty()
                        && target_tab != self.settings_form.active_tab
                    {
                        self.settings_form.active_tab = target_tab;
                    }
                    let s = lock_state(&self.state);
                    if let Some(act) = render_settings_view(ui, &mut self.settings_form, &s) {
                        action = act;
                    }
                    drop(s);
                    lock_state(&self.state).pro.settings_tab = self.settings_form.active_tab;
                    // Live theme preview while editing Settings (Heuristic 2: direct manipulation)
                    if self.settings_form.theme != self.applied_theme {
                        apply_theme(ctx, &self.settings_form.theme);
                        self.applied_theme = self.settings_form.theme.clone();
                    } else if !self.settings_form.is_dirty() && s_active_theme != self.applied_theme
                    {
                        apply_theme(ctx, &s_active_theme);
                        self.applied_theme = s_active_theme;
                    }
                }
                View::About => {
                    if let Some(a) = render_about_view(ui) {
                        action = a;
                    }
                }
            }
        });

        if self.command_palette_open && !is_login {
            if let Some(a) = render_command_palette(
                ctx,
                &self.state,
                &mut self.command_palette_open,
                &mut self.command_palette_query,
            ) {
                action = a;
            }
        }

        if self.shortcuts_modal_open {
            let mut keep_open = true;
            egui::Window::new("⌨ Keyboard Shortcuts (?)")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .default_width(440.0)
                .open(&mut keep_open)
                .show(ctx, |ui| {
                    egui::Grid::new("shortcuts_grid")
                        .num_columns(2)
                        .spacing([20.0, 6.0])
                        .striped(true)
                        .show(ui, |ui| {
                            for entry in crate::constants::SHORTCUTS {
                                ui.label(egui::RichText::new(entry.keys).monospace().strong());
                                ui.label(entry.description);
                                ui.end_row();
                            }
                        });
                });
            if !keep_open || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.shortcuts_modal_open = false;
            }
        }

        // Unified Destructive Confirmation Modal (Heuristics 3 & 5)
        {
            let mut pending_confirm = lock_state(&self.state).pro.pending_confirm.clone();
            if pending_confirm.is_some() {
                if let Some(confirmed) = render_confirm_dialog(ctx, &mut pending_confirm) {
                    action = confirmed;
                }
                lock_state(&self.state).pro.pending_confirm = pending_confirm;
            }
        }

        if matches!(action, PendingAction::SaveSettings(_)) {
            self.settings_form.mark_saved();
        }
        dispatch_pending_action(action, &self.state, &self.audio_tx, ctx);

        // Synchronize embedded Win32 child video viewport position/visibility with the active frame
        {
            let s = lock_state(&self.state);
            let host = s.pro.stage_host.clone();
            let canvas_rect = host.last_canvas_rect();
            let show_embedded = !vp_minimized
                && !self.command_palette_open
                && !self.shortcuts_modal_open
                && s.pro.docked_theater_mode
                && s.pro.mpv_is_docked
                && s.player_state.is_video_active()
                && matches!(
                    &s.current_view,
                    View::VideoDetails { video, .. }
                        if s.player_state.matches_video(&video.id, &video.title)
                );
            drop(s);
            host.sync_frame(ctx, show_embedded, canvas_rect);
        }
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
            watched_video_ids: std::collections::HashSet::new(),
            thumbnails: HashMap::new(),
            thumbnail_lru: VecDeque::new(),
            current_view: View::Subscriptions,
            view_history: Vec::new(),
            logging_in: false,
            login_error: None,
            downloads: HashMap::new(),
            download_metadata: HashMap::new(),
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
            watched_videos_path: tmp.join("watched.json"),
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
            transcripts: HashMap::new(),
            related_videos: HashMap::new(),
            recent_searches: VecDeque::from(["rust async".to_string()]),
            last_dismissed_video: Some("old_vid".to_string()),
            audio_cancel_token: None,
            queue: youtube_client_lib::PlaybackQueue::new(),
            queue_path: tmp.join("queue.json"),
            bookmarks: youtube_client_lib::BookmarkStore::default(),
            bookmarks_path: tmp.join("bookmarks.json"),
            sleep_timer_deadline: None,
            show_queue_drawer: false,
            pending_auto_action: None,
            active_theme: "dark".to_string(),
            ui_complexity: youtube_client_lib::UiComplexity::Moderate,
            active_profile: "default".to_string(),
            channel_speeds: HashMap::new(),
            last_feed_refresh: None,
            distraction_free_mode: false,
            dep_health: youtube_client_lib::utils::DependencyHealth::default(),
            services: services::GuiServices::in_memory(),
            pro: ProClientState::default(),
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
            ..Default::default()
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
                    ..Default::default()
                }],
            );
        }

        let state = AppState::new_test(tmp);
        lock_state(&state).mock_backend = Some(mock.clone());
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
