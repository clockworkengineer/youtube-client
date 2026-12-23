//! # Unified Media Playback Queue ("Up Next")
//!
//! Manages an ordered playback queue for both audio (Rodio) and video (MPV IPC) streams,
//! supporting Play Next, Append to Queue, Reorder, Previous Track history, and Repeat modes.

use std::collections::VecDeque;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::models::Video;

/// Loop / repeat behavior for the playback queue.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RepeatMode {
    #[default]
    Off,
    One,
    All,
}

impl RepeatMode {
    /// Cycle through `Off -> All -> One -> Off`.
    pub fn cycle(self) -> Self {
        match self {
            Self::Off => Self::All,
            Self::All => Self::One,
            Self::One => Self::Off,
        }
    }

    /// Short display icon/label for UI controls.
    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "🔁 Off",
            Self::All => "🔁 All",
            Self::One => "🔂 One",
        }
    }
}

/// An item scheduled in the unified playback queue.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueueItem {
    pub video_id: String,
    pub title: String,
    #[serde(default)]
    pub channel_title: String,
    #[serde(default)]
    pub thumbnail_url: String,
    /// When `true`, play via in-app Rodio audio; when `false`, stream video via MPV.
    #[serde(default)]
    pub is_audio: bool,
    /// Optional local media file path for offline playback.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_path: Option<PathBuf>,
}

impl QueueItem {
    /// Construct a queue item from a [`Video`] model.
    pub fn from_video(video: &Video, is_audio: bool) -> Self {
        Self {
            video_id: video.id.clone(),
            title: video.title.clone(),
            channel_title: video.channel_title.clone(),
            thumbnail_url: video.thumbnail_url.clone(),
            is_audio,
            local_path: None,
        }
    }
}

/// Ordered playback queue with history stack and repeat semantics.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct PlaybackQueue {
    items: VecDeque<QueueItem>,
    history: Vec<QueueItem>,
    current: Option<QueueItem>,
    repeat_mode: RepeatMode,
}

impl PlaybackQueue {
    /// Create a new empty playback queue.
    pub fn new() -> Self {
        Self::default()
    }

    /// Append an item to the end of the Up Next queue.
    pub fn push_back(&mut self, item: QueueItem) {
        self.items.push_back(item);
    }

    /// Insert an item at the front of the Up Next queue ("Play Next").
    pub fn push_front(&mut self, item: QueueItem) {
        self.items.push_front(item);
    }

    /// Record the currently playing item (pushing any previous current item into history).
    pub fn set_current(&mut self, item: QueueItem) {
        if let Some(prev) = self.current.replace(item) {
            self.history.push(prev);
            if self.history.len() > 100 {
                self.history.remove(0);
            }
        }
    }

    /// Return the currently active queue item, if any.
    pub fn current(&self) -> Option<&QueueItem> {
        self.current.as_ref()
    }

    /// Advance to the next item in the queue, honoring [`RepeatMode`].
    pub fn pop_next(&mut self) -> Option<QueueItem> {
        match self.repeat_mode {
            RepeatMode::One => self.current.clone().or_else(|| {
                let next = self.items.pop_front()?;
                self.current = Some(next.clone());
                Some(next)
            }),
            RepeatMode::All => {
                if let Some(prev) = self.current.take() {
                    self.history.push(prev.clone());
                    self.items.push_back(prev);
                }
                let next = self.items.pop_front()?;
                self.current = Some(next.clone());
                Some(next)
            }
            RepeatMode::Off => {
                let next = self.items.pop_front()?;
                if let Some(prev) = self.current.replace(next.clone()) {
                    self.history.push(prev);
                }
                Some(next)
            }
        }
    }

    /// Go back to the most recently played item in history (re-queuing current at front).
    pub fn pop_previous(&mut self) -> Option<QueueItem> {
        let prev = self.history.pop()?;
        if let Some(curr) = self.current.replace(prev.clone()) {
            self.items.push_front(curr);
        }
        Some(prev)
    }

    /// Remove an item at `index` from the upcoming queue.
    pub fn remove_at(&mut self, index: usize) -> Option<QueueItem> {
        self.items.remove(index)
    }

