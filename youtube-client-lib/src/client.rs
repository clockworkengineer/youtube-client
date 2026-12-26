//! # Core YouTube Client Implementation

use google_youtube3::{YouTube, hyper_rustls, hyper_util};
use std::path::Path;
use std::sync::Arc;
use yup_oauth2::authenticator_delegate::InstalledFlowDelegate;
use yup_oauth2::{ApplicationSecret, InstalledFlowAuthenticator, InstalledFlowReturnMethod};

use crate::auth::delegate::OpenBrowserFlowDelegate;
use crate::builder::YoutubeClientBuilder;
use crate::cache::MetadataCache;
use crate::config::resolve_credentials;
use crate::error::{Result, YoutubeError};
use crate::models::{
    ChannelDetails, Comment, LiveBroadcastStatus, Page, Playlist, Rating, SearchFilter,
    SearchResultItem, Subscription, Video, VideoDetails,
};
use crate::quota::QuotaTracker;
use crate::retry::retry_api_call;
use crate::traits::{
    BackendCapabilities, CommentReader, CommentWriter, MediaDownloader, PlaylistMutator,
    PlaylistReader, SubscriptionMutator, SubscriptionReader, VideoMutator, VideoReader,
};

/// Default scopes requested for full YouTube read/write client features.
pub const YOUTUBE_SCOPES: &[&str] = &[
    "https://www.googleapis.com/auth/youtube",
    "https://www.googleapis.com/auth/youtube.force-ssl",
    "https://www.googleapis.com/auth/youtube.readonly",
];

/// A pinned, heap-allocated asynchronous stream.
pub type BoxStream<'a, T> =
    std::pin::Pin<Box<dyn futures_core::stream::Stream<Item = T> + Send + 'a>>;

fn extract_thumbnail_url(thumbnails: Option<google_youtube3::api::ThumbnailDetails>) -> String {
    if let Some(t) = thumbnails {
        if let Some(url) = t
            .high
            .and_then(|t| t.url)
            .or_else(|| t.medium.and_then(|t| t.url))
            .or_else(|| t.default.and_then(|t| t.url))
            .or_else(|| t.standard.and_then(|t| t.url))
            .or_else(|| t.maxres.and_then(|t| t.url))
        {
            return url;
        }
    }
    String::new()
}

fn build_https_client() -> Result<
    hyper_util::client::legacy::Client<
        hyper_rustls::HttpsConnector<hyper_util::client::legacy::connect::HttpConnector>,
        google_youtube3::common::Body,
    >,
> {
    let connector = hyper_rustls::HttpsConnectorBuilder::new()
        .with_native_roots()?
        .https_only()
        .enable_http2()
        .build();
    Ok(
        hyper_util::client::legacy::Client::builder(hyper_util::rt::TokioExecutor::new())
            .build(connector),
    )
}

/// The primary client for interacting with the YouTube API v3.
pub struct YoutubeClient {
    hub: YouTube<hyper_rustls::HttpsConnector<hyper_util::client::legacy::connect::HttpConnector>>,
    cache: Option<Arc<MetadataCache>>,
    quota_tracker: Option<Arc<QuotaTracker>>,
    api_key: Option<String>,
}

impl YoutubeClient {
    /// Create a fluent builder for configuring and instantiating a [`YoutubeClient`].
    pub fn builder() -> YoutubeClientBuilder {
        YoutubeClientBuilder::new()
    }

    /// Attach an in-memory metadata cache with TTL to this client.
    pub fn with_cache(mut self, cache: Arc<MetadataCache>) -> Self {
        self.cache = Some(cache);
        self
    }

    /// Attach a quota tracker to this client to record API operation costs.
    pub fn with_quota_tracker(mut self, tracker: Arc<QuotaTracker>) -> Self {
        self.quota_tracker = Some(tracker);
        self
    }

    /// Set or update the API key for unauthenticated requests.
    pub fn with_api_key(mut self, key: impl Into<String>) -> Self {
        self.api_key = Some(key.into());
        self
    }

    /// Access the attached metadata cache, if any.
    pub fn cache(&self) -> Option<&Arc<MetadataCache>> {
        self.cache.as_ref()
    }

    /// Access the attached quota tracker, if any.
    pub fn quota_tracker(&self) -> Option<&Arc<QuotaTracker>> {
        self.quota_tracker.as_ref()
    }

    /// Returns the configured API key, if any.
    pub fn api_key(&self) -> Option<&str> {
        self.api_key.as_deref()
    }

    /// Returns `true` if the client is configured exclusively with an API key without OAuth tokens.
    pub fn is_api_key_only(&self) -> bool {
        self.api_key.is_some()
    }

    /// Create a new `YoutubeClient` authorized with a Google Cloud API Key for public read operations.
    ///
    /// This mode requires zero OAuth configuration, zero user interaction, and zero tokens.
    /// It can execute search queries, fetch video/channel details, and browse public playlists.
    pub async fn new_api_key(api_key: &str) -> Result<Self> {
        let client = build_https_client()?;
        let hub = YouTube::new(client, crate::auth::NoAuth);

        Ok(Self {
            hub,
            cache: None,
            quota_tracker: None,
            api_key: Some(api_key.to_string()),
        })
    }

    /// Create a new `YoutubeClient` with read-only OAuth scopes.
    pub async fn new_oauth(
        client_id: &str,
        client_secret: &str,
        token_cache_path: &Path,
    ) -> Result<Self> {
        Self::new_oauth_with_scopes(
            client_id,
            client_secret,
            token_cache_path,
            &["https://www.googleapis.com/auth/youtube.readonly"],
        )
        .await
    }

    /// Create a new `YoutubeClient` with custom OAuth scopes.
    pub async fn new_oauth_with_scopes(
        client_id: &str,
        client_secret: &str,
        token_cache_path: &Path,
        scopes: &[&str],
    ) -> Result<Self> {
        Self::construct_with_params(
            client_id,
            client_secret,
            token_cache_path,
            scopes,
            InstalledFlowReturnMethod::HTTPRedirect,
            Box::new(OpenBrowserFlowDelegate),
        )
        .await
    }

    /// Create a new `YoutubeClient` with interactive terminal OAuth (prompts with code for headless/SSH).
    pub async fn new_oauth_interactive(
        client_id: &str,
        client_secret: &str,
        token_cache_path: &Path,
        scopes: &[&str],
    ) -> Result<Self> {
        Self::construct_with_params(
            client_id,
            client_secret,
            token_cache_path,
            scopes,
            InstalledFlowReturnMethod::Interactive,
            Box::new(crate::auth::InteractiveFlowDelegate),
        )
        .await
    }

    /// Create a new `YoutubeClient` using the Google Device Authorization flow (`https://www.google.com/device`).
    pub async fn new_device_flow(
        client_id: &str,
        client_secret: &str,
        token_cache_path: &Path,
        scopes: &[&str],
    ) -> Result<Self> {
        let secret = ApplicationSecret {
            client_id: client_id.to_string(),
            client_secret: client_secret.to_string(),
            token_uri: "https://oauth2.googleapis.com/token".to_string(),
            auth_uri: "https://accounts.google.com/o/oauth2/auth".to_string(),
            ..Default::default()
        };

        let auth = yup_oauth2::DeviceFlowAuthenticator::builder(secret)
            .flow_delegate(Box::new(crate::auth::TerminalDeviceFlowDelegate))
            .persist_tokens_to_disk(token_cache_path)
            .build()
            .await?;

        if !scopes.is_empty() {
            auth.token(scopes).await?;
        }

        let client = build_https_client()?;
        let hub = YouTube::new(client, auth);

        Ok(Self {
            hub,
            cache: None,
            quota_tracker: None,
            api_key: None,
        })
    }

