use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use crate::types::{AppState, PendingAction, lock_state};

/// Handle application settings persistence actions (Single Responsibility Principle).
pub fn handle_settings_action(action: &PendingAction, state: &Arc<Mutex<AppState>>) -> bool {
    match action {
        PendingAction::SaveSettings(update) => {
            let mut config = youtube_client_lib::load_config();
            let mode_changed = update.apply_to_config(&mut config);
            let _ = youtube_client_lib::save_config(&config);

            let mut s_lock = lock_state(state);
            s_lock.active_theme = update.theme.clone();
            s_lock.distraction_free_mode = update.distraction_free_mode;
            if let Some(ref d) = update.downloads_dir {
                s_lock.downloads_dir = PathBuf::from(d);
            }
            if mode_changed {
                s_lock.cached_backend = None;
            }
            s_lock.set_toast("Settings saved successfully!", false);
            true
        }
        PendingAction::UpdateYtDlp => {
            {
                let mut s_lock = lock_state(state);
                s_lock.set_toast("Checking for yt-dlp updates...", false);
            }
            let state_clone = state.clone();
            tokio::spawn(async move {
                match youtube_client_lib::utils::update_yt_dlp().await {
                    Ok(msg) => {
                        let first_line = msg.lines().last().unwrap_or("yt-dlp updated!");
                        let mut s = lock_state(&state_clone);
                        s.dep_health = youtube_client_lib::utils::check_dependency_health();
                        s.set_toast(format!("yt-dlp: {first_line}"), false);
                    }
                    Err(e) => {
                        let mut s = lock_state(&state_clone);
                        s.set_toast(format!("yt-dlp update failed: {e}"), true);
                    }
                }
            });
            true
        }
        PendingAction::SwitchProfile { name } => {
            let mut config = youtube_client_lib::load_config();
            config.active_profile = Some(name.clone());
            let _ = youtube_client_lib::save_config(&config);
            let mut s_lock = lock_state(state);
            s_lock.active_profile = name.clone();
            s_lock.cached_backend = None;
            s_lock.subscriptions = None;
            s_lock.new_videos = None;
            s_lock.playlists = None;
            s_lock.set_toast(format!("Switched active profile to '{name}'."), false);
            true
        }
        PendingAction::CreateProfile { name } => {
            let trimmed = name.trim();
            if !trimmed.is_empty() {
                let _store = youtube_client_lib::LocalProfileStore::load_profile(trimmed);
                let mut config = youtube_client_lib::load_config();
                config.active_profile = Some(trimmed.to_string());
                let _ = youtube_client_lib::save_config(&config);
                let mut s_lock = lock_state(state);
                s_lock.active_profile = trimmed.to_string();
                s_lock.cached_backend = None;
                s_lock.subscriptions = None;
                s_lock.new_videos = None;
                s_lock.playlists = None;
                s_lock.set_toast(
                    format!("Created and switched to profile '{trimmed}'."),
                    false,
                );
            }
            true
        }
        PendingAction::DeleteProfile { name } => {
            let mut s_lock = lock_state(state);
            match youtube_client_lib::LocalProfileStore::delete_profile(name) {
                Ok(()) => s_lock.set_toast(format!("Deleted profile '{name}'."), false),
                Err(e) => s_lock.set_toast(format!("Failed to delete profile: {e}"), true),
            }
            true
        }
        PendingAction::ExportWorkspaceBackup { path } => {
            let mut s_lock = lock_state(state);
            let backup = youtube_client_lib::WorkspaceBackup::capture_default(false);
            match backup.save_to_file(path) {
                Ok(()) => s_lock.set_toast(
                    format!("Exported workspace backup to {}", path.display()),
                    false,
                ),
                Err(e) => s_lock.set_toast(format!("Workspace backup failed: {e}"), true),
            }
            true
        }
        PendingAction::RestoreWorkspaceBackup { path } => {
            let mut s_lock = lock_state(state);
            match youtube_client_lib::WorkspaceBackup::load_from_file(path)
                .and_then(|b| b.restore_to_default())
            {
                Ok(()) => {
                    s_lock.cached_backend = None;
                    s_lock.subscriptions = None;
                    s_lock.new_videos = None;
                    s_lock.playlists = None;
                    s_lock.queue =
                        youtube_client_lib::PlaybackQueue::load_from_file(&s_lock.queue_path);
                    s_lock.bookmarks =
                        youtube_client_lib::BookmarkStore::load_from_file(&s_lock.bookmarks_path);
                    s_lock.set_toast("Workspace backup restored! Refreshing feeds...", false);
                }
                Err(e) => s_lock.set_toast(format!("Restore failed: {e}"), true),
            }
            true
        }
        _ => false,
    }
}
