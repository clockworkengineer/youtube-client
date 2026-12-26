//! `yt-dlp` JSON metadata extraction and parsing collaborator (SRP).

use crate::error::{Result, YoutubeError};
use crate::models::{Video, VideoDetails};

/// Subprocess metadata extractor backed by `yt-dlp --dump-single-json`.
#[derive(Clone, Copy, Debug, Default)]
pub struct YtDlpMetadataClient;

impl YtDlpMetadataClient {
    /// Run `yt-dlp --dump-single-json` and parse the resulting JSON value.
    pub async fn run_json(args: &[&str]) -> Result<serde_json::Value> {
        let ytdlp_bin = crate::tool_manager::resolve_managed_or_system_tool("yt-dlp");
        let mut cmd = tokio::process::Command::new(ytdlp_bin);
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
                let channel_id = entry
                    .get("channel_id")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .map(ToString::to_string);
                let duration_seconds = entry
                    .get("duration")
                    .and_then(|v| v.as_u64().or_else(|| v.as_f64().map(|f| f as u64)))
                    .filter(|&d| d > 0);
                let view_count = entry.get("view_count").and_then(|v| v.as_u64());
                let live_status = entry
                    .get("live_status")
                    .and_then(|v| v.as_str())
                    .and_then(|s| match s {
                        "is_live" => Some(crate::models::LiveBroadcastStatus::Live),
                        "is_upcoming" => Some(crate::models::LiveBroadcastStatus::Upcoming),
                        _ => None,
                    });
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

                let mut vid = Video::new(
                    id,
                    title,
                    description,
                    published_at,
                    thumbnail_url,
                    channel_title,
                );
                vid.channel_id = channel_id;
                vid.duration_seconds = duration_seconds;
                vid.view_count = view_count;
                vid.live_status = live_status;
                Some(vid)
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

/// Inspectable stream format option parsed from `yt-dlp -J` (`formats` array).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StreamFormatOption {
    pub format_id: String,
    pub ext: String,
    pub resolution: String,
    pub height: Option<u32>,
    pub fps: Option<u32>,
    pub vcodec: String,
    pub acodec: String,
    pub filesize_bytes: Option<u64>,
    pub dynamic_range: Option<String>,
    pub language: Option<String>,
}

impl StreamFormatOption {
    pub fn is_video_only(&self) -> bool {
        self.vcodec != "none" && self.acodec == "none"
    }

    pub fn is_audio_only(&self) -> bool {
        self.vcodec == "none" && self.acodec != "none"
    }

    pub fn summary_label(&self) -> String {
        let kind = if self.is_audio_only() {
            format!("🎵 Audio ({}, {})", self.ext, self.acodec)
        } else if self.is_video_only() {
            format!(
                "🎬 {} {} ({}, video+bestaudio)",
                self.resolution,
                self.fps.map(|f| format!("{f}fps")).unwrap_or_default(),
                self.vcodec
            )
        } else {
            format!(
                "🎬 {} ({}, {}+{})",
                self.resolution, self.ext, self.vcodec, self.acodec
            )
        };
        let lang_part = self
            .language
            .as_deref()
            .filter(|l| !l.is_empty())
            .map(|l| format!(" [{l}]"))
            .unwrap_or_default();
        let size_part = self
            .filesize_bytes
            .map(|b| format!(" • ~{}", crate::utils::format_file_size(b)))
            .unwrap_or_default();
        format!("[{}] {kind}{lang_part}{size_part}", self.format_id)
    }

    /// Build a `yt-dlp -f` selector string that merges audio automatically for video-only DASH/HLS streams.
    pub fn ytdlp_selector(&self) -> String {
        if self.is_video_only() {
            format!("{}+bestaudio/best", self.format_id)
        } else {
            self.format_id.clone()
        }
    }
}

/// Available subtitle language entry parsed from `yt-dlp -J`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubtitleTrackOption {
    pub lang: String,
    pub is_auto: bool,
}

/// Full stream & subtitle matrix inspected for a single YouTube video.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MediaFormatMatrix {
    pub video_id: String,
    pub title: String,
    pub formats: Vec<StreamFormatOption>,
    pub subtitles: Vec<SubtitleTrackOption>,
}

use serde::{Deserialize, Serialize};

