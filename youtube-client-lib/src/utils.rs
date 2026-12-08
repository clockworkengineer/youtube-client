//! # Shared Utilities & Helper Primitives
//!
//! Provides filename sanitization, video ID extraction from paths, string set persistence,
//! table printing, external player invocation, and media download status tracking.

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};

/// Represents the download state of a video.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DownloadStatus {
    NotStarted,
    Downloading { progress: String },
    Finished(PathBuf),
    Failed(String),
}

/// Validate that a YouTube video ID contains only safe identifier characters (`[A-Za-z0-9_-]`)
/// and has a reasonable length (between 4 and 64 characters) to prevent URL parameter injection
/// and path traversal.
pub fn is_valid_video_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && !id.starts_with('-')
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Validate that a YouTube channel ID or handle contains only safe characters (`[A-Za-z0-9_@-]`)
/// and has a reasonable length (between 1 and 128 characters).
pub fn is_valid_channel_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && !id.starts_with('-')
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '@')
}

/// Sanitize an arbitrary identifier string so it contains only `[A-Za-z0-9_-]`, preventing
/// path traversal (`../`) or separator injection in temporary filenames and IPC socket names.
pub fn sanitize_identifier(id: &str) -> String {
    let cleaned: String = id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(64)
        .collect();
    let trimmed = cleaned.trim_start_matches('-');
    if trimmed.is_empty() {
        "default_id".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Extract a YouTube video ID from a URL (`youtube.com/watch?v=...`, `youtu.be/...`,
/// `youtube.com/shorts/...`, `youtube.com/embed/...`, `youtube-client://...`) or raw 11-char ID.
pub fn extract_video_id_from_url(input: &str) -> Option<String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }

    // Direct 11-char video ID (no slashes, spaces, or dots)
    if trimmed.len() == 11
        && !trimmed.contains('/')
        && !trimmed.contains('.')
        && is_valid_video_id(trimmed)
    {
        return Some(trimmed.to_string());
    }

    // Query parameter `?v=` or `&v=`
    for marker in ["?v=", "&v="] {
        if let Some(pos) = trimmed.find(marker) {
            let after = &trimmed[pos + marker.len()..];
            let id = after.split(['&', '#', '/', '?']).next().unwrap_or("");
            if id.len() == 11 && is_valid_video_id(id) {
                return Some(id.to_string());
            }
        }
    }

    // Short / path-based URLs: youtu.be/<id>, /shorts/<id>, /embed/<id>, /live/<id>
    for marker in ["youtu.be/", "/shorts/", "/embed/", "/live/"] {
        if let Some(pos) = trimmed.find(marker) {
            let after = &trimmed[pos + marker.len()..];
            let id = after.split(['?', '&', '#', '/']).next().unwrap_or("");
            if id.len() == 11 && is_valid_video_id(id) {
                return Some(id.to_string());
            }
        }
    }

    None
}

/// Summary of detected external media helper tools on this machine.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DependencyHealth {
    pub yt_dlp: Option<PathBuf>,
    pub ffmpeg: Option<PathBuf>,
    pub mpv: Option<PathBuf>,
    pub vlc: Option<PathBuf>,
}

/// Probe `PATH` for external media tools (`yt-dlp`, `ffmpeg`, `mpv`, `vlc`).
pub fn check_dependency_health() -> DependencyHealth {
    use crate::player::find_executable;
    DependencyHealth {
        yt_dlp: find_executable("yt-dlp"),
        ffmpeg: find_executable("ffmpeg"),
        mpv: find_executable("mpv"),
        vlc: find_executable("vlc"),
    }
}

/// Extract a YouTube video ID from a file path (expects a stem of length 11 or bracketed `[ID]`).
pub fn extract_video_id_from_path(path: &Path) -> Option<String> {
    let stem = path.file_stem()?.to_str()?;
    if stem.len() == 11 {
        return Some(stem.to_string());
    }
    // Look for pattern "[VIDEOID]" at the end of the filename
    let open_bracket = stem.rfind('[')?;
    let close_bracket = stem.rfind(']')?;
    if open_bracket < close_bracket && close_bracket == stem.len() - 1 {
        let id = &stem[open_bracket + 1..close_bracket];
        if id.len() == 11 {
            return Some(id.to_string());
        }
    }
    None
}

