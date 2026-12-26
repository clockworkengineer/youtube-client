//! Zero-quota live search autocomplete suggestion client (SRP).
//!
//! Queries YouTube's public JSON suggest endpoint with optional Invidious fallback,
//! returning instant typeahead suggestions without consuming YouTube Data API v3 quota.

use reqwest::Client;

/// Parse a YouTube suggest JSON payload (`["query", ["sug1", "sug2", ...], ...]`)
/// or nested Google suggest structure (`["query", [["sug1", 0], ["sug2", 0]]]`).
pub fn parse_youtube_suggest_json(raw: &str) -> Vec<String> {
    let trimmed = raw.trim();
    // Strip optional JSONP wrapper if returned as `window.google.ac.h([...])`
    let json_slice = if let (Some(start), Some(end)) = (trimmed.find('['), trimmed.rfind(']')) {
        if start < end {
            &trimmed[start..=end]
        } else {
            return Vec::new();
        }
    } else {
        return Vec::new();
    };

    let Ok(val) = serde_json::from_str::<serde_json::Value>(json_slice) else {
        return Vec::new();
    };
    let Some(outer) = val.as_array() else {
        return Vec::new();
    };
    let Some(candidates) = outer.get(1).and_then(|v| v.as_array()) else {
        return Vec::new();
    };

    let mut out = Vec::new();
    for item in candidates {
        let maybe_str = item.as_str().or_else(|| {
            item.as_array()
                .and_then(|a| a.first())
                .and_then(|v| v.as_str())
        });
        if let Some(s) = maybe_str {
            let clean = s.trim();
            if !clean.is_empty() && !out.iter().any(|e: &String| e.eq_ignore_ascii_case(clean)) {
                out.push(clean.to_string());
            }
        }
    }
    out
}

/// Parse an Invidious `/api/v1/search/suggestions?q=...` payload (`{"query":"...","suggestions":[...]}`).
pub fn parse_invidious_suggest_json(raw: &str) -> Vec<String> {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(raw) else {
        return Vec::new();
    };
    val.get("suggestions")
        .and_then(|s| s.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(str::trim))
                .filter(|s| !s.is_empty())
                .map(ToString::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// Fetch live search autocomplete suggestions for `prefix` (up to `limit` items) with zero API quota.
pub async fn fetch_search_suggestions(
    http_client: &Client,
    prefix: &str,
    invidious_base: Option<&str>,
    limit: usize,
) -> Vec<String> {
    let q = prefix.trim();
    if q.len() < 2 || limit == 0 {
        return Vec::new();
    }

    // 1. If an Invidious instance is configured (e.g. Local Privacy Mode), try it first
    if let Some(base) = invidious_base.map(str::trim).filter(|b| !b.is_empty()) {
        let url = format!("{}/api/v1/search/suggestions", base.trim_end_matches('/'));
        if let Ok(resp) = http_client
            .get(&url)
            .query(&[("q", q)])
            .timeout(std::time::Duration::from_millis(1200))
            .send()
            .await
        {
            if resp.status().is_success() {
                if let Ok(body) = resp.text().await {
                    let mut parsed = parse_invidious_suggest_json(&body);
                    if !parsed.is_empty() {
                        parsed.truncate(limit);
                        return parsed;
                    }
                }
            }
        }
    }

    // 2. Public zero-quota YouTube Firefox-format JSON autocomplete endpoint
    if let Ok(resp) = http_client
        .get("https://suggestqueries.google.com/complete/search")
        .query(&[("client", "firefox"), ("ds", "yt"), ("q", q)])
        .timeout(std::time::Duration::from_millis(1200))
        .send()
        .await
    {
        if resp.status().is_success() {
            if let Ok(body) = resp.text().await {
                let mut parsed = parse_youtube_suggest_json(&body);
                parsed.truncate(limit);
                return parsed;
            }
        }
    }

    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_youtube_suggest_firefox_and_jsonp() {
        let raw_ff = r#"["rust",["rust async","rust egui","rust Programming","rust async"]]"#;
        assert_eq!(
            parse_youtube_suggest_json(raw_ff),
            vec!["rust async", "rust egui", "rust Programming"]
        );

        let raw_jsonp =
            r#"window.google.ac.h(["mpv",[["mpv player",0],["mpv sponsorblock",0]],{}])"#;
        assert_eq!(
            parse_youtube_suggest_json(raw_jsonp),
            vec!["mpv player", "mpv sponsorblock"]
        );
    }

    #[test]
    fn test_parse_invidious_suggest() {
        let raw = r#"{"query":"tokio","suggestions":["tokio rust","tokio tutorial"]}"#;
        assert_eq!(
            parse_invidious_suggest_json(raw),
            vec!["tokio rust", "tokio tutorial"]
        );
    }
}
