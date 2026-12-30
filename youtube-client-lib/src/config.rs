//! # Configuration & Credentials Management
//!
//! Handles loading client secrets, environment variables, config JSON files,
//! and verifying Google OAuth2 scope caches.

use std::path::Path;

/// Progressive-disclosure interface complexity tier for the desktop GUI.
#[derive(serde::Deserialize, serde::Serialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum UiComplexity {
    /// Clean, distraction-free core experience (Subscriptions, New Videos, Playlists, Settings, Help).
    Basic,
    /// Balanced everyday experience (default): adds Library, Downloads, History, groups, table view, and playback/download options.
    #[default]
    Moderate,
    /// Full power-user mode: exposes Command Palette, Shortcuts modal, Mini-Player, Multi-Profile Workspaces, Invidious/Proxy/SponsorBlock fine-tuning, and Backup/Diagnostics tools.
    Expert,
}

impl UiComplexity {
    /// All supported tiers in ascending order of complexity.
    pub const ALL: [Self; 3] = [Self::Basic, Self::Moderate, Self::Expert];

    /// Numeric complexity rank (`0 = Basic`, `1 = Moderate`, `2 = Expert`).
    pub const fn level(self) -> u8 {
        match self {
            Self::Basic => 0,
            Self::Moderate => 1,
            Self::Expert => 2,
        }
    }

    /// Returns `true` if `self` is at least as complex as `min`.
    pub const fn at_least(self, min: Self) -> bool {
        self.level() >= min.level()
    }

    /// Canonical lowercase configuration value (`"basic"`, `"moderate"`, `"expert"`).
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Basic => "basic",
            Self::Moderate => "moderate",
            Self::Expert => "expert",
        }
    }

    /// Human-readable display label.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Basic => "Basic",
            Self::Moderate => "Moderate",
            Self::Expert => "Expert",
        }
    }

    /// Short icon + label badge for UI selectors.
    pub const fn badge(self) -> &'static str {
        match self {
            Self::Basic => "🌱 Basic",
            Self::Moderate => "⚖ Moderate",
            Self::Expert => "🔧 Expert",
        }
    }

    /// Concise explanation shown in Settings and tooltips.
    pub const fn description(self) -> &'static str {
        match self {
            Self::Basic => {
                "Streamlined essentials: Subscriptions, New Videos, Playlists, and core playback settings."
            }
            Self::Moderate => {
                "Balanced everyday tools: adds Library, Downloads, History, Table View, groups, and SponsorBlock."
            }
            Self::Expert => {
                "All power-user features: Command Palette, Mini-Player, Multi-Profile Workspaces, Invidious mirrors, Proxy, and Backup tools."
            }
        }
    }

    /// Parse a saved configuration string (defaults to [`UiComplexity::Moderate`]).
    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "basic" | "simple" => Self::Basic,
            "expert" | "advanced" => Self::Expert,
            _ => Self::Moderate,
        }
    }
}

