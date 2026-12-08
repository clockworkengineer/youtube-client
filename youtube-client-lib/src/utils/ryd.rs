//! Shared HTTP client factory and Return YouTube Dislike (RYD) enrichment helper.

use super::validation::is_valid_video_id;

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

/// Query the public Return YouTube Dislike (RYD) API using an injected HTTP client (DIP).
pub async fn fetch_dislike_count_with_client(
    client: &reqwest::Client,
    video_id: &str,
) -> Option<u64> {
    if !is_valid_video_id(video_id) {
        return None;
    }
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

/// Query the public Return YouTube Dislike (RYD) API for estimated video dislike counts.
pub async fn fetch_dislike_count(video_id: &str) -> Option<u64> {
    static HTTP_CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    let client = HTTP_CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .connect_timeout(std::time::Duration::from_secs(2))
            .timeout(std::time::Duration::from_secs(3))
            .build()
            .unwrap_or_default()
    });
    fetch_dislike_count_with_client(client, video_id).await
}
