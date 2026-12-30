//! # GUI Domain Action Handlers (SRP & Open/Closed Principle)
//!
//! Defines the pluggable [`ActionHandler`] trait and [`ActionDispatcher`] registry so new
//! action domains can be registered without modifying the core dispatch pipeline.

pub mod auth;
pub mod download;
pub mod library;
pub mod navigation;
pub mod playback;
pub mod playback_diagnostics;
pub mod playback_ipc;
pub mod settings;

use eframe::egui;
use std::sync::{Arc, Mutex, mpsc::Sender};

use crate::types::{AppState, PendingAction, PlayerCommand};

/// Shared read/write context passed to every [`ActionHandler`] (ISP).
pub struct ActionContext<'a> {
    pub state: &'a Arc<Mutex<AppState>>,
    pub audio_tx: &'a Sender<PlayerCommand>,
    pub ctx: &'a egui::Context,
}

/// Extensible contract for a domain-specific GUI action handler (OCP).
/// Returns `true` if the handler consumed `action`.
pub trait ActionHandler: Send + Sync {
    fn handle(&self, action: &PendingAction, cx: &ActionContext<'_>) -> bool;
}

struct NavigationHandler;
impl ActionHandler for NavigationHandler {
    fn handle(&self, action: &PendingAction, cx: &ActionContext<'_>) -> bool {
        navigation::handle_navigation_action(action, cx.state, cx.ctx)
    }
}

struct AuthHandler;
impl ActionHandler for AuthHandler {
    fn handle(&self, action: &PendingAction, cx: &ActionContext<'_>) -> bool {
        auth::handle_auth_action(action, cx.state, cx.ctx)
    }
}

struct PlaybackHandler;
impl ActionHandler for PlaybackHandler {
    fn handle(&self, action: &PendingAction, cx: &ActionContext<'_>) -> bool {
        playback::handle_playback_action(action, cx.state, cx.audio_tx, cx.ctx)
    }
}

struct DownloadHandler;
impl ActionHandler for DownloadHandler {
    fn handle(&self, action: &PendingAction, cx: &ActionContext<'_>) -> bool {
        download::handle_download_action(action, cx.state, cx.ctx)
    }
}

struct SettingsHandler;
impl ActionHandler for SettingsHandler {
    fn handle(&self, action: &PendingAction, cx: &ActionContext<'_>) -> bool {
        settings::handle_settings_action(action, cx.state)
    }
}

struct LibraryHandler;
impl ActionHandler for LibraryHandler {
    fn handle(&self, action: &PendingAction, cx: &ActionContext<'_>) -> bool {
        library::handle_library_action(action, cx.state, cx.ctx)
    }
}

/// Ordered registry of [`ActionHandler`] implementations (Open/Closed Principle).
#[derive(Default)]
pub struct ActionDispatcher {
    handlers: Vec<Box<dyn ActionHandler>>,
}

impl ActionDispatcher {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(mut self, handler: impl ActionHandler + 'static) -> Self {
        self.handlers.push(Box::new(handler));
        self
    }

    /// Build the default ordered dispatcher for all GUI domains.
    pub fn with_defaults() -> Self {
        Self::new()
            .register(NavigationHandler)
            .register(AuthHandler)
            .register(PlaybackHandler)
            .register(DownloadHandler)
            .register(SettingsHandler)
            .register(LibraryHandler)
    }

    /// Route `action` to the first registered handler that claims it.
    pub fn dispatch(&self, action: &PendingAction, cx: &ActionContext<'_>) -> bool {
        if *action == PendingAction::None {
            return false;
        }
        for handler in &self.handlers {
            if handler.handle(action, cx) {
                return true;
            }
        }
        false
    }
}

/// Convenience facade dispatching a pending UI action through the default [`ActionDispatcher`].
pub fn dispatch_pending_action(
    action: PendingAction,
    state: &Arc<Mutex<AppState>>,
    audio_tx: &Sender<PlayerCommand>,
    ctx: &egui::Context,
) {
    let cx = ActionContext {
        state,
        audio_tx,
        ctx,
    };
    let _ = ActionDispatcher::with_defaults().dispatch(&action, &cx);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::lock_state;
    use std::sync::atomic::{AtomicBool, Ordering};

    struct CustomTestHandler {
        called: Arc<AtomicBool>,
    }

    impl ActionHandler for CustomTestHandler {
        fn handle(&self, action: &PendingAction, _cx: &ActionContext<'_>) -> bool {
            if matches!(action, PendingAction::GoToAbout) {
                self.called.store(true, Ordering::SeqCst);
                return true;
            }
            false
        }
    }

    #[test]
    fn test_action_dispatcher_ocp_custom_handler_and_dip_config_store() {
        let state = AppState::new_test(std::env::temp_dir().join("yt_gui_solid_test"));
        let (audio_tx, _audio_rx) = std::sync::mpsc::channel();
        let ctx = egui::Context::default();
        let cx = ActionContext {
            state: &state,
            audio_tx: &audio_tx,
            ctx: &ctx,
        };

        // OCP: Custom handler registered before defaults intercepts GoToAbout cleanly
        let called = Arc::new(AtomicBool::new(false));
        let dispatcher = ActionDispatcher::new()
            .register(CustomTestHandler {
                called: called.clone(),
            })
            .register(NavigationHandler);
        assert!(dispatcher.dispatch(&PendingAction::GoToAbout, &cx));
        assert!(called.load(Ordering::SeqCst));

        // DIP: SaveSettings writes to injected in-memory ConfigStore without touching filesystem
        let save_act = PendingAction::SaveSettings(Box::new(crate::types::SettingsUpdate {
            player_path: Some("mpv".into()),
            downloads_dir: None,
            cookies_file: None,
            cookies_from_browser: None,
            preferred_resolution: Some("1080p".into()),
            preferred_audio_bitrate: None,
            sponsorblock_enabled: true,
            sponsorblock_categories: vec![],
            local_mode: false,
            invidious_instance: None,
            invidious_instances: vec![],
            download_rate_limit: None,
            hide_shorts: true,
            dearrow_enabled: true,
            distraction_free_mode: false,
            blocked_keywords: vec![],
            embed_subtitles: false,
            embed_metadata: true,
            sponsorblock_remove_downloads: false,
            proxy_url: None,
            theme: "catppuccin".into(),
            ui_complexity: youtube_client_lib::UiComplexity::Expert,
        }));
        assert!(ActionDispatcher::with_defaults().dispatch(&save_act, &cx));
        let stored = lock_state(&state).services.config_store.load();
        assert_eq!(stored.theme.as_deref(), Some("catppuccin"));
        assert_eq!(stored.hide_shorts, Some(true));

        // LSP: EmbeddedStageHost satisfies StageEmbedder trait object contract
        let embedder: Box<dyn crate::embedded_mpv::StageEmbedder> =
            Box::new(crate::embedded_mpv::EmbeddedStageHost::default());
        embedder.destroy_child();
    }
}