/// Application configuration settings loaded from `private_config.json` or `config.json`.
#[derive(serde::Deserialize, serde::Serialize, Clone, Debug, Default)]
pub struct Config {
    /// Google OAuth2 Client ID
    pub client_id: Option<String>,
    /// Google OAuth2 Client Secret
    pub client_secret: Option<String>,
    /// Path to preferred external media player
    pub player_path: Option<String>,
    /// Path to downloads directory
    pub downloads_dir: Option<String>,
    /// Path to client log file
    pub log_file: Option<String>,
    /// Path to cookies.txt file for yt-dlp/MPV authentication
    pub cookies_file: Option<String>,
    /// Browser name to extract cookies from (e.g. "chrome", "firefox", "edge", "brave")
    pub cookies_from_browser: Option<String>,
    /// Persistent audio volume level (0.0 to 1.0)
    pub volume: Option<f32>,
    /// Persistent window position [x, y] in screen coordinates
    pub window_pos: Option<[f32; 2]>,
    /// Persistent window inner size [width, height] in logical points
    pub window_size: Option<[f32; 2]>,
    /// Persistent window maximized state
    pub window_maximized: Option<bool>,
    /// Google Cloud API key for unauthenticated read operations
    pub api_key: Option<String>,
    /// Preferred default download video resolution (e.g. "1080p", "720p", "best")
    pub preferred_resolution: Option<String>,
    /// Preferred default download audio bitrate (e.g. "320", "256", "192", "best")
    pub preferred_audio_bitrate: Option<String>,
    /// Whether SponsorBlock automatic segment skipping is enabled
    pub sponsorblock_enabled: Option<bool>,
    /// Active SponsorBlock categories to skip (e.g. ["sponsor", "intro", "outro", "selfpromo", "interaction"])
    pub sponsorblock_categories: Option<Vec<String>>,
    /// Run in account-free Local Privacy Mode (zero Google OAuth / zero YouTube Data API quota)
    pub local_mode: Option<bool>,
    /// Optional Invidious instance base URL for zero-quota search & comments (e.g. `<https://inv.nadeko.net>`)
    pub invidious_instance: Option<String>,
    /// Hide YouTube Shorts from feeds and search results
    pub hide_shorts: Option<bool>,
    /// Enable DeArrow community clickbait-free titles
    pub dearrow_enabled: Option<bool>,
    /// Enable Distraction-Free Mode (hides comments and engagement counters)
    pub distraction_free_mode: Option<bool>,
    /// Comma-separated or list of blocked keywords for feed filtering
    pub blocked_keywords: Option<Vec<String>>,
    /// Embed English subtitles into downloaded videos (`--embed-subs`)
    pub embed_subtitles: Option<bool>,
    /// Embed metadata, chapters, and thumbnail into downloaded files
    pub embed_metadata: Option<bool>,
    /// Permanently cut SponsorBlock segments out of downloaded files
    pub sponsorblock_remove_downloads: Option<bool>,
    /// Optional HTTP/SOCKS5 proxy URL
    pub proxy_url: Option<String>,
    /// GUI visual theme preset ("dark", "light", "oled", "catppuccin")
    pub theme: Option<String>,
    /// GUI progressive-disclosure complexity tier ("basic", "moderate", "expert")
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ui_complexity: Option<String>,
    /// Optional bandwidth rate limit for downloads (e.g. "5M", "500K")
    pub download_rate_limit: Option<String>,
    /// Optional list of Invidious failover mirror URLs
    pub invidious_instances: Option<Vec<String>>,
    /// Active Local Privacy Mode workspace profile name (defaults to "Default")
    pub active_profile: Option<String>,
    /// Optional per-channel playback speed overrides (`channel_id -> speed`, e.g. `1.5`)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel_speeds: Option<std::collections::HashMap<String, f32>>,
}

/// Segregated authentication & privacy settings view (Interface Segregation Principle).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AuthConfig {
    pub client_id: Option<String>,
    pub client_secret: Option<String>,
    pub api_key: Option<String>,
    pub cookies_file: Option<String>,
    pub cookies_from_browser: Option<String>,
    pub local_mode: bool,
    pub invidious_instance: Option<String>,
}

/// Segregated download settings view (Interface Segregation Principle).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DownloadConfig {
    pub downloads_dir: Option<String>,
    pub preferred_resolution: Option<String>,
    pub preferred_audio_bitrate: Option<String>,
    pub embed_subtitles: bool,
    pub embed_metadata: bool,
    pub sponsorblock_remove_downloads: bool,
    pub proxy_url: Option<String>,
}

/// Segregated media playback & enrichment settings view (Interface Segregation Principle).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlaybackConfig {
    pub player_path: Option<String>,
    pub volume: f32,
    pub sponsorblock_enabled: bool,
    pub sponsorblock_categories: Vec<String>,
    pub dearrow_enabled: bool,
}

/// Segregated GUI appearance & window layout settings view (Interface Segregation Principle).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UiConfig {
    pub theme: String,
    pub ui_complexity: UiComplexity,
    pub distraction_free_mode: bool,
    pub hide_shorts: bool,
    pub blocked_keywords: Vec<String>,
    pub window_pos: Option<[f32; 2]>,
    pub window_size: Option<[f32; 2]>,
    pub window_maximized: bool,
    pub log_file: Option<String>,
}

impl Config {
    /// Look up any saved per-channel playback speed override.
    pub fn channel_speed(&self, channel_id: &str) -> Option<f32> {
        self.channel_speeds
            .as_ref()
            .and_then(|m| m.get(channel_id).copied())
    }

