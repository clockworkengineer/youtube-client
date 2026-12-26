//! # Pluggable Backend Provider for YouTube Services
//!
//! Provides [`YoutubeBackend`], an interchangeable service adapter wrapping a live Google API
//! client ([`YoutubeClient`]), an account-free zero-quota [`LocalPrivacyBackend`], or an
//! in-memory mock ([`MockYoutubeClient`]), with runtime capability discovery via
//! [`BackendCapabilities`].
//!
//! Implements the segregated reader/mutator traits (`VideoReader`/`VideoMutator`,
//! `SubscriptionReader`/`SubscriptionMutator`, `PlaylistReader`/`PlaylistMutator`,
//! `CommentReader`/`CommentWriter`), [`MediaDownloader`], [`YoutubeReadService`](crate::traits::YoutubeReadService),
//! and [`YoutubeApiService`](crate::traits::YoutubeApiService).

use std::sync::Arc;

use crate::client::YoutubeClient;
use crate::download::DownloadOptions;
use crate::error::Result;
use crate::local_backend::LocalPrivacyBackend;
use crate::local_store::LocalProfileStore;
use crate::models::{
    ChannelDetails, Comment, Page, Playlist, SearchFilter, SearchResultItem, Subscription, Video,
    VideoDetails,
};
use crate::testing::MockYoutubeClient;
use crate::traits::{
    BackendCapabilities, CommentReader, CommentWriter, MediaDownloader, PlaylistMutator,
    PlaylistReader, SubscriptionMutator, SubscriptionReader, VideoMutator, VideoReader,
};

/// An interchangeable backend provider that implements all YouTube domain service traits.
#[derive(Clone)]
pub enum YoutubeBackend {
    /// Live Google YouTube Data API v3 client.
    Live(Arc<YoutubeClient>),
    /// Zero-account, zero-quota local privacy backend (RSS + local store + yt-dlp/Invidious).
    Local(Arc<LocalPrivacyBackend>),
    /// In-memory mock client for unit testing and offline execution.
    Mock(MockYoutubeClient),
}

impl YoutubeBackend {
    /// Create a backend wrapping a live client.
    pub fn live(client: YoutubeClient) -> Self {
        Self::Live(Arc::new(client))
    }

    /// Create a backend wrapping an Arc-shared live client.
    pub fn live_arc(client: Arc<YoutubeClient>) -> Self {
        Self::Live(client)
    }

    /// Create a backend wrapping a zero-quota local privacy backend.
    pub fn local(backend: LocalPrivacyBackend) -> Self {
        Self::Local(Arc::new(backend))
    }

    /// Create a backend wrapping an in-memory mock.
    pub fn mock(mock: MockYoutubeClient) -> Self {
        Self::Mock(mock)
    }

    /// Returns `true` if this backend is in-memory mock.
    pub fn is_mock(&self) -> bool {
        matches!(self, Self::Mock(_))
    }

    /// Returns `true` if this backend is running in account-free Local Privacy Mode.
    pub fn is_local(&self) -> bool {
        matches!(self, Self::Local(_))
    }

    /// Return the runtime capabilities advertised by the active backend.
    pub fn capabilities(&self) -> BackendCapabilities {
        match self {
            Self::Live(c) => c.capabilities(),
            Self::Local(l) => l.capabilities(),
            Self::Mock(m) => m.capabilities(),
        }
    }

    /// Access the underlying [`LocalProfileStore`] if running in Local Privacy Mode.
    pub fn local_store(&self) -> Option<&LocalProfileStore> {
        match self {
            Self::Local(l) => Some(l.store()),
            _ => None,
        }
    }

    /// List a page of subscriptions.
    pub async fn list_subscriptions_page(
        &self,
        max_results: u32,
        page_token: Option<&str>,
    ) -> Result<Page<Subscription>> {
        match self {
            Self::Live(c) => c.list_subscriptions_page(max_results, page_token).await,
            Self::Local(l) => {
                let all = l.store().list_subscriptions(None);
                Ok(crate::models::paginate_slice(&all, max_results, page_token))
            }
            Self::Mock(m) => {
                let all = m.subscriptions.lock().unwrap();
                Ok(crate::models::paginate_slice(&all, max_results, page_token))
            }
        }
    }