impl YtDlpMetadataClient {
    /// Parse a `yt-dlp --dump-single-json` video payload into a clean [`MediaFormatMatrix`].
    pub fn parse_format_matrix(val: &serde_json::Value) -> Result<MediaFormatMatrix> {
        let video_id = val
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        let title = val
            .get("title")
            .and_then(|v| v.as_str())
            .unwrap_or(&video_id)
            .to_string();

        let mut formats = Vec::new();
        if let Some(arr) = val.get("formats").and_then(|f| f.as_array()) {
            for f in arr {
                let Some(fid) = f.get("format_id").and_then(|v| v.as_str()) else {
                    continue;
                };
                let ext = f
                    .get("ext")
                    .and_then(|v| v.as_str())
                    .unwrap_or("mp4")
                    .to_string();
                if ext == "mhtml" {
                    continue; // Skip storyboard sprite sheets
                }
                let vcodec = f
                    .get("vcodec")
                    .and_then(|v| v.as_str())
                    .unwrap_or("none")
                    .to_string();
                let acodec = f
                    .get("acodec")
                    .and_then(|v| v.as_str())
                    .unwrap_or("none")
                    .to_string();
                if vcodec == "none" && acodec == "none" {
                    continue;
                }
                let height = f.get("height").and_then(|v| v.as_u64()).map(|h| h as u32);
                let resolution = f
                    .get("resolution")
                    .and_then(|v| v.as_str())
                    .map(ToString::to_string)
                    .or_else(|| height.map(|h| format!("{h}p")))
                    .unwrap_or_else(|| "audio".to_string());
                let fps = f
                    .get("fps")
                    .and_then(|v| v.as_f64())
                    .map(|v| v.round() as u32)
                    .filter(|&v| v > 0);
                let filesize_bytes = f
                    .get("filesize")
                    .or_else(|| f.get("filesize_approx"))
                    .and_then(|v| v.as_u64());
                let dynamic_range = f
                    .get("dynamic_range")
                    .and_then(|v| v.as_str())
                    .filter(|s| *s != "SDR")
                    .map(ToString::to_string);
                let language = f
                    .get("language")
                    .and_then(|v| v.as_str())
                    .map(ToString::to_string);

                formats.push(StreamFormatOption {
                    format_id: fid.to_string(),
                    ext,
                    resolution,
                    height,
                    fps,
                    vcodec,
                    acodec,
                    filesize_bytes,
                    dynamic_range,
                    language,
                });
            }
        }
        // Sort highest resolution first, then audio tracks
        formats.sort_by(|a, b| {
            b.height
                .unwrap_or(0)
                .cmp(&a.height.unwrap_or(0))
                .then_with(|| {
                    b.filesize_bytes
                        .unwrap_or(0)
                        .cmp(&a.filesize_bytes.unwrap_or(0))
                })
        });

        let mut subtitles = Vec::new();
        if let Some(obj) = val.get("subtitles").and_then(|s| s.as_object()) {
            for lang in obj.keys() {
                if lang != "live_chat" {
                    subtitles.push(SubtitleTrackOption {
                        lang: lang.clone(),
                        is_auto: false,
                    });
                }
            }
        }
        if let Some(obj) = val.get("automatic_captions").and_then(|s| s.as_object()) {
            for lang in obj.keys().take(12) {
                if !subtitles.iter().any(|s| s.lang == *lang) {
                    subtitles.push(SubtitleTrackOption {
                        lang: lang.clone(),
                        is_auto: true,
                    });
                }
            }
        }

        Ok(MediaFormatMatrix {
            video_id,
            title,
            formats,
            subtitles,
        })
    }

    /// Inspect all available stream formats, codecs, dubbed audio tracks, and subtitles for `video_id`.
    pub async fn inspect_video_formats(video_id: &str) -> Result<MediaFormatMatrix> {
        if !crate::utils::is_valid_video_id(video_id) {
            return Err(YoutubeError::InvalidInput(format!(
                "Invalid video ID '{video_id}'"
            )));
        }
        let url = format!("https://www.youtube.com/watch?v={video_id}");
        let mut args_owned: Vec<String> = vec!["--no-playlist".into()];
        if let Some(cf) = crate::config::resolve_cookies_file(None) {
            args_owned.push("--cookies".into());
            args_owned.push(cf.to_string_lossy().to_string());
        } else if let Some(cb) = crate::config::resolve_cookies_from_browser(None) {
            args_owned.push("--cookies-from-browser".into());
            args_owned.push(cb);
        }
        args_owned.push("--".into());
        args_owned.push(url);
        let arg_refs: Vec<&str> = args_owned.iter().map(|s| s.as_str()).collect();
        let val = Self::run_json(&arg_refs).await?;
        Self::parse_format_matrix(&val)
    }
}
