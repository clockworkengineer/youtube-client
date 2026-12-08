//! # Zero-Quota Local Privacy Backend (`LocalPrivacyBackend`)
//!
//! Enables full account-free, zero-Google-API-quota usage of `youtube-client`:
//! - **Subscriptions & Groups:** Stored locally in [`LocalProfileStore`] (`local_profile.json`)
//! - **Playlists (incl. Watch Later):** Stored locally in [`LocalProfileStore`]
//! - **Channel Uploads & Subscription Feed:** Fetched via public Atom/RSS feeds (0 quota)
//! - **Search, Video Details & Comments:** Fetched via configurable Invidious API or `yt-dlp` JSON extraction (0 quota)
//! - **Dislikes:** Enriched via Return YouTube Dislike (RYD) public API

use std::path::Path;
use std::sync::Arc;

use reqwest::Client;

use crate::download::{DownloadOptions, DownloadProgress, download_video_with_options};
use crate::error::{Result, YoutubeError};
use crate::local_store::{LocalProfileStore, LocalSubscription};
use crate::models::{
    ChannelDetails, Comment, Page, Playlist, SearchFilter, SearchOrder, Subscription, Video,
    VideoDetails,
};
use crate::rss::fetch_channel_videos_via_rss;
use crate::traits::{
    CommentService, MediaDownloader, PlaylistService, SubscriptionService, VideoService,
};
use crate::utils::{
    default_http_client, fetch_dislike_count, is_valid_channel_id, is_valid_video_id,
};

/// Account-free, zero-quota YouTube backend powered by local storage, RSS feeds,
/// optional Invidious instances, and `yt-dlp` JSON metadata extraction.
#[derive(Clone)]
pub struct LocalPrivacyBackend {
    store: LocalProfileStore,
    http_client: Client,
    invidious_instance: Option<String>,
}

impl LocalPrivacyBackend {
    /// Create a new local privacy backend using the provided [`LocalProfileStore`].
    pub fn new(store: LocalProfileStore) -> Self {
        let cfg = crate::config::load_config();
        Self {
            store,
            http_client: default_http_client(),
            invidious_instance: cfg
                .invidious_instance
                .filter(|s| !s.trim().is_empty())
                .map(|s| s.trim_end_matches('/').to_string()),
        }
    }

    /// Create a new local privacy backend backed by the default OS app data file.
    pub fn load_default() -> Self {
        Self::new(LocalProfileStore::load_default())
    }

    /// Configure an optional Invidious API base URL (e.g. `https://inv.nadeko.net`).
    pub fn with_invidious_instance(mut self, url: impl Into<String>) -> Self {
        let trimmed = url.into().trim().trim_end_matches('/').to_string();
        if !trimmed.is_empty() {
            self.invidious_instance = Some(trimmed);
        }
        self
    }

    /// Access the underlying [`LocalProfileStore`].
    pub fn store(&self) -> &LocalProfileStore {
        &self.store
    }

    /// Access the shared HTTP client.
    pub fn http_client(&self) -> &Client {
        &self.http_client
    }

    /// Fetch channel metadata (title, description, thumbnail) using public RSS feed.
    pub async fn get_channel_details(&self, channel_id: &str) -> Result<ChannelDetails> {
        if !is_valid_channel_id(channel_id) {
            return Err(YoutubeError::InvalidInput(format!(
                "Invalid channel ID '{channel_id}'"
            )));
        }

        // Try local store first for known title/thumbnail
        let local_sub = self
            .store
            .list_subscriptions(None)
            .into_iter()
            .find(|s| s.channel_id == channel_id);

        let rss_videos = fetch_channel_videos_via_rss(&self.http_client, channel_id)
            .await
            .unwrap_or_default();

        let title = local_sub
            .as_ref()
            .map(|s| s.title.clone())
            .filter(|t| !t.is_empty())
            .or_else(|| rss_videos.first().map(|v| v.channel_title.clone()))
            .unwrap_or_else(|| channel_id.to_string());

        let description = local_sub
            .as_ref()
            .map(|s| s.description.clone())
            .unwrap_or_default();

        let thumbnail_url = local_sub
            .as_ref()
            .map(|s| s.thumbnail_url.clone())
            .filter(|t| !t.is_empty())
            .or_else(|| rss_videos.first().map(|v| v.thumbnail_url.clone()))
            .unwrap_or_default();

        Ok(ChannelDetails {
            id: channel_id.to_string(),
            title,
            description,
            custom_url: None,
            thumbnail_url,
            subscriber_count: 0,
            video_count: rss_videos.len() as u64,
            view_count: 0,
        })
    }

