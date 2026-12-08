#![allow(async_fn_in_trait)]

pub mod comment_service;
pub mod downloader;
pub mod playlist_service;
pub mod subscription_service;
pub mod video_service;

pub use comment_service::{CommentReader, CommentService, CommentWriter};
pub use downloader::MediaDownloader;
pub use playlist_service::{PlaylistMutator, PlaylistReader, PlaylistService};
pub use subscription_service::{SubscriptionMutator, SubscriptionReader, SubscriptionService};
pub use video_service::{VideoMutator, VideoReader, VideoService};

use crate::Result;
use crate::config::Config;

/// Runtime capability flags advertised by a YouTube backend (Liskov Substitution Principle).
///
/// Allows callers to inspect supported operations upfront rather than relying on
/// `YoutubeError::AuthenticationRequired` runtime failures.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BackendCapabilities {
    pub can_rate_videos: bool,
    pub can_post_comments: bool,
    pub can_manage_playlists: bool,
    pub can_manage_subscriptions: bool,
    pub supports_search_filters: bool,
    pub supports_pagination: bool,
}

impl BackendCapabilities {
    /// Full authenticated OAuth or mock backend capabilities.
    pub const fn full() -> Self {
        Self {
            can_rate_videos: true,
            can_post_comments: true,
            can_manage_playlists: true,
            can_manage_subscriptions: true,
            supports_search_filters: true,
            supports_pagination: true,
        }
    }

    /// API-key-only read capabilities (no account mutations).
    pub const fn api_key_readonly() -> Self {
        Self {
            can_rate_videos: false,
            can_post_comments: false,
            can_manage_playlists: false,
            can_manage_subscriptions: false,
            supports_search_filters: true,
            supports_pagination: true,
        }
    }

    /// Account-free Local Privacy Mode capabilities (local subscriptions/playlists, no remote writes).
    pub const fn local_privacy() -> Self {
        Self {
            can_rate_videos: false,
            can_post_comments: false,
            can_manage_playlists: true,
            can_manage_subscriptions: true,
            supports_search_filters: false,
            supports_pagination: false,
        }
    }
}

/// Abstract configuration store port (Dependency Inversion Principle).
pub trait ConfigStore: Send + Sync {
    fn load(&self) -> Config;
    fn save(&self, config: &Config) -> Result<()>;
}

/// Default filesystem-backed [`ConfigStore`] delegating to `config::load_config` / `save_config`.
#[derive(Clone, Debug, Default)]
pub struct FsConfigStore;

impl ConfigStore for FsConfigStore {
    fn load(&self) -> Config {
        crate::config::load_config()
    }

    fn save(&self, config: &Config) -> Result<()> {
        crate::config::save_config(config).map_err(crate::error::YoutubeError::Io)
    }
}

/// In-memory [`ConfigStore`] for deterministic, filesystem-free unit tests.
#[derive(Debug, Default)]
pub struct MemoryConfigStore {
    inner: std::sync::RwLock<Config>,
}

impl MemoryConfigStore {
    pub fn new(config: Config) -> Self {
        Self {
            inner: std::sync::RwLock::new(config),
        }
    }
}

impl ConfigStore for MemoryConfigStore {
    fn load(&self) -> Config {
        self.inner.read().unwrap().clone()
    }

    fn save(&self, config: &Config) -> Result<()> {
        *self.inner.write().unwrap() = config.clone();
        Ok(())
    }
}

/// Abstract OS URL/file launcher port (Dependency Inversion Principle).
pub trait ExternalOpener: Send + Sync {
    fn open(&self, target: &str) -> std::result::Result<(), String>;
}

/// Default OS launcher delegating to `open::that_detached`.
#[derive(Clone, Debug, Default)]
pub struct SystemOpener;

impl ExternalOpener for SystemOpener {
    fn open(&self, target: &str) -> std::result::Result<(), String> {
        open::that_detached(target).map_err(|e| e.to_string())
    }
}

/// Composite read-only service trait across all YouTube domains.
pub trait YoutubeReadService:
    VideoReader + SubscriptionReader + PlaylistReader + CommentReader + Send + Sync
{
}

impl<T> YoutubeReadService for T where
    T: VideoReader + SubscriptionReader + PlaylistReader + CommentReader + Send + Sync
{
}

/// Composite service trait combining all YouTube client domain capabilities.
pub trait YoutubeApiService:
    VideoService + SubscriptionService + PlaylistService + CommentService + Send + Sync
{
}

impl<T> YoutubeApiService for T where
    T: VideoService + SubscriptionService + PlaylistService + CommentService + Send + Sync
{
}