    pub(crate) async fn construct_with_params(
        client_id: &str,
        client_secret: &str,
        token_cache_path: &Path,
        scopes: &[&str],
        return_method: InstalledFlowReturnMethod,
        delegate: Box<dyn InstalledFlowDelegate>,
    ) -> Result<Self> {
        let secret = ApplicationSecret {
            client_id: client_id.to_string(),
            client_secret: client_secret.to_string(),
            token_uri: "https://oauth2.googleapis.com/token".to_string(),
            auth_uri: "https://accounts.google.com/o/oauth2/auth".to_string(),
            redirect_uris: vec!["http://localhost".to_string()],
            ..Default::default()
        };

        let auth = InstalledFlowAuthenticator::builder(secret, return_method)
            .flow_delegate(delegate)
            .persist_tokens_to_disk(token_cache_path)
            .build()
            .await?;

        if !scopes.is_empty() {
            auth.token(scopes).await?;
        }

        let client = build_https_client()?;
        let hub = YouTube::new(client, auth);

        Ok(Self {
            hub,
            cache: None,
            quota_tracker: None,
            api_key: None,
        })
    }

    /// List a page of the authenticated user's subscriptions.
    pub async fn list_subscriptions_page(
        &self,
        max_results: u32,
        page_token: Option<&str>,
    ) -> Result<Page<Subscription>> {
        if self.is_api_key_only() {
            return Err(YoutubeError::AuthenticationRequired(
                "Accessing user subscriptions requires OAuth2 credentials, but client was initialized with an API key.".to_string(),
            ));
        }
        let limit = max_results.min(50);
        let (_response, list) = retry_api_call(|| async {
            let mut req = self
                .hub
                .subscriptions()
                .list(&vec!["snippet".to_string()])
                .mine(true)
                .max_results(limit);
            if let Some(token) = page_token {
                req = req.page_token(token);
            }
            req.doit().await
        })
        .await?;

        let next_page_token = list.next_page_token;
        let mut subscriptions = Vec::new();
        if let Some(items) = list.items {
            for item in items {
                if let Some(snippet) = item.snippet {
                    let id = item.id.unwrap_or_default();
                    let title = snippet.title.unwrap_or_default();
                    let description = snippet.description.unwrap_or_default();
                    let channel_id = snippet
                        .resource_id
                        .and_then(|r| r.channel_id)
                        .unwrap_or_default();
                    let thumbnail_url = extract_thumbnail_url(snippet.thumbnails);

                    subscriptions.push(Subscription {
                        id,
                        title,
                        description,
                        channel_id,
                        thumbnail_url,
                    });
                }
            }
        }
        Ok(Page::new(subscriptions, next_page_token))
    }

    /// List the authenticated user's subscriptions up to `max_results`.
    pub async fn list_subscriptions(&self, max_results: u32) -> Result<Vec<Subscription>> {
        let page = self.list_subscriptions_page(max_results, None).await?;
        Ok(page.items)
    }

    /// List uploaded videos from a channel with pagination.
    pub async fn list_videos_page(
        &self,
        channel_id: &str,
        max_results: u32,
        page_token: Option<&str>,
    ) -> Result<Page<Video>> {
        let (_resp, channel_res) = retry_api_call(|| async {
            let mut req = self
                .hub
                .channels()
                .list(&vec!["contentDetails".to_string()])
                .add_id(channel_id);
            if let Some(key) = &self.api_key {
                req = req.param("key", key);
            }
            req.doit().await
        })
        .await?;

        let items = channel_res
            .items
            .ok_or_else(|| YoutubeError::Other("Channel not found".to_string()))?;
        if items.is_empty() {
            return Err(YoutubeError::Other(
                "Channel has no content details".to_string(),
            ));
        }
        let uploads_playlist_id = items[0]
            .content_details
            .as_ref()
            .and_then(|cd| cd.related_playlists.as_ref())
            .and_then(|rp| rp.uploads.as_ref())
            .ok_or_else(|| {
                YoutubeError::Other("No uploads playlist found for this channel".to_string())
            })?;

        let limit = max_results.min(50);
        let (_resp, playlist_res) = retry_api_call(|| async {
            let mut req = self
                .hub
                .playlist_items()
                .list(&vec!["snippet".to_string(), "contentDetails".to_string()])
                .playlist_id(uploads_playlist_id)
                .max_results(limit);
            if let Some(token) = page_token {
                req = req.page_token(token);
            }
            if let Some(key) = &self.api_key {
                req = req.param("key", key);
            }
            req.doit().await
        })
        .await?;

        let next_page_token = playlist_res.next_page_token;
        let mut videos = Vec::new();
        if let Some(items) = playlist_res.items {
            for item in items {
                if let Some(snippet) = item.snippet {
                    let video_id = item
                        .content_details
                        .and_then(|cd| cd.video_id)
                        .unwrap_or_else(|| {
                            snippet
                                .resource_id
                                .and_then(|r| r.video_id)
                                .unwrap_or_default()
                        });
                    let title = snippet.title.unwrap_or_default();
                    let description = snippet.description.unwrap_or_default();
                    let published_at = snippet.published_at.unwrap_or_default();
                    let channel_title = snippet.channel_title.clone().unwrap_or_default();
                    let channel_id = snippet.channel_id.clone().filter(|s| !s.is_empty());
                    let thumbnail_url = extract_thumbnail_url(snippet.thumbnails);

                    videos.push(Video {
                        id: video_id,
                        title,
                        description,
                        published_at: published_at.to_string(),
                        thumbnail_url,
                        channel_title,
                        playlist_item_id: item.id.clone(),
                        channel_id,
                        ..Default::default()
                    });
                }
            }
        }
        Ok(Page::new(videos, next_page_token))
    }

    /// List uploaded videos from a channel.
    pub async fn list_videos(&self, channel_id: &str, max_results: u32) -> Result<Vec<Video>> {
        let page = self.list_videos_page(channel_id, max_results, None).await?;
        Ok(page.items)
    }

    /// Search for videos using a query string with pagination and optional search filter.
    pub async fn search_videos_page_with_filter(
        &self,
        query: &str,
        max_results: u32,
        page_token: Option<&str>,
        filter: Option<&SearchFilter>,
    ) -> Result<Page<Video>> {
        let limit = max_results.min(50);
        let (_resp, search_res) = retry_api_call(|| async {
            let mut req = self
                .hub
                .search()
                .list(&vec!["snippet".to_string()])
                .q(query)
                .max_results(limit);

            if let Some(f) = filter {
                if let Some(order) = &f.order {
                    req = req.order(order.as_api_str());
                }
                if let Some(duration) = &f.duration {
                    req = req.video_duration(duration.as_api_str());
                }
                if let Some(published_after) = &f.published_after {
                    req = req.param("publishedAfter", published_after);
                }
                if let Some(content_type) = &f.content_type {
                    req = req.add_type(content_type.as_api_str());
                } else {
                    req = req.add_type("video");
                }
            } else {
                req = req.add_type("video");
            }

            if let Some(token) = page_token {
                req = req.page_token(token);
            }
            if let Some(key) = &self.api_key {
                req = req.param("key", key);
            }
            req.doit().await
        })
        .await?;

        if let Some(q) = &self.quota_tracker {
            q.record_search();
        }

        let next_page_token = search_res.next_page_token;
        let mut videos = Vec::new();
        if let Some(items) = search_res.items {
            for item in items {
                if let Some(snippet) = item.snippet {
                    let video_id = item.id.and_then(|id| id.video_id).unwrap_or_default();
                    if video_id.is_empty() {
                        continue;
                    }

                    let title = snippet.title.unwrap_or_default();
                    let description = snippet.description.unwrap_or_default();
                    let published_at = snippet.published_at.unwrap_or_default();
                    let channel_title = snippet.channel_title.clone().unwrap_or_default();
                    let channel_id = snippet.channel_id.clone().filter(|s| !s.is_empty());
                    let live_status = snippet
                        .live_broadcast_content
                        .as_deref()
                        .and_then(LiveBroadcastStatus::from_api_str);
                    let thumbnail_url = extract_thumbnail_url(snippet.thumbnails);

                    videos.push(Video {
                        id: video_id,
                        title,
                        description,
                        published_at: published_at.to_string(),
                        thumbnail_url,
                        channel_title,
                        playlist_item_id: None,
                        channel_id,
                        duration_seconds: None,
                        view_count: None,
                        live_status,
                    });
                }
            }
        }
        Ok(Page::new(videos, next_page_token))
    }

