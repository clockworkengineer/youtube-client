//! # DeArrow Anti-Clickbait Integration
//!
//! Queries the public DeArrow API (`https://sponsor.ajay.app/api/branding`) to retrieve
//! community-submitted, clickbait-free titles and clean thumbnail timestamps for YouTube videos.

use serde::{Deserialize, Serialize};

use crate::error::{Result, YoutubeError};
use crate::utils::is_valid_video_id;

/// Community-submitted clickbait-free branding for a video from DeArrow.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DeArrowBranding {
    /// Clean, non-clickbait title if available.
    pub title: Option<String>,
    /// Suggested clean thumbnail timestamp in seconds, if available.
    pub thumbnail_timestamp: Option<f64>,
}

#[derive(Deserialize)]
struct RawDeArrowResponse {
    #[serde(default)]
    titles: Vec<RawDeArrowTitle>,
    #[serde(default)]
    thumbnails: Vec<RawDeArrowThumbnail>,
}

#[derive(Deserialize)]
struct RawDeArrowTitle {
    title: String,
    #[serde(default)]
    votes: i64,
    #[serde(default)]
    locked: bool,
}

#[derive(Deserialize)]
struct RawDeArrowThumbnail {
    timestamp: Option<f64>,
    #[serde(default)]
    votes: i64,
    #[serde(default)]
    locked: bool,
}

/// Parse a raw DeArrow JSON response into [`DeArrowBranding`], selecting the highest-voted or locked entry.
pub fn parse_dearrow_json(body: &str) -> Option<DeArrowBranding> {
    let raw: RawDeArrowResponse = serde_json::from_str(body).ok()?;

    let title = raw
        .titles
        .into_iter()
        .filter(|t| !t.title.trim().is_empty() && t.votes >= 0)
        .max_by_key(|t| (t.locked, t.votes))
        .map(|t| t.title.trim().to_string());

    let thumbnail_timestamp = raw
        .thumbnails
        .into_iter()
        .filter(|t| t.timestamp.is_some_and(|ts| ts.is_finite() && ts >= 0.0) && t.votes >= 0)
        .max_by_key(|t| (t.locked, t.votes))
        .and_then(|t| t.timestamp);

    if title.is_none() && thumbnail_timestamp.is_none() {
        None
    } else {
        Some(DeArrowBranding {
            title,
            thumbnail_timestamp,
        })
    }
}

/// Fetch DeArrow branding for a YouTube video ID.
///
/// Returns `Ok(None)` if the video has no community branding (HTTP 404 or empty response).
pub async fn fetch_dearrow_branding(
    http_client: &reqwest::Client,
    video_id: &str,
) -> Result<Option<DeArrowBranding>> {
    if !is_valid_video_id(video_id) {
        return Err(YoutubeError::InvalidInput(format!(
            "Invalid video ID '{video_id}'"
        )));
    }

    let url = format!("https://sponsor.ajay.app/api/branding?videoID={video_id}");
    let resp = match http_client.get(&url).send().await {
        Ok(r) => r,
        Err(e) => {
            return Err(YoutubeError::Other(format!("DeArrow request failed: {e}")));
        }
    };

    if resp.status() == reqwest::StatusCode::NOT_FOUND || !resp.status().is_success() {
        return Ok(None);
    }

    let body = resp.text().await.unwrap_or_default();
    Ok(parse_dearrow_json(&body))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_dearrow_json_prefers_locked_and_highest_votes() {
        let json = r#"{
            "titles": [
                {"title": "Low vote title", "votes": 1, "locked": false},
                {"title": "Clean Factual Title", "votes": 15, "locked": false}
            ],
            "thumbnails": [
                {"timestamp": 42.5, "votes": 5, "locked": true},
                {"timestamp": 10.0, "votes": 99, "locked": false}
            ]
        }"#;
        let branding = parse_dearrow_json(json).expect("should parse");
        assert_eq!(branding.title.as_deref(), Some("Clean Factual Title"));
        assert_eq!(branding.thumbnail_timestamp, Some(42.5));
    }

    #[test]
    fn test_parse_dearrow_json_ignores_negative_votes() {
        let json = r#"{"titles":[{"title":"Bad","votes":-3,"locked":false}],"thumbnails":[]}"#;
        assert!(parse_dearrow_json(json).is_none());
    }
}