    /// Download media via `yt-dlp` with full options and progress callback.
    pub async fn download_video_with_options<F>(
        &self,
        video_id: &str,
        output_path: &Path,
        options: &DownloadOptions,
        progress_callback: F,
    ) -> Result<()>
    where
        F: Fn(DownloadProgress) + Send + Sync + 'static,
    {
        download_video_with_options(video_id, output_path, options, progress_callback).await
    }

    /// Helper to run `yt-dlp --dump-single-json` and parse the resulting JSON value.
    async fn run_ytdlp_json(args: &[&str]) -> Result<serde_json::Value> {
        let mut cmd = tokio::process::Command::new("yt-dlp");
        cmd.arg("--dump-single-json").arg("--no-warnings");
        for a in args {
            cmd.arg(a);
        }

        #[cfg(windows)]
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW

        let output = match cmd.output().await {
            Ok(out) => out,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Err(YoutubeError::YtDlpMissing(e.to_string()));
            }
            Err(e) => return Err(YoutubeError::Io(e)),
        };

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(YoutubeError::Other(format!(
                "yt-dlp metadata extraction failed: {}",
                stderr.trim()
            )));
        }

        serde_json::from_slice::<serde_json::Value>(&output.stdout)
            .map_err(|e| YoutubeError::Other(format!("Failed to parse yt-dlp JSON metadata: {e}")))
    }

    /// Search YouTube via Invidious API if configured.
    async fn search_via_invidious(
        &self,
        instance: &str,
        query: &str,
        limit: u32,
    ) -> Option<Vec<Video>> {
        let resp = self
            .http_client
            .get(format!("{instance}/api/v1/search"))
            .query(&[("q", query), ("type", "video")])
            .send()
            .await
            .ok()?;

        if !resp.status().is_success() {
            return None;
        }

        let items = resp.json::<Vec<serde_json::Value>>().await.ok()?;
        let videos: Vec<Video> = items
            .into_iter()
            .take(limit as usize)
            .filter_map(|v| {
                let id = v.get("videoId")?.as_str()?.to_string();
                let title = v.get("title")?.as_str()?.to_string();
                let description = v
                    .get("description")
                    .and_then(|d| d.as_str())
                    .unwrap_or_default()
                    .to_string();
                let channel_title = v
                    .get("author")
                    .and_then(|a| a.as_str())
                    .unwrap_or_default()
                    .to_string();
                let published_at = v
                    .get("publishedText")
                    .and_then(|p| p.as_str())
                    .unwrap_or_default()
                    .to_string();
                let thumbnail_url = format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg");
                Some(Video::new(
                    id,
                    title,
                    description,
                    published_at,
                    thumbnail_url,
                    channel_title,
                ))
            })
            .collect();

        if videos.is_empty() {
            None
        } else {
            Some(videos)
        }
    }

    /// Parse a yt-dlp flat-playlist search JSON response into a list of [`Video`] items.
    pub fn parse_ytdlp_search_json(val: &serde_json::Value) -> Vec<Video> {
        let Some(entries) = val.get("entries").and_then(|e| e.as_array()) else {
            return Vec::new();
        };

        entries
            .iter()
            .filter_map(|entry| {
                let id = entry.get("id").and_then(|v| v.as_str())?.to_string();
                if id.is_empty() {
                    return None;
                }
                let title = entry
                    .get("title")
                    .and_then(|v| v.as_str())
                    .unwrap_or(&id)
                    .to_string();
                let description = entry
                    .get("description")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string();
                let channel_title = entry
                    .get("channel")
                    .or_else(|| entry.get("uploader"))
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string();
                let published_at = entry
                    .get("upload_date")
                    .and_then(|v| v.as_str())
                    .map(format_yyyymmdd_to_iso)
                    .unwrap_or_default();
                let thumbnail_url = entry
                    .get("thumbnails")
                    .and_then(|t| t.as_array())
                    .and_then(|arr| arr.last())
                    .and_then(|t| t.get("url"))
                    .and_then(|u| u.as_str())
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg"));

                Some(Video::new(
                    id,
                    title,
                    description,
                    published_at,
                    thumbnail_url,
                    channel_title,
                ))
            })
            .collect()
    }

    /// Parse a yt-dlp single-video JSON payload into [`VideoDetails`].
    pub fn parse_ytdlp_video_details(
        val: &serde_json::Value,
        dislike_count: Option<u64>,
    ) -> Result<VideoDetails> {
        let id = val
            .get("id")
            .and_then(|v| v.as_str())
            .ok_or_else(|| YoutubeError::Other("Missing video ID in yt-dlp output".to_string()))?
            .to_string();
        let title = val
            .get("title")
            .and_then(|v| v.as_str())
            .unwrap_or(&id)
            .to_string();
        let description = val
            .get("description")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        let published_at = val
            .get("upload_date")
            .and_then(|v| v.as_str())
            .map(format_yyyymmdd_to_iso)
            .unwrap_or_default();
        let channel_id = val
            .get("channel_id")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        let channel_title = val
            .get("channel")
            .or_else(|| val.get("uploader"))
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        let thumbnail_url = val
            .get("thumbnail")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg"));
        let view_count = val.get("view_count").and_then(|v| v.as_u64()).unwrap_or(0);
        let like_count = val.get("like_count").and_then(|v| v.as_u64()).unwrap_or(0);
        let comment_count = val
            .get("comment_count")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let duration_seconds = val
            .get("duration")
            .and_then(|v| v.as_u64().or_else(|| v.as_f64().map(|f| f as u64)))
            .unwrap_or(0);
        let duration_formatted = VideoDetails::format_duration(duration_seconds);
        let tags = val
            .get("tags")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|t| t.as_str().map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_default();

        Ok(VideoDetails {
            id,
            title,
            description,
            published_at,
            channel_id,
            channel_title,
            thumbnail_url,
            view_count,
            like_count,
            comment_count,
            duration_seconds,
            duration_formatted,
            tags,
            dislike_count,
        })
    }
}

