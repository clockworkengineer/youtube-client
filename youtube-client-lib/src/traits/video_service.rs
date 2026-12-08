use crate::Result;
use crate::models::{SearchFilter, Video, VideoDetails};

/// Read-only video query operations (Interface Segregation Principle).
pub trait VideoReader: Send + Sync {
    async fn list_videos(&self, channel_id: &str, max_results: u32) -> Result<Vec<Video>>;
    async fn search_videos(&self, query: &str, max_results: u32) -> Result<Vec<Video>>;
    async fn search_videos_with_filter(
        &self,
        query: &str,
        max_results: u32,
        filter: Option<&SearchFilter>,
    ) -> Result<Vec<Video>> {
        let _ = filter;
        self.search_videos(query, max_results).await
    }
    async fn fetch_video_details(&self, video_id: &str) -> Result<VideoDetails>;
    async fn get_videos_batch(&self, video_ids: &[&str]) -> Result<Vec<VideoDetails>>;
}

/// Authenticated video mutation operations (Interface Segregation Principle).
pub trait VideoMutator: Send + Sync {
    async fn rate_video(&self, video_id: &str, rating: &str) -> Result<()>;
}

/// Combined read + write video service trait.
pub trait VideoService: VideoReader + VideoMutator {}

impl<T: VideoReader + VideoMutator> VideoService for T {}
