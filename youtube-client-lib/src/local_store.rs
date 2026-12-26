//! # Local Privacy Profile Store (Zero-Account Persistence)
//!
//! Provides thread-safe, atomically persisted local storage for subscriptions,
//! subscription groups/folders, local playlists (including "Watch Later"),
//! and content filter rules — enabling full account-free operation without
//! Google OAuth or YouTube Data API v3 quota.

use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use serde::{Deserialize, Serialize};

use crate::error::{Result, YoutubeError};
use crate::models::{Playlist, Subscription, Video};
use crate::utils::{now_unix_secs, write_json_atomic};

/// Default local playlist ID for Watch Later.
pub const WATCH_LATER_PLAYLIST_ID: &str = "local_watch_later";

pub use crate::feed_filter::FeedFilterRules;

/// A locally stored channel subscription with optional group/folder tags.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalSubscription {
    pub channel_id: String,
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub thumbnail_url: String,
    #[serde(default)]
    pub groups: Vec<String>,
    #[serde(default)]
    pub added_at: u64,
}

impl From<&LocalSubscription> for Subscription {
    fn from(s: &LocalSubscription) -> Self {
        Subscription {
            id: format!("local_sub_{}", s.channel_id),
            title: s.title.clone(),
            description: s.description.clone(),
            channel_id: s.channel_id.clone(),
            thumbnail_url: s.thumbnail_url.clone(),
        }
    }
}

/// A locally stored playlist containing full [`Video`] metadata.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalPlaylist {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub items: Vec<Video>,
    #[serde(default)]
    pub updated_at: u64,
}

impl From<&LocalPlaylist> for Playlist {
    fn from(p: &LocalPlaylist) -> Self {
        let thumbnail_url = p
            .items
            .first()
            .map(|v| v.thumbnail_url.clone())
            .unwrap_or_default();
        Playlist {
            id: p.id.clone(),
            title: p.title.clone(),
            description: p.description.clone(),
            thumbnail_url,
            video_count: p.items.len() as u32,
        }
    }
}

/// Dynamic query specification for an auto-populated Smart Playlist.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmartPlaylistRule {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub unwatched_only: bool,
    #[serde(default)]
    pub in_progress_only: bool,
    #[serde(default)]
    pub keyword: String,
    #[serde(default)]
    pub min_duration_secs: Option<u64>,
    #[serde(default)]
    pub max_duration_secs: Option<u64>,
}

impl SmartPlaylistRule {
    /// Built-in default Smart Playlists for instant productivity.
    pub fn built_in_presets() -> Vec<Self> {
        vec![
            Self {
                id: "smart_quick_unwatched".into(),
                title: "⚡ Quick Unwatched (< 15m)".into(),
                unwatched_only: true,
                in_progress_only: false,
                keyword: String::new(),
                min_duration_secs: Some(61),
                max_duration_secs: Some(900),
            },
            Self {
                id: "smart_longform".into(),
                title: "🎧 Long-Form Talks & Podcasts (> 25m)".into(),
                unwatched_only: false,
                in_progress_only: false,
                keyword: String::new(),
                min_duration_secs: Some(1500),
                max_duration_secs: None,
            },
            Self {
                id: "smart_continue".into(),
                title: "▶ Continue Watching (In Progress)".into(),
                unwatched_only: false,
                in_progress_only: true,
                keyword: String::new(),
                min_duration_secs: None,
                max_duration_secs: None,
            },
        ]
    }