/// Windows reserved device names that cannot be used as filenames or stems.
const WINDOWS_RESERVED_NAMES: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Sanitize a filename for safe, cross-platform filesystem usage.
///
/// Features:
/// - Strips illegal characters: `['/', '\\', ':', '*', '?', '"', '<', '>', '|', '\0']`
/// - Strips leading dashes to prevent command-line option injection in external utilities
/// - Guards against Windows reserved device names (`CON`, `PRN`, `AUX`, `NUL`, `COM1..9`, `LPT1..9`)
/// - Truncates Unicode characters safely to a maximum of 60 characters
/// - Trims invalid trailing dots and spaces
pub fn sanitize_filename(name: &str) -> String {
    let sanitized: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\0' => '_',
            _ => c,
        })
        .collect();

    // Trim trailing dots and spaces, which are invalid on Windows filesystems
    let trimmed = sanitized.trim_end_matches([' ', '.']);

    // Strip leading dashes and spaces to prevent argument injection in subprocesses
    let no_leading = trimmed.trim_start_matches(['-', ' ']);

    let effective_name = if no_leading.is_empty() {
        "unnamed"
    } else {
        no_leading
    };

    // Check Windows reserved names
    let stem = effective_name.split('.').next().unwrap_or(effective_name);
    let is_reserved = WINDOWS_RESERVED_NAMES
        .iter()
        .any(|&res| res.eq_ignore_ascii_case(stem));

    let mut result = if is_reserved {
        format!("{effective_name}_")
    } else {
        effective_name.to_string()
    };

    // Safely truncate to max 60 Unicode chars to avoid MAX_PATH restrictions
    if result.chars().count() > 60 {
        result = result.chars().take(60).collect();
        result = result.trim_end_matches([' ', '.']).to_string();
    }

    if result.is_empty() {
        "unnamed".to_string()
    } else {
        result
    }
}

/// Maximum directory recursion depth when scanning local download folders.
pub const MAX_SCAN_DEPTH: usize = 4;

/// Maximum number of files inspected during a directory scan to prevent DoS/OOM.
pub const MAX_SCANNED_FILES: usize = 5_000;

/// Scan a downloads directory and populate a map of known downloads.
///
/// Recursion is bounded by [`MAX_SCAN_DEPTH`] and [`MAX_SCANNED_FILES`], and symlinks are skipped.
pub fn scan_downloads_dir(dir: &Path, downloads: &mut HashMap<String, DownloadStatus>) {
    let mut scanned_files = 0usize;
    scan_downloads_dir_inner(dir, downloads, 0, &mut scanned_files);
}

fn scan_downloads_dir_inner(
    dir: &Path,
    downloads: &mut HashMap<String, DownloadStatus>,
    depth: usize,
    scanned_files: &mut usize,
) {
    if depth > MAX_SCAN_DEPTH || *scanned_files >= MAX_SCANNED_FILES {
        return;
    }
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            if *scanned_files >= MAX_SCANNED_FILES {
                break;
            }
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_symlink() {
                continue;
            }
            let path = entry.path();
            if ft.is_dir() {
                scan_downloads_dir_inner(&path, downloads, depth + 1, scanned_files);
            } else if ft.is_file() {
                *scanned_files += 1;
                if let Some(ext) = path.extension() {
                    let ext_str = ext.to_string_lossy();
                    if ext_str == "mp3" || ext_str == "mp4" {
                        if let Some(video_id) = extract_video_id_from_path(&path) {
                            downloads.insert(video_id, DownloadStatus::Finished(path));
                        } else if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                            downloads.insert(stem.to_string(), DownloadStatus::Finished(path));
                        }
                    }
                }
            }
        }
    }
}

/// Metadata for an offline downloaded media item in the local filesystem.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DownloadedItem {
    pub video_id: Option<String>,
    pub file_name: String,
    pub path: PathBuf,
    pub size_bytes: u64,
    pub is_audio: bool,
    pub modified_secs: Option<u64>,
}

/// Recursively scans a directory for downloaded media files (mp3, mp4, mkv, webm, m4a, etc.).
///
/// Recursion is bounded by [`MAX_SCAN_DEPTH`] and [`MAX_SCANNED_FILES`], and symlinks are skipped.
pub fn scan_downloaded_items(dir: &Path) -> Vec<DownloadedItem> {
    let mut items = Vec::new();
    let mut scanned_files = 0usize;
    scan_downloaded_items_inner(dir, &mut items, 0, &mut scanned_files);
    items.sort_by_key(|a| std::cmp::Reverse(a.modified_secs));
    items
}