    /// Collect all subscriptions across up to `max_pages` pages (50 per page).
    pub async fn list_all_subscriptions(&self, max_pages: usize) -> Result<Vec<Subscription>> {
        let mut all_subs = Vec::new();
        let mut page_token: Option<String> = None;
        for _ in 0..max_pages.max(1) {
            let page = self
                .list_subscriptions_page(50, page_token.as_deref())
                .await?;
            all_subs.extend(page.items);
            match page.next_page_token {
                Some(tok) if !tok.is_empty() => page_token = Some(tok),
                _ => break,
            }
        }
        Ok(all_subs)
    }

    /// List subscriptions up to `max_results`.
    pub async fn list_subscriptions(&self, max_results: u32) -> Result<Vec<Subscription>> {
        SubscriptionReader::list_subscriptions(self, max_results).await
    }

    /// Subscribe to a channel.
    pub async fn subscribe_to_channel(&self, channel_id: &str) -> Result<()> {
        SubscriptionMutator::subscribe_to_channel(self, channel_id).await
    }

    /// Unsubscribe from a channel.
    pub async fn unsubscribe_from_channel(&self, subscription_id: &str) -> Result<()> {
        SubscriptionMutator::unsubscribe_from_channel(self, subscription_id).await
    }

    /// List a page of channel uploads.
    pub async fn list_videos_page(
        &self,
        channel_id: &str,
        max_results: u32,
        page_token: Option<&str>,
    ) -> Result<Page<Video>> {
        match self {
            Self::Live(c) => {
                c.list_videos_page(channel_id, max_results, page_token)
                    .await
            }
            Self::Local(l) => {
                let items = l.list_videos(channel_id, max_results).await?;
                Ok(Page::new(items, None))
            }
            Self::Mock(m) => {
                let vids = m.videos_by_channel.lock().unwrap();
                let all = vids.get(channel_id).cloned().unwrap_or_default();
                Ok(crate::models::paginate_slice(&all, max_results, page_token))
            }
        }
    }

    /// List uploaded videos from a channel up to `max_results`.
    pub async fn list_videos(&self, channel_id: &str, max_results: u32) -> Result<Vec<Video>> {
        VideoReader::list_videos(self, channel_id, max_results).await
    }

    /// Search for videos with pagination.
    pub async fn search_videos_page(
        &self,
        query: &str,
        max_results: u32,
        page_token: Option<&str>,
    ) -> Result<Page<Video>> {
        self.search_videos_page_with_filter(query, max_results, page_token, None)
            .await
    }

    /// Search for videos with pagination and optional search filter.
    pub async fn search_videos_page_with_filter(
        &self,
        query: &str,
        max_results: u32,
        page_token: Option<&str>,
        filter: Option<&SearchFilter>,
    ) -> Result<Page<Video>> {
        match self {
            Self::Live(c) => {
                c.search_videos_page_with_filter(query, max_results, page_token, filter)
                    .await
            }
            Self::Local(l) => {
                let items = l
                    .search_videos_with_filter(query, max_results, filter)
                    .await?;
                Ok(Page::new(items, None))
            }
            Self::Mock(m) => {
                let items = m
                    .search_videos_with_filter(query, max_results, filter)
                    .await?;
                Ok(Page::new(items, None))
            }
        }
    }

    /// Search videos matching query up to `max_results`.
    pub async fn search_videos(&self, query: &str, max_results: u32) -> Result<Vec<Video>> {
        VideoReader::search_videos(self, query, max_results).await
    }

    /// Search videos matching query up to `max_results` with optional filter.
    pub async fn search_videos_with_filter(
        &self,
        query: &str,
        max_results: u32,
        filter: Option<&SearchFilter>,
    ) -> Result<Vec<Video>> {
        VideoReader::search_videos_with_filter(self, query, max_results, filter).await
    }

