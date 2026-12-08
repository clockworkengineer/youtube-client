use crate::Result;
use crate::models::{Playlist, Video};

/// Read-only playlist query operations (Interface Segregation Principle).
pub trait PlaylistReader: Send + Sync {
    async fn list_playlists(&self, max_results: u32) -> Result<Vec<Playlist>>;
    async fn list_playlist_videos(&self, playlist_id: &str, max_results: u32)
    -> Result<Vec<Video>>;
}

/// Playlist mutation operations (Interface Segregation Principle).
pub trait PlaylistMutator: Send + Sync {
    async fn add_to_playlist(&self, playlist_id: &str, video_id: &str) -> Result<()>;
    async fn remove_from_playlist(&self, playlist_item_id: &str) -> Result<()>;
    async fn create_playlist(&self, title: &str, description: Option<&str>) -> Result<Playlist>;
    async fn update_playlist(
        &self,
        playlist_id: &str,
        title: &str,
        description: Option<&str>,
    ) -> Result<Playlist>;
    async fn delete_playlist(&self, playlist_id: &str) -> Result<()>;
}

/// Combined read + write playlist service trait.
pub trait PlaylistService: PlaylistReader + PlaylistMutator {}

impl<T: PlaylistReader + PlaylistMutator> PlaylistService for T {}
