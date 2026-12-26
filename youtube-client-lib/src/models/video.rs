/// Live broadcast or scheduled premiere state for a [`Video`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LiveBroadcastStatus {
    #[default]
    None,
    Live,
    Upcoming,
}

impl LiveBroadcastStatus {
    pub fn from_api_str(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "live" => Some(Self::Live),
            "upcoming" => Some(Self::Upcoming),
            "none" | "" => None,
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Video {
    pub id: String,
    pub title: String,
    pub description: String,
    pub published_at: String,
    pub thumbnail_url: String,
    pub channel_title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub playlist_item_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_seconds: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view_count: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live_status: Option<LiveBroadcastStatus>,
}

impl Video {
    /// Create a standard Video instance without an associated playlist item ID.
    pub fn new(
        id: impl Into<String>,
        title: impl Into<String>,
        description: impl Into<String>,
        published_at: impl Into<String>,
        thumbnail_url: impl Into<String>,
        channel_title: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            description: description.into(),
            published_at: published_at.into(),
            thumbnail_url: thumbnail_url.into(),
            channel_title: channel_title.into(),
            playlist_item_id: None,
            channel_id: None,
            duration_seconds: None,
            view_count: None,
            live_status: None,
        }
    }

    /// Attach a channel ID to this video.
    pub fn with_channel_id(mut self, channel_id: impl Into<String>) -> Self {
        let cid = channel_id.into();
        if !cid.is_empty() {
            self.channel_id = Some(cid);
        }
        self
    }

    /// Attach duration in seconds.
    pub fn with_duration(mut self, duration_seconds: u64) -> Self {
        if duration_seconds > 0 {
            self.duration_seconds = Some(duration_seconds);
        }
        self
    }

    /// Attach view count.
    pub fn with_view_count(mut self, view_count: u64) -> Self {
        self.view_count = Some(view_count);
        self
    }

    /// Attach live broadcast / premiere status.
    pub fn with_live_status(mut self, status: Option<LiveBroadcastStatus>) -> Self {
        self.live_status = status.filter(|s| *s != LiveBroadcastStatus::None);
        self
    }

    /// Returns `true` if this video appears to be a YouTube Short (<= 60s or `#shorts` tag).
    pub fn is_short(&self) -> bool {
        if matches!(
            self.live_status,
            Some(LiveBroadcastStatus::Live | LiveBroadcastStatus::Upcoming)
        ) {
            return false;
        }
        if let Some(d) = self.duration_seconds {
            if d > 0 && d <= 60 {
                return true;
            }
        }
        let lower = self.title.to_ascii_lowercase();
        lower.contains("#shorts") || lower.contains("#short")
    }

    /// Format `duration_seconds` as `MM:SS` or `H:MM:SS` when known.
    pub fn formatted_duration(&self) -> Option<String> {
        self.duration_seconds
            .filter(|&d| d > 0)
            .map(crate::models::VideoDetails::format_duration)
    }
}