fn format_yyyymmdd_to_iso(s: &str) -> String {
    if s.len() == 8 && s.chars().all(|c| c.is_ascii_digit()) {
        format!("{}-{}-{}T00:00:00Z", &s[0..4], &s[4..6], &s[6..8])
    } else {
        s.to_string()
    }
}

impl SubscriptionService for LocalPrivacyBackend {
    async fn list_subscriptions(&self, max_results: u32) -> Result<Vec<Subscription>> {
        let mut subs = self.store.list_subscriptions(None);
        if max_results > 0 && subs.len() > max_results as usize {
            subs.truncate(max_results as usize);
        }
        Ok(subs)
    }

    async fn subscribe_to_channel(&self, channel_id: &str) -> Result<()> {
        if !is_valid_channel_id(channel_id) {
            return Err(YoutubeError::InvalidInput(format!(
                "Invalid channel ID '{channel_id}'"
            )));
        }
        let details = self.get_channel_details(channel_id).await.ok();
        let title = details
            .as_ref()
            .map(|d| d.title.clone())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| channel_id.to_string());
        let thumbnail_url = details
            .as_ref()
            .map(|d| d.thumbnail_url.clone())
            .unwrap_or_default();

        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();

        self.store.subscribe(LocalSubscription {
            channel_id: channel_id.to_string(),
            title,
            description: String::new(),
            thumbnail_url,
            groups: Vec::new(),
            added_at: now,
        })
    }

    async fn unsubscribe_from_channel(&self, subscription_id: &str) -> Result<()> {
        self.store.unsubscribe(subscription_id)
    }
}

impl PlaylistService for LocalPrivacyBackend {
    async fn list_playlists(&self, max_results: u32) -> Result<Vec<Playlist>> {
        let mut pls = self.store.list_playlists();
        if max_results > 0 && pls.len() > max_results as usize {
            pls.truncate(max_results as usize);
        }
        Ok(pls)
    }

    async fn list_playlist_videos(
        &self,
        playlist_id: &str,
        max_results: u32,
    ) -> Result<Vec<Video>> {
        let mut vids = self.store.list_playlist_videos(playlist_id);
        if max_results > 0 && vids.len() > max_results as usize {
            vids.truncate(max_results as usize);
        }
        Ok(vids)
    }

    async fn add_to_playlist(&self, playlist_id: &str, video_id: &str) -> Result<()> {
        if !is_valid_video_id(video_id) {
            return Err(YoutubeError::InvalidInput(format!(
                "Invalid video ID '{video_id}'"
            )));
        }
        // Enrich metadata if possible, otherwise store minimal placeholder
        let video = match self.fetch_video_details(video_id).await {
            Ok(d) => Video::new(
                d.id,
                d.title,
                d.description,
                d.published_at,
                d.thumbnail_url,
                d.channel_title,
            ),
            Err(_) => Video::new(
                video_id,
                format!("YouTube Video ({video_id})"),
                "",
                "",
                format!("https://i.ytimg.com/vi/{video_id}/hqdefault.jpg"),
                "",
            ),
        };
        self.store.add_video_to_playlist(playlist_id, video)
    }