    /// Search for videos using a query string with pagination.
    pub async fn search_videos_page(
        &self,
        query: &str,
        max_results: u32,
        page_token: Option<&str>,
    ) -> Result<Page<Video>> {
        self.search_videos_page_with_filter(query, max_results, page_token, None)
            .await
    }

    /// Search for videos using a query string.
    pub async fn search_videos(&self, query: &str, max_results: u32) -> Result<Vec<Video>> {
        let page = self.search_videos_page(query, max_results, None).await?;
        Ok(page.items)
    }

    /// Search for videos using a query string and optional filter.
    pub async fn search_videos_with_filter(
        &self,
        query: &str,
        max_results: u32,
        filter: Option<&SearchFilter>,
    ) -> Result<Vec<Video>> {
        let page = self
            .search_videos_page_with_filter(query, max_results, None, filter)
            .await?;
        Ok(page.items)
    }

    /// Search for polymorphic entities (videos, channels, and playlists) with pagination.
    pub async fn search_entities_page_with_filter(
        &self,
        query: &str,
        max_results: u32,
        page_token: Option<&str>,
        filter: Option<&SearchFilter>,
    ) -> Result<Page<SearchResultItem>> {
        let limit = max_results.min(50);
        let (_resp, search_res) = retry_api_call(|| async {
            let mut req = self
                .hub
                .search()
                .list(&vec!["snippet".to_string()])
                .q(query)
                .max_results(limit);

            if let Some(f) = filter {
                if let Some(order) = &f.order {
                    req = req.order(order.as_api_str());
                }
                if let Some(duration) = &f.duration {
                    req = req.video_duration(duration.as_api_str());
                }
                if let Some(published_after) = &f.published_after {
                    req = req.param("publishedAfter", published_after);
                }
                if let Some(content_type) = &f.content_type {
                    if *content_type == crate::models::SearchType::All {
                        req = req
                            .add_type("video")
                            .add_type("channel")
                            .add_type("playlist");
                    } else {
                        req = req.add_type(content_type.as_api_str());
                    }
                } else {
                    req = req.add_type("video");
                }
            } else {
                req = req.add_type("video");
            }

            if let Some(token) = page_token {
                req = req.page_token(token);
            }
            if let Some(key) = &self.api_key {
                req = req.param("key", key);
            }
            req.doit().await
        })
        .await?;

        if let Some(q) = &self.quota_tracker {
            q.record_search();
        }

        let next_page_token = search_res.next_page_token;
        let mut results = Vec::new();
        if let Some(items) = search_res.items {
            for item in items {
                let Some(snippet) = item.snippet else {
                    continue;
                };
                let Some(res_id) = item.id else {
                    continue;
                };
                let title = snippet.title.unwrap_or_default();
                let description = snippet.description.unwrap_or_default();
                let published_at = snippet
                    .published_at
                    .map(|d| d.to_string())
                    .unwrap_or_default();
                let channel_title = snippet.channel_title.clone().unwrap_or_default();
                let channel_id = snippet.channel_id.clone().filter(|s| !s.is_empty());
                let live_status = snippet
                    .live_broadcast_content
                    .as_deref()
                    .and_then(LiveBroadcastStatus::from_api_str);
                let thumbnail_url = extract_thumbnail_url(snippet.thumbnails);

                if let Some(vid) = res_id.video_id.filter(|s| !s.is_empty()) {
                    results.push(SearchResultItem::Video(Video {
                        id: vid,
                        title,
                        description,
                        published_at,
                        thumbnail_url,
                        channel_title,
                        playlist_item_id: None,
                        channel_id,
                        duration_seconds: None,
                        view_count: None,
                        live_status,
                    }));
                } else if let Some(cid) = res_id
                    .channel_id
                    .or_else(|| channel_id.clone())
                    .filter(|s| !s.is_empty())
                    && res_id.playlist_id.is_none()
                {
                    results.push(SearchResultItem::Channel(Subscription {
                        id: String::new(),
                        title: if title.is_empty() {
                            channel_title
                        } else {
                            title
                        },
                        description,
                        channel_id: cid,
                        thumbnail_url,
                    }));
                } else if let Some(pid) = res_id.playlist_id.filter(|s| !s.is_empty()) {
                    results.push(SearchResultItem::Playlist(Playlist {
                        id: pid,
                        title,
                        description,
                        thumbnail_url,
                        video_count: 0,
                    }));
                }
            }
        }
        Ok(Page::new(results, next_page_token))
    }

    /// Lightweight batch enrichment for [`Video`] cards (1 quota unit per 50 missing IDs).
    ///
    /// Populates `duration_seconds`, `view_count`, `channel_id`, and `live_status` without
    /// making per-video external RYD requests.
    pub async fn enrich_videos_batch(&self, videos: &mut [Video]) -> Result<()> {
        if videos.is_empty() {
            return Ok(());
        }

        let mut missing_ids: Vec<String> = Vec::new();
        for v in videos.iter_mut() {
            if v.duration_seconds.is_some() && v.view_count.is_some() && v.channel_id.is_some() {
                continue;
            }
            if let Some(cache) = &self.cache {
                if let Some(cached) = cache.get_video(&v.id) {
                    if v.duration_seconds.is_none() && cached.duration_seconds > 0 {
                        v.duration_seconds = Some(cached.duration_seconds);
                    }
                    if v.view_count.is_none() {
                        v.view_count = Some(cached.view_count);
                    }
                    if v.channel_id.is_none() && !cached.channel_id.is_empty() {
                        v.channel_id = Some(cached.channel_id);
                    }
                    continue;
                }
            }
            if !v.id.is_empty() && !missing_ids.contains(&v.id) {
                missing_ids.push(v.id.clone());
            }
        }

        if missing_ids.is_empty() {
            return Ok(());
        }

        type EnrichedVideoMeta = (
            Option<u64>,
            Option<u64>,
            Option<String>,
            Option<LiveBroadcastStatus>,
        );
        let mut meta_map: std::collections::HashMap<String, EnrichedVideoMeta> =
            std::collections::HashMap::new();

        for chunk in missing_ids.chunks(50) {
            let chunk_vec: Vec<String> = chunk.to_vec();
            let (_resp, video_res) = retry_api_call(|| async {
                let mut req = self.hub.videos().list(&vec![
                    "snippet".to_string(),
                    "statistics".to_string(),
                    "contentDetails".to_string(),
                ]);
                for id in &chunk_vec {
                    req = req.add_id(id);
                }
                if let Some(key) = &self.api_key {
                    req = req.param("key", key);
                }
                req.doit().await
            })
            .await?;

            if let Some(q) = &self.quota_tracker {
                q.record_read();
            }

            if let Some(items) = video_res.items {
                for item in items {
                    let Some(id) = item.id.filter(|s| !s.is_empty()) else {
                        continue;
                    };
                    let dur = item
                        .content_details
                        .and_then(|cd| cd.duration)
                        .map(|iso| VideoDetails::parse_iso8601_duration(&iso))
                        .filter(|&d| d > 0);
                    let views = item.statistics.and_then(|st| st.view_count);
                    let (cid, live) = if let Some(snip) = item.snippet {
                        let c = snip.channel_id.filter(|s| !s.is_empty());
                        let l = snip
                            .live_broadcast_content
                            .as_deref()
                            .and_then(LiveBroadcastStatus::from_api_str);
                        (c, l)
                    } else {
                        (None, None)
                    };
                    meta_map.insert(id, (dur, views, cid, live));
                }
            }
        }

        for v in videos.iter_mut() {
            if let Some((dur, views, cid, live)) = meta_map.get(&v.id) {
                if v.duration_seconds.is_none() {
                    v.duration_seconds = *dur;
                }
                if v.view_count.is_none() {
                    v.view_count = *views;
                }
                if v.channel_id.is_none() {
                    v.channel_id = cid.clone();
                }
                if v.live_status.is_none() {
                    v.live_status = *live;
                }
            }
        }

        Ok(())
    }

