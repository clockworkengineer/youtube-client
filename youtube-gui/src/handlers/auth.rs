use eframe::egui;
use std::sync::{Arc, Mutex};

use crate::actions::{spawn_default_login, spawn_fetch_subscriptions, spawn_login_and_auth};
use crate::types::{AppState, PendingAction, View, lock_state};

/// Handle authentication and session actions (Single Responsibility Principle).
pub fn handle_auth_action(
    action: &PendingAction,
    state: &Arc<Mutex<AppState>>,
    ctx: &egui::Context,
) -> bool {
    match action {
        PendingAction::SpawnDefaultLogin => {
            let mut config = youtube_client_lib::load_config();
            config.local_mode = Some(false);
            let _ = youtube_client_lib::save_config(&config);
            spawn_default_login(state.clone(), ctx.clone());
            true
        }
        PendingAction::EnableLocalMode => {
            let mut config = youtube_client_lib::load_config();
            config.local_mode = Some(true);
            let _ = youtube_client_lib::save_config(&config);
            {
                let mut s_lock = lock_state(state);
                s_lock.cached_backend = Some(youtube_client_lib::YoutubeBackend::local(
                    youtube_client_lib::LocalPrivacyBackend::load_default(),
                ));
                s_lock.login_error = None;
                s_lock.subscriptions = None;
                s_lock.new_videos = None;
                s_lock.playlists = None;
                s_lock.current_view = View::Subscriptions;
                s_lock.set_toast(
                    "Local Privacy Mode enabled (0 Google API quota). Import subscriptions in Settings or search to subscribe!",
                    false,
                );
            }
            spawn_fetch_subscriptions(state.clone(), ctx.clone());
            ctx.request_repaint();
            true
        }
        PendingAction::SpawnLogin { id, secret } => {
            spawn_login_and_auth(state.clone(), ctx.clone(), id.clone(), secret.clone());
            true
        }
        PendingAction::CancelLogin => {
            let mut s_lock = lock_state(state);
            s_lock.logging_in = false;
            s_lock.login_error = None;
            s_lock.set_toast("Sign-in cancelled.", false);
            ctx.request_repaint();
            true
        }
        PendingAction::SignOut => {
            let token_path = youtube_client_lib::resolve_token_cache_path();
            if token_path.exists() {
                let _ = std::fs::remove_file(&token_path);
            }
            let mut config = youtube_client_lib::load_config();
            config.local_mode = Some(false);
            let _ = youtube_client_lib::save_config(&config);
            let mut s_lock = lock_state(state);
            s_lock.cached_backend = None;
            s_lock.subscriptions = None;
            s_lock.new_videos = None;
            s_lock.playlists = None;
            s_lock.current_view = View::Login;
            s_lock.view_history.clear();
            s_lock.set_toast("Signed out successfully.", false);
            true
        }
        _ => false,
    }
}
