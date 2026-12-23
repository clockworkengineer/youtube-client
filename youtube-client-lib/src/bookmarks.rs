//! Personal Timestamp Bookmarks & Video Notes (`bookmarks.json`) (SRP).

use std::collections::HashMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::utils::{format_time_mmss, now_unix_secs, write_json_atomic};

/// A user-saved timestamp bookmark and optional note on a YouTube video.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VideoBookmark {
    pub position_secs: f32,
    pub label: String,
    pub created_at: u64,
}

/// Persistent store mapping `video_id -> Vec<VideoBookmark>`.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct BookmarkStore {
    #[serde(default)]
    pub entries: HashMap<String, Vec<VideoBookmark>>,
}

impl BookmarkStore {
    /// Load bookmarks from `path`, returning an empty store if missing or invalid.
    pub fn load_from_file(path: &Path) -> Self {
        if path.exists() {
            if let Ok(content) = std::fs::read_to_string(path) {
                if let Ok(store) = serde_json::from_str::<Self>(&content) {
                    return store;
                }
            }
        }
        Self::default()
    }

    /// Persist bookmarks atomically to `path`.
    pub fn save_to_file(&self, path: &Path) -> Result<(), String> {
        write_json_atomic(path, self)
    }

    /// Add a timestamp bookmark for `video_id` and keep bookmarks sorted by timestamp.
    pub fn add(
        &mut self,
        video_id: impl Into<String>,
        position_secs: f32,
        label: impl Into<String>,
    ) {
        let label_str = label.into();
        let trimmed = label_str.trim();
        let final_label = if trimmed.is_empty() {
            format!("Bookmark at {}", format_time_mmss(position_secs))
        } else {
            trimmed.to_string()
        };
        let list = self.entries.entry(video_id.into()).or_default();
        list.push(VideoBookmark {
            position_secs: position_secs.max(0.0),
            label: final_label,
            created_at: now_unix_secs(),
        });
        list.sort_by(|a, b| {
            a.position_secs
                .partial_cmp(&b.position_secs)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
    }

    /// Remove a bookmark by index for `video_id`.
    pub fn remove(&mut self, video_id: &str, index: usize) -> Option<VideoBookmark> {
        let list = self.entries.get_mut(video_id)?;
        if index < list.len() {
            let removed = list.remove(index);
            if list.is_empty() {
                self.entries.remove(video_id);
            }
            Some(removed)
        } else {
            None
        }
    }

    /// List bookmarks for `video_id`.
    pub fn list(&self, video_id: &str) -> &[VideoBookmark] {
        self.entries.get(video_id).map(Vec::as_slice).unwrap_or(&[])
    }

    /// Export a video's bookmarks as clean Markdown notes.
    pub fn export_markdown(&self, video_id: &str, video_title: &str) -> String {
        let mut out = format!("# {video_title}\n\nhttps://www.youtube.com/watch?v={video_id}\n\n");
        for bm in self.list(video_id) {
            let secs = bm.position_secs.max(0.0) as u64;
            out.push_str(&format!(
                "- [{}](https://www.youtube.com/watch?v={video_id}&t={secs}s) — {}\n",
                format_time_mmss(bm.position_secs),
                bm.label
            ));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn test_bookmark_store_crud_sort_and_markdown() {
        let tmp = tempdir().unwrap();
        let path = tmp.path().join("bookmarks.json");

        let mut store = BookmarkStore::default();
        store.add("vid12345678", 125.0, "Benchmarks");
        store.add("vid12345678", 30.0, "Intro");
        store.add("vid12345678", 65.0, "   ");

        let list = store.list("vid12345678");
        assert_eq!(list.len(), 3);
        assert_eq!(list[0].label, "Intro");
        assert_eq!(list[1].label, "Bookmark at 01:05");
        assert_eq!(list[2].label, "Benchmarks");

        let md = store.export_markdown("vid12345678", "Rust Deep Dive");
        assert!(md.contains("# Rust Deep Dive"));
        assert!(md.contains("[00:30]"));
        assert!(md.contains("t=125s"));

        store.save_to_file(&path).unwrap();
        let reloaded = BookmarkStore::load_from_file(&path);
        assert_eq!(reloaded.list("vid12345678").len(), 3);

        let mut reloaded = reloaded;
        assert!(reloaded.remove("vid12345678", 1).is_some());
        assert_eq!(reloaded.list("vid12345678").len(), 2);
    }
}