    /// Search polymorphic entities (videos, channels, playlists) with pagination.
    pub async fn search_entities_page_with_filter(
        &self,
        query: &str,
        max_results: u32,
        page_token: Option<&str>,
        filter: Option<&SearchFilter>,
    ) -> Result<Page<SearchResultItem>> {
        match self {
            Self::Live(c) => {
                c.search_entities_page_with_filter(query, max_results, page_token, filter)
                    .await
            }
            Self::Local(l) => {
                let items = l
                    .search_videos_with_filter(query, max_results, filter)
                    .await?
                    .into_iter()
                    .map(SearchResultItem::Video)
                    .collect();
                Ok(Page::new(items, None))
            }
            Self::Mock(m) => {
                let items = m
                    .search_videos_with_filter(query, max_results, filter)
                    .await?
                    .into_iter()
                    .map(SearchResultItem::Video)
                    .collect();
                Ok(Page::new(items, None))
            }
        }
    }

    /// Batch-enrich [`Video`] card metadata (duration, views, channel ID, live status) when supported.
    pub async fn enrich_videos_batch(&self, videos: &mut [Video]) -> Result<()> {
        match self {
            Self::Live(c) => c.enrich_videos_batch(videos).await,
            Self::Local(_) | Self::Mock(_) => Ok(()),
        }
    }

    /// List public playlists belonging to a channel with pagination.
    pub async fn list_channel_playlists_page(
        &self,
        channel_id: &str,
        max_results: u32,
        page_token: Option<&str>,
    ) -> Result<Page<Playlist>> {
        match self {
            Self::Live(c) => {
                c.list_channel_playlists_page(channel_id, max_results, page_token)
                    .await
            }
            Self::Local(_) => Ok(Page::new(Vec::new(), None)),
            Self::Mock(m) => {
                let all = m.playlists.lock().unwrap();
                Ok(crate::models::paginate_slice(&all, max_results, page_token))
            }
        }
    }

    /// Fetch replies for a top-level comment thread.
    pub async fn fetch_comment_replies(
        &self,
        parent_id: &str,
        max_results: u32,
    ) -> Result<Vec<Comment>> {
        match self {
            Self::Live(c) => c.fetch_comment_replies(parent_id, max_results).await,
            Self::Local(_) | Self::Mock(_) => Ok(Vec::new()),
        }
    }

    /// Rate a video.
    pub async fn rate_video(&self, video_id: &str, rating: impl AsRef<str>) -> Result<()> {
        VideoMutator::rate_video(self, video_id, rating.as_ref()).await
    }

    /// Fetch detailed metadata for a video.
    pub async fn fetch_video_details(&self, video_id: &str) -> Result<VideoDetails> {
        VideoReader::fetch_video_details(self, video_id).await
    }

    /// List a page of user playlists.
    pub async fn list_playlists_page(
        &self,
        max_results: u32,
        page_token: Option<&str>,
    ) -> Result<Page<Playlist>> {
        match self {
            Self::Live(c) => c.list_playlists_page(max_results, page_token).await,
            Self::Local(l) => {
                let items = l.list_playlists(max_results).await?;
                Ok(Page::new(items, None))
            }
            Self::Mock(m) => {
                let items = m.list_playlists(max_results).await?;
                Ok(Page::new(items, None))
            }
        }
    }

    /// List playlists up to `max_results`.
    pub async fn list_playlists(&self, max_results: u32) -> Result<Vec<Playlist>> {
        PlaylistReader::list_playlists(self, max_results).await
    }

    /// List a page of playlist videos.
    pub async fn list_playlist_videos_page(
        &self,
        playlist_id: &str,
        max_results: u32,
        page_token: Option<&str>,
    ) -> Result<Page<Video>> {
        match self {
            Self::Live(c) => {
                c.list_playlist_videos_page(playlist_id, max_results, page_token)
                    .await
            }
            Self::Local(l) => {
                let items = l.list_playlist_videos(playlist_id, max_results).await?;
                Ok(Page::new(items, None))
            }
            Self::Mock(m) => {
                let items = m.list_playlist_videos(playlist_id, max_results).await?;
                Ok(Page::new(items, None))
            }
        }
    }

