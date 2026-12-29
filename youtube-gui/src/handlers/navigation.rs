use eframe::egui;
use std::sync::{Arc, Mutex};

use crate::actions::{spawn_fetch_new_videos, spawn_refresh_library};
use crate::types::{AppState, PendingAction, View, lock_state};

/// Handle GUI navigation and view routing actions (Single Responsibility Principle).
pub fn handle_navigation_action(
    action: &PendingAction,
    state: &Arc<Mutex<AppState>>,
    ctx: &egui::Context,
) -> bool {
    match action {
        PendingAction::GoBack => {
            let mut s_lock = lock_state(state);
            s_lock.go_back();
            true
        }
        PendingAction::GoToSubscriptions => {
            let mut s_lock = lock_state(state);
            s_lock.navigate_clear_history(View::Subscriptions);
            true
        }
        PendingAction::GoToNewVideos => {
            let has_cache = {
                let mut s_lock = lock_state(state);
                s_lock.navigate_clear_history(View::NewVideos);
                s_lock.new_videos.is_some()
            };
            if !has_cache {
                spawn_fetch_new_videos(state.clone(), ctx.clone());
            }
            true
        }
        PendingAction::GoToSettings => {
            let mut s_lock = lock_state(state);
            s_lock.navigate_clear_history(View::Settings);
            true
        }
        PendingAction::GoToAbout => {
            let mut s_lock = lock_state(state);
            s_lock.navigate_clear_history(View::About);
            true
        }
        PendingAction::GoToLibrary => {
            {
                let mut s_lock = lock_state(state);
                s_lock.navigate_clear_history(View::Library);
            }
            spawn_refresh_library(state.clone(), ctx.clone());
            true
        }
        PendingAction::GoToDownloads => {
            let mut s_lock = lock_state(state);
            s_lock.navigate_clear_history(View::Downloads);
            true
        }
        PendingAction::RefreshLibrary => {
            spawn_refresh_library(state.clone(), ctx.clone());
            true
        }
        PendingAction::GoToHistory => {
            let mut s_lock = lock_state(state);
            s_lock.navigate_clear_history(View::History);
            true
        }
        PendingAction::GoToSettingsTab { tab } => {
            let mut s_lock = lock_state(state);
            s_lock.pro.settings_tab = *tab;
            s_lock.navigate_clear_history(View::Settings);
            true
        }
        PendingAction::RequestConfirm(req) => {
            let mut s_lock = lock_state(state);
            s_lock.pro.pending_confirm = Some((**req).clone());
            ctx.request_repaint();
            true
        }
        PendingAction::RemoveRecentSearch { query } => {
            let mut s_lock = lock_state(state);
            s_lock
                .recent_searches
                .retain(|q| !q.eq_ignore_ascii_case(query));
            ctx.request_repaint();
            true
        }
        PendingAction::OpenLogFile => {
            let (log_path, opener) = {
                let s = lock_state(state);
                (s.log_file.clone(), s.services.opener.clone())
            };
            if log_path.exists() {
                if let Err(e) = opener.open(&log_path.to_string_lossy()) {
                    lock_state(state).set_toast(format!("Could not open log file: {e}"), true);
                }
            } else {
                lock_state(state).set_toast("No log file has been created yet.", false);
            }
            true
        }
        _ => false,
    }
}
