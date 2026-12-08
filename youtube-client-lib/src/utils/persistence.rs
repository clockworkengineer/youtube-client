//! Atomic file persistence, playback progress, watch history, and string-set storage.

use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::Path;

/// Playback position and duration metadata for resume-from-last-watched features.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Default)]
pub struct PlaybackProgress {
    /// Playback position in seconds
    pub position_secs: f32,
    /// Total duration in seconds (if known)
    pub duration_secs: f32,
    /// Unix timestamp in seconds when last updated
    pub updated_at: u64,
    /// Optional video title for rich Watch History display
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Optional channel title for rich Watch History display
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel_title: Option<String>,
    /// Optional channel ID for direct channel navigation from History
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel_id: Option<String>,
    /// Optional thumbnail URL for Watch History cards
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail_url: Option<String>,
}

/// An entry representing recorded watch progress for a video.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct HistoryEntry {
    pub video_id: String,
    pub progress: PlaybackProgress,
}

/// Atomically write string content to a file using a synchronized temporary file.
pub fn write_atomic(path: &Path, content: &str) -> Result<(), String> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    if !parent.as_os_str().is_empty() && !parent.exists() {
        let _ = std::fs::create_dir_all(parent);
    }

    let mut temp = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
    temp.write_all(content.as_bytes())
        .map_err(|e| e.to_string())?;
    temp.as_file().sync_all().map_err(|e| e.to_string())?;
    temp.persist(path).map_err(|e| e.to_string())?;

    Ok(())
}

/// Serialize `value` as pretty JSON and write it atomically to `path`.
pub fn write_json_atomic<T: serde::Serialize + ?Sized>(
    path: &Path,
    value: &T,
) -> Result<(), String> {
    let content = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    write_atomic(path, &content)
}

/// Load playback progress map (`video_id -> PlaybackProgress`) from a JSON file.
pub fn load_playback_positions_from_file(path: &Path) -> HashMap<String, PlaybackProgress> {
    if path.exists() {
        if let Ok(content) = std::fs::read_to_string(path) {
            if let Ok(map) = serde_json::from_str::<HashMap<String, PlaybackProgress>>(&content) {
                return map;
            }
        }
    }
    HashMap::new()
}

/// Save playback progress map to a JSON file atomically using a temporary file.
pub fn save_playback_positions_to_file(
    path: &Path,
    positions: &HashMap<String, PlaybackProgress>,
) -> Result<(), String> {
    write_json_atomic(path, positions)
}

/// Load watch history sorted by most recently updated descending.
pub fn get_watch_history(path: &Path) -> Vec<HistoryEntry> {
    let map = load_playback_positions_from_file(path);
    let mut entries: Vec<HistoryEntry> = map
        .into_iter()
        .map(|(video_id, progress)| HistoryEntry { video_id, progress })
        .collect();
    entries.sort_by_key(|a| std::cmp::Reverse(a.progress.updated_at));
    entries
}

/// Remove a single video from the watch history file.
pub fn remove_watch_history_entry(path: &Path, video_id: &str) -> Result<(), String> {
    let mut map = load_playback_positions_from_file(path);
    map.remove(video_id);
    save_playback_positions_to_file(path, &map)
}

/// Clear all entries from the watch history file.
pub fn clear_watch_history(path: &Path) -> Result<(), String> {
    let empty = HashMap::new();
    save_playback_positions_to_file(path, &empty)
}

/// Load a set of strings from a JSON array file.
pub fn load_string_set_from_file(path: &Path) -> HashSet<String> {
    if path.exists() {
        if let Ok(content) = std::fs::read_to_string(path) {
            if let Ok(ids) = serde_json::from_str::<Vec<String>>(&content) {
                return ids.into_iter().collect();
            }
        }
    }
    HashSet::new()
}

/// Save a set of strings to a JSON array file atomically using a temporary file.
pub fn save_string_set_to_file(path: &Path, set: &HashSet<String>) -> Result<(), String> {
    let list: Vec<&String> = set.iter().collect();
    write_json_atomic(path, &list)
}