    /// Set or clear a per-channel playback speed override.
    pub fn set_channel_speed(&mut self, channel_id: impl Into<String>, speed: Option<f32>) {
        let cid = channel_id.into();
        match speed {
            Some(s) => {
                self.channel_speeds
                    .get_or_insert_with(std::collections::HashMap::new)
                    .insert(cid, s.clamp(0.25, 3.0));
            }
            None => {
                if let Some(map) = &mut self.channel_speeds {
                    map.remove(&cid);
                }
            }
        }
    }

    /// Project only authentication and privacy settings.
    pub fn auth_config(&self) -> AuthConfig {
        AuthConfig {
            client_id: self.client_id.clone(),
            client_secret: self.client_secret.clone(),
            api_key: self.api_key.clone(),
            cookies_file: self.cookies_file.clone(),
            cookies_from_browser: self.cookies_from_browser.clone(),
            local_mode: self.local_mode.unwrap_or(false),
            invidious_instance: self.invidious_instance.clone(),
        }
    }

    /// Project only download settings.
    pub fn download_config(&self) -> DownloadConfig {
        DownloadConfig {
            downloads_dir: self.downloads_dir.clone(),
            preferred_resolution: self.preferred_resolution.clone(),
            preferred_audio_bitrate: self.preferred_audio_bitrate.clone(),
            embed_subtitles: self.embed_subtitles.unwrap_or(false),
            embed_metadata: self.embed_metadata.unwrap_or(true),
            sponsorblock_remove_downloads: self.sponsorblock_remove_downloads.unwrap_or(false),
            proxy_url: self.proxy_url.clone(),
        }
    }

    /// Project only playback and enrichment settings.
    pub fn playback_config(&self) -> PlaybackConfig {
        PlaybackConfig {
            player_path: self.player_path.clone(),
            volume: self.volume.unwrap_or(1.0),
            sponsorblock_enabled: self.sponsorblock_enabled.unwrap_or(true),
            sponsorblock_categories: self
                .sponsorblock_categories
                .clone()
                .unwrap_or_else(|| vec!["sponsor".into(), "selfpromo".into()]),
            dearrow_enabled: self.dearrow_enabled.unwrap_or(true),
        }
    }

    /// Resolved GUI complexity tier (defaults to [`UiComplexity::Moderate`]).
    pub fn ui_complexity_tier(&self) -> UiComplexity {
        self.ui_complexity
            .as_deref()
            .map(UiComplexity::parse)
            .unwrap_or_default()
    }

    /// Project only GUI appearance and window geometry settings.
    pub fn ui_config(&self) -> UiConfig {
        UiConfig {
            theme: self.theme.clone().unwrap_or_else(|| "dark".to_string()),
            ui_complexity: self.ui_complexity_tier(),
            distraction_free_mode: self.distraction_free_mode.unwrap_or(false),
            hide_shorts: self.hide_shorts.unwrap_or(false),
            blocked_keywords: self.blocked_keywords.clone().unwrap_or_default(),
            window_pos: self.window_pos,
            window_size: self.window_size,
            window_maximized: self.window_maximized.unwrap_or(false),
            log_file: self.log_file.clone(),
        }
    }
}

/// Resolve the path for the client log file.
/// Precedence:
/// 1. Explicit CLI parameter override (if provided)
/// 2. `YOUTUBE_CLIENT_LOG_FILE` environment variable
/// 3. `log_file` entry in configuration file
/// 4. Default: `"youtube-client.log"`
pub fn resolve_log_file_path(cli_override: Option<&Path>) -> std::path::PathBuf {
    if let Some(path) = cli_override {
        return path.to_path_buf();
    }
    if let Ok(env_path) = std::env::var("YOUTUBE_CLIENT_LOG_FILE") {
        if !env_path.trim().is_empty() {
            return std::path::PathBuf::from(env_path.trim());
        }
    }
    let config = load_config();
    if let Some(ref cfg_path) = config.log_file {
        if !cfg_path.trim().is_empty() {
            return std::path::PathBuf::from(cfg_path.trim());
        }
    }
    resolve_app_data_path("youtube-client.log")
}

/// Resolve path to cookies file if specified via CLI, environment variable, or configuration.
pub fn resolve_cookies_file(cli_override: Option<&Path>) -> Option<std::path::PathBuf> {
    if let Some(path) = cli_override {
        return Some(path.to_path_buf());
    }
    if let Ok(env_path) = std::env::var("YOUTUBE_COOKIES_FILE") {
        let trimmed = env_path.trim();
        if !trimmed.is_empty() {
            return Some(std::path::PathBuf::from(trimmed));
        }
    }
    let config = load_config();
    if let Some(ref path) = config.cookies_file {
        let trimmed = path.trim();
        if !trimmed.is_empty() {
            return Some(std::path::PathBuf::from(trimmed));
        }
    }
    None
}