fn scan_downloaded_items_inner(
    dir: &Path,
    items: &mut Vec<DownloadedItem>,
    depth: usize,
    scanned_files: &mut usize,
) {
    if depth > MAX_SCAN_DEPTH || *scanned_files >= MAX_SCANNED_FILES {
        return;
    }
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            if *scanned_files >= MAX_SCANNED_FILES {
                break;
            }
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_symlink() {
                continue;
            }
            let path = entry.path();
            if ft.is_dir() {
                scan_downloaded_items_inner(&path, items, depth + 1, scanned_files);
            } else if ft.is_file() {
                *scanned_files += 1;
                if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
                    let ext_lower = ext.to_ascii_lowercase();
                    let is_audio = matches!(
                        ext_lower.as_str(),
                        "mp3" | "m4a" | "opus" | "ogg" | "flac" | "wav"
                    );
                    let is_video =
                        matches!(ext_lower.as_str(), "mp4" | "mkv" | "webm" | "avi" | "mov");
                    if is_audio || is_video {
                        let size_bytes = entry.metadata().map(|m| m.len()).unwrap_or(0);
                        let modified_secs = entry
                            .metadata()
                            .ok()
                            .and_then(|m| m.modified().ok())
                            .and_then(|t| {
                                t.duration_since(std::time::UNIX_EPOCH)
                                    .ok()
                                    .map(|d| d.as_secs())
                            });
                        let file_name = path
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_default();
                        let video_id = extract_video_id_from_path(&path);
                        items.push(DownloadedItem {
                            video_id,
                            file_name,
                            path,
                            size_bytes,
                            is_audio,
                            modified_secs,
                        });
                    }
                }
            }
        }
    }
}

use std::borrow::Cow;

/// Truncate a string to max_chars, adding an ellipsis if truncated. Returns a zero-copy reference when not truncated.
pub fn truncate(s: &str, max_chars: usize) -> Cow<'_, str> {
    if s.chars().count() > max_chars {
        let mut truncated: String = s.chars().take(max_chars.saturating_sub(3)).collect();
        truncated.push_str("...");
        Cow::Owned(truncated)
    } else {
        Cow::Borrowed(s)
    }
}

/// Format tabular data into an aligned, column-padded String.
pub fn format_table<T>(
    headers: &[&str],
    widths: &[usize],
    items: &[T],
    row_formatter: impl Fn(&T, usize) -> Vec<String>,
) -> String {
    if items.is_empty() {
        return "No items found.".to_string();
    }

    let mut out = String::new();
    for (i, header) in headers.iter().enumerate() {
        let width = widths.get(i).copied().unwrap_or(12);
        out.push_str(&format!("{header:<width$} "));
    }
    out.push('\n');

    let col_count = headers.len().max(widths.len());
    let sum_widths: usize = (0..col_count)
        .map(|i| widths.get(i).copied().unwrap_or(12))
        .sum();
    let total_width = sum_widths.saturating_add(col_count.saturating_sub(1));
    out.push_str(&"-".repeat(total_width));
    out.push('\n');

    for (idx, item) in items.iter().enumerate() {
        let cols = row_formatter(item, idx);
        for (i, col) in cols.iter().enumerate() {
            let width = widths.get(i).copied().unwrap_or(12);
            out.push_str(&format!("{col:<width$} "));
        }
        out.push('\n');
    }
    out.trim_end_matches('\n').to_string()
}

/// Format and print tabular data to stdout.
pub fn print_table<T>(
    headers: &[&str],
    widths: &[usize],
    items: &[T],
    row_formatter: impl Fn(&T, usize) -> Vec<String>,
) {
    println!("{}", format_table(headers, widths, items, row_formatter));
}

/// Construct the expected file path for a downloaded video/audio file.
pub fn get_download_path(
    downloads_base: &Path,
    channel_title: &str,
    video_title: &str,
    video_id: &str,
    is_audio: bool,
) -> PathBuf {
    let channel_dir_name = if channel_title.is_empty() {
        "Unknown Channel".to_string()
    } else {
        sanitize_filename(channel_title)
    };

    let ext = if is_audio { "mp3" } else { "mp4" };
    let file_name = format!("{} [{}].{}", sanitize_filename(video_title), video_id, ext);
    downloads_base.join(channel_dir_name).join(file_name)
}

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

/// Playback position and duration metadata for resume-from-last-watched features.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Default)]
pub struct PlaybackProgress {
    /// Playback position in seconds
    pub position_secs: f32,
    /// Total duration in seconds (if known)
    pub duration_secs: f32,
    /// Unix timestamp in seconds when last updated
    pub updated_at: u64,
    /// Optional video title for rich Watch History display
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Optional channel title for rich Watch History display
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel_title: Option<String>,
    /// Optional channel ID for direct channel navigation from History
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel_id: Option<String>,
    /// Optional thumbnail URL for Watch History cards
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail_url: Option<String>,
}

