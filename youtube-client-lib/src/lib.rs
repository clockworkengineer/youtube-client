//! # YouTube Client Library (`youtube-client-lib`)
//!
//! A modular, asynchronous Rust library for interacting with the YouTube Data API v3,
//! managing subscriptions, browsing uploaded videos and playlists, streaming audio via Rodio,
//! and downloading media streams via yt-dlp.
//!
//! ## Architecture Overview
//!
//! The library is organized around SOLID principles and clean module boundaries:
//! - **[`client::YoutubeClient`] & [`backend::YoutubeBackend`]**: Core YouTube Data API v3 client, [`builder::YoutubeClientBuilder`], and unified backend adapter supporting live OAuth/API-key, [`local_backend::LocalPrivacyBackend`], and [`testing::MockYoutubeClient`].
//! - **[`traits`]**: Segregated read/write service traits (`VideoReader`/`VideoMutator`, `SubscriptionReader`/`SubscriptionMutator`, `PlaylistReader`/`PlaylistMutator`, `CommentReader`/`CommentWriter`, `YoutubeReadService`, `YoutubeApiService`, `MediaDownloader`), [`traits::BackendCapabilities`], [`traits::ConfigStore`], and [`traits::ExternalOpener`].
//! - **[`local_store`], [`feed_filter`], [`invidious`], [`ytdlp_metadata`], [`rss`], [`feed`]**: Zero-account, zero-quota Local Privacy Mode persistence, content filtering, concurrent Atom/RSS feeds, Invidious API, and `yt-dlp` JSON metadata extraction.
//! - **[`player`], [`mpv_ipc`], [`sponsorblock`], [`dearrow`], [`chapters`], [`queue`], [`download`], [`audio`]**: Pluggable media players with `PlayerCapabilities`/`PlayerArgStrategy`, MPV IPC sync, SponsorBlock EDL, DeArrow titles, chapter/timestamp parsing, playback queue, `YtDlpDownloader`, and Rodio audio.
//! - **[`models`]**: Rich domain types including [`models::Video`], [`models::Playlist`], [`models::Subscription`], [`models::Comment`], typed [`models::Rating`], and generic [`models::Page`] (`paginate_slice`, `paginate_stream`).
//! - **[`quota`] & [`cache`]**: Daily YouTube API v3 quota tracking and in-memory/disk TTL metadata caching.
//! - **[`importers`]**: Interoperability across OPML XML, Google Takeout CSV, NewPipe JSON, and FreeTube `.db` NDJSON.
//! - **[`config`] & [`utils`]**: Backwards-compatible `Config` + segregated projections (`AuthConfig`, `DownloadConfig`, `PlaybackConfig`, `UiConfig`), and 6 single-responsibility utility submodules (`validation`, `formatting`, `persistence`, `library_scanner`, `logging`, `ryd`).
//!
//! ## Quickstart Example
//!
//! ```no_run
//! use youtube_client_lib::{YoutubeClient, VideoService, Rating};
//! use std::path::Path;
//!
//! #[tokio::main]
//! async fn main() -> Result<(), Box<dyn std::error::Error>> {
//!     let client = YoutubeClient::builder()
//!         .with_credentials("MY_CLIENT_ID", "MY_CLIENT_SECRET")
//!         .with_token_cache("tokencache.json")
//!         .build()
//!         .await?;
//!
//!     let videos = client.list_videos("UC_x5XG1OV2P6uZZ5FSM9Ttw", 10).await?;
//!     for video in videos {
//!         println!("Title: {}", video.title);
//!     }
//!
//!     Ok(())
//! }
//! ```

pub mod audio;
pub mod auth;
pub mod auto_sync;
pub mod backend;
pub mod backup;
pub mod bookmarks;
pub mod builder;
pub mod cache;
pub mod chapters;
pub mod client;
pub mod config;
pub mod dearrow;
pub mod digest;
pub mod download;
pub mod download_queue;
pub mod error;
pub mod feed;
pub mod feed_filter;
pub mod importers;
pub mod invidious;
pub mod local_backend;
pub mod local_store;
pub mod models;
pub mod mpv_ipc;
pub mod player;
pub mod queue;
pub mod quota;
pub mod retry;
pub mod rss;
pub mod sponsorblock;
pub mod suggest;
pub mod testing;
pub mod tool_manager;
pub mod traits;
pub mod transcript;
pub mod utils;
pub mod ytdlp_metadata;