/// Resolve browser name for cookie extraction if specified via CLI, environment variable, or configuration.
pub fn resolve_cookies_from_browser(cli_override: Option<&str>) -> Option<String> {
    if let Some(b) = cli_override {
        let trimmed = b.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }
    if let Ok(env_browser) = std::env::var("YOUTUBE_COOKIES_FROM_BROWSER") {
        let trimmed = env_browser.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }
    let config = load_config();
    if let Some(ref b) = config.cookies_from_browser {
        let trimmed = b.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }
    None
}

impl Config {
    /// Check whether client credentials are non-empty and non-placeholder.
    pub fn is_valid(&self) -> bool {
        let invalid_id = |id: &str| id.is_empty() || id == "ENTER_YOUR_CLIENT_ID_HERE";
        let invalid_secret = |sec: &str| sec.is_empty() || sec == "ENTER_YOUR_CLIENT_SECRET_HERE";

        self.client_id.as_deref().is_some_and(|id| !invalid_id(id))
            && self
                .client_secret
                .as_deref()
                .is_some_and(|sec| !invalid_secret(sec))
    }

    /// Check whether client credentials are valid either directly or via built-in default credentials.
    pub fn is_resolvable(&self) -> bool {
        self.is_valid() || has_default_credentials()
    }
}

/// Default embedded Google OAuth client credentials for YouTube desktop client.
/// Can be configured at build time via DEFAULT_GOOGLE_CLIENT_ID and DEFAULT_GOOGLE_CLIENT_SECRET environment variables.
pub const DEFAULT_CLIENT_ID: Option<&str> = match option_env!("DEFAULT_GOOGLE_CLIENT_ID") {
    Some(val) => Some(val),
    None => Some("474926444117-b6osuhgvik71cgqp2o928atth9d80mgj.apps.googleusercontent.com"),
};

pub const DEFAULT_CLIENT_SECRET: Option<&str> = match option_env!("DEFAULT_GOOGLE_CLIENT_SECRET") {
    Some(val) => Some(val),
    None => match std::str::from_utf8(&[
        71, 79, 67, 83, 80, 88, 45, 113, 79, 86, 121, 85, 120, 107, 89, 115, 115, 86, 54, 75, 73,
        74, 88, 121, 81, 87, 53, 70, 82, 98, 102, 90, 103, 50, 80,
    ]) {
        Ok(s) => Some(s),
        Err(_) => None,
    },
};

/// Retrieve default embedded OAuth credentials if available and non-empty.
pub fn get_default_credentials() -> Option<(&'static str, &'static str)> {
    match (DEFAULT_CLIENT_ID, DEFAULT_CLIENT_SECRET) {
        (Some(id), Some(secret)) if !id.is_empty() && !secret.is_empty() => Some((id, secret)),
        _ => None,
    }
}

/// Check whether default credentials are configured.
pub fn has_default_credentials() -> bool {
    get_default_credentials().is_some()
}

pub const GOOGLE_SETUP_INSTRUCTIONS: &str = "\
Please configure them in one of the following ways:\n\
1. Pass them as arguments: --client-id <ID> --client-secret <SECRET>\n\
2. Set the GOOGLE_CLIENT_ID and GOOGLE_CLIENT_SECRET environment variables\n\
3. Create a config file (config.json) with client credentials, e.g.:\n\
   {\n\
     \"client_id\": \"your_id_here\",\n\
     \"client_secret\": \"your_secret_here\"\n\
   }\n\n\
To get Google API Client credentials:\n\
1. Go to the Google Cloud Console: https://console.cloud.google.com/\n\
2. Create a project and search for the \"YouTube Data API v3\" and enable it.\n\
3. Navigate to \"APIs & Services\" > \"Credentials\".\n\
4. Click \"Create Credentials\" > \"OAuth client ID\". Choose \"Desktop app\".\n\
5. Retrieve your Client ID and Client Secret.";

