//! Bounded local download directory scanning, media item metadata, and dependency health probing.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::validation::{extract_video_id_from_path, sanitize_filename};

/// Represents the download state of a video.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DownloadStatus {
    NotStarted,
    Downloading { progress: String },
    Finished(PathBuf),
    Failed(String),
}

/// Summary of detected external media helper tools on this machine.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DependencyHealth {
    pub yt_dlp: Option<PathBuf>,
    pub ffmpeg: Option<PathBuf>,
    pub mpv: Option<PathBuf>,
    pub vlc: Option<PathBuf>,
}

/// Probe `PATH` and standard OS install directories for external media tools (`yt-dlp`, `ffmpeg`, `mpv`, `vlc`).
pub fn check_dependency_health() -> DependencyHealth {
    use crate::player::{MpvPlayer, VlcPlayer, find_executable};
    DependencyHealth {
        yt_dlp: find_executable("yt-dlp"),
        ffmpeg: find_executable("ffmpeg"),
        mpv: MpvPlayer::new().executable_path().map(|p| p.to_path_buf()),
        vlc: VlcPlayer::new().executable_path().map(|p| p.to_path_buf()),
    }
}

/// Run `yt-dlp -U` to self-update `yt-dlp` to the latest release.
pub async fn update_yt_dlp() -> Result<String, String> {
    let ytdlp_bin = crate::tool_manager::resolve_managed_or_system_tool("yt-dlp");
    let mut cmd = tokio::process::Command::new(ytdlp_bin);
    cmd.arg("-U");
    #[cfg(windows)]
    cmd.creation_flags(0x08000000);

    let out = cmd
        .output()
        .await
        .map_err(|e| format!("Failed to run yt-dlp -U: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
    if out.status.success() {
        Ok(if stdout.is_empty() {
            "yt-dlp is up to date.".to_string()
        } else {
            stdout
        })
    } else {
        Err(if stderr.is_empty() { stdout } else { stderr })
    }
}

/// Maximum directory recursion depth when scanning local download folders.
pub const MAX_SCAN_DEPTH: usize = 4;

/// Maximum number of files inspected during a directory scan to prevent DoS/OOM.
pub const MAX_SCANNED_FILES: usize = 5_000;

/// Scan a downloads directory and populate a map of known downloads.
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