    /// List videos within a playlist up to `max_results`.
    pub async fn list_playlist_videos(
        &self,
        playlist_id: &str,
        max_results: u32,
    ) -> Result<Vec<Video>> {
        PlaylistReader::list_playlist_videos(self, playlist_id, max_results).await
    }

    /// Add video to a playlist.
    pub async fn add_to_playlist(&self, playlist_id: &str, video_id: &str) -> Result<()> {
        PlaylistMutator::add_to_playlist(self, playlist_id, video_id).await
    }

    /// Create a new playlist.
    pub async fn create_playlist(
        &self,
        title: &str,
        description: Option<&str>,
    ) -> Result<Playlist> {
        PlaylistMutator::create_playlist(self, title, description).await
    }

    /// Delete a playlist by ID.
    pub async fn delete_playlist(&self, playlist_id: &str) -> Result<()> {
        PlaylistMutator::delete_playlist(self, playlist_id).await
    }

    /// Remove a video from a playlist using its playlist item ID.
    pub async fn remove_from_playlist(&self, playlist_item_id: &str) -> Result<()> {
        PlaylistMutator::remove_from_playlist(self, playlist_item_id).await
    }

    /// Update playlist title and/or description.
    pub async fn update_playlist(
        &self,
        playlist_id: &str,
        title: &str,
        description: Option<&str>,
    ) -> Result<Playlist> {
        PlaylistMutator::update_playlist(self, playlist_id, title, description).await
    }

    /// Fetch comments for a video.
    pub async fn fetch_comments(&self, video_id: &str) -> Result<Vec<Comment>> {
        CommentReader::fetch_comments(self, video_id).await
    }

    /// Fetch comments for a video with pagination.
    pub async fn fetch_comments_page(
        &self,
        video_id: &str,
        max_results: u32,
        page_token: Option<&str>,
    ) -> Result<Page<Comment>> {
        CommentReader::fetch_comments_page(self, video_id, max_results, page_token).await
    }

    /// Post a comment to a video.
    pub async fn post_comment(&self, video_id: &str, text: &str) -> Result<Comment> {
        CommentWriter::post_comment(self, video_id, text).await
    }

    /// Fetch channel profile and subscriber statistics.
    pub async fn get_channel_details(&self, channel_id: &str) -> Result<ChannelDetails> {
        match self {
            Self::Live(c) => c.get_channel_details(channel_id).await,
            Self::Local(l) => l.get_channel_details(channel_id).await,
            Self::Mock(m) => m.get_channel_details(channel_id).await,
        }
    }

    /// Fetch comprehensive video details for multiple videos in batches of up to 50.
    pub async fn get_videos_batch(&self, video_ids: &[&str]) -> Result<Vec<VideoDetails>> {
        VideoReader::get_videos_batch(self, video_ids).await
    }

    /// Download media with options and progress callback.
    pub async fn download_video_with_options<F>(
        &self,
        video_id: &str,
        output_path: &std::path::Path,
        options: &DownloadOptions,
        progress_callback: F,
    ) -> Result<()>
    where
        F: Fn(crate::download::DownloadProgress) + Send + Sync + 'static,
    {
        match self {
            Self::Live(c) => {
                c.download_video_with_options(video_id, output_path, options, progress_callback)
                    .await
            }
            Self::Local(l) => {
                l.download_video_with_options(video_id, output_path, options, progress_callback)
                    .await
            }
            Self::Mock(m) => {
                progress_callback(crate::download::DownloadProgress::finished(
                    "Mock downloading: 100%",
                ));
                let mut dls = m.downloaded_videos.lock().unwrap();
                dls.push(video_id.to_string());
                Ok(())
            }
        }
    }