    /// Fetch comprehensive video details including engagement metrics, duration, and tags.
    pub async fn fetch_video_details(&self, video_id: &str) -> Result<VideoDetails> {
        if let Some(cache) = &self.cache {
            if let Some(cached) = cache.get_video(video_id) {
                return Ok(cached);
            }
        }

        let (_resp, video_res) = retry_api_call(|| async {
            let mut req = self
                .hub
                .videos()
                .list(&vec![
                    "snippet".to_string(),
                    "statistics".to_string(),
                    "contentDetails".to_string(),
                ])
                .add_id(video_id);
            if let Some(key) = &self.api_key {
                req = req.param("key", key);
            }
            req.doit().await
        })
        .await?;

        if let Some(q) = &self.quota_tracker {
            q.record_read();
        }

        let item = video_res
            .items
            .and_then(|items| items.into_iter().next())
            .ok_or_else(|| YoutubeError::Other(format!("Video '{video_id}' not found")))?;

        let snippet = item.snippet.unwrap_or_default();
        let stats = item.statistics.unwrap_or_default();
        let content_details = item.content_details.unwrap_or_default();

        let title = snippet.title.unwrap_or_default();
        let description = snippet.description.unwrap_or_default();
        let published_at = snippet
            .published_at
            .map(|dt| dt.to_string())
            .unwrap_or_default();
        let channel_id = snippet.channel_id.unwrap_or_default();
        let channel_title = snippet.channel_title.unwrap_or_default();
        let thumbnail_url = extract_thumbnail_url(snippet.thumbnails);
        let tags = snippet.tags.unwrap_or_default();

        let view_count = stats.view_count.unwrap_or(0);
        let like_count = stats.like_count.unwrap_or(0);
        let comment_count = stats.comment_count.unwrap_or(0);

        let duration_iso = content_details.duration.unwrap_or_default();
        let duration_seconds = VideoDetails::parse_iso8601_duration(&duration_iso);
        let duration_formatted = VideoDetails::format_duration(duration_seconds);
        let dislike_count = crate::utils::fetch_dislike_count(video_id).await;

        let details = VideoDetails {
            id: video_id.to_string(),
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
        };

        if let Some(cache) = &self.cache {
            cache.set_video(video_id, details.clone());
        }

        Ok(details)
    }

    /// Fetch comprehensive video details for multiple video IDs in batches of up to 50.
    ///
    /// Minimizes YouTube Data API v3 quota consumption by resolving cached entries first
    /// and chunking missing IDs into unified multi-ID requests (`videos.list(id=[...])`).
    pub async fn get_videos_batch(&self, video_ids: &[&str]) -> Result<Vec<VideoDetails>> {
        if video_ids.is_empty() {
            return Ok(Vec::new());
        }

        let mut cached_map = std::collections::HashMap::new();
        let mut missing_ids = Vec::new();

        for &id in video_ids {
            if let Some(cache) = &self.cache {
                if let Some(cached) = cache.get_video(id) {
                    cached_map.insert(id.to_string(), cached);
                    continue;
                }
            }
            if !missing_ids.contains(&id) {
                missing_ids.push(id);
            }
        }

        let mut fetched_map = std::collections::HashMap::new();

        for chunk in missing_ids.chunks(50) {
            let chunk_vec: Vec<String> = chunk.iter().map(|s| s.to_string()).collect();
            let (_resp, video_res) = retry_api_call(|| async {
                let mut req = self.hub.videos().list(&vec![
                    "snippet".to_string(),
                    "statistics".to_string(),
                    "contentDetails".to_string(),
                ]);
                for id in &chunk_vec {
                    req = req.add_id(id);
                }
                if let Some(key) = &self.api_key {
                    req = req.param("key", key);
                }
                req.doit().await
            })
            .await?;

            if let Some(q) = &self.quota_tracker {
                q.record_read();
            }

            if let Some(items) = video_res.items {
                for item in items {
                    let id = item.id.clone().unwrap_or_default();
                    if id.is_empty() {
                        continue;
                    }
                    let snippet = item.snippet.unwrap_or_default();
                    let stats = item.statistics.unwrap_or_default();
                    let content_details = item.content_details.unwrap_or_default();

                    let title = snippet.title.unwrap_or_default();
                    let description = snippet.description.unwrap_or_default();
                    let published_at = snippet
                        .published_at
                        .map(|dt| dt.to_string())
                        .unwrap_or_default();
                    let channel_id = snippet.channel_id.unwrap_or_default();
                    let channel_title = snippet.channel_title.unwrap_or_default();
                    let thumbnail_url = extract_thumbnail_url(snippet.thumbnails);
                    let tags = snippet.tags.unwrap_or_default();

                    let view_count = stats.view_count.unwrap_or(0);
                    let like_count = stats.like_count.unwrap_or(0);
                    let comment_count = stats.comment_count.unwrap_or(0);

                    let duration_iso = content_details.duration.unwrap_or_default();
                    let duration_seconds = VideoDetails::parse_iso8601_duration(&duration_iso);
                    let duration_formatted = VideoDetails::format_duration(duration_seconds);
                    let dislike_count = crate::utils::fetch_dislike_count(&id).await;

                    let details = VideoDetails {
                        id: id.clone(),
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
                    };

                    if let Some(cache) = &self.cache {
                        cache.set_video(&id, details.clone());
                    }

                    fetched_map.insert(id, details);
                }
            }
        }

        let mut results = Vec::new();
        for &id in video_ids {
            if let Some(details) = cached_map.get(id) {
                results.push(details.clone());
            } else if let Some(details) = fetched_map.get(id) {
                results.push(details.clone());
            }
        }

        Ok(results)
    }