/// Load playback progress map (`video_id -> PlaybackProgress`) from a JSON file.
pub fn load_playback_positions_from_file(
    path: &Path,
) -> std::collections::HashMap<String, PlaybackProgress> {
    if path.exists() {
        if let Ok(content) = std::fs::read_to_string(path) {
            if let Ok(map) = serde_json::from_str::<
                std::collections::HashMap<String, PlaybackProgress>,
            >(&content)
            {
                return map;
            }
        }
    }
    std::collections::HashMap::new()
}

/// Current Unix timestamp in seconds (UTC).
pub fn now_unix_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

/// Convert days since Unix epoch (1970-01-01) to Gregorian `(year, month, day)` using Howard Hinnant's algorithm.
pub fn unix_days_to_ymd(mut days: i64) -> (i64, u32, u32) {
    days += 719468;
    let era = if days >= 0 { days } else { days - 146096 } / 146097;
    let doe = (days - era * 146097) as u32;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    (y, m, d)
}

/// Format a Unix timestamp in seconds into an ISO 8601 / RFC 3339 UTC string (`YYYY-MM-DDTHH:MM:SSZ`).
pub fn format_unix_to_rfc3339(total_secs: u64) -> String {
    let sec = (total_secs % 60) as u32;
    let total_mins = total_secs / 60;
    let min = (total_mins % 60) as u32;
    let total_hours = total_mins / 60;
    let hour = (total_hours % 24) as u32;
    let (y, m, d) = unix_days_to_ymd((total_hours / 24) as i64);
    format!("{y:04}-{m:02}-{d:02}T{hour:02}:{min:02}:{sec:02}Z")
}

/// Format a playback duration in seconds as `MM:SS`.
pub fn format_time_mmss(secs: f32) -> String {
    let total = secs.max(0.0) as u32;
    format!("{:02}:{:02}", total / 60, total % 60)
}

/// Format a large numeric counter compactly (e.g. `1.2K`, `3.45M`, `1.20B`).
pub fn format_metric_compact(n: u64) -> String {
    if n >= 1_000_000_000 {
        format!("{:.2}B", n as f64 / 1_000_000_000.0)
    } else if n >= 1_000_000 {
        format!("{:.2}M", n as f64 / 1_000_000.0)
    } else if n >= 1_000 {
        format!("{:.1}K", n as f64 / 1_000.0)
    } else {
        n.to_string()
    }
}

/// Format a byte count into a human-readable size (`MB` / `GB`).
pub fn format_file_size(bytes: u64) -> String {
    let mb = (bytes as f64) / 1024.0 / 1024.0;
    if mb >= 1024.0 {
        format!("{:.2} GB", mb / 1024.0)
    } else {
        format!("{mb:.1} MB")
    }
}

/// Serialize `value` as pretty JSON and write it atomically to `path`.
pub fn write_json_atomic<T: serde::Serialize + ?Sized>(
    path: &Path,
    value: &T,
) -> Result<(), String> {
    let content = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    write_atomic(path, &content)
}

/// Save playback progress map to a JSON file atomically using a temporary file.
pub fn save_playback_positions_to_file(
    path: &Path,
    positions: &std::collections::HashMap<String, PlaybackProgress>,
) -> Result<(), String> {
    write_json_atomic(path, positions)
}

/// An entry representing recorded watch progress for a video.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct HistoryEntry {
    pub video_id: String,
    pub progress: PlaybackProgress,
}

/// Load watch history sorted by most recently updated descending.
pub fn get_watch_history(path: &Path) -> Vec<HistoryEntry> {
    let map = load_playback_positions_from_file(path);
    let mut entries: Vec<HistoryEntry> = map
        .into_iter()
        .map(|(video_id, progress)| HistoryEntry { video_id, progress })
        .collect();
    entries.sort_by_key(|a| std::cmp::Reverse(a.progress.updated_at));
    entries
}

/// Remove a single video from the watch history file.
pub fn remove_watch_history_entry(path: &Path, video_id: &str) -> Result<(), String> {
    let mut map = load_playback_positions_from_file(path);
    map.remove(video_id);
    save_playback_positions_to_file(path, &map)
}

/// Clear all entries from the watch history file.
pub fn clear_watch_history(path: &Path) -> Result<(), String> {
    let empty = std::collections::HashMap::new();
    save_playback_positions_to_file(path, &empty)
}

