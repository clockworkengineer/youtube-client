//! Persistent Resumable Download Queue (`download_queue.rs`, SRP).
//!
//! Persists queued, active, paused, completed, and failed downloads to `download_queue.json`
//! so batch downloads survive application restarts and can be paused/resumed cleanly.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::utils::{now_unix_secs, write_json_atomic};

/// Lifecycle state of a persisted download job.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QueuedDownloadState {
    Queued,
    Downloading,
    Paused,
    Finished,
    Failed,
}

/// Persisted download queue record with custom codec/format & subtitle selection.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueuedDownloadEntry {
    pub video_id: String,
    pub title: String,
    #[serde(default)]
    pub channel_title: String,
    pub is_audio: bool,
    /// Optional explicit yt-dlp format selector (e.g. `"137+140"` or `"bestvideo[vcodec^=av01]+bestaudio"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_format: Option<String>,
    /// Optional subtitle language code to embed/download (e.g. `"en"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitle_lang: Option<String>,
    pub state: QueuedDownloadState,
    pub added_at_unix: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_path: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
}

/// Crash-resilient persistent download queue backed by an atomic JSON store.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct PersistentDownloadQueue {
    #[serde(default)]
    pub entries: Vec<QueuedDownloadEntry>,
}

impl PersistentDownloadQueue {
    /// Load queue from `path`, resetting any interrupted `Downloading` jobs to `Paused` for safe resume.
    pub fn load_from_file(path: &Path) -> Self {
        let mut q = std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str::<Self>(&s).ok())
            .unwrap_or_default();
        for entry in &mut q.entries {
            if entry.state == QueuedDownloadState::Downloading {
                entry.state = QueuedDownloadState::Paused;
            }
        }
        q
    }

    /// Save queue atomically to `path`.
    pub fn save_to_file(&self, path: &Path) -> Result<(), String> {
        write_json_atomic(path, self)
    }

    /// Upsert a download job into the persistent queue.
    #[allow(clippy::too_many_arguments)]
    pub fn upsert(
        &mut self,
        video_id: impl Into<String>,
        title: impl Into<String>,
        channel_title: impl Into<String>,
        is_audio: bool,
        custom_format: Option<String>,
        subtitle_lang: Option<String>,
        state: QueuedDownloadState,
    ) {
        let vid = video_id.into();
        if let Some(existing) = self.entries.iter_mut().find(|e| e.video_id == vid) {
            existing.title = title.into();
            existing.is_audio = is_audio;
            if custom_format.is_some() {
                existing.custom_format = custom_format;
            }
            if subtitle_lang.is_some() {
                existing.subtitle_lang = subtitle_lang;
            }
            existing.state = state;
            existing.last_error = None;
        } else {
            self.entries.push(QueuedDownloadEntry {
                video_id: vid,
                title: title.into(),
                channel_title: channel_title.into(),
                is_audio,
                custom_format,
                subtitle_lang,
                state,
                added_at_unix: now_unix_secs(),
                output_path: None,
                last_error: None,
            });
        }
    }

    /// Mark an item paused.
    pub fn mark_paused(&mut self, video_id: &str) {
        if let Some(e) = self.entries.iter_mut().find(|e| e.video_id == video_id) {
            e.state = QueuedDownloadState::Paused;
        }
    }

    /// Mark an item finished with its saved file path.
    pub fn mark_finished(&mut self, video_id: &str, path: PathBuf) {
        if let Some(e) = self.entries.iter_mut().find(|e| e.video_id == video_id) {
            e.state = QueuedDownloadState::Finished;
            e.output_path = Some(path);
            e.last_error = None;
        }
    }

    /// Mark an item failed with error text.
    pub fn mark_failed(&mut self, video_id: &str, err: String) {
        if let Some(e) = self.entries.iter_mut().find(|e| e.video_id == video_id) {
            e.state = QueuedDownloadState::Failed;
            e.last_error = Some(err);
        }
    }

    /// Remove an entry by video ID.
    pub fn remove(&mut self, video_id: &str) {
        self.entries.retain(|e| e.video_id != video_id);
    }

    /// Return all paused or queued entries eligible for resumption.
    pub fn resumable_entries(&self) -> Vec<QueuedDownloadEntry> {
        self.entries
            .iter()
            .filter(|e| {
                matches!(
                    e.state,
                    QueuedDownloadState::Paused | QueuedDownloadState::Queued
                )
            })
            .cloned()
            .collect()
    }

    /// Remove all finished entries from the queue history.
    pub fn clear_finished(&mut self) {
        self.entries
            .retain(|e| e.state != QueuedDownloadState::Finished);
    }

    /// Remove all failed entries from the queue history.
    pub fn clear_failed(&mut self) {
        self.entries
            .retain(|e| e.state != QueuedDownloadState::Failed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn test_persistent_download_queue_recovery_and_lifecycle() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("download_queue.json");
        let mut q = PersistentDownloadQueue::default();
        q.upsert(
            "dQw4w9WgXcQ",
            "Test Track",
            "Channel",
            false,
            Some("137+140".into()),
            Some("en".into()),
            QueuedDownloadState::Downloading,
        );
        q.save_to_file(&path).unwrap();

        // Reloading turns interrupted `Downloading` into `Paused`
        let loaded = PersistentDownloadQueue::load_from_file(&path);
        assert_eq!(loaded.entries.len(), 1);
        assert_eq!(loaded.entries[0].state, QueuedDownloadState::Paused);
        assert_eq!(loaded.resumable_entries().len(), 1);
    }
}
