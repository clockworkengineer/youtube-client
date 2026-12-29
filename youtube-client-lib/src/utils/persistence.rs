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

/// Deserialize a JSON file into `T`, returning `None` if missing, unreadable, or invalid.
pub fn read_json_opt<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    let content = std::fs::read_to_string(path).ok()?;
    serde_json::from_str::<T>(&content).ok()
}

/// Deserialize a JSON file into `T`, returning `T::default()` if missing, unreadable, or invalid.
pub fn read_json_or_default<T: serde::de::DeserializeOwned + Default>(path: &Path) -> T {
    read_json_opt(path).unwrap_or_default()
}

/// Load playback progress map (`video_id -> PlaybackProgress`) from a JSON file.
pub fn load_playback_positions_from_file(path: &Path) -> HashMap<String, PlaybackProgress> {
    read_json_or_default(path)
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

/// Aggregated local watch-time insights computed from watch history & completed video IDs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WatchAnalytics {
    pub total_watched_secs: f64,
    pub in_progress_count: usize,
    pub completed_count: usize,
    pub top_channels: Vec<(String, usize)>,
}

/// Compute local watch-time analytics from playback positions and completed video IDs.
pub fn compute_watch_analytics(
    positions: &HashMap<String, PlaybackProgress>,
    watched_ids: &HashSet<String>,
) -> WatchAnalytics {
    let mut total_secs = 0.0_f64;
    let mut channel_counts: HashMap<String, usize> = HashMap::new();
    for prog in positions.values() {
        total_secs += prog.position_secs.max(0.0) as f64;
        if let Some(ref ch) = prog.channel_title {
            let trimmed = ch.trim();
            if !trimmed.is_empty() {
                *channel_counts.entry(trimmed.to_string()).or_insert(0) += 1;
            }
        }
    }
    let mut top_channels: Vec<(String, usize)> = channel_counts.into_iter().collect();
    top_channels.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    top_channels.truncate(3);

    WatchAnalytics {
        total_watched_secs: total_secs,
        in_progress_count: positions.len(),
        completed_count: watched_ids.len(),
        top_channels,
    }
}

/// Export watch progress history to RFC-4180 CSV format.
pub fn export_watch_history_csv(positions: &HashMap<String, PlaybackProgress>) -> String {
    let mut entries: Vec<(&String, &PlaybackProgress)> = positions.iter().collect();
    entries.sort_by_key(|a| std::cmp::Reverse(a.1.updated_at));
    let mut out =
        String::from("video_id,title,channel,position_secs,duration_secs,updated_at,url\n");
    for (vid, p) in entries {
        let esc = |s: &str| {
            if s.contains([',', '"', '\n', '\r']) {
                format!("\"{}\"", s.replace('"', "\"\""))
            } else {
                s.to_string()
            }
        };
        let title = esc(p.title.as_deref().unwrap_or(""));
        let channel = esc(p.channel_title.as_deref().unwrap_or(""));
        out.push_str(&format!(
            "{},{},{},{:.1},{:.1},{},https://www.youtube.com/watch?v={}\n",
            vid, title, channel, p.position_secs, p.duration_secs, p.updated_at, vid
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_watch_analytics_and_csv_export() {
        let mut map = HashMap::new();
        map.insert(
            "dQw4w9WgXcQ".to_string(),
            PlaybackProgress {
                position_secs: 120.0,
                duration_secs: 240.0,
                updated_at: 1000,
                title: Some("Video, One".to_string()),
                channel_title: Some("Rust Channel".to_string()),
                channel_id: None,
                thumbnail_url: None,
            },
        );
        let watched = HashSet::from(["abc123XYZ89".to_string()]);
        let stats = compute_watch_analytics(&map, &watched);
        assert_eq!(stats.in_progress_count, 1);
        assert_eq!(stats.completed_count, 1);
        assert!((stats.total_watched_secs - 120.0).abs() < 0.01);
        assert_eq!(stats.top_channels, vec![("Rust Channel".to_string(), 1)]);

        let csv = export_watch_history_csv(&map);
        assert!(csv.contains("\"Video, One\""));
        assert!(csv.contains("https://www.youtube.com/watch?v=dQw4w9WgXcQ"));
    }
}
