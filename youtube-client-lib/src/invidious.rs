//! Zero-quota Invidious HTTP API client collaborator (SRP + DIP).

use reqwest::Client;

use crate::models::{Comment, Video};

/// Lightweight Invidious REST API client for account-free search and comments.
#[derive(Clone, Debug)]
pub struct InvidiousClient {
    http_client: Client,
    base_url: String,
}

impl InvidiousClient {
    pub fn new(http_client: Client, base_url: impl Into<String>) -> Self {
        Self {
            http_client,
            base_url: base_url.into().trim_end_matches('/').to_string(),
        }
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    /// Search videos via Invidious `/api/v1/search`.
    pub async fn search_videos(&self, query: &str, limit: u32) -> Option<Vec<Video>> {
        let resp = self
            .http_client
            .get(format!("{}/api/v1/search", self.base_url))
            .query(&[("q", query), ("type", "video")])
            .send()
            .await
            .ok()?;

        if !resp.status().is_success() {
            return None;
        }

        let items = resp.json::<Vec<serde_json::Value>>().await.ok()?;
        let videos: Vec<Video> = items
            .into_iter()
            .take(limit as usize)
            .filter_map(|v| {
                let id = v.get("videoId")?.as_str()?.to_string();
                let title = v.get("title")?.as_str()?.to_string();
                let description = v
                    .get("description")
                    .and_then(|d| d.as_str())
                    .unwrap_or_default()
                    .to_string();
                let channel_title = v
                    .get("author")
                    .and_then(|a| a.as_str())
                    .unwrap_or_default()
                    .to_string();
                let published_at = v
                    .get("publishedText")
                    .and_then(|p| p.as_str())
                    .unwrap_or_default()
                    .to_string();
                let thumbnail_url = format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg");
                Some(Video::new(
                    id,
                    title,
                    description,
                    published_at,
                    thumbnail_url,
                    channel_title,
                ))
            })
            .collect();

        if videos.is_empty() {
            None
        } else {
            Some(videos)
        }
    }

    /// Fetch comments for a video via Invidious `/api/v1/comments/{video_id}`.
    pub async fn fetch_comments(&self, video_id: &str, max_results: u32) -> Option<Vec<Comment>> {
        let resp = self
            .http_client
            .get(format!("{}/api/v1/comments/{video_id}", self.base_url))
            .send()
            .await
            .ok()?;

        if !resp.status().is_success() {
            return None;
        }

        let val = resp.json::<serde_json::Value>().await.ok()?;
        let arr = val.get("comments")?.as_array()?;
        let comments = arr
            .iter()
            .take(max_results as usize)
            .filter_map(|c| {
                Some(Comment {
                    author_name: c
                        .get("author")
                        .and_then(|v| v.as_str())
                        .unwrap_or("Unknown")
                        .to_string(),
                    author_thumbnail: String::new(),
                    text_display: c.get("content").and_then(|v| v.as_str())?.to_string(),
                    like_count: c.get("likeCount").and_then(|v| v.as_u64()).unwrap_or(0) as u32,
                    published_at: c
                        .get("publishedText")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default()
                        .to_string(),
                })
            })
            .collect();
        Some(comments)
    }
}