    /// Fetch channel statistics and profile metadata.
    pub async fn get_channel_details(&self, channel_id: &str) -> Result<ChannelDetails> {
        if let Some(cache) = &self.cache {
            if let Some(cached) = cache.get_channel(channel_id) {
                return Ok(cached);
            }
        }

        let (_resp, channel_res) = retry_api_call(|| async {
            let mut req = self
                .hub
                .channels()
                .list(&vec!["snippet".to_string(), "statistics".to_string()])
                .add_id(channel_id);
            if let Some(key) = &self.api_key {
                req = req.param("key", key);
            }
            req.doit().await
        })
        .await?;

        if let Some(q) = &self.quota_tracker {
            q.record_read();
        }

        let item = channel_res
            .items
            .and_then(|items| items.into_iter().next())
            .ok_or_else(|| YoutubeError::Other(format!("Channel '{channel_id}' not found")))?;

        let snippet = item.snippet.unwrap_or_default();
        let stats = item.statistics.unwrap_or_default();

        let title = snippet.title.unwrap_or_default();
        let description = snippet.description.unwrap_or_default();
        let custom_url = snippet.custom_url;
        let thumbnail_url = extract_thumbnail_url(snippet.thumbnails);

        let subscriber_count = stats.subscriber_count.unwrap_or(0);
        let video_count = stats.video_count.unwrap_or(0);
        let view_count = stats.view_count.unwrap_or(0);

        let details = ChannelDetails {
            id: channel_id.to_string(),
            title,
            description,
            custom_url,
            thumbnail_url,
            subscriber_count,
            video_count,
            view_count,
        };

        if let Some(cache) = &self.cache {
            cache.set_channel(channel_id, details.clone());
        }

        Ok(details)
    }

    /// List the authenticated user's playlists with pagination.
    pub async fn list_playlists_page(
        &self,
        max_results: u32,
        page_token: Option<&str>,
    ) -> Result<Page<Playlist>> {
        if self.is_api_key_only() {
            return Err(YoutubeError::AuthenticationRequired(
                "Accessing user playlists requires OAuth2 credentials, but client was initialized with an API key.".to_string(),
            ));
        }
        let limit = max_results.min(50);
        let (_resp, playlist_res) = retry_api_call(|| async {
            let mut req = self
                .hub
                .playlists()
                .list(&vec!["snippet".to_string(), "contentDetails".to_string()])
                .mine(true)
                .max_results(limit);
            if let Some(token) = page_token {
                req = req.page_token(token);
            }
            req.doit().await
        })
        .await?;

        let next_page_token = playlist_res.next_page_token;
        let mut playlists = Vec::new();
        if let Some(items) = playlist_res.items {
            for item in items {
                let id = item.id.unwrap_or_default();
                if id.is_empty() {
                    continue;
                }
                if let Some(snippet) = item.snippet {
                    let title = snippet.title.unwrap_or_default();
                    let description = snippet.description.unwrap_or_default();
                    let thumbnail_url = extract_thumbnail_url(snippet.thumbnails);
                    let video_count = item
                        .content_details
                        .and_then(|cd| cd.item_count)
                        .unwrap_or(0);

                    playlists.push(Playlist {
                        id,
                        title,
                        description,
                        thumbnail_url,
                        video_count,
                    });
                }
            }
        }
        Ok(Page::new(playlists, next_page_token))
    }

    /// List the authenticated user's playlists.
    pub async fn list_playlists(&self, max_results: u32) -> Result<Vec<Playlist>> {
        let page = self.list_playlists_page(max_results, None).await?;
        Ok(page.items)
    }

    /// List public playlists belonging to a specific channel (`playlists.list(channelId=...)`).
    pub async fn list_channel_playlists_page(
        &self,
        channel_id: &str,
        max_results: u32,
        page_token: Option<&str>,
    ) -> Result<Page<Playlist>> {
        let limit = max_results.min(50);
        let (_resp, playlist_res) = retry_api_call(|| async {
            let mut req = self
                .hub
                .playlists()
                .list(&vec!["snippet".to_string(), "contentDetails".to_string()])
                .channel_id(channel_id)
                .max_results(limit);
            if let Some(token) = page_token {
                req = req.page_token(token);
            }
            if let Some(key) = &self.api_key {
                req = req.param("key", key);
            }
            req.doit().await
        })
        .await?;

        if let Some(q) = &self.quota_tracker {
            q.record_read();
        }

        let next_page_token = playlist_res.next_page_token;
        let mut playlists = Vec::new();
        if let Some(items) = playlist_res.items {
            for item in items {
                let id = item.id.unwrap_or_default();
                if id.is_empty() {
                    continue;
                }
                if let Some(snippet) = item.snippet {
                    let title = snippet.title.unwrap_or_default();
                    let description = snippet.description.unwrap_or_default();
                    let thumbnail_url = extract_thumbnail_url(snippet.thumbnails);
                    let video_count = item
                        .content_details
                        .and_then(|cd| cd.item_count)
                        .unwrap_or(0);

                    playlists.push(Playlist {
                        id,
                        title,
                        description,
                        thumbnail_url,
                        video_count,
                    });
                }
            }
        }
        Ok(Page::new(playlists, next_page_token))
    }

    /// List the videos inside a specific playlist with pagination.
    pub async fn list_playlist_videos_page(
        &self,
        playlist_id: &str,
        max_results: u32,
        page_token: Option<&str>,
    ) -> Result<Page<Video>> {
        let limit = max_results.min(50);
        let (_resp, playlist_res) = retry_api_call(|| async {
            let mut req = self
                .hub
                .playlist_items()
                .list(&vec!["snippet".to_string(), "contentDetails".to_string()])
                .playlist_id(playlist_id)
                .max_results(limit);
            if let Some(token) = page_token {
                req = req.page_token(token);
            }
            if let Some(key) = &self.api_key {
                req = req.param("key", key);
            }
            req.doit().await
        })
        .await?;

        let next_page_token = playlist_res.next_page_token;
        let mut videos = Vec::new();
        if let Some(items) = playlist_res.items {
            for item in items {
                if let Some(snippet) = item.snippet {
                    let video_id = item
                        .content_details
                        .and_then(|cd| cd.video_id)
                        .unwrap_or_else(|| {
                            snippet
                                .resource_id
                                .and_then(|r| r.video_id)
                                .unwrap_or_default()
                        });
                    let title = snippet.title.unwrap_or_default();
                    let description = snippet.description.unwrap_or_default();
                    let published_at = snippet.published_at.unwrap_or_default();
                    let channel_title = snippet
                        .video_owner_channel_title
                        .clone()
                        .or_else(|| snippet.channel_title.clone())
                        .unwrap_or_default();
                    let channel_id = snippet
                        .video_owner_channel_id
                        .clone()
                        .or_else(|| snippet.channel_id.clone())
                        .filter(|s| !s.is_empty());
                    let thumbnail_url = extract_thumbnail_url(snippet.thumbnails);

                    videos.push(Video {
                        id: video_id,
                        title,
                        description,
                        published_at: published_at.to_string(),
                        thumbnail_url,
                        channel_title,
                        playlist_item_id: item.id,
                        channel_id,
                        ..Default::default()
                    });
                }
            }
        }
        Ok(Page::new(videos, next_page_token))
    }

    /// List the videos inside a specific playlist.
    pub async fn list_playlist_videos(
        &self,
        playlist_id: &str,
        max_results: u32,
    ) -> Result<Vec<Video>> {
        let page = self
            .list_playlist_videos_page(playlist_id, max_results, None)
            .await?;
        Ok(page.items)
    }