    async fn remove_from_playlist(&self, playlist_item_id: &str) -> Result<()> {
        self.store.remove_from_playlist(playlist_item_id)
    }

    async fn create_playlist(&self, title: &str, description: Option<&str>) -> Result<Playlist> {
        self.store.create_playlist(title, description)
    }

    async fn update_playlist(
        &self,
        playlist_id: &str,
        title: &str,
        description: Option<&str>,
    ) -> Result<Playlist> {
        self.store.update_playlist(playlist_id, title, description)
    }

    async fn delete_playlist(&self, playlist_id: &str) -> Result<()> {
        self.store.delete_playlist(playlist_id)
    }
}

impl VideoService for LocalPrivacyBackend {
    async fn list_videos(&self, channel_id: &str, max_results: u32) -> Result<Vec<Video>> {
        let mut videos = fetch_channel_videos_via_rss(&self.http_client, channel_id)
            .await
            .map_err(YoutubeError::Other)?;
        let rules = self.store.filter_rules();
        videos.retain(|v| !rules.should_hide(v));
        if max_results > 0 && videos.len() > max_results as usize {
            videos.truncate(max_results as usize);
        }
        Ok(videos)
    }

    async fn search_videos(&self, query: &str, max_results: u32) -> Result<Vec<Video>> {
        self.search_videos_with_filter(query, max_results, None)
            .await
    }

    async fn search_videos_with_filter(
        &self,
        query: &str,
        max_results: u32,
        filter: Option<&SearchFilter>,
    ) -> Result<Vec<Video>> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return Ok(Vec::new());
        }
        let limit = max_results.clamp(1, 50);

        // 1. Try configured Invidious instance first if set
        if let Some(ref instance) = self.invidious_instance {
            if let Some(mut vids) = self.search_via_invidious(instance, trimmed, limit).await {
                let rules = self.store.filter_rules();
                vids.retain(|v| !rules.should_hide(v));
                return Ok(vids);
            }
        }

        // 2. Zero-quota yt-dlp flat search extraction
        let prefix = match filter.and_then(|f| f.order) {
            Some(SearchOrder::Date) => format!("ytsearchdate{limit}:{trimmed}"),
            _ => format!("ytsearch{limit}:{trimmed}"),
        };
        let val = Self::run_ytdlp_json(&["--flat-playlist", "--", &prefix]).await?;
        let mut videos = Self::parse_ytdlp_search_json(&val);
        let rules = self.store.filter_rules();
        videos.retain(|v| !rules.should_hide(v));
        Ok(videos)
    }

    async fn rate_video(&self, _video_id: &str, _rating: &str) -> Result<()> {
        Err(YoutubeError::AuthenticationRequired(
            "Rating videos on YouTube requires signing in with a Google account.".to_string(),
        ))
    }

    async fn fetch_video_details(&self, video_id: &str) -> Result<VideoDetails> {
        if !is_valid_video_id(video_id) {
            return Err(YoutubeError::InvalidInput(format!(
                "Invalid video ID '{video_id}'"
            )));
        }
        let url = format!("https://www.youtube.com/watch?v={video_id}");
        let args = ["--no-playlist", "--", url.as_str()];
        let (json_res, dislikes) =
            tokio::join!(Self::run_ytdlp_json(&args), fetch_dislike_count(video_id));
        let val = json_res?;
        Self::parse_ytdlp_video_details(&val, dislikes)
    }

    async fn get_videos_batch(&self, video_ids: &[&str]) -> Result<Vec<VideoDetails>> {
        let mut out = Vec::with_capacity(video_ids.len());
        for &vid in video_ids {
            if let Ok(details) = self.fetch_video_details(vid).await {
                out.push(details);
            }
        }
        Ok(out)
    }
}

impl CommentService for LocalPrivacyBackend {
    async fn fetch_comments(&self, video_id: &str) -> Result<Vec<Comment>> {
        let page = self.fetch_comments_page(video_id, 20, None).await?;
        Ok(page.items)
    }