    /// Evaluate this rule against candidate videos and watch state.
    pub fn evaluate(
        &self,
        candidates: &[Video],
        watched_ids: &std::collections::HashSet<String>,
        in_progress_ids: &std::collections::HashSet<String>,
    ) -> Vec<Video> {
        let kw = self.keyword.trim().to_lowercase();
        let mut seen = std::collections::HashSet::new();
        candidates
            .iter()
            .filter(|v| {
                if !seen.insert(v.id.clone()) {
                    return false;
                }
                if self.unwatched_only && watched_ids.contains(&v.id) {
                    return false;
                }
                if self.in_progress_only && !in_progress_ids.contains(&v.id) {
                    return false;
                }
                if !kw.is_empty()
                    && !v.title.to_lowercase().contains(&kw)
                    && !v.channel_title.to_lowercase().contains(&kw)
                {
                    return false;
                }
                if let Some(min_d) = self.min_duration_secs {
                    if min_d > 60 && v.is_short() {
                        return false;
                    }
                    if let Some(d) = v.duration_seconds {
                        if d < min_d {
                            return false;
                        }
                    }
                }
                if let (Some(max_d), Some(d)) = (self.max_duration_secs, v.duration_seconds) {
                    if d > max_d {
                        return false;
                    }
                }
                true
            })
            .cloned()
            .collect()
    }
}

/// Serializable root document for `local_profile.json`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LocalProfileData {
    #[serde(default = "default_profile_name")]
    pub profile_name: String,
    #[serde(default)]
    pub subscriptions: Vec<LocalSubscription>,
    #[serde(default)]
    pub groups: Vec<String>,
    #[serde(default = "default_local_playlists")]
    pub playlists: Vec<LocalPlaylist>,
    #[serde(default = "SmartPlaylistRule::built_in_presets")]
    pub smart_playlists: Vec<SmartPlaylistRule>,
    #[serde(default)]
    pub filter_rules: FeedFilterRules,
}

fn default_profile_name() -> String {
    "Default".to_string()
}

fn default_local_playlists() -> Vec<LocalPlaylist> {
    vec![LocalPlaylist {
        id: WATCH_LATER_PLAYLIST_ID.to_string(),
        title: "Watch Later".to_string(),
        description: "Local queue of videos saved to watch later.".to_string(),
        items: Vec::new(),
        updated_at: now_unix_secs(),
    }]
}

impl Default for LocalProfileData {
    fn default() -> Self {
        Self {
            profile_name: default_profile_name(),
            subscriptions: Vec::new(),
            groups: Vec::new(),
            playlists: default_local_playlists(),
            smart_playlists: SmartPlaylistRule::built_in_presets(),
            filter_rules: FeedFilterRules::default(),
        }
    }
}

/// Thread-safe, disk-backed store for local subscriptions, groups, playlists, and filter rules.
#[derive(Clone)]
pub struct LocalProfileStore {
    path: PathBuf,
    data: Arc<RwLock<LocalProfileData>>,
}

impl LocalProfileStore {
    /// Load a profile store from disk, or initialize a default store if the file does not exist.
    pub fn load_or_new(path: impl Into<PathBuf>) -> Self {
        let path = path.into();
        let data = if path.exists() {
            std::fs::read_to_string(&path)
                .ok()
                .and_then(|s| serde_json::from_str::<LocalProfileData>(&s).ok())
                .unwrap_or_default()
        } else {
            LocalProfileData::default()
        };
        Self {
            path,
            data: Arc::new(RwLock::new(data)),
        }
    }

    /// Load from the active profile path (defaults to `local_profile.json`, or `profiles/<slug>.json`).
    pub fn load_default() -> Self {
        let cfg = crate::config::load_config();
        if let Some(ref prof) = cfg.active_profile {
            let trimmed = prof.trim();
            if !trimmed.is_empty() && !trimmed.eq_ignore_ascii_case("default") {
                return Self::load_profile(trimmed);
            }
        }
        let path = crate::config::resolve_app_data_path("local_profile.json");
        Self::load_or_new(path)
    }

    /// Load or create a named local profile workspace (`profiles/<slug>.json`).
    pub fn load_profile(name: &str) -> Self {
        let slug = crate::utils::sanitize_identifier(name).to_lowercase();
        let rel = format!("profiles/{slug}.json");
        let path = crate::config::resolve_app_data_path(&rel);
        let store = Self::load_or_new(path);
        {
            let mut d = store.write_data();
            d.profile_name = name.trim().to_string();
        }
        store
    }