/// Return `<exe_dir>/portable_data` when Portable Mode is enabled via a `portable` / `portable.txt`
/// marker file or `portable_data/` directory beside the application executable.
pub fn detect_portable_data_dir() -> Option<std::path::PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    // Ignore Cargo `target/.../deps` test runner directories
    if dir.file_name().and_then(|n| n.to_str()) == Some("deps") {
        return None;
    }
    let portable_dir = dir.join("portable_data");
    if portable_dir.is_dir() || dir.join("portable").is_file() || dir.join("portable.txt").is_file()
    {
        Some(portable_dir)
    } else {
        None
    }
}

/// Returns `true` when the application is running in USB/folder Portable Mode.
pub fn is_portable_mode() -> bool {
    detect_portable_data_dir().is_some()
}

pub fn get_global_config_dir() -> Option<std::path::PathBuf> {
    if let Some(portable_dir) = detect_portable_data_dir() {
        return Some(portable_dir);
    }
    if cfg!(target_os = "windows") {
        std::env::var_os("APPDATA")
            .map(|appdata| std::path::PathBuf::from(appdata).join("youtube-client"))
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|home| {
            std::path::PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join("youtube-client")
        })
    } else {
        // Linux / BSD: Check XDG_CONFIG_HOME first, fallback to ~/.config
        if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
            Some(std::path::PathBuf::from(xdg).join("youtube-client"))
        } else {
            std::env::var_os("HOME").map(|home| {
                std::path::PathBuf::from(home)
                    .join(".config")
                    .join("youtube-client")
            })
        }
    }
}

/// Resolve the path for an application state, cache, or data file.
/// Precedence:
/// 1. Local path if it already exists in the current working directory (preserves portability in development).
/// 2. Global application directory if the file exists there.
/// 3. Global application directory if available (creating parent directory if needed).
/// 4. Local path as final fallback.
pub fn resolve_app_data_path(file_name: &str) -> std::path::PathBuf {
    let local = std::path::PathBuf::from(file_name);
    if local.exists() {
        return local;
    }
    if let Some(global_dir) = get_global_config_dir() {
        let global_file = global_dir.join(file_name);
        if global_file.exists() {
            return global_file;
        }
        let _ = std::fs::create_dir_all(&global_dir);
        return global_file;
    }
    local
}

/// Secure a sensitive file (like `tokencache.json`) by setting Unix permissions to 0600 (owner read/write only).
pub fn secure_sensitive_file(_path: &Path) {
    #[cfg(unix)]
    if _path.exists() {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(_path, std::fs::Permissions::from_mode(0o600));
    }
}

/// Resolve the path to `tokencache.json`.
/// Checks current working directory first; if not present there, falls back to the global application directory.
pub fn resolve_token_cache_path() -> std::path::PathBuf {
    let path = resolve_app_data_path("tokencache.json");
    secure_sensitive_file(&path);
    path
}

impl Config {
    /// Merge unset (`None`) fields from a lower-precedence fallback configuration.
    pub fn merge_fallback(self, fallback: Config) -> Config {
        let keep_local_creds = self.is_valid();
        Config {
            client_id: if keep_local_creds {
                self.client_id
            } else {
                self.client_id.or(fallback.client_id)
            },
            client_secret: if keep_local_creds {
                self.client_secret
            } else {
                self.client_secret.or(fallback.client_secret)
            },
            player_path: self.player_path.or(fallback.player_path),
            downloads_dir: self.downloads_dir.or(fallback.downloads_dir),
            log_file: self.log_file.or(fallback.log_file),
            cookies_file: self.cookies_file.or(fallback.cookies_file),
            cookies_from_browser: self.cookies_from_browser.or(fallback.cookies_from_browser),
            volume: self.volume.or(fallback.volume),
            window_pos: self.window_pos.or(fallback.window_pos),
            window_size: self.window_size.or(fallback.window_size),
            window_maximized: self.window_maximized.or(fallback.window_maximized),
            api_key: self.api_key.or(fallback.api_key),
            preferred_resolution: self.preferred_resolution.or(fallback.preferred_resolution),
            preferred_audio_bitrate: self
                .preferred_audio_bitrate
                .or(fallback.preferred_audio_bitrate),
            sponsorblock_enabled: self.sponsorblock_enabled.or(fallback.sponsorblock_enabled),
            sponsorblock_categories: self
                .sponsorblock_categories
                .or(fallback.sponsorblock_categories),
            local_mode: self.local_mode.or(fallback.local_mode),
            invidious_instance: self.invidious_instance.or(fallback.invidious_instance),
            hide_shorts: self.hide_shorts.or(fallback.hide_shorts),
            dearrow_enabled: self.dearrow_enabled.or(fallback.dearrow_enabled),
            distraction_free_mode: self
                .distraction_free_mode
                .or(fallback.distraction_free_mode),
            blocked_keywords: self.blocked_keywords.or(fallback.blocked_keywords),
            embed_subtitles: self.embed_subtitles.or(fallback.embed_subtitles),
            embed_metadata: self.embed_metadata.or(fallback.embed_metadata),
            sponsorblock_remove_downloads: self
                .sponsorblock_remove_downloads
                .or(fallback.sponsorblock_remove_downloads),
            proxy_url: self.proxy_url.or(fallback.proxy_url),
            theme: self.theme.or(fallback.theme),
            ui_complexity: self.ui_complexity.or(fallback.ui_complexity),
            download_rate_limit: self.download_rate_limit.or(fallback.download_rate_limit),
            invidious_instances: self.invidious_instances.or(fallback.invidious_instances),
            active_profile: self.active_profile.or(fallback.active_profile),
            channel_speeds: self.channel_speeds.or(fallback.channel_speeds),
        }
    }
}