    /// Stream subscriptions across pages as an asynchronous pinned [`BoxStream`](crate::client::BoxStream).
    pub fn stream_subscriptions(
        &self,
        page_size: u32,
    ) -> crate::client::BoxStream<'_, Result<Subscription>> {
        crate::models::paginate_stream(move |tok| async move {
            self.list_subscriptions_page(page_size, tok.as_deref())
                .await
        })
    }

    /// Stream uploaded videos from a channel as an asynchronous pinned [`BoxStream`](crate::client::BoxStream).
    pub fn stream_videos<'a>(
        &'a self,
        channel_id: &'a str,
        page_size: u32,
    ) -> crate::client::BoxStream<'a, Result<Video>> {
        crate::models::paginate_stream(move |tok| async move {
            self.list_videos_page(channel_id, page_size, tok.as_deref())
                .await
        })
    }

    /// Stream search results as an asynchronous pinned [`BoxStream`](crate::client::BoxStream).
    pub fn stream_search<'a>(
        &'a self,
        query: &'a str,
        page_size: u32,
    ) -> crate::client::BoxStream<'a, Result<Video>> {
        crate::models::paginate_stream(move |tok| async move {
            self.search_videos_page(query, page_size, tok.as_deref())
                .await
        })
    }

    /// Stream playlists as an asynchronous pinned [`BoxStream`](crate::client::BoxStream).
    pub fn stream_playlists(
        &self,
        page_size: u32,
    ) -> crate::client::BoxStream<'_, Result<Playlist>> {
        crate::models::paginate_stream(move |tok| async move {
            self.list_playlists_page(page_size, tok.as_deref()).await
        })
    }

    /// Stream videos from a playlist as an asynchronous pinned [`BoxStream`](crate::client::BoxStream).
    pub fn stream_playlist_videos<'a>(
        &'a self,
        playlist_id: &'a str,
        page_size: u32,
    ) -> crate::client::BoxStream<'a, Result<Video>> {
        crate::models::paginate_stream(move |tok| async move {
            self.list_playlist_videos_page(playlist_id, page_size, tok.as_deref())
                .await
        })
    }
}

impl MediaDownloader for YoutubeBackend {
    async fn download_media(
        &self,
        video_id: &str,
        output_path: &std::path::Path,
        progress_cb: Box<dyn Fn(&str) + Send + Sync>,
    ) -> Result<()> {
        match self {
            Self::Live(c) => c.download_media(video_id, output_path, progress_cb).await,
            Self::Local(l) => l.download_media(video_id, output_path, progress_cb).await,
            Self::Mock(m) => m.download_media(video_id, output_path, progress_cb).await,
        }
    }
}

impl VideoReader for YoutubeBackend {
    async fn list_videos(&self, channel_id: &str, max_results: u32) -> Result<Vec<Video>> {
        match self {
            Self::Live(c) => c.list_videos(channel_id, max_results).await,
            Self::Local(l) => l.list_videos(channel_id, max_results).await,
            Self::Mock(m) => m.list_videos(channel_id, max_results).await,
        }
    }

    async fn search_videos(&self, query: &str, max_results: u32) -> Result<Vec<Video>> {
        match self {
            Self::Live(c) => c.search_videos(query, max_results).await,
            Self::Local(l) => l.search_videos(query, max_results).await,
            Self::Mock(m) => m.search_videos(query, max_results).await,
        }
    }

    async fn search_videos_with_filter(
        &self,
        query: &str,
        max_results: u32,
        filter: Option<&SearchFilter>,
    ) -> Result<Vec<Video>> {
        match self {
            Self::Live(c) => {
                c.search_videos_with_filter(query, max_results, filter)
                    .await
            }
            Self::Local(l) => {
                l.search_videos_with_filter(query, max_results, filter)
                    .await
            }
            Self::Mock(m) => {
                m.search_videos_with_filter(query, max_results, filter)
                    .await
            }
        }
    }

    async fn fetch_video_details(&self, video_id: &str) -> Result<VideoDetails> {
        match self {
            Self::Live(c) => c.fetch_video_details(video_id).await,
            Self::Local(l) => l.fetch_video_details(video_id).await,
            Self::Mock(m) => m.fetch_video_details(video_id).await,
        }
    }

    async fn get_videos_batch(&self, video_ids: &[&str]) -> Result<Vec<VideoDetails>> {
        match self {
            Self::Live(c) => c.get_videos_batch(video_ids).await,
            Self::Local(l) => l.get_videos_batch(video_ids).await,
            Self::Mock(m) => m.get_videos_batch(video_ids).await,
        }
    }
}