    async fn fetch_comments_page(
        &self,
        video_id: &str,
        max_results: u32,
        _page_token: Option<&str>,
    ) -> Result<Page<Comment>> {
        if !is_valid_video_id(video_id) {
            return Err(YoutubeError::InvalidInput(format!(
                "Invalid video ID '{video_id}'"
            )));
        }

        // Try Invidious comments API if configured
        if let Some(ref instance) = self.invidious_instance {
            if let Ok(resp) = self
                .http_client
                .get(format!("{instance}/api/v1/comments/{video_id}"))
                .send()
                .await
            {
                if resp.status().is_success() {
                    if let Ok(val) = resp.json::<serde_json::Value>().await {
                        if let Some(arr) = val.get("comments").and_then(|c| c.as_array()) {
                            let comments: Vec<Comment> = arr
                                .iter()
                                .take(max_results as usize)
                                .filter_map(|c| {
                                    Some(Comment {
                                        author_name: c
                                            .get("author")
                                            .and_then(|v| v.as_str())
                                            .unwrap_or("Unknown")
                                            .to_string(),
                                        author_thumbnail: String::new(),
                                        text_display: c
                                            .get("content")
                                            .and_then(|v| v.as_str())?
                                            .to_string(),
                                        like_count: c
                                            .get("likeCount")
                                            .and_then(|v| v.as_u64())
                                            .unwrap_or(0)
                                            as u32,
                                        published_at: c
                                            .get("publishedText")
                                            .and_then(|v| v.as_str())
                                            .unwrap_or_default()
                                            .to_string(),
                                    })
                                })
                                .collect();
                            return Ok(Page::new(comments, None));
                        }
                    }
                }
            }
        }

        // Fallback: return empty page cleanly without failing details view when no Invidious instance is configured
        Ok(Page::new(Vec::new(), None))
    }

    async fn post_comment(&self, _video_id: &str, _text: &str) -> Result<Comment> {
        Err(YoutubeError::AuthenticationRequired(
            "Posting comments on YouTube requires signing in with a Google account.".to_string(),
        ))
    }
}

impl MediaDownloader for LocalPrivacyBackend {
    async fn download_media(
        &self,
        video_id: &str,
        output_path: &Path,
        progress_cb: Box<dyn Fn(&str) + Send + Sync>,
    ) -> Result<()> {
        let cb = Arc::new(progress_cb);
        download_video_with_options(
            video_id,
            output_path,
            &DownloadOptions::default(),
            move |prog| {
                cb(&prog.raw_message);
            },
        )
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn test_parse_ytdlp_search_json() {
        let sample = serde_json::json!({
            "entries": [
                {
                    "id": "dQw4w9WgXcQ",
                    "title": "Rust Async Deep Dive",
                    "channel": "Rust Lang",
                    "upload_date": "20260315",
                    "description": "Async patterns"
                }
            ]
        });
        let videos = LocalPrivacyBackend::parse_ytdlp_search_json(&sample);
        assert_eq!(videos.len(), 1);
        assert_eq!(videos[0].id, "dQw4w9WgXcQ");
        assert_eq!(videos[0].title, "Rust Async Deep Dive");
        assert_eq!(videos[0].channel_title, "Rust Lang");
        assert_eq!(videos[0].published_at, "2026-03-15T00:00:00Z");
    }

    #[test]
    fn test_parse_ytdlp_video_details() {
        let sample = serde_json::json!({
            "id": "abc123xyz89",
            "title": "Sample Video",
            "description": "Hello world",
            "upload_date": "20260401",
            "channel_id": "UC_test123",
            "channel": "Test Channel",
            "view_count": 12345,
            "like_count": 678,
            "comment_count": 42,
            "duration": 185,
            "tags": ["rust", "youtube"]
        });
        let details = LocalPrivacyBackend::parse_ytdlp_video_details(&sample, Some(12)).unwrap();
        assert_eq!(details.id, "abc123xyz89");
        assert_eq!(details.view_count, 12345);
        assert_eq!(details.dislike_count, Some(12));
        assert_eq!(details.duration_formatted, "3:05");
        assert_eq!(details.tags, vec!["rust", "youtube"]);
    }

    #[tokio::test]
    async fn test_local_backend_playlists_and_subscriptions() {
        let dir = tempdir().unwrap();
        let store = LocalProfileStore::load_or_new(dir.path().join("profile.json"));
        let backend = LocalPrivacyBackend::new(store);

        let pl = backend
            .create_playlist("Favorites", Some("My local favorites"))
            .await
            .unwrap();
        assert_eq!(pl.title, "Favorites");

        let pls = backend.list_playlists(50).await.unwrap();
        assert_eq!(pls.len(), 2); // Watch Later + Favorites

        backend.delete_playlist(&pl.id).await.unwrap();
        assert_eq!(backend.list_playlists(50).await.unwrap().len(), 1);

        // Write operations requiring Google account return AuthenticationRequired
        assert!(matches!(
            backend.rate_video("dQw4w9WgXcQ", "like").await,
            Err(YoutubeError::AuthenticationRequired(_))
        ));
    }
}