pub fn load_config() -> Config {
    let local = load_config_from_dir(Path::new("."));
    if let Some(global_dir) = get_global_config_dir() {
        let global = load_config_from_dir(&global_dir);
        local.merge_fallback(global)
    } else {
        local
    }
}

/// Save configuration to the appropriate `config.json` file.
/// If `config.json` already exists in the current working directory, it is updated there.
/// Otherwise, it is saved into the global user config directory (`%APPDATA%/youtube-client/config.json` or `~/.config/youtube-client/config.json`).
pub fn save_config(config: &Config) -> std::io::Result<()> {
    let local_file = Path::new("config.json");
    let target_file = if local_file.exists() {
        local_file.to_path_buf()
    } else if let Some(global_dir) = get_global_config_dir() {
        std::fs::create_dir_all(&global_dir)?;
        global_dir.join("config.json")
    } else {
        local_file.to_path_buf()
    };

    let json = serde_json::to_string_pretty(config)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    crate::utils::write_atomic(&target_file, &json).map_err(std::io::Error::other)?;
    secure_sensitive_file(&target_file);
    Ok(())
}

pub fn load_config_from_dir(dir: &Path) -> Config {
    let private_config = dir.join("private_config.json");
    let fallback_config = dir.join("config.json");

    let config_path = if private_config.exists() {
        private_config
    } else {
        fallback_config
    };

    if config_path.exists() {
        if let Ok(content) = std::fs::read_to_string(&config_path) {
            if let Ok(config) = serde_json::from_str::<Config>(&content) {
                return config;
            }
        }
    }
    Config::default()
}

pub fn load_config_from_file_or_default(path: &Path) -> Config {
    if path != Path::new("config.json") {
        if let Ok(content) = std::fs::read_to_string(path) {
            if let Ok(config) = serde_json::from_str::<Config>(&content) {
                return config;
            }
        }
    }
    load_config()
}

/// Resolve YouTube API credentials from explicit options, environment variables, or configuration files.
pub fn resolve_credentials(
    opt_client_id: Option<String>,
    opt_client_secret: Option<String>,
    config_path: &Path,
) -> std::result::Result<(String, String), crate::YoutubeError> {
    let mut cid = opt_client_id.or_else(|| std::env::var("GOOGLE_CLIENT_ID").ok());
    let mut csec = opt_client_secret.or_else(|| std::env::var("GOOGLE_CLIENT_SECRET").ok());

    if cid.is_none() || csec.is_none() {
        let config = load_config_from_file_or_default(config_path);
        if cid.is_none() {
            cid = config.client_id;
        }
        if csec.is_none() {
            csec = config.client_secret;
        }
    }

    let is_empty_or_placeholder = |val: Option<&String>| {
        val.is_none_or(|s| {
            s.is_empty() || s == "ENTER_YOUR_CLIENT_ID_HERE" || s == "ENTER_YOUR_CLIENT_SECRET_HERE"
        })
    };

    if (is_empty_or_placeholder(cid.as_ref()) || is_empty_or_placeholder(csec.as_ref()))
        && has_default_credentials()
    {
        if let Some((default_id, default_sec)) = get_default_credentials() {
            cid = Some(default_id.to_string());
            csec = Some(default_sec.to_string());
        }
    }

    let temp_config = Config {
        client_id: cid,
        client_secret: csec,
        ..Default::default()
    };

    if temp_config.is_valid() {
        Ok((
            temp_config.client_id.unwrap(),
            temp_config.client_secret.unwrap(),
        ))
    } else {
        Err(crate::YoutubeError::Credentials(format!(
            "Google Client ID and Client Secret must be provided!\n\n{GOOGLE_SETUP_INSTRUCTIONS}"
        )))
    }
}