    /// Move an item one slot earlier in the queue.
    pub fn move_up(&mut self, index: usize) {
        if index > 0 && index < self.items.len() {
            self.items.swap(index - 1, index);
        }
    }

    /// Move an item one slot later in the queue.
    pub fn move_down(&mut self, index: usize) {
        if index + 1 < self.items.len() {
            self.items.swap(index, index + 1);
        }
    }

    /// Clear all upcoming items (does not clear `current`).
    pub fn clear(&mut self) {
        self.items.clear();
    }

    /// Shuffle upcoming items in-place using Fisher-Yates with a time-seeded PRNG.
    pub fn shuffle(&mut self) {
        let len = self.items.len();
        if len <= 1 {
            return;
        }
        let mut seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9E37_79B9_7F4A_7C15)
            ^ (len as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        for i in (1..len).rev() {
            seed = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = seed;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^= z >> 31;
            let j = (z as usize) % (i + 1);
            self.items.swap(i, j);
        }
    }

    /// Load a persisted playback queue from disk, returning an empty queue if missing/invalid.
    pub fn load_from_file(path: &std::path::Path) -> Self {
        if path.exists() {
            if let Ok(content) = std::fs::read_to_string(path) {
                if let Ok(q) = serde_json::from_str::<Self>(&content) {
                    return q;
                }
            }
        }
        Self::new()
    }

    /// Persist the playback queue atomically to disk.
    pub fn save_to_file(&self, path: &std::path::Path) -> Result<(), String> {
        crate::utils::write_json_atomic(path, self)
    }

    /// Slice-like iterator over upcoming queue items.
    pub fn items(&self) -> &VecDeque<QueueItem> {
        &self.items
    }

    /// Number of upcoming items in the queue.
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Returns `true` if there are no upcoming items.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Returns `true` if there is a previous item available in history.
    pub fn has_previous(&self) -> bool {
        !self.history.is_empty()
    }

    /// Current repeat mode.
    pub fn repeat_mode(&self) -> RepeatMode {
        self.repeat_mode
    }

    /// Cycle repeat mode (`Off -> All -> One -> Off`).
    pub fn cycle_repeat_mode(&mut self) -> RepeatMode {
        self.repeat_mode = self.repeat_mode.cycle();
        self.repeat_mode
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_item(id: &str) -> QueueItem {
        QueueItem {
            video_id: id.to_string(),
            title: format!("Title {id}"),
            channel_title: "Channel".to_string(),
            thumbnail_url: String::new(),
            is_audio: true,
            local_path: None,
        }
    }

    #[test]
    fn test_queue_push_pop_and_reorder() {
        let mut q = PlaybackQueue::new();
        q.push_back(sample_item("v1"));
        q.push_back(sample_item("v2"));
        q.push_front(sample_item("v0"));

        assert_eq!(q.len(), 3);
        assert_eq!(q.items()[0].video_id, "v0");

        q.move_down(0);
        assert_eq!(q.items()[0].video_id, "v1");
        assert_eq!(q.items()[1].video_id, "v0");

        let first = q.pop_next().unwrap();
        assert_eq!(first.video_id, "v1");
        let second = q.pop_next().unwrap();
        assert_eq!(second.video_id, "v0");

        // Go back to previous
        let prev = q.pop_previous().unwrap();
        assert_eq!(prev.video_id, "v1");
        assert_eq!(q.items()[0].video_id, "v0");
    }

    #[test]
    fn test_queue_repeat_modes() {
        let mut q = PlaybackQueue::new();
        q.set_current(sample_item("a"));
        q.push_back(sample_item("b"));

        // Repeat All loops a -> b -> a
        assert_eq!(q.cycle_repeat_mode(), RepeatMode::All);
        assert_eq!(q.pop_next().unwrap().video_id, "b");
        assert_eq!(q.pop_next().unwrap().video_id, "a");

        // Repeat One stays on current
        assert_eq!(q.cycle_repeat_mode(), RepeatMode::One);
        assert_eq!(q.pop_next().unwrap().video_id, "a");
        assert_eq!(q.pop_next().unwrap().video_id, "a");
    }
}
