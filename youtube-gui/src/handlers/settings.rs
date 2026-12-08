use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use crate::types::{AppState, PendingAction, lock_state};

/// Handle application settings persistence actions (Single Responsibility Principle).
pub fn handle_settings_action(action: &PendingAction, state: &Arc<Mutex<AppState>>) -> bool {
    match action {
        PendingAction::SaveSettings {
            player_path,
            downloads_dir,
            cookies_from_browser,
            preferred_resolution,
            preferred_audio_bitrate,
            sponsorblock_enabled,
            sponsorblock_categories,
            local_mode,
            invidious_instance,
            hide_shorts,
            dearrow_enabled,
            distraction_free_mode,
            blocked_keywords,
            embed_subtitles,
            embed_metadata,
            sponsorblock_remove_downloads,
            proxy_url,
            theme,
        } => {
            let mut config = youtube_client_lib::load_config();
            let mode_changed = config.local_mode.unwrap_or(false) != *local_mode
                || config.invidious_instance != *invidious_instance;
            config.player_path = player_path.clone();
            config.downloads_dir = downloads_dir.clone();
            config.cookies_from_browser = cookies_from_browser.clone();
            config.preferred_resolution = preferred_resolution.clone();
            config.preferred_audio_bitrate = preferred_audio_bitrate.clone();
            config.sponsorblock_enabled = Some(*sponsorblock_enabled);
            config.sponsorblock_categories = Some(sponsorblock_categories.clone());
            config.local_mode = Some(*local_mode);
            config.invidious_instance = invidious_instance.clone();
            config.hide_shorts = Some(*hide_shorts);
            config.dearrow_enabled = Some(*dearrow_enabled);
            config.distraction_free_mode = Some(*distraction_free_mode);
            config.blocked_keywords = if blocked_keywords.is_empty() {
                None
            } else {
                Some(blocked_keywords.clone())
            };
            config.embed_subtitles = Some(*embed_subtitles);
            config.embed_metadata = Some(*embed_metadata);
            config.sponsorblock_remove_downloads = Some(*sponsorblock_remove_downloads);
            config.proxy_url = proxy_url.clone();
            config.theme = Some(theme.clone());

            let _ = youtube_client_lib::save_config(&config);

            let mut s_lock = lock_state(state);
            s_lock.active_theme = theme.clone();
            if let Some(d) = downloads_dir {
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