    /// Subscribe to a channel.
    pub async fn subscribe_to_channel(&self, channel_id: &str) -> Result<()> {
        if self.is_api_key_only() {
            return Err(YoutubeError::AuthenticationRequired(
                "Subscribing to a channel requires OAuth2 credentials, but client was initialized with an API key.".to_string(),
            ));
        }
        use google_youtube3::api::{ResourceId, Subscription as YtSub, SubscriptionSnippet};
        let snippet = SubscriptionSnippet {
            resource_id: Some(ResourceId {
                kind: Some("youtube#channel".to_string()),
                channel_id: Some(channel_id.to_string()),
                ..Default::default()
            }),
            ..Default::default()
        };
        let sub = YtSub {
            snippet: Some(snippet),
            ..Default::default()
        };
        retry_api_call(|| async { self.hub.subscriptions().insert(sub.clone()).doit().await })
            .await?;
        Ok(())
    }

    /// Unsubscribe from a channel using its subscription ID.
    pub async fn unsubscribe_from_channel(&self, subscription_id: &str) -> Result<()> {
        if self.is_api_key_only() {
            return Err(YoutubeError::AuthenticationRequired(
                "Unsubscribing from a channel requires OAuth2 credentials, but client was initialized with an API key.".to_string(),
            ));
        }
        retry_api_call(|| async {
            self.hub
                .subscriptions()
                .delete(subscription_id)
                .doit()
                .await
        })
        .await?;
        Ok(())
    }

    /// Create a new playlist.
    pub async fn create_playlist(
        &self,
        title: &str,
        description: Option<&str>,
    ) -> Result<Playlist> {
        if self.is_api_key_only() {
            return Err(YoutubeError::AuthenticationRequired(
                "Creating a playlist requires OAuth2 credentials, but client was initialized with an API key.".to_string(),
            ));
        }
        use google_youtube3::api::{Playlist as YtPlaylist, PlaylistSnippet};
        let snippet = PlaylistSnippet {
            title: Some(title.to_string()),
            description: description.map(|d| d.to_string()),
            ..Default::default()
        };
        let pl = YtPlaylist {
            snippet: Some(snippet),
            ..Default::default()
        };
        let (_resp, playlist_res) =
            retry_api_call(|| async { self.hub.playlists().insert(pl.clone()).doit().await })
                .await?;
        let id = playlist_res.id.unwrap_or_default();
        let title = playlist_res
            .snippet
            .as_ref()
            .and_then(|s| s.title.clone())
            .unwrap_or_default();
        let description = playlist_res
            .snippet
            .as_ref()
            .and_then(|s| s.description.clone())
            .unwrap_or_default();
        let thumbnail_url = playlist_res
            .snippet
            .as_ref()
            .and_then(|s| s.thumbnails.clone())
            .and_then(|t| t.default)
            .and_then(|t| t.url)
            .unwrap_or_default();
        let video_count = playlist_res
            .content_details
            .and_then(|cd| cd.item_count)
            .unwrap_or(0);

        Ok(Playlist {
            id,
            title,
            description,
            thumbnail_url,
            video_count,
        })
    }

    /// Delete a playlist owned by the authenticated user.
    pub async fn delete_playlist(&self, playlist_id: &str) -> Result<()> {
        if self.is_api_key_only() {
            return Err(YoutubeError::AuthenticationRequired(
                "Deleting a playlist requires OAuth2 credentials, but client was initialized with an API key.".to_string(),
            ));
        }
        retry_api_call(|| async { self.hub.playlists().delete(playlist_id).doit().await }).await?;
        Ok(())
    }

    /// Add a video to a playlist.
    pub async fn add_to_playlist(&self, playlist_id: &str, video_id: &str) -> Result<()> {
        if self.is_api_key_only() {
            return Err(YoutubeError::AuthenticationRequired(
                "Modifying playlist items requires OAuth2 credentials, but client was initialized with an API key.".to_string(),
            ));
        }
        use google_youtube3::api::{PlaylistItem, PlaylistItemSnippet, ResourceId};
        let snippet = PlaylistItemSnippet {
            playlist_id: Some(playlist_id.to_string()),
            resource_id: Some(ResourceId {
                kind: Some("youtube#video".to_string()),
                video_id: Some(video_id.to_string()),
                ..Default::default()
            }),
            ..Default::default()
        };
        let item = PlaylistItem {
            snippet: Some(snippet),
            ..Default::default()
        };
        retry_api_call(|| async { self.hub.playlist_items().insert(item.clone()).doit().await })
            .await?;
        Ok(())
    }

    /// Remove a video from a playlist using its playlist item ID.
    pub async fn remove_from_playlist(&self, playlist_item_id: &str) -> Result<()> {
        if self.is_api_key_only() {
            return Err(YoutubeError::AuthenticationRequired(
                "Modifying playlist items requires OAuth2 credentials, but client was initialized with an API key.".to_string(),
            ));
        }
        retry_api_call(|| async {
            self.hub
                .playlist_items()
                .delete(playlist_item_id)
                .doit()
                .await
        })
        .await?;
        Ok(())
    }

    /// Update playlist title and/or description.
    pub async fn update_playlist(
        &self,
        playlist_id: &str,
        title: &str,
        description: Option<&str>,
    ) -> Result<Playlist> {
        if self.is_api_key_only() {
            return Err(YoutubeError::AuthenticationRequired(
                "Updating a playlist requires OAuth2 credentials, but client was initialized with an API key.".to_string(),
            ));
        }
        use google_youtube3::api::{Playlist as GooglePlaylist, PlaylistSnippet};
        let snippet = PlaylistSnippet {
            title: Some(title.to_string()),
            description: description.map(|d| d.to_string()),
            ..Default::default()
        };
        let p = GooglePlaylist {
            id: Some(playlist_id.to_string()),
            snippet: Some(snippet),
            ..Default::default()
        };
        let (_resp, updated) =
            retry_api_call(|| async { self.hub.playlists().update(p.clone()).doit().await })
                .await?;
        let id = updated.id.unwrap_or_else(|| playlist_id.to_string());
        let snip = updated.snippet.unwrap_or_default();
        Ok(Playlist {
            id,
            title: snip.title.unwrap_or_else(|| title.to_string()),
            description: snip.description.unwrap_or_default(),
            video_count: 0,
            thumbnail_url: extract_thumbnail_url(snip.thumbnails),
        })
    }

    /// Rate a video ("like", "dislike", or "none") using a raw string or [`Rating`] enum.
    pub async fn rate_video(&self, video_id: &str, rating: impl AsRef<str>) -> Result<()> {
        if self.is_api_key_only() {
            return Err(YoutubeError::AuthenticationRequired(
                "Rating a video requires OAuth2 credentials, but client was initialized with an API key.".to_string(),
            ));
        }
        let rating_str = rating.as_ref();
        retry_api_call(|| async { self.hub.videos().rate(video_id, rating_str).doit().await })
            .await?;
        Ok(())
    }

    /// Rate a video with typed [`Rating`].
    pub async fn rate_video_typed(&self, video_id: &str, rating: Rating) -> Result<()> {
        self.rate_video(video_id, rating.as_api_str()).await
    }

