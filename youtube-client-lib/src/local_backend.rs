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
    BackendCapabilities, CommentReader, CommentWriter, MediaDownloader, PlaylistMutator,
    PlaylistReader, SubscriptionMutator, SubscriptionReader, VideoMutator, VideoReader,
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
    invidious_pool: crate::invidious::InvidiousPool,
}

impl LocalPrivacyBackend {
    /// Create a new local privacy backend using the provided [`LocalProfileStore`].
    pub fn new(store: LocalProfileStore) -> Self {
        let cfg = crate::config::load_config();
        let mut instances = Vec::new();
        if let Some(primary) = cfg.invidious_instance {
            let trimmed = primary.trim().trim_end_matches('/').to_string();
            if !trimmed.is_empty() {
                instances.push(trimmed);
            }
        }
        if let Some(extra) = cfg.invidious_instances {
            for url in extra {
                let trimmed = url.trim().trim_end_matches('/').to_string();
                if !trimmed.is_empty() && !instances.contains(&trimmed) {
                    instances.push(trimmed);
                }
            }
        }
        let http_client = default_http_client();
        let invidious_pool = crate::invidious::InvidiousPool::new(http_client.clone(), instances);
        Self {
            store,
            http_client,
            invidious_pool,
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
            let mut instances = self.invidious_pool.instances().to_vec();
            if !instances.contains(&trimmed) {
                instances.insert(0, trimmed);
            }
            self.invidious_pool =
                crate::invidious::InvidiousPool::new(self.http_client.clone(), instances);
        }
        self
    }

    /// Fetch related/recommended videos via configured Invidious failover mirrors.
    pub async fn fetch_related_videos(&self, video_id: &str, limit: usize) -> Vec<Video> {
        if !is_valid_video_id(video_id) {
            return Vec::new();
        }
        let mut vids = self
            .invidious_pool
            .fetch_related_videos(video_id, limit)
            .await
            .unwrap_or_default();
        let rules = self.store.filter_rules();
        vids.retain(|v| !rules.should_hide(v));
        vids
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

    /// Parse a yt-dlp flat-playlist search JSON response into a list of [`Video`] items.
    pub fn parse_ytdlp_search_json(val: &serde_json::Value) -> Vec<Video> {
        crate::ytdlp_metadata::YtDlpMetadataClient::parse_search_json(val)
    }

    /// Parse a yt-dlp single-video JSON payload into [`VideoDetails`].
    pub fn parse_ytdlp_video_details(
        val: &serde_json::Value,
        dislike_count: Option<u64>,
    ) -> Result<VideoDetails> {
        crate::ytdlp_metadata::YtDlpMetadataClient::parse_video_details(val, dislike_count)
    }
}

impl LocalPrivacyBackend {
    /// Return the runtime capabilities advertised by Local Privacy Mode.
    pub const fn capabilities(&self) -> BackendCapabilities {
        BackendCapabilities::local_privacy()
    }
}

impl SubscriptionReader for LocalPrivacyBackend {
    async fn list_subscriptions(&self, max_results: u32) -> Result<Vec<Subscription>> {
        let mut subs = self.store.list_subscriptions(None);
        if max_results > 0 && subs.len() > max_results as usize {
            subs.truncate(max_results as usize);
        }
        Ok(subs)
    }
}

impl SubscriptionMutator for LocalPrivacyBackend {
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

        let now = crate::utils::now_unix_secs();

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

impl PlaylistReader for LocalPrivacyBackend {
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
}

impl PlaylistMutator for LocalPrivacyBackend {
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

impl VideoReader for LocalPrivacyBackend {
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

        // 1. Try configured Invidious failover pool first if any mirrors are set
        if !self.invidious_pool.instances().is_empty() {
            if let Some(mut vids) = self.invidious_pool.search_videos(trimmed, limit).await {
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
        let val = crate::ytdlp_metadata::YtDlpMetadataClient::run_json(&[
            "--flat-playlist",
            "--",
            &prefix,
        ])
        .await?;
        let mut videos = Self::parse_ytdlp_search_json(&val);
        let rules = self.store.filter_rules();
        videos.retain(|v| !rules.should_hide(v));
        Ok(videos)
    }

    async fn fetch_video_details(&self, video_id: &str) -> Result<VideoDetails> {
        if !is_valid_video_id(video_id) {
            return Err(YoutubeError::InvalidInput(format!(
                "Invalid video ID '{video_id}'"
            )));
        }
        let url = format!("https://www.youtube.com/watch?v={video_id}");
        let args = ["--no-playlist", "--", url.as_str()];
        let (json_res, dislikes) = tokio::join!(
            crate::ytdlp_metadata::YtDlpMetadataClient::run_json(&args),
            fetch_dislike_count(video_id)
        );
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

impl VideoMutator for LocalPrivacyBackend {
    async fn rate_video(&self, _video_id: &str, _rating: &str) -> Result<()> {
        Err(YoutubeError::AuthenticationRequired(
            "Rating videos on YouTube requires signing in with a Google account.".to_string(),
        ))
    }
}

impl CommentReader for LocalPrivacyBackend {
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

        // Try Invidious comments API failover pool if configured
        if !self.invidious_pool.instances().is_empty() {
            if let Some(comments) = self
                .invidious_pool
                .fetch_comments(video_id, max_results)
                .await
            {
                return Ok(Page::new(comments, None));
            }
        }

        // Fallback: return empty page cleanly without failing details view when no Invidious instance is configured
        Ok(Page::new(Vec::new(), None))
    }
}

impl CommentWriter for LocalPrivacyBackend {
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