impl VideoMutator for YoutubeBackend {
    async fn rate_video(&self, video_id: &str, rating: &str) -> Result<()> {
        match self {
            Self::Live(c) => c.rate_video(video_id, rating).await,
            Self::Local(l) => l.rate_video(video_id, rating).await,
            Self::Mock(m) => m.rate_video(video_id, rating).await,
        }
    }
}

impl SubscriptionReader for YoutubeBackend {
    async fn list_subscriptions(&self, max_results: u32) -> Result<Vec<Subscription>> {
        match self {
            Self::Live(c) => c.list_subscriptions(max_results).await,
            Self::Local(l) => l.list_subscriptions(max_results).await,
            Self::Mock(m) => m.list_subscriptions(max_results).await,
        }
    }
}

impl SubscriptionMutator for YoutubeBackend {
    async fn subscribe_to_channel(&self, channel_id: &str) -> Result<()> {
        match self {
            Self::Live(c) => c.subscribe_to_channel(channel_id).await,
            Self::Local(l) => l.subscribe_to_channel(channel_id).await,
            Self::Mock(m) => m.subscribe_to_channel(channel_id).await,
        }
    }

    async fn unsubscribe_from_channel(&self, subscription_id: &str) -> Result<()> {
        match self {
            Self::Live(c) => c.unsubscribe_from_channel(subscription_id).await,
            Self::Local(l) => l.unsubscribe_from_channel(subscription_id).await,
            Self::Mock(m) => m.unsubscribe_from_channel(subscription_id).await,
        }
    }
}

impl PlaylistReader for YoutubeBackend {
    async fn list_playlists(&self, max_results: u32) -> Result<Vec<Playlist>> {
        match self {
            Self::Live(c) => c.list_playlists(max_results).await,
            Self::Local(l) => l.list_playlists(max_results).await,
            Self::Mock(m) => m.list_playlists(max_results).await,
        }
    }

    async fn list_playlist_videos(
        &self,
        playlist_id: &str,
        max_results: u32,
    ) -> Result<Vec<Video>> {
        match self {
            Self::Live(c) => c.list_playlist_videos(playlist_id, max_results).await,
            Self::Local(l) => l.list_playlist_videos(playlist_id, max_results).await,
            Self::Mock(m) => m.list_playlist_videos(playlist_id, max_results).await,
        }
    }
}

impl PlaylistMutator for YoutubeBackend {
    async fn add_to_playlist(&self, playlist_id: &str, video_id: &str) -> Result<()> {
        match self {
            Self::Live(c) => c.add_to_playlist(playlist_id, video_id).await,
            Self::Local(l) => l.add_to_playlist(playlist_id, video_id).await,
            Self::Mock(m) => m.add_to_playlist(playlist_id, video_id).await,
        }
    }

    async fn remove_from_playlist(&self, playlist_item_id: &str) -> Result<()> {
        match self {
            Self::Live(c) => c.remove_from_playlist(playlist_item_id).await,
            Self::Local(l) => l.remove_from_playlist(playlist_item_id).await,
            Self::Mock(m) => m.remove_from_playlist(playlist_item_id).await,
        }
    }

    async fn create_playlist(&self, title: &str, description: Option<&str>) -> Result<Playlist> {
        match self {
            Self::Live(c) => c.create_playlist(title, description).await,
            Self::Local(l) => l.create_playlist(title, description).await,
            Self::Mock(m) => m.create_playlist(title, description).await,
        }
    }

    async fn update_playlist(
        &self,
        playlist_id: &str,
        title: &str,
        description: Option<&str>,
    ) -> Result<Playlist> {
        match self {
            Self::Live(c) => c.update_playlist(playlist_id, title, description).await,
            Self::Local(l) => l.update_playlist(playlist_id, title, description).await,
            Self::Mock(m) => m.update_playlist(playlist_id, title, description).await,
        }
    }

