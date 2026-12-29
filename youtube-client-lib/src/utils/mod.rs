//! # Shared Utilities & Helper Primitives
//!
//! Decomposed into cohesive single-responsibility submodules (SRP) and re-exported
//! for backwards-compatible imports:
//! - [`validation`] — video/channel ID validation, URL extraction, filename sanitization
//! - [`formatting`] — time, metric, file-size, RFC3339, and tabular formatting
//! - [`persistence`] — atomic JSON writes, playback progress, watch history, string sets
//! - [`library_scanner`] — bounded downloads directory scanning and dependency probing
//! - [`logging`] — buffered file-handle-cached logging
//! - [`ryd`] — shared HTTP client and Return YouTube Dislike enrichment

pub mod formatting;
pub mod library_scanner;
pub mod logging;
pub mod persistence;
pub mod process;
pub mod ryd;
pub mod validation;

pub use formatting::*;
pub use library_scanner::*;
pub use logging::*;
pub use persistence::*;
pub use process::*;
pub use ryd::*;
pub use validation::*;

use std::path::Path;

/// Retrieve configured media player path from config if specified.
pub fn get_configured_player_path() -> Option<String> {
    let config = crate::load_config();
    config
        .player_path
        .filter(|s| !s.is_empty() && s != "ENTER_PATH_TO_MEDIA_PLAYER_HERE")
}

/// Launch an external media player for a file or URL target with cross-platform fallbacks.
pub fn launch_external_player(target: &std::ffi::OsStr) -> Result<(), String> {
    launch_external_player_with_log(target, None)
}

/// Launch an external media player for a file or URL target with cross-platform fallbacks and logging.
pub fn launch_external_player_with_log(
    target: &std::ffi::OsStr,
    log_file: Option<&Path>,
) -> Result<(), String> {
    launch_external_player_with_options(target, log_file, None)
}

/// Launch an external media player for a file or URL target with start offset position and logging.
pub fn launch_external_player_with_options(
    target: &std::ffi::OsStr,
    log_file: Option<&Path>,
    start_secs: Option<f32>,
) -> Result<(), String> {
    let opts = crate::player::PlayOptions {
        start_secs,
        cookies_file: crate::config::resolve_cookies_file(None),
        cookies_from_browser: crate::config::resolve_cookies_from_browser(None),
        log_file: log_file.map(|p| p.to_path_buf()),
        title: None,
        ..Default::default()
    };
    let registry = crate::player::PlayerRegistry::with_defaults();
    registry.launch(target, &opts)
}