/// Load a set of strings from a JSON array file.
pub fn load_string_set_from_file(path: &Path) -> std::collections::HashSet<String> {
    if path.exists() {
        if let Ok(content) = std::fs::read_to_string(path) {
            if let Ok(ids) = serde_json::from_str::<Vec<String>>(&content) {
                return ids.into_iter().collect();
            }
        }
    }
    std::collections::HashSet::new()
}

/// Atomically write string content to a file using a synchronized temporary file.
pub fn write_atomic(path: &Path, content: &str) -> Result<(), String> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    if !parent.as_os_str().is_empty() && !parent.exists() {
        let _ = std::fs::create_dir_all(parent);
    }

    let mut temp = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
    temp.write_all(content.as_bytes())
        .map_err(|e| e.to_string())?;
    temp.as_file().sync_all().map_err(|e| e.to_string())?;
    temp.persist(path).map_err(|e| e.to_string())?;

    Ok(())
}

/// Save a set of strings to a JSON array file atomically using a temporary file.
pub fn save_string_set_to_file(
    path: &Path,
    set: &std::collections::HashSet<String>,
) -> Result<(), String> {
    let list: Vec<&String> = set.iter().collect();
    write_json_atomic(path, &list)
}

fn format_current_timestamp() -> String {
    let total_secs = now_unix_secs();
    let sec = (total_secs % 60) as u32;
    let total_mins = total_secs / 60;
    let min = (total_mins % 60) as u32;
    let total_hours = total_mins / 60;
    let hour = (total_hours % 24) as u32;
    let (y, m, d) = unix_days_to_ymd((total_hours / 24) as i64);
    format!("{y:04}-{m:02}-{d:02} {hour:02}:{min:02}:{sec:02}")
}

static LOG_WRITERS: std::sync::Mutex<
    Option<std::collections::HashMap<std::path::PathBuf, std::io::BufWriter<std::fs::File>>>,
> = std::sync::Mutex::new(None);

/// Append a line with a timestamp and prefix to a log file, caching open file handles to avoid repeated filesystem opens.
pub fn append_to_log(path: &Path, prefix: &str, message: &str) {
    append_lines_to_log(path, prefix, &[message]);
}

/// Append multiple lines to a log file in a single buffered operation.
pub fn append_lines_to_log(path: &Path, prefix: &str, lines: &[&str]) {
    if lines.is_empty() {
        return;
    }
    use std::fs::OpenOptions;
    use std::io::Write;

    let now = format_current_timestamp();
    let mut payload = Vec::new();
    for line in lines {
        payload.extend_from_slice(format!("[{now}] [{prefix}] {line}\n").as_bytes());
    }

    let mut lock = LOG_WRITERS.lock().unwrap_or_else(|p| p.into_inner());
    let map = lock.get_or_insert_with(std::collections::HashMap::new);
    if let std::collections::hash_map::Entry::Vacant(v) = map.entry(path.to_path_buf()) {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() && !parent.exists() {
                let _ = std::fs::create_dir_all(parent);
            }
        }
        if let Ok(file) = OpenOptions::new().create(true).append(true).open(path) {
            v.insert(std::io::BufWriter::new(file));
        }
    }

    if let Some(writer) = map.get_mut(path) {
        if writer
            .write_all(&payload)
            .and_then(|_| writer.flush())
            .is_err()
        {
            map.remove(path);
        }
    }
}

/// Return a shared, timeout-configured [`reqwest::Client`] with a 5-second connect timeout
/// and 15-second total request timeout.
pub fn default_http_client() -> reqwest::Client {
    static SHARED_HTTP_CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    SHARED_HTTP_CLIENT
        .get_or_init(|| {
            reqwest::Client::builder()
                .connect_timeout(std::time::Duration::from_secs(5))
                .timeout(std::time::Duration::from_secs(15))
                .build()
                .unwrap_or_default()
        })
        .clone()
}

/// Query the public Return YouTube Dislike (RYD) API for estimated video dislike counts.
pub async fn fetch_dislike_count(video_id: &str) -> Option<u64> {
    if !is_valid_video_id(video_id) {
        return None;
    }
    static HTTP_CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    let client = HTTP_CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .connect_timeout(std::time::Duration::from_secs(2))
            .timeout(std::time::Duration::from_secs(3))
            .build()
            .unwrap_or_default()
    });
    let url = format!("https://returnyoutubedislikeapi.com/votes?videoId={video_id}");
    let resp = client.get(&url).send().await.ok()?;
    if resp.status().is_success() {
        #[derive(serde::Deserialize)]
        struct RydResponse {
            dislikes: Option<u64>,
        }
        if let Ok(ryd) = resp.json::<RydResponse>().await {
            return ryd.dislikes;
        }
    }
    None
}