    /// Fetch top comment threads for a video with pagination.
    pub async fn fetch_comments_page(
        &self,
        video_id: &str,
        max_results: u32,
        page_token: Option<&str>,
    ) -> Result<Page<Comment>> {
        let limit = max_results.clamp(1, 100);
        let (_resp, comment_res) = retry_api_call(|| async {
            let mut req = self
                .hub
                .comment_threads()
                .list(&vec!["snippet".to_string(), "replies".to_string()])
                .video_id(video_id)
                .max_results(limit)
                .clear_scopes()
                .add_scope(google_youtube3::api::Scope::Readonly);
            if let Some(token) = page_token {
                req = req.page_token(token);
            }
            if let Some(key) = &self.api_key {
                req = req.param("key", key);
            }
            req.doit().await
        })
        .await?;

        let next_page_token = comment_res.next_page_token;
        let mut comments = Vec::new();
        if let Some(items) = comment_res.items {
            for item in items {
                let thread_id = item.id.unwrap_or_default();
                let reply_count = item
                    .snippet
                    .as_ref()
                    .and_then(|s| s.total_reply_count)
                    .unwrap_or(0);
                let parsed_replies: Vec<Comment> = item
                    .replies
                    .and_then(|r| r.comments)
                    .unwrap_or_default()
                    .into_iter()
                    .filter_map(|rc| {
                        let rid = rc.id.unwrap_or_default();
                        let rs = rc.snippet?;
                        Some(Comment {
                            id: rid,
                            author_name: rs.author_display_name.unwrap_or_default(),
                            author_thumbnail: rs.author_profile_image_url.unwrap_or_default(),
                            text_display: rs.text_display.unwrap_or_default(),
                            published_at: rs
                                .published_at
                                .map(|d| d.to_string())
                                .unwrap_or_default(),
                            like_count: rs.like_count.unwrap_or(0),
                            reply_count: 0,
                            replies: Vec::new(),
                        })
                    })
                    .collect();

                if let Some(snippet) = item
                    .snippet
                    .and_then(|s| s.top_level_comment)
                    .and_then(|c| c.snippet)
                {
                    let author_name = snippet.author_display_name.unwrap_or_default();
                    let author_thumbnail = snippet.author_profile_image_url.unwrap_or_default();
                    let text_display = snippet.text_display.unwrap_or_default();
                    let published_at = snippet.published_at.unwrap_or_default();
                    let like_count = snippet.like_count.unwrap_or(0);

                    comments.push(Comment {
                        id: thread_id,
                        author_name,
                        author_thumbnail,
                        text_display,
                        published_at: published_at.to_string(),
                        like_count,
                        reply_count,
                        replies: parsed_replies,
                    });
                }
            }
        }
        Ok(Page::new(comments, next_page_token))
    }

    /// Fetch top comment threads for a video.
    pub async fn fetch_comments(&self, video_id: &str) -> Result<Vec<Comment>> {
        let page = self.fetch_comments_page(video_id, 20, None).await?;
        Ok(page.items)
    }

    /// Fetch replies for a specific top-level comment thread (`comments.list(parentId=...)`).
    pub async fn fetch_comment_replies(
        &self,
        parent_id: &str,
        max_results: u32,
    ) -> Result<Vec<Comment>> {
        let limit = max_results.clamp(1, 100);
        let (_resp, res) = retry_api_call(|| async {
            let mut req = self
                .hub
                .comments()
                .list(&vec!["snippet".to_string()])
                .parent_id(parent_id)
                .max_results(limit)
                .clear_scopes()
                .add_scope(google_youtube3::api::Scope::Readonly);
            if let Some(key) = &self.api_key {
                req = req.param("key", key);
            }
            req.doit().await
        })
        .await?;

        if let Some(q) = &self.quota_tracker {
            q.record_read();
        }

        let mut replies = Vec::new();
        if let Some(items) = res.items {
            for rc in items {
                let rid = rc.id.unwrap_or_default();
                if let Some(rs) = rc.snippet {
                    replies.push(Comment {
                        id: rid,
                        author_name: rs.author_display_name.unwrap_or_default(),
                        author_thumbnail: rs.author_profile_image_url.unwrap_or_default(),
                        text_display: rs.text_display.unwrap_or_default(),
                        published_at: rs.published_at.map(|d| d.to_string()).unwrap_or_default(),
                        like_count: rs.like_count.unwrap_or(0),
                        reply_count: 0,
                        replies: Vec::new(),
                    });
                }
            }
        }
        Ok(replies)
    }

    /// Post a new top-level comment on a video.
    pub async fn post_comment(&self, video_id: &str, text: &str) -> Result<Comment> {
        if self.is_api_key_only() {
            return Err(YoutubeError::AuthenticationRequired(
                "Posting a comment requires OAuth2 credentials, but client was initialized with an API key.".to_string(),
            ));
        }
        use google_youtube3::api::{
            Comment as YtComment, CommentSnippet as YtCommentSnippet, CommentThread,
            CommentThreadSnippet,
        };

        let comment_snippet = YtCommentSnippet {
            text_original: Some(text.to_string()),
            ..Default::default()
        };
        let top_level = YtComment {
            snippet: Some(comment_snippet),
            ..Default::default()
        };
        let thread_snippet = CommentThreadSnippet {
            video_id: Some(video_id.to_string()),
            top_level_comment: Some(top_level),
            ..Default::default()
        };
        let thread = CommentThread {
            snippet: Some(thread_snippet),
            ..Default::default()
        };

        let (_resp, created_thread) = retry_api_call(|| async {
            self.hub
                .comment_threads()
                .insert(thread.clone())
                .add_part("snippet")
                .doit()
                .await
        })
        .await?;

        let snippet = created_thread
            .snippet
            .and_then(|s| s.top_level_comment)
            .and_then(|c| c.snippet)
            .unwrap_or_default();

        Ok(Comment {
            id: created_thread.id.unwrap_or_default(),
            author_name: snippet
                .author_display_name
                .unwrap_or_else(|| "You".to_string()),
            author_thumbnail: snippet.author_profile_image_url.unwrap_or_default(),
            text_display: snippet.text_display.unwrap_or_else(|| text.to_string()),
            published_at: snippet
                .published_at
                .map(|dt| dt.to_string())
                .unwrap_or_else(|| "Just now".to_string()),
            like_count: 0,
            ..Default::default()
        })
    }

    /// Download a YouTube video by ID to the target path.
    pub async fn download_video<F>(
        &self,
        video_id: &str,
        output_path: &Path,
        on_progress: F,
    ) -> Result<()>
    where
        F: Fn(crate::download::DownloadProgress) + Send + Sync + 'static,
    {
        crate::download::download_video_direct(video_id, output_path, on_progress).await
    }

    /// Download a YouTube video by ID to the target path with custom [`DownloadOptions`](crate::download::DownloadOptions).
    pub async fn download_video_with_options<F>(
        &self,
        video_id: &str,
        output_path: &Path,
        options: &crate::download::DownloadOptions,
        on_progress: F,
    ) -> Result<()>
    where
        F: Fn(crate::download::DownloadProgress) + Send + Sync + 'static,
    {
        crate::download::download_video_with_options(video_id, output_path, options, on_progress)
            .await
    }

    /// Play the video using the system's default media player.
    pub fn play_video_system(&self, file_path: &Path) -> Result<()> {
        open::that(file_path).map_err(|e| YoutubeError::Media(e.to_string()))?;
        Ok(())
    }

    /// Play the audio of the downloaded video file using Rodio.
    pub async fn play_audio_rodio(file_path: std::path::PathBuf) -> Result<()> {
        crate::audio::play_audio_rodio(file_path).await
    }

