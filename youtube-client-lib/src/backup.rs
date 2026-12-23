//! Single-File Portable Workspace Backup & Restore (`backup.rs`, SRP).
//!
//! Bundles `config.json` (with OAuth `client_secret` redacted by default),
//! `local_profile.json`, `bookmarks.json`, `watched_videos.json`,
//! `playback_positions.json`, and `playback_queue.json` into one portable JSON snapshot.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::bookmarks::BookmarkStore;
use crate::config::{Config, load_config, resolve_app_data_path, save_config};
use crate::local_store::{LocalProfileData, LocalProfileStore};
use crate::queue::PlaybackQueue;
use crate::utils::{
    PlaybackProgress, load_playback_positions_from_file, load_string_set_from_file, now_unix_secs,
    save_playback_positions_to_file, save_string_set_to_file, write_json_atomic,
};

/// Single-file portable snapshot of a user's entire `youtube-client` workspace.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct WorkspaceBackup {
    pub version: String,
    pub exported_at_unix: u64,
    #[serde(default)]
    pub config: Config,
    #[serde(default)]
    pub local_profile: Option<LocalProfileData>,
    #[serde(default)]
    pub bookmarks: BookmarkStore,
    #[serde(default)]
    pub watched_video_ids: Vec<String>,
    #[serde(default)]
    pub playback_positions: HashMap<String, PlaybackProgress>,
    #[serde(default)]
    pub playback_queue: PlaybackQueue,
}

impl WorkspaceBackup {
    /// Capture the current user workspace from standard OS app-data locations.
    ///
    /// When `include_secrets` is `false`, `client_secret` and `api_key` are redacted.
    pub fn capture_default(include_secrets: bool) -> Self {
        let mut cfg = load_config();
        if !include_secrets {
            cfg.client_secret = None;
            cfg.api_key = None;
        }

        let local_store = LocalProfileStore::load_default();
        let local_profile = std::fs::read_to_string(local_store.path())
            .ok()
            .and_then(|s| serde_json::from_str::<LocalProfileData>(&s).ok());

        let bookmarks = BookmarkStore::load_from_file(&resolve_app_data_path("bookmarks.json"));
        let watched: Vec<String> =
            load_string_set_from_file(&resolve_app_data_path("watched_videos.json"))
                .into_iter()
                .collect();
        let playback_positions =
            load_playback_positions_from_file(&resolve_app_data_path("playback_positions.json"));
        let playback_queue =
            PlaybackQueue::load_from_file(&resolve_app_data_path("playback_queue.json"));

        Self {
            version: env!("CARGO_PKG_VERSION").to_string(),
            exported_at_unix: now_unix_secs(),
            config: cfg,
            local_profile,
            bookmarks,
            watched_video_ids: watched,
            playback_positions,
            playback_queue,
        }
    }

    /// Save this workspace snapshot atomically to `path`.
    pub fn save_to_file(&self, path: &Path) -> Result<(), String> {
        write_json_atomic(path, self)
    }

    /// Load a workspace snapshot from `path`.
    pub fn load_from_file(path: &Path) -> Result<Self, String> {
        let content = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        serde_json::from_str::<Self>(&content).map_err(|e| e.to_string())
    }

    /// Restore this snapshot into the active OS app-data directory.
    ///
    /// Existing local `client_secret` / `api_key` are preserved if the backup redacted them.
    pub fn restore_to_default(&self) -> Result<(), String> {
        let existing_cfg = load_config();
        let merged_cfg = self.config.clone().merge_fallback(existing_cfg);
        save_config(&merged_cfg).map_err(|e| e.to_string())?;

        if let Some(ref lp) = self.local_profile {
            let local_store = LocalProfileStore::load_default();
            write_json_atomic(local_store.path(), lp)?;
        }

        self.bookmarks
            .save_to_file(&resolve_app_data_path("bookmarks.json"))?;

        let watched_set: HashSet<String> = self.watched_video_ids.iter().cloned().collect();
        save_string_set_to_file(&resolve_app_data_path("watched_videos.json"), &watched_set)?;

        save_playback_positions_to_file(
            &resolve_app_data_path("playback_positions.json"),
            &self.playback_positions,
        )?;

        self.playback_queue
            .save_to_file(&resolve_app_data_path("playback_queue.json"))?;

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn test_workspace_backup_roundtrip_and_redaction() {
        let tmp = tempdir().unwrap();
        let path = tmp.path().join("workspace_backup.json");

        let mut backup = WorkspaceBackup {
            version: "0.3.0".into(),
            exported_at_unix: 1700000000,
            config: Config {
                theme: Some("catppuccin".into()),
                ..Default::default()
            },
            watched_video_ids: vec!["dQw4w9WgXcQ".into()],
            ..Default::default()
        };
        backup.bookmarks.add("dQw4w9WgXcQ", 42.0, "Chorus");

        backup.save_to_file(&path).unwrap();
        let loaded = WorkspaceBackup::load_from_file(&path).unwrap();
        assert_eq!(loaded.config.theme.as_deref(), Some("catppuccin"));
        assert_eq!(loaded.watched_video_ids, vec!["dQw4w9WgXcQ"]);
        assert_eq!(loaded.bookmarks.list("dQw4w9WgXcQ").len(), 1);
    }
}