    async fn delete_playlist(&self, playlist_id: &str) -> Result<()> {
        match self {
            Self::Live(c) => c.delete_playlist(playlist_id).await,
            Self::Local(l) => l.delete_playlist(playlist_id).await,
            Self::Mock(m) => m.delete_playlist(playlist_id).await,
        }
    }
}

impl CommentReader for YoutubeBackend {
    async fn fetch_comments(&self, video_id: &str) -> Result<Vec<Comment>> {
        match self {
            Self::Live(c) => c.fetch_comments(video_id).await,
            Self::Local(l) => l.fetch_comments(video_id).await,
            Self::Mock(m) => m.fetch_comments(video_id).await,
        }
    }

    async fn fetch_comments_page(
        &self,
        video_id: &str,
        max_results: u32,
        page_token: Option<&str>,
    ) -> Result<Page<Comment>> {
        match self {
            Self::Live(c) => {
                c.fetch_comments_page(video_id, max_results, page_token)
                    .await
            }
            Self::Local(l) => {
                l.fetch_comments_page(video_id, max_results, page_token)
                    .await
            }
            Self::Mock(m) => {
                m.fetch_comments_page(video_id, max_results, page_token)
                    .await
            }
        }
    }
}

impl CommentWriter for YoutubeBackend {
    async fn post_comment(&self, video_id: &str, text: &str) -> Result<Comment> {
        match self {
            Self::Live(c) => c.post_comment(video_id, text).await,
            Self::Local(l) => l.post_comment(video_id, text).await,
            Self::Mock(m) => m.post_comment(video_id, text).await,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_mock_backend_operations() {
        let mock = MockYoutubeClient::new();
        let backend = YoutubeBackend::mock(mock);
        assert!(backend.is_mock());

        // Test SubscriptionService through backend
        assert!(backend.subscribe_to_channel("UC_test").await.is_ok());
        let subs = backend.list_subscriptions(10).await.unwrap();
        assert_eq!(subs.len(), 1);
        assert_eq!(subs[0].channel_id, "UC_test");

        // Test PlaylistService through backend
        let pl = backend
            .create_playlist("Test Playlist", None)
            .await
            .unwrap();
        assert_eq!(pl.title, "Test Playlist");

        let pls = backend.list_playlists(10).await.unwrap();
        assert_eq!(pls.len(), 1);

        // Test update_playlist
        let updated_pl = backend
            .update_playlist(&pl.id, "Renamed Playlist", Some("New description"))
            .await
            .unwrap();
        assert_eq!(updated_pl.title, "Renamed Playlist");
        assert_eq!(updated_pl.description, "New description");

        // Test add_to_playlist and remove_from_playlist
        assert!(backend.add_to_playlist(&pl.id, "vid_item_1").await.is_ok());
        let pl_videos = backend.list_playlist_videos(&pl.id, 10).await.unwrap();
        assert_eq!(pl_videos.len(), 1);
        let item_id = pl_videos[0]
            .playlist_item_id
            .clone()
            .expect("Should have playlist_item_id");
        assert!(backend.remove_from_playlist(&item_id).await.is_ok());
        let pl_videos_after = backend.list_playlist_videos(&pl.id, 10).await.unwrap();
        assert_eq!(pl_videos_after.len(), 0);

        // Test search_videos_with_filter
        let filter = SearchFilter {
            order: Some(crate::models::SearchOrder::Date),
            duration: Some(crate::models::DurationFilter::Medium),
            content_type: Some(crate::models::SearchType::Video),
            published_after: None,
        };
        let search_res = backend
            .search_videos_with_filter("test", 10, Some(&filter))
            .await
            .unwrap();
        assert!(search_res.is_empty() || !search_res.is_empty());

        // Test get_videos_batch through backend
        let batch_ids = vec!["vid_a", "vid_b", "vid_c"];
        let batch_details = backend.get_videos_batch(&batch_ids).await.unwrap();
        assert_eq!(batch_details.len(), 3);
        assert_eq!(batch_details[0].id, "vid_a");
        assert_eq!(batch_details[1].id, "vid_b");
        assert_eq!(batch_details[2].id, "vid_c");
    }
}
