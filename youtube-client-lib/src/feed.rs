//! # Concurrent Zero-Quota Subscription Feed Aggregator
//!
//! Aggregates latest uploads across any number of subscribed channels in parallel
//! using YouTube's public Atom/RSS feeds (`https://www.youtube.com/feeds/videos.xml`),
//! consuming zero YouTube Data API v3 quota.

use std::collections::HashSet;
use std::sync::Arc;

use reqwest::Client;
use tokio::sync::Semaphore;

use crate::local_store::FeedFilterRules;
use crate::models::Video;
use crate::rss::fetch_channel_videos_via_rss;

/// Default maximum concurrent RSS feed requests.
pub const DEFAULT_FEED_CONCURRENCY: usize = 12;

/// Fetch and merge the latest videos across all `channel_ids` concurrently via public RSS feeds.
///
/// - Deduplicates videos by `video.id`.
/// - Applies optional [`FeedFilterRules`] (Shorts / keyword / channel filtering).
/// - Sorts results by `published_at` descending (newest first).
/// - Gracefully skips individual channels whose RSS feed fails or times out.
pub async fn fetch_subscription_feed_rss(
    http_client: &Client,
    channel_ids: &[String],
    max_concurrency: usize,
    per_channel_limit: usize,
    filter_rules: Option<&FeedFilterRules>,
) -> Vec<Video> {
    if channel_ids.is_empty() {
        return Vec::new();
    }

    let concurrency = max_concurrency.clamp(1, 32);
    let semaphore = Arc::new(Semaphore::new(concurrency));
    let mut handles = Vec::with_capacity(channel_ids.len());

    for ch_id in channel_ids {
        let client = http_client.clone();
        let cid = ch_id.clone();
        let sem = semaphore.clone();
        handles.push(tokio::spawn(async move {
            let _permit = sem.acquire_owned().await.ok()?;
            match fetch_channel_videos_via_rss(&client, &cid).await {
                Ok(mut vids) => {
                    if per_channel_limit > 0 && vids.len() > per_channel_limit {
                        vids.truncate(per_channel_limit);
                    }
                    Some(vids)
                }
                Err(_) => None,
            }
        }));
    }

    let mut seen_ids = HashSet::new();
    let mut all_videos = Vec::new();

    for handle in handles {
        if let Ok(Some(vids)) = handle.await {
            for video in vids {
                if let Some(rules) = filter_rules {
                    if rules.should_hide(&video) {
                        continue;
                    }
                }
                if seen_ids.insert(video.id.clone()) {
                    all_videos.push(video);
                }
            }
        }
    }

    all_videos.sort_by(|a, b| b.published_at.cmp(&a.published_at));
    all_videos
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_empty_channel_list_returns_empty() {
        let client = crate::utils::default_http_client();
        let videos = fetch_subscription_feed_rss(&client, &[], 8, 5, None).await;
        assert!(videos.is_empty());
    }
}