    /// List all available local profile names (always includes `"Default"`).
    pub fn list_profiles() -> Vec<String> {
        let mut names = vec!["Default".to_string()];
        let dir = crate::config::resolve_app_data_path("profiles");
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("json"))
                {
                    if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                        if !stem.eq_ignore_ascii_case("default") {
                            names.push(stem.to_string());
                        }
                    }
                }
            }
        }
        names.sort();
        names.dedup();
        names
    }

    /// Delete a named non-default local profile workspace file.
    pub fn delete_profile(name: &str) -> Result<()> {
        if name.trim().eq_ignore_ascii_case("default") {
            return Err(YoutubeError::InvalidInput(
                "Cannot delete the Default profile.".to_string(),
            ));
        }
        let slug = crate::utils::sanitize_identifier(name).to_lowercase();
        let path = crate::config::resolve_app_data_path(&format!("profiles/{slug}.json"));
        if path.exists() {
            std::fs::remove_file(&path).map_err(YoutubeError::Io)?;
        }
        Ok(())
    }

    /// Path to the backing JSON file.
    pub fn path(&self) -> &Path {
        &self.path
    }

    fn read_data(&self) -> std::sync::RwLockReadGuard<'_, LocalProfileData> {
        self.data.read().unwrap_or_else(|e| e.into_inner())
    }

    fn write_data(&self) -> std::sync::RwLockWriteGuard<'_, LocalProfileData> {
        self.data.write().unwrap_or_else(|e| e.into_inner())
    }

    /// Persist the current profile state atomically to disk.
    pub fn save(&self) -> Result<()> {
        let snapshot = self.read_data().clone();
        write_json_atomic(&self.path, &snapshot).map_err(YoutubeError::Other)
    }

    // --- Subscriptions ---

    /// List all local subscriptions, optionally filtered by group name.
    pub fn list_subscriptions(&self, group: Option<&str>) -> Vec<Subscription> {
        let data = self.read_data();
        data.subscriptions
            .iter()
            .filter(|s| match group {
                Some(g) if !g.is_empty() => s.groups.iter().any(|sg| sg.eq_ignore_ascii_case(g)),
                _ => true,
            })
            .map(Subscription::from)
            .collect()
    }

    /// Return all subscribed channel IDs, optionally filtered by group name.
    pub fn subscribed_channel_ids(&self, group: Option<&str>) -> Vec<String> {
        let data = self.read_data();
        data.subscriptions
            .iter()
            .filter(|s| match group {
                Some(g) if !g.is_empty() => s.groups.iter().any(|sg| sg.eq_ignore_ascii_case(g)),
                _ => true,
            })
            .map(|s| s.channel_id.clone())
            .collect()
    }

    /// Subscribe to a channel locally (idempotent).
    pub fn subscribe(&self, sub: LocalSubscription) -> Result<()> {
        {
            let mut data = self.write_data();
            if let Some(existing) = data
                .subscriptions
                .iter_mut()
                .find(|s| s.channel_id == sub.channel_id)
            {
                if !sub.title.is_empty() {
                    existing.title = sub.title;
                }
                if !sub.description.is_empty() {
                    existing.description = sub.description;
                }
                if !sub.thumbnail_url.is_empty() {
                    existing.thumbnail_url = sub.thumbnail_url;
                }
                for g in sub.groups {
                    if !existing.groups.iter().any(|eg| eg.eq_ignore_ascii_case(&g)) {
                        existing.groups.push(g);
                    }
                }
            } else {
                data.subscriptions.push(sub);
            }
        }
        self.save()
    }

    /// Unsubscribe from a channel by channel ID or synthetic subscription ID (`local_sub_<channel_id>`).
    pub fn unsubscribe(&self, id_or_channel_id: &str) -> Result<()> {
        let channel_id = id_or_channel_id
            .strip_prefix("local_sub_")
            .unwrap_or(id_or_channel_id);
        {
            let mut data = self.write_data();
            data.subscriptions.retain(|s| s.channel_id != channel_id);
        }
        self.save()
    }

    /// Bulk-import subscriptions (deduplicated by `channel_id`). Returns count of newly added channels.
    pub fn import_subscriptions(
        &self,
        imports: &[crate::importers::SubscriptionImport],
    ) -> Result<usize> {
        let mut added = 0;
        {
            let mut data = self.write_data();
            let now = now_unix_secs();
            for imp in imports {
                if !data
                    .subscriptions
                    .iter()
                    .any(|s| s.channel_id == imp.channel_id)
                {
                    data.subscriptions.push(LocalSubscription {
                        channel_id: imp.channel_id.clone(),
                        title: imp.channel_title.clone(),
                        description: String::new(),
                        thumbnail_url: String::new(),
                        groups: Vec::new(),
                        added_at: now,
                    });
                    added += 1;
                }
            }
        }
        self.save()?;
        Ok(added)
    }

    // --- Subscription Groups ---

    /// List all defined subscription groups.
    pub fn list_groups(&self) -> Vec<String> {
        self.read_data().groups.clone()
    }

    /// Create a new subscription group (case-insensitive deduplication).
    pub fn create_group(&self, name: &str) -> Result<()> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(YoutubeError::InvalidInput(
                "Group name cannot be empty".to_string(),
            ));
        }
        {
            let mut data = self.write_data();
            if !data.groups.iter().any(|g| g.eq_ignore_ascii_case(trimmed)) {
                data.groups.push(trimmed.to_string());
            }
        }
        self.save()
    }

    /// Assign a channel to a subscription group (creating the group if needed).
    pub fn assign_channel_to_group(&self, channel_id: &str, group: &str) -> Result<()> {
        let trimmed = group.trim();
        if trimmed.is_empty() {
            return Ok(());
        }
        {
            let mut data = self.write_data();
            if !data.groups.iter().any(|g| g.eq_ignore_ascii_case(trimmed)) {
                data.groups.push(trimmed.to_string());
            }
            if let Some(sub) = data
                .subscriptions
                .iter_mut()
                .find(|s| s.channel_id == channel_id)
            {
                if !sub.groups.iter().any(|g| g.eq_ignore_ascii_case(trimmed)) {
                    sub.groups.push(trimmed.to_string());
                }
            }
        }
        self.save()
    }

    // --- Local Playlists ---

    /// List all local playlists.
    pub fn list_playlists(&self) -> Vec<Playlist> {
        self.read_data()
            .playlists
            .iter()
            .map(Playlist::from)
            .collect()
    }

    /// List videos in a local playlist.
    pub fn list_playlist_videos(&self, playlist_id: &str) -> Vec<Video> {
        let data = self.read_data();
        data.playlists
            .iter()
            .find(|p| p.id == playlist_id)
            .map(|p| {
                p.items
                    .iter()
                    .cloned()
                    .map(|mut v| {
                        if v.playlist_item_id.is_none() {
                            v.playlist_item_id = Some(format!("{playlist_id}::{}", v.id));
                        }
                        v
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Create a new local playlist.
    pub fn create_playlist(&self, title: &str, description: Option<&str>) -> Result<Playlist> {
        let trimmed = title.trim();
        if trimmed.is_empty() {
            return Err(YoutubeError::InvalidInput(
                "Playlist title cannot be empty".to_string(),
            ));
        }
        let now = now_unix_secs();
        let id = format!(
            "local_pl_{}_{}",
            now,
            crate::utils::sanitize_identifier(trimmed)
        );
        let pl = LocalPlaylist {
            id,
            title: trimmed.to_string(),
            description: description.unwrap_or_default().to_string(),
            items: Vec::new(),
            updated_at: now,
        };
        let out = Playlist::from(&pl);
        {
            let mut data = self.write_data();
            data.playlists.push(pl);
        }
        self.save()?;
        Ok(out)
    }

    /// Update a local playlist's title and/or description.
    pub fn update_playlist(
        &self,
        playlist_id: &str,
        title: &str,
        description: Option<&str>,
    ) -> Result<Playlist> {
        let out = {
            let mut data = self.write_data();
            let pl = data
                .playlists
                .iter_mut()
                .find(|p| p.id == playlist_id)
                .ok_or_else(|| {
                    YoutubeError::Other(format!("Local playlist '{playlist_id}' not found"))
                })?;
            pl.title = title.trim().to_string();
            if let Some(d) = description {
                pl.description = d.to_string();
            }
            pl.updated_at = now_unix_secs();
            Playlist::from(&*pl)
        };
        self.save()?;
        Ok(out)
    }

    /// Delete a local playlist by ID.
    pub fn delete_playlist(&self, playlist_id: &str) -> Result<()> {
        {
            let mut data = self.write_data();
            data.playlists.retain(|p| p.id != playlist_id);
        }
        self.save()
    }

    /// Add a video to a local playlist (deduplicated by `video.id`).
    pub fn add_video_to_playlist(&self, playlist_id: &str, mut video: Video) -> Result<()> {
        {
            let mut data = self.write_data();
            let pl = data
                .playlists
                .iter_mut()
                .find(|p| p.id == playlist_id)
                .ok_or_else(|| {
                    YoutubeError::Other(format!("Local playlist '{playlist_id}' not found"))
                })?;
            if !pl.items.iter().any(|v| v.id == video.id) {
                video.playlist_item_id = Some(format!("{playlist_id}::{}", video.id));
                pl.items.push(video);
                pl.updated_at = now_unix_secs();
            }
        }
        self.save()
    }

    /// Remove a video from a local playlist using its synthetic `playlist_item_id` (`<pl_id>::<vid_id>`).
    pub fn remove_from_playlist(&self, playlist_item_id: &str) -> Result<()> {
        {
            let mut data = self.write_data();
            if let Some((pl_id, vid_id)) = playlist_item_id.split_once("::") {
                if let Some(pl) = data.playlists.iter_mut().find(|p| p.id == pl_id) {
                    pl.items.retain(|v| v.id != vid_id);
                    pl.updated_at = now_unix_secs();
                }
            } else {
                for pl in &mut data.playlists {
                    pl.items
                        .retain(|v| v.playlist_item_id.as_deref() != Some(playlist_item_id));
                }
            }
        }
        self.save()
    }

    // --- Filter Rules ---

    /// List configured Smart Playlists.
    pub fn list_smart_playlists(&self) -> Vec<SmartPlaylistRule> {
        self.read_data().smart_playlists.clone()
    }

    /// Save or clone an entire snapshot of videos into a local playlist (Hybrid Cloud -> Local backup).
    pub fn save_playlist_snapshot(
        &self,
        title: &str,
        description: &str,
        mut videos: Vec<Video>,
    ) -> Result<Playlist> {
        let now = now_unix_secs();
        let id = format!(
            "local_pl_{}_{}",
            now,
            crate::utils::sanitize_identifier(title)
        );
        for v in &mut videos {
            v.playlist_item_id = Some(format!("{id}::{}", v.id));
        }
        let pl = LocalPlaylist {
            id,
            title: title.trim().to_string(),
            description: description.to_string(),
            items: videos,
            updated_at: now,
        };
        let out = Playlist::from(&pl);
        {
            let mut data = self.write_data();
            data.playlists.push(pl);
        }
        self.save()?;
        Ok(out)
    }

    /// Remove duplicate video IDs or empty/unavailable placeholders from a local playlist.
    pub fn deduplicate_playlist(&self, playlist_id: &str) -> Result<usize> {
        let removed = {
            let mut data = self.write_data();
            let pl = data
                .playlists
                .iter_mut()
                .find(|p| p.id == playlist_id)
                .ok_or_else(|| {
                    YoutubeError::Other(format!("Local playlist '{playlist_id}' not found"))
                })?;
            let before = pl.items.len();
            let mut seen = std::collections::HashSet::new();
            pl.items
                .retain(|v| !v.id.trim().is_empty() && seen.insert(v.id.clone()));
            let diff = before.saturating_sub(pl.items.len());
            if diff > 0 {
                pl.updated_at = now_unix_secs();
            }
            diff
        };
        if removed > 0 {
            self.save()?;
        }
        Ok(removed)
    }

    /// Reorder an item inside a local playlist (`from_idx` -> `to_idx`).
    pub fn move_playlist_video(
        &self,
        playlist_id: &str,
        from_idx: usize,
        to_idx: usize,
    ) -> Result<()> {
        {
            let mut data = self.write_data();
            let pl = data
                .playlists
                .iter_mut()
                .find(|p| p.id == playlist_id)
                .ok_or_else(|| {
                    YoutubeError::Other(format!("Local playlist '{playlist_id}' not found"))
                })?;
            if from_idx < pl.items.len() && to_idx < pl.items.len() && from_idx != to_idx {
                let item = pl.items.remove(from_idx);
                pl.items.insert(to_idx, item);
                pl.updated_at = now_unix_secs();
            }
        }
        self.save()
    }

    /// Get the current feed filter rules.
    pub fn filter_rules(&self) -> FeedFilterRules {
        self.read_data().filter_rules.clone()
    }

    /// Update and persist feed filter rules.
    pub fn set_filter_rules(&self, rules: FeedFilterRules) -> Result<()> {
        {
            let mut data = self.write_data();
            data.filter_rules = rules;
        }
        self.save()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn test_local_store_subscriptions_groups_and_playlists() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("local_profile.json");
        let store = LocalProfileStore::load_or_new(&path);

        // Default Watch Later playlist exists
        let pls = store.list_playlists();
        assert_eq!(pls.len(), 1);
        assert_eq!(pls[0].id, WATCH_LATER_PLAYLIST_ID);

        // Subscribe & assign group
        store
            .subscribe(LocalSubscription {
                channel_id: "UC1234567890123456789012".to_string(),
                title: "Rust Channel".to_string(),
                description: "Systems programming".to_string(),
                thumbnail_url: String::new(),
                groups: vec!["Tech".to_string()],
                added_at: 100,
            })
            .unwrap();
        store
            .assign_channel_to_group("UC1234567890123456789012", "Tech")
            .unwrap();

        assert_eq!(store.list_subscriptions(None).len(), 1);
        assert_eq!(store.list_subscriptions(Some("tech")).len(), 1);
        assert_eq!(store.list_subscriptions(Some("Music")).len(), 0);

        // Add video to Watch Later and reload from disk
        let vid = Video::new("dQw4w9WgXcQ", "Test Video", "", "2026-01-01", "", "Rust");
        store
            .add_video_to_playlist(WATCH_LATER_PLAYLIST_ID, vid)
            .unwrap();

        let reloaded = LocalProfileStore::load_or_new(&path);
        assert_eq!(reloaded.list_subscriptions(None).len(), 1);
        let wl_vids = reloaded.list_playlist_videos(WATCH_LATER_PLAYLIST_ID);
        assert_eq!(wl_vids.len(), 1);
        let item_id = wl_vids[0].playlist_item_id.clone().unwrap();
        reloaded.remove_from_playlist(&item_id).unwrap();
        assert!(
            reloaded
                .list_playlist_videos(WATCH_LATER_PLAYLIST_ID)
                .is_empty()
        );
    }

    #[test]
    fn test_feed_filter_rules() {
        let rules = FeedFilterRules {
            hide_shorts: true,
            blocked_keywords: vec!["clickbait".to_string()],
            blocked_channels: vec!["Spam Channel".to_string()],
        };

        let short_vid = Video::new("v1", "Funny clip #shorts", "", "", "", "Creator");
        assert!(rules.should_hide(&short_vid));

        let kw_vid = Video::new("v2", "Ultimate CLICKBAIT title", "", "", "", "Creator");
        assert!(rules.should_hide(&kw_vid));

        let ch_vid = Video::new("v3", "Normal video", "", "", "", "Spam Channel");
        assert!(rules.should_hide(&ch_vid));

        let good_vid = Video::new("v4", "Deep dive into Rust", "", "", "", "Rustacean");
        assert!(!rules.should_hide(&good_vid));
    }
}