    /// Fetch SponsorBlock skip segments (sponsors, intros, selfpromo, etc.) for a video.
    pub async fn fetch_skip_segments(
        &self,
        video_id: &str,
    ) -> Result<Vec<crate::sponsorblock::SkipSegment>> {
        let http = reqwest::Client::new();
        crate::sponsorblock::fetch_skip_segments(&http, video_id, None).await
    }

    /// Test the connection to YouTube by querying a single subscription.
    pub async fn test_connection(&self) -> Result<()> {
        let _ = self.list_subscriptions(1).await?;
        Ok(())
    }

    /// Stream the authenticated user's subscriptions as an asynchronous pinned [`BoxStream`].
    pub fn stream_subscriptions(&self, page_size: u32) -> BoxStream<'_, Result<Subscription>> {
        crate::models::paginate_stream(move |token| async move {
            self.list_subscriptions_page(page_size, token.as_deref())
                .await
        })
    }

    /// Stream uploaded videos from a channel as an asynchronous pinned [`BoxStream`].
    pub fn stream_videos<'a>(
        &'a self,
        channel_id: &'a str,
        page_size: u32,
    ) -> BoxStream<'a, Result<Video>> {
        crate::models::paginate_stream(move |token| async move {
            self.list_videos_page(channel_id, page_size, token.as_deref())
                .await
        })
    }

    /// Stream search results for a query string as an asynchronous pinned [`BoxStream`].
    pub fn stream_search<'a>(
        &'a self,
        query: &'a str,
        page_size: u32,
    ) -> BoxStream<'a, Result<Video>> {
        crate::models::paginate_stream(move |token| async move {
            self.search_videos_page(query, page_size, token.as_deref())
                .await
        })
    }

    /// Stream the authenticated user's playlists as an asynchronous pinned [`BoxStream`].
    pub fn stream_playlists(&self, page_size: u32) -> BoxStream<'_, Result<Playlist>> {
        crate::models::paginate_stream(move |token| async move {
            self.list_playlists_page(page_size, token.as_deref()).await
        })
    }

    /// Stream videos inside a playlist as an asynchronous pinned [`BoxStream`].
    pub fn stream_playlist_videos<'a>(
        &'a self,
        playlist_id: &'a str,
        page_size: u32,
    ) -> BoxStream<'a, Result<Video>> {
        crate::models::paginate_stream(move |token| async move {
            self.list_playlist_videos_page(playlist_id, page_size, token.as_deref())
                .await
        })
    }
}

impl YoutubeClient {
    /// Return the runtime capabilities supported by this client instance.
    pub fn capabilities(&self) -> BackendCapabilities {
        if self.is_api_key_only() {
            BackendCapabilities::api_key_readonly()
        } else {
            BackendCapabilities::full()
        }
    }
}

impl SubscriptionReader for YoutubeClient {
    async fn list_subscriptions(&self, max_results: u32) -> Result<Vec<Subscription>> {
        self.list_subscriptions(max_results).await
    }
}

impl SubscriptionMutator for YoutubeClient {
    async fn subscribe_to_channel(&self, channel_id: &str) -> Result<()> {
        self.subscribe_to_channel(channel_id).await
    }
    async fn unsubscribe_from_channel(&self, subscription_id: &str) -> Result<()> {
        self.unsubscribe_from_channel(subscription_id).await
    }
}

impl VideoReader for YoutubeClient {
    async fn list_videos(&self, channel_id: &str, max_results: u32) -> Result<Vec<Video>> {
        self.list_videos(channel_id, max_results).await
    }
    async fn search_videos(&self, query: &str, max_results: u32) -> Result<Vec<Video>> {
        self.search_videos(query, max_results).await
    }
    async fn search_videos_with_filter(
        &self,
        query: &str,
        max_results: u32,
        filter: Option<&SearchFilter>,
    ) -> Result<Vec<Video>> {
        self.search_videos_with_filter(query, max_results, filter)
            .await
    }
    async fn fetch_video_details(&self, video_id: &str) -> Result<VideoDetails> {
        self.fetch_video_details(video_id).await
    }
    async fn get_videos_batch(&self, video_ids: &[&str]) -> Result<Vec<VideoDetails>> {
        self.get_videos_batch(video_ids).await
    }
}

impl VideoMutator for YoutubeClient {
    async fn rate_video(&self, video_id: &str, rating: &str) -> Result<()> {
        self.rate_video(video_id, rating).await
    }
}

impl PlaylistReader for YoutubeClient {
    async fn list_playlists(&self, max_results: u32) -> Result<Vec<Playlist>> {
        self.list_playlists(max_results).await
    }
    async fn list_playlist_videos(
        &self,
        playlist_id: &str,
        max_results: u32,
    ) -> Result<Vec<Video>> {
        self.list_playlist_videos(playlist_id, max_results).await
    }
}

impl PlaylistMutator for YoutubeClient {
    async fn add_to_playlist(&self, playlist_id: &str, video_id: &str) -> Result<()> {
        self.add_to_playlist(playlist_id, video_id).await
    }
    async fn remove_from_playlist(&self, playlist_item_id: &str) -> Result<()> {
        self.remove_from_playlist(playlist_item_id).await
    }
    async fn create_playlist(&self, title: &str, description: Option<&str>) -> Result<Playlist> {
        self.create_playlist(title, description).await
    }
    async fn update_playlist(
        &self,
        playlist_id: &str,
        title: &str,
        description: Option<&str>,
    ) -> Result<Playlist> {
        self.update_playlist(playlist_id, title, description).await
    }
    async fn delete_playlist(&self, playlist_id: &str) -> Result<()> {
        self.delete_playlist(playlist_id).await
    }
}

impl CommentReader for YoutubeClient {
    async fn fetch_comments(&self, video_id: &str) -> Result<Vec<Comment>> {
        self.fetch_comments(video_id).await
    }
    async fn fetch_comments_page(
        &self,
        video_id: &str,
        max_results: u32,
        page_token: Option<&str>,
    ) -> Result<Page<Comment>> {
        self.fetch_comments_page(video_id, max_results, page_token)
            .await
    }
}

impl CommentWriter for YoutubeClient {
    async fn post_comment(&self, video_id: &str, text: &str) -> Result<Comment> {
        self.post_comment(video_id, text).await
    }
}

impl MediaDownloader for YoutubeClient {
    async fn download_media(
        &self,
        video_id: &str,
        output_path: &Path,
        progress_cb: Box<dyn Fn(&str) + Send + Sync>,
    ) -> Result<()> {
        self.download_video(video_id, output_path, move |prog| {
            progress_cb(&prog);
        })
        .await
    }
}

/// Initialize a `YoutubeClient` with resolved credentials and standard YouTube scopes.
pub async fn init_client(
    opt_client_id: Option<String>,
    opt_client_secret: Option<String>,
    config_path: &Path,
    token_cache_path: &Path,
) -> Result<YoutubeClient> {
    let (client_id, client_secret) =
        resolve_credentials(opt_client_id, opt_client_secret, config_path)?;

    let resolved_token_cache =
        if token_cache_path == Path::new("tokencache.json") && !token_cache_path.exists() {
            if let Some(global_dir) = crate::config::get_global_config_dir() {
                let _ = std::fs::create_dir_all(&global_dir);
                global_dir.join("tokencache.json")
            } else {
                token_cache_path.to_path_buf()
            }
        } else {
            token_cache_path.to_path_buf()
        };

    YoutubeClient::new_oauth_with_scopes(
        &client_id,
        &client_secret,
        &resolved_token_cache,
        YOUTUBE_SCOPES,
    )
    .await
}
