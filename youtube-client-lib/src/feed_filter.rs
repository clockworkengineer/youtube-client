//! Content filtering rules applied to feeds and search results (SRP).

use serde::{Deserialize, Serialize};

use crate::models::Video;

/// Content filtering rules applied to feeds and search results.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedFilterRules {
    /// Hide YouTube Shorts (videos <= 60s or containing `#shorts`).
    #[serde(default)]
    pub hide_shorts: bool,
    /// Hide videos whose title or channel matches any of these case-insensitive keywords.
    #[serde(default)]
    pub blocked_keywords: Vec<String>,
    /// Hide videos from these channel IDs or channel names.
    #[serde(default)]
    pub blocked_channels: Vec<String>,
}

impl FeedFilterRules {
    /// Returns `true` if a video should be hidden based on the configured rules.
    pub fn should_hide(&self, video: &Video) -> bool {
        let title_lower = video.title.to_lowercase();
        let channel_lower = video.channel_title.to_lowercase();

        if self.hide_shorts
            && (title_lower.contains("#shorts")
                || title_lower.contains("#short")
                || video.description.to_lowercase().contains("#shorts"))
        {
            return true;
        }

        for kw in &self.blocked_keywords {
            let k = kw.trim().to_lowercase();
            if !k.is_empty() && (title_lower.contains(&k) || channel_lower.contains(&k)) {
                return true;
            }
        }

        for ch in &self.blocked_channels {
            let c = ch.trim().to_lowercase();
            if !c.is_empty() && channel_lower == c {
                return true;
            }
        }

        false
    }
}
