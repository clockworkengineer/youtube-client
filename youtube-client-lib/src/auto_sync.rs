//! Smart Subscription Auto-Download Rules Engine ("Smart Mode" / DVR, SRP).
//!
//! Evaluates user-defined per-channel download rules (polling interval, title keyword filters,
//! duration bounds, audio/video target, and episode retention pruning).

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::models::Video;
use crate::utils::{now_unix_secs, sanitize_filename, write_json_atomic};

/// Automated subscription download rule (comparable to 4K Video Downloader+ Smart Mode).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutoSyncRule {
    pub id: String,
    pub channel_id: String,
    pub channel_title: String,
    pub enabled: bool,
    /// Polling cadence in minutes (minimum 15 minutes).
    pub interval_mins: u64,
    /// Optional case-insensitive required title substring.
    #[serde(default)]
    pub include_keyword: String,
    /// Optional case-insensitive excluded title substring.
    #[serde(default)]
    pub exclude_keyword: String,
    /// Optional minimum duration in seconds (e.g. `65` to skip Shorts).
    #[serde(default)]
    pub min_duration_secs: Option<u64>,
    /// Optional maximum duration in seconds (e.g. `7200` to skip 6-hour VODs).
    #[serde(default)]
    pub max_duration_secs: Option<u64>,
    /// Download as MP3 audio (`true`) or MP4 video (`false`).
    pub is_audio: bool,
    /// Keep at most the latest N downloaded files in this channel's folder (`None` = keep all).
    #[serde(default)]
    pub keep_latest_n: Option<usize>,
    #[serde(default)]
    pub last_checked_unix: u64,
}

impl AutoSyncRule {
    /// Returns `true` if `video` satisfies this rule's keyword and duration constraints.
    pub fn matches_video(&self, video: &Video) -> bool {
        let title_lower = video.title.to_lowercase();
        let inc = self.include_keyword.trim().to_lowercase();
        if !inc.is_empty() && !title_lower.contains(&inc) {
            return false;
        }
        let exc = self.exclude_keyword.trim().to_lowercase();
        if !exc.is_empty() && title_lower.contains(&exc) {
            return false;
        }
        if let Some(min_d) = self.min_duration_secs {
            if min_d >= 60 && video.is_short() {
                return false;
            }
            if let Some(dur) = video.duration_seconds {
                if dur < min_d {
                    return false;
                }
            }
        }
        if let (Some(max_d), Some(dur)) = (self.max_duration_secs, video.duration_seconds) {
            if dur > max_d {
                return false;
            }
        }
        true
    }

    /// Returns `true` when this rule is enabled and due for background polling at `now_unix`.
    pub fn is_due(&self, now_unix: u64) -> bool {
        if !self.enabled {
            return false;
        }
        let interval_secs = self.interval_mins.max(15).saturating_mul(60);
        now_unix.saturating_sub(self.last_checked_unix) >= interval_secs
    }
}

/// Persistent collection of [`AutoSyncRule`]s stored in `auto_sync_rules.json`.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AutoSyncStore {
    #[serde(default)]
    pub rules: Vec<AutoSyncRule>,
}

impl AutoSyncStore {
    pub fn load_from_file(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str::<Self>(&s).ok())
            .unwrap_or_default()
    }

    pub fn save_to_file(&self, path: &Path) -> Result<(), String> {
        write_json_atomic(path, self)
    }

    pub fn add_or_replace(&mut self, rule: AutoSyncRule) {
        if let Some(existing) = self
            .rules
            .iter_mut()
            .find(|r| r.id == rule.id || r.channel_id == rule.channel_id)
        {
            *existing = rule;
        } else {
            self.rules.push(rule);
        }
    }

    pub fn remove(&mut self, rule_id: &str) {
        self.rules.retain(|r| r.id != rule_id);
    }

    pub fn mark_checked(&mut self, rule_id: &str) {
        let now = now_unix_secs();
        if let Some(r) = self.rules.iter_mut().find(|r| r.id == rule_id) {
            r.last_checked_unix = now;
        }
    }
}

/// Enforce `keep_latest_n` retention on a channel's download subdirectory, deleting oldest media files beyond `keep_n`.
pub fn enforce_channel_retention(
    downloads_root: &Path,
    channel_title: &str,
    keep_n: usize,
) -> usize {
    if keep_n == 0 {
        return 0;
    }
    let dir = downloads_root.join(sanitize_filename(channel_title));
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return 0;
    };
    let mut media_files: Vec<(std::time::SystemTime, std::path::PathBuf)> = entries
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            let ext = p.extension()?.to_str()?.to_ascii_lowercase();
            if !matches!(
                ext.as_str(),
                "mp4" | "mkv" | "webm" | "mp3" | "m4a" | "opus"
            ) {
                return None;
            }
            let mtime = e
                .metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .unwrap_or(std::time::SystemTime::UNIX_EPOCH);
            Some((mtime, p))
        })
        .collect();

    if media_files.len() <= keep_n {
        return 0;
    }
    // Sort newest first, remove items past `keep_n`
    media_files.sort_by_key(|a| std::cmp::Reverse(a.0));
    let mut removed = 0usize;
    for (_, old_path) in media_files.into_iter().skip(keep_n) {
        if std::fs::remove_file(old_path).is_ok() {
            removed += 1;
        }
    }
    removed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_auto_sync_rule_matching_and_due_check() {
        let rule = AutoSyncRule {
            id: "r1".into(),
            channel_id: "UC1234567890123456789012".into(),
            channel_title: "Rust Talks".into(),
            enabled: true,
            interval_mins: 60,
            include_keyword: "async".into(),
            exclude_keyword: "short".into(),
            min_duration_secs: Some(120),
            max_duration_secs: Some(3600),
            is_audio: false,
            keep_latest_n: Some(5),
            last_checked_unix: 1_000,
        };

        let good = Video::new("v1", "Rust Async Architecture", "", "", "", "Rust Talks")
            .with_duration(900);
        let excluded =
            Video::new("v2", "Rust Async Short", "", "", "", "Rust Talks").with_duration(45);
        assert!(rule.matches_video(&good));
        assert!(!rule.matches_video(&excluded));
        assert!(rule.is_due(1_000 + 3600));
        assert!(!rule.is_due(1_000 + 600));
    }
}
