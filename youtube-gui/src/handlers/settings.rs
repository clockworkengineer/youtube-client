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
        _ => false,
    }
}