pub use audio::*;
pub use auth::*;
pub use auto_sync::*;
pub use backend::*;
pub use backup::*;
pub use bookmarks::*;
pub use builder::YoutubeClientBuilder;
pub use cache::*;
pub use chapters::*;
pub use client::*;
pub use config::*;
pub use dearrow::*;
pub use digest::*;
pub use download::*;
pub use download_queue::*;
pub use error::*;
pub use feed::*;
pub use feed_filter::*;
pub use importers::*;
pub use invidious::*;
pub use local_backend::*;
pub use local_store::*;
pub use models::*;
pub use mpv_ipc::*;
pub use player::*;
pub use queue::*;
pub use quota::*;
pub use rss::*;
pub use sponsorblock::*;
pub use suggest::*;
pub use testing::MockYoutubeClient;
pub use tool_manager::*;
pub use traits::*;
pub use transcript::*;
pub use utils::*;
pub use ytdlp_metadata::*;
pub use yup_oauth2;
pub use yup_oauth2::InstalledFlowReturnMethod;

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[tokio::test]
    async fn test_new_oauth_invalid_credentials() {
        let temp_dir = std::env::temp_dir();
        let cache_path = temp_dir.join("dummy_youtube_token_cache.json");

        let dummy_cache_content = r#"[
            {
                "scopes": ["https://www.googleapis.com/auth/youtube.readonly"],
                "token": {
                    "access_token": "dummy_access_token",
                    "refresh_token": "dummy_refresh_token",
                    "token_type": "Bearer",
                    "expires_at": "2020-01-01T00:00:00Z"
                }
            }
        ]"#;

        std::fs::write(&cache_path, dummy_cache_content).unwrap();

        let client =
            YoutubeClient::new_oauth("invalid_client_id", "invalid_client_secret", &cache_path)
                .await;

        let _ = std::fs::remove_file(&cache_path);
        assert!(client.is_err());
    }

    #[tokio::test]
    async fn test_new_api_key_initialization() {
        let client = YoutubeClient::new_api_key("AIzaSyDummyKeyTest123")
            .await
            .expect("Failed to initialize API Key client");

        assert!(client.is_api_key_only());
        assert_eq!(client.api_key(), Some("AIzaSyDummyKeyTest123"));

        // Private endpoints must return AuthenticationRequired error
        let sub_err = client.list_subscriptions_page(10, None).await;
        match sub_err {
            Err(YoutubeError::AuthenticationRequired(msg)) => {
                assert!(msg.contains("OAuth2"));
            }
            other => panic!("Expected AuthenticationRequired error, got: {other:?}"),
        }

        let rate_err = client.rate_video("test_vid", "like").await;
        match rate_err {
            Err(YoutubeError::AuthenticationRequired(_)) => {}
            other => panic!("Expected AuthenticationRequired error for rate_video, got: {other:?}"),
        }

        let playlist_err = client.create_playlist("Test PL", None).await;
        match playlist_err {
            Err(YoutubeError::AuthenticationRequired(_)) => {}
            other => {
                panic!("Expected AuthenticationRequired error for create_playlist, got: {other:?}")
            }
        }
    }

    #[test]
    fn test_check_token_cache_scopes() {
        let temp_dir = std::env::temp_dir();
        let cache_path = temp_dir.join("test_check_token_cache_scopes.json");

        let dummy_cache_content = r#"[
            {
                "scopes": ["https://www.googleapis.com/auth/youtube.readonly"],
                "token": {}
            }
        ]"#;
        std::fs::write(&cache_path, dummy_cache_content).unwrap();

        assert!(check_token_cache_scopes(
            &cache_path,
            &["https://www.googleapis.com/auth/youtube.readonly"]
        ));
        assert!(!check_token_cache_scopes(
            &cache_path,
            &["https://www.googleapis.com/auth/youtube"]
        ));

        let _ = std::fs::remove_file(&cache_path);
    }

    #[test]
    fn test_load_config_from_file_or_default() {
        let temp_dir = std::env::temp_dir();
        let custom_config_path = temp_dir.join("test_custom_config.json");

        let custom_content = r#"{
            "client_id": "custom_id",
            "client_secret": "custom_secret"
        }"#;
        std::fs::write(&custom_config_path, custom_content).unwrap();

        let cfg1 = load_config_from_file_or_default(&custom_config_path);
        assert_eq!(cfg1.client_id, Some("custom_id".to_string()));
        assert_eq!(cfg1.client_secret, Some("custom_secret".to_string()));

        let cfg2 = load_config_from_file_or_default(Path::new("config.json"));
        let _ = cfg2.is_valid();

        let _ = std::fs::remove_file(&custom_config_path);
    }

    #[tokio::test]
    async fn test_retry_api_call_non_retryable() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering};

        let counter = Arc::new(AtomicUsize::new(0));

        let res: std::result::Result<(), YoutubeError> = retry::retry_api_call(|| {
            let counter_clone = counter.clone();
            async move {
                counter_clone.fetch_add(1, Ordering::SeqCst);
                Err(google_youtube3::Error::MissingAPIKey)
            }
        })
        .await;

        assert!(res.is_err());
        assert_eq!(counter.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn test_rating_parsing() {
        use std::str::FromStr;
        assert_eq!(Rating::from_str("like").unwrap(), Rating::Like);
        assert_eq!(Rating::from_str("DISLIKE").unwrap(), Rating::Dislike);
        assert_eq!(Rating::from_str("none").unwrap(), Rating::None);
        assert!(Rating::from_str("invalid").is_err());
    }

    #[test]
    fn test_page_helpers() {
        let page = Page::new(vec![1, 2, 3], Some("next_token".to_string()));
        assert_eq!(page.len(), 3);
        assert!(!page.is_empty());
        assert!(page.has_more());

        let last_page = Page::new(vec![4], None);
        assert_eq!(last_page.len(), 1);
        assert!(!last_page.has_more());
    }

    #[test]
    fn test_default_credentials_and_resolution() {
        assert!(has_default_credentials());
        let (def_id, def_sec) =
            get_default_credentials().expect("default credentials should be present");
        assert_eq!(
            def_id,
            "474926444117-b6osuhgvik71cgqp2o928atth9d80mgj.apps.googleusercontent.com"
        );
        assert_eq!(def_sec.len(), 35);
        assert!(def_sec.starts_with("GOCSPX-"));

        // When non-existent config path is supplied and no opt credentials, it should resolve to default credentials
        let dummy_path = Path::new("non_existent_config_file_xyz.json");
        let (resolved_id, resolved_sec) = resolve_credentials(None, None, dummy_path).unwrap();
        assert_eq!(resolved_id, def_id);
        assert_eq!(resolved_sec, def_sec);

        // When explicit credentials are provided, they take precedence
        let (custom_id, custom_sec) = resolve_credentials(
            Some("my_custom_client_id".to_string()),
            Some("my_custom_client_secret".to_string()),
            dummy_path,
        )
        .unwrap();
        assert_eq!(custom_id, "my_custom_client_id");
        assert_eq!(custom_sec, "my_custom_client_secret");
    }

    #[test]
    fn test_resolve_token_cache_path() {
        let path = resolve_token_cache_path();
        assert!(path.to_string_lossy().contains("tokencache.json"));
    }

    #[test]
    fn test_inspect_scopes() {
        assert_eq!(
            google_youtube3::api::Scope::Readonly.as_ref(),
            "https://www.googleapis.com/auth/youtube.readonly"
        );
    }

    #[test]
    fn test_resolve_log_file_path() {
        // CLI override takes highest precedence
        let cli_override = Path::new("cli_specified.log");
        assert_eq!(
            resolve_log_file_path(Some(cli_override)),
            std::path::PathBuf::from("cli_specified.log")
        );

        // When no CLI override is provided, fallback is used (either config or youtube-client.log)
        let resolved = resolve_log_file_path(None);
        assert!(
            resolved.to_string_lossy().contains(".log"),
            "Resolved path should have .log extension"
        );
    }

    #[test]
    fn test_append_to_log() {
        let temp_dir = tempfile::tempdir().expect("Failed to create tempdir");
        let log_file = temp_dir.path().join("subdir").join("test_run.log");

        utils::append_to_log(&log_file, "INFO", "Application initialization test message");
        utils::append_to_log(&log_file, "STDERR", "ffmpeg: processing audio stream");

        assert!(log_file.exists(), "Log file should have been created");
        let content = std::fs::read_to_string(&log_file).expect("Failed to read test log file");
        assert!(content.contains("[INFO] Application initialization test message"));
        assert!(content.contains("[STDERR] ffmpeg: processing audio stream"));
    }

    #[test]
    fn test_resolve_cookies_options() {
        let cli_file = Path::new("test_cookies.txt");
        assert_eq!(
            resolve_cookies_file(Some(cli_file)),
            Some(std::path::PathBuf::from("test_cookies.txt"))
        );

        let cli_browser = "firefox";
        assert_eq!(
            resolve_cookies_from_browser(Some(cli_browser)),
            Some("firefox".to_string())
        );
    }

    #[test]
    fn test_window_state_config_serialization() {
        let config = Config {
            window_pos: Some([150.0, 220.0]),
            window_size: Some([1024.0, 768.0]),
            window_maximized: Some(true),
            ..Default::default()
        };

        let json = serde_json::to_string(&config).expect("Serialization failed");
        assert!(json.contains("150.0"));
        assert!(json.contains("1024.0"));
        assert!(json.contains("true"));

        let deserialized: Config = serde_json::from_str(&json).expect("Deserialization failed");
        assert_eq!(deserialized.window_pos, Some([150.0, 220.0]));
        assert_eq!(deserialized.window_size, Some([1024.0, 768.0]));
        assert_eq!(deserialized.window_maximized, Some(true));
    }
}
