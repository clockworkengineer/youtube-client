//! `yt-dlp` JSON metadata extraction and parsing collaborator (SRP).

use crate::error::{Result, YoutubeError};
use crate::models::{Video, VideoDetails};

/// Subprocess metadata extractor backed by `yt-dlp --dump-single-json`.
#[derive(Clone, Copy, Debug, Default)]
pub struct YtDlpMetadataClient;

impl YtDlpMetadataClient {
    /// Run `yt-dlp --dump-single-json` and parse the resulting JSON value.
    pub async fn run_json(args: &[&str]) -> Result<serde_json::Value> {
        let mut cmd = tokio::process::Command::new("yt-dlp");
        cmd.arg("--dump-single-json").arg("--no-warnings");
        for a in args {
            cmd.arg(a);
        }

        #[cfg(windows)]
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW

        let output = match cmd.output().await {
            Ok(out) => out,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Err(YoutubeError::YtDlpMissing(e.to_string()));
            }
            Err(e) => return Err(YoutubeError::Io(e)),
        };

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(YoutubeError::Other(format!(
                "yt-dlp metadata extraction failed: {}",
                stderr.trim()
            )));
        }

        serde_json::from_slice::<serde_json::Value>(&output.stdout)
            .map_err(|e| YoutubeError::Other(format!("Failed to parse yt-dlp JSON metadata: {e}")))
    }

    /// Parse a yt-dlp flat-playlist search JSON response into a list of [`Video`] items.
    pub fn parse_search_json(val: &serde_json::Value) -> Vec<Video> {
        let Some(entries) = val.get("entries").and_then(|e| e.as_array()) else {
            return Vec::new();
        };

        entries
            .iter()
            .filter_map(|entry| {
                let id = entry.get("id").and_then(|v| v.as_str())?.to_string();
                if id.is_empty() {
                    return None;
                }
                let title = entry
                    .get("title")
                    .and_then(|v| v.as_str())
                    .unwrap_or(&id)
                    .to_string();
                let description = entry
                    .get("description")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string();
                let channel_title = entry
                    .get("channel")
                    .or_else(|| entry.get("uploader"))
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string();
                let published_at = entry
                    .get("upload_date")
                    .and_then(|v| v.as_str())
                    .map(format_yyyymmdd_to_iso)
                    .unwrap_or_default();
                let thumbnail_url = entry
                    .get("thumbnails")
                    .and_then(|t| t.as_array())
                    .and_then(|arr| arr.last())
                    .and_then(|t| t.get("url"))
                    .and_then(|u| u.as_str())
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg"));

                Some(Video::new(
                    id,
                    title,
                    description,
                    published_at,
                    thumbnail_url,
                    channel_title,
                ))
            })
            .collect()
    }

    /// Parse a yt-dlp single-video JSON payload into [`VideoDetails`].
    pub fn parse_video_details(
        val: &serde_json::Value,
        dislike_count: Option<u64>,
    ) -> Result<VideoDetails> {
        let id = val
            .get("id")
            .and_then(|v| v.as_str())
            .ok_or_else(|| YoutubeError::Other("Missing video ID in yt-dlp output".to_string()))?
            .to_string();
        let title = val
            .get("title")
            .and_then(|v| v.as_str())
            .unwrap_or(&id)
            .to_string();
        let description = val
            .get("description")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        let published_at = val
            .get("upload_date")
            .and_then(|v| v.as_str())
            .map(format_yyyymmdd_to_iso)
            .unwrap_or_default();
        let channel_id = val
            .get("channel_id")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        let channel_title = val
            .get("channel")
            .or_else(|| val.get("uploader"))
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        let thumbnail_url = val
            .get("thumbnail")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg"));
        let view_count = val.get("view_count").and_then(|v| v.as_u64()).unwrap_or(0);
        let like_count = val.get("like_count").and_then(|v| v.as_u64()).unwrap_or(0);
        let comment_count = val
            .get("comment_count")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let duration_seconds = val
            .get("duration")
            .and_then(|v| v.as_u64().or_else(|| v.as_f64().map(|f| f as u64)))
            .unwrap_or(0);
        let duration_formatted = VideoDetails::format_duration(duration_seconds);
        let tags = val
            .get("tags")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|t| t.as_str().map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_default();

        Ok(VideoDetails {
            id,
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
        })
    }
}

fn format_yyyymmdd_to_iso(s: &str) -> String {
    if s.len() == 8 && s.chars().all(|c| c.is_ascii_digit()) {
        format!("{}-{}-{}T00:00:00Z", &s[0..4], &s[4..6], &s[6..8])
    } else {
        s.to_string()
    }
}