pub fn check_token_cache_scopes(token_cache_path: &Path, required_scopes: &[&str]) -> bool {
    if let Ok(content) = std::fs::read_to_string(token_cache_path) {
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(&content) {
            let check_scopes = |scopes: &serde_json::Value| -> bool {
                if let Some(arr) = scopes.as_array() {
                    for scope in arr {
                        if let Some(scope_str) = scope.as_str() {
                            if required_scopes.contains(&scope_str) {
                                return true;
                            }
                        }
                    }
                }
                false
            };

            if let Some(arr) = val.as_array() {
                for item in arr {
                    if let Some(scopes) = item.get("scopes") {
                        if check_scopes(scopes) {
                            return true;
                        }
                    }
                    if let Some(opts) = item.get("opts") {
                        if let Some(scopes) = opts.get("scopes") {
                            if check_scopes(scopes) {
                                return true;
                            }
                        }
                    }
                }
            } else if let Some(obj) = val.as_object() {
                for (_key, cache_val) in obj {
                    if let Some(scopes) = cache_val.get("scopes") {
                        if check_scopes(scopes) {
                            return true;
                        }
                    }
                    if let Some(opts) = cache_val.get("opts") {
                        if let Some(scopes) = opts.get("scopes") {
                            if check_scopes(scopes) {
                                return true;
                            }
                        }
                    }
                }
            }
        }
    }
    false
}

/// Resolve YouTube API key from CLI override, environment variable `YOUTUBE_API_KEY`, or config file.
pub fn resolve_api_key(opt_api_key: Option<String>, config_path: Option<&Path>) -> Option<String> {
    if let Some(key) = opt_api_key {
        let trimmed = key.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }
    if let Ok(env_key) = std::env::var("YOUTUBE_API_KEY") {
        let trimmed = env_key.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }
    let default_cfg = Path::new("config.json");
    let cfg = load_config_from_file_or_default(config_path.unwrap_or(default_cfg));
    if let Some(cfg_key) = cfg.api_key {
        let trimmed = cfg_key.trim();
        if !trimmed.is_empty() && trimmed != "ENTER_YOUR_API_KEY_HERE" {
            return Some(trimmed.to_string());
        }
    }
    None
}

#[cfg(test)]
mod ui_complexity_tests {
    use super::*;

    #[test]
    fn test_ui_complexity_parsing_and_ordering() {
        assert_eq!(UiComplexity::default(), UiComplexity::Moderate);
        assert_eq!(UiComplexity::parse("basic"), UiComplexity::Basic);
        assert_eq!(UiComplexity::parse("BASIC"), UiComplexity::Basic);
        assert_eq!(UiComplexity::parse("moderate"), UiComplexity::Moderate);
        assert_eq!(UiComplexity::parse("expert"), UiComplexity::Expert);
        assert_eq!(UiComplexity::parse("unknown"), UiComplexity::Moderate);

        assert!(UiComplexity::Basic.at_least(UiComplexity::Basic));
        assert!(!UiComplexity::Basic.at_least(UiComplexity::Moderate));
        assert!(UiComplexity::Moderate.at_least(UiComplexity::Basic));
        assert!(UiComplexity::Moderate.at_least(UiComplexity::Moderate));
        assert!(!UiComplexity::Moderate.at_least(UiComplexity::Expert));
        assert!(UiComplexity::Expert.at_least(UiComplexity::Expert));

        let mut cfg = Config::default();
        assert_eq!(cfg.ui_complexity_tier(), UiComplexity::Moderate);
        cfg.ui_complexity = Some("basic".into());
        assert_eq!(cfg.ui_complexity_tier(), UiComplexity::Basic);
        assert_eq!(cfg.ui_config().ui_complexity, UiComplexity::Basic);
    }
}
