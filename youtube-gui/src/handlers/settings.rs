use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use crate::types::{AppState, PendingAction, lock_state};

/// Handle application settings persistence actions (Single Responsibility Principle).
pub fn handle_settings_action(action: &PendingAction, state: &Arc<Mutex<AppState>>) -> bool {
    match action {
        PendingAction::SaveSettings(update) => {
            let config_store = lock_state(state).services.config_store.clone();
            let mut config = config_store.load();
            let mode_changed = update.apply_to_config(&mut config);
            let _ = config_store.save(&config);

            let mut s_lock = lock_state(state);
            s_lock.active_theme = update.theme.clone();
            s_lock.ui_complexity = update.ui_complexity;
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
        PendingAction::SetUiComplexity(tier) => {
            let config_store = lock_state(state).services.config_store.clone();
            let mut config = config_store.load();
            config.ui_complexity = Some(tier.as_str().to_string());
            let _ = config_store.save(&config);

            let mut s_lock = lock_state(state);
            s_lock.ui_complexity = *tier;
            if *tier == youtube_client_lib::UiComplexity::Basic {
                s_lock.pro.show_sidebar = false;
                s_lock.show_queue_drawer = false;
            }
            s_lock.set_toast(format!("Interface mode set to {}", tier.label()), false);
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
        PendingAction::InstallPortableYtDlp => {
            {
                let mut s_lock = lock_state(state);
                s_lock.set_toast(
                    "Downloading standalone portable yt-dlp into managed bin/...",
                    false,
                );
            }
            let state_clone = state.clone();
            tokio::spawn(async move {
                let http = youtube_client_lib::utils::default_http_client();
                match youtube_client_lib::install_or_update_portable_ytdlp(&http).await {
                    Ok((path, ver)) => {
                        let mut s = lock_state(&state_clone);
                        s.dep_health = youtube_client_lib::utils::check_dependency_health();
                        s.set_toast(
                            format!("Installed portable yt-dlp ({ver}) to {}", path.display()),
                            false,
                        );
                    }
                    Err(e) => {
                        let mut s = lock_state(&state_clone);
                        s.set_toast(e, true);
                    }
                }
            });
            true
        }
        PendingAction::TestStreamAuth => {
            {
                let mut s = lock_state(state);
                s.pro.stream_auth_status = None;
                s.set_toast("Testing YouTube stream & cookie authentication...", false);
            }
            let state_clone = state.clone();
            tokio::spawn(async move {
                let res = youtube_client_lib::test_youtube_stream_auth("jNQXAC9IVRw").await;
                let mut s = lock_state(&state_clone);
                match &res {
                    Ok(msg) => s.set_toast(msg.clone(), false),
                    Err(err) => s.set_toast(err.clone(), true),
                }
                s.pro.stream_auth_status = Some(res);
            });
            true
        }
        PendingAction::PickNativePath { target } => {
            let tgt = *target;
            let state_clone = state.clone();
            tokio::spawn(async move {
                use crate::types::FilePickerTarget;
                let chosen = match tgt {
                    FilePickerTarget::DownloadsDir => {
                        crate::os_integration::pick_folder_native("Select Downloads Directory")
                            .await
                    }
                    FilePickerTarget::PlayerPath => {
                        crate::os_integration::pick_file_native(
                            "Select External Media Player Executable",
                            "Executables (*.exe)|*.exe|All Files (*.*)|*.*",
                        )
                        .await
                    }
                    FilePickerTarget::CookiesFile => {
                        crate::os_integration::pick_file_native(
                            "Select Netscape cookies.txt File",
                            "Text Files (*.txt)|*.txt|All Files (*.*)|*.*",
                        )
                        .await
                    }
                    FilePickerTarget::ImportSubscriptions => {
                        crate::os_integration::pick_file_native(
                            "Select Subscriptions File (OPML / CSV / JSON / FreeTube DB)",
                            "Subscription Files (*.opml;*.xml;*.csv;*.json;*.db)|*.opml;*.xml;*.csv;*.json;*.db|All Files (*.*)|*.*",
                        )
                        .await
                    }
                    FilePickerTarget::RestoreBackup => {
                        crate::os_integration::pick_file_native(
                            "Select Workspace Backup JSON",
                            "JSON Files (*.json)|*.json|All Files (*.*)|*.*",
                        )
                        .await
                    }
                };
                if let Some(path) = chosen {
                    let mut s = lock_state(&state_clone);
                    s.pro.picked_paths.insert(tgt, path);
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
        PendingAction::ToggleSidebar => {
            let mut s = lock_state(state);
            s.pro.show_sidebar = !s.pro.show_sidebar;
            true
        }
        PendingAction::ExportEncryptedWorkspaceBackup { path, passphrase } => {
            let mut s_lock = lock_state(state);
            let backup = youtube_client_lib::WorkspaceBackup::capture_default(false);
            match backup.save_encrypted_to_file(path, passphrase) {
                Ok(()) => s_lock.set_toast(
                    format!("Exported E2EE encrypted sync file to {}", path.display()),
                    false,
                ),
                Err(e) => s_lock.set_toast(format!("Encrypted export failed: {e}"), true),
            }
            true
        }
        PendingAction::MergeWorkspaceSyncFile { path, passphrase } => {
            let mut s_lock = lock_state(state);
            let incoming_res = match passphrase
                .as_deref()
                .map(str::trim)
                .filter(|p| !p.is_empty())
            {
                Some(pw) => youtube_client_lib::WorkspaceBackup::load_encrypted_from_file(path, pw),
                None => youtube_client_lib::WorkspaceBackup::load_from_file(path),
            };
            match incoming_res {
                Ok(incoming) => {
                    let mut local_snap = youtube_client_lib::WorkspaceBackup::capture_default(true);
                    local_snap.merge_with(&incoming);
                    match local_snap.restore_to_default() {
                        Ok(()) => {
                            s_lock.cached_backend = None;
                            s_lock.subscriptions = None;
                            s_lock.new_videos = None;
                            s_lock.playlists = None;
                            s_lock.bookmarks = youtube_client_lib::BookmarkStore::load_from_file(
                                &s_lock.bookmarks_path,
                            );
                            s_lock.watched_video_ids =
                                local_snap.watched_video_ids.into_iter().collect();
                            s_lock.playback_positions = local_snap.playback_positions;
                            s_lock.set_toast(
                                "Cross-device workspace merged (watched, progress, bookmarks & playlists synced)!",
                                false,
                            );
                        }
                        Err(e) => s_lock.set_toast(format!("Sync apply failed: {e}"), true),
                    }
                }
                Err(e) => s_lock.set_toast(format!("Sync load failed: {e}"), true),
            }
            true
        }
        _ => false,
    }
}
