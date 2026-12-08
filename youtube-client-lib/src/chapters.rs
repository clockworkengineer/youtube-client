//! # Video Chapters & Clickable Timestamp Parser
//!
//! Extracts structured video chapters from descriptions (e.g. `0:00 Intro`, `12:34 Benchmarks`)
//! and inline clickable timestamps from comments or descriptions.

use serde::{Deserialize, Serialize};

/// A single chapter marker parsed from a video description or metadata.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VideoChapter {
    /// Start timestamp in seconds.
    pub start_secs: f64,
    /// Formatted timestamp string (e.g. `"01:23"` or `"1:05:10"`).
    pub timestamp_label: String,
    /// Human-readable chapter title.
    pub title: String,
}

/// Parse a timestamp token like `0:00`, `12:34`, or `1:02:45` into total seconds.
pub fn parse_timestamp_token(token: &str) -> Option<f64> {
    let cleaned = token
        .trim_matches(|c: char| !c.is_ascii_digit() && c != ':')
        .trim_matches(':');
    let parts: Vec<&str> = cleaned.split(':').collect();
    match parts.len() {
        2 => {
            let mins: u64 = parts[0].parse().ok()?;
            let secs: u64 = parts[1].parse().ok()?;
            if secs >= 60 || parts[1].len() != 2 {
                return None;
            }
            Some((mins * 60 + secs) as f64)
        }
        3 => {
            let hours: u64 = parts[0].parse().ok()?;
            let mins: u64 = parts[1].parse().ok()?;
            let secs: u64 = parts[2].parse().ok()?;
            if mins >= 60 || secs >= 60 || parts[1].len() != 2 || parts[2].len() != 2 {
                return None;
            }
            Some((hours * 3600 + mins * 60 + secs) as f64)
        }
        _ => None,
    }
}

/// Extract ordered [`VideoChapter`] markers from a video description.
///
/// Recognizes lines starting with a timestamp (optionally wrapped in `[]` or `()`),
/// separated from the chapter title by whitespace, `-`, `–`, `—`, or `:`.
pub fn parse_chapters_from_description(description: &str) -> Vec<VideoChapter> {
    let mut chapters = Vec::new();

    for raw_line in description.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let mut tokens = line.split_whitespace();
        let Some(first) = tokens.next() else {
            continue;
        };
        if let Some(secs) = parse_timestamp_token(first) {
            let rest = line[first.len()..].trim();
            let title = rest
                .trim_start_matches(['-', '–', '—', ':', '|', ' '])
                .trim();
            if !title.is_empty() {
                let ts_label = first
                    .trim_matches(|c: char| !c.is_ascii_digit() && c != ':')
                    .to_string();
                chapters.push(VideoChapter {
                    start_secs: secs,
                    timestamp_label: ts_label,
                    title: title.to_string(),
                });
            }
        }
    }

    // YouTube requires at least 2 chapters in ascending order to be considered valid chapters
    if chapters.len() < 2 {
        return Vec::new();
    }
    chapters.sort_by(|a, b| a.start_secs.total_cmp(&b.start_secs));
    chapters.dedup_by(|a, b| (a.start_secs - b.start_secs).abs() < 0.5);
    chapters
}

/// Extract unique inline clickable timestamps (`(seconds, display_label)`) from arbitrary text (e.g. a comment).
pub fn extract_timestamps_from_text(text: &str) -> Vec<(f64, String)> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();

    for word in text.split_whitespace() {
        if let Some(secs) = parse_timestamp_token(word) {
            let key = secs as u64;
            if seen.insert(key) {
                let label = word
                    .trim_matches(|c: char| !c.is_ascii_digit() && c != ':')
                    .to_string();
                out.push((secs, label));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_timestamp_token() {
        assert_eq!(parse_timestamp_token("0:00"), Some(0.0));
        assert_eq!(parse_timestamp_token("04:33"), Some(273.0));
        assert_eq!(parse_timestamp_token("[1:02:10]"), Some(3730.0));
        assert_eq!(parse_timestamp_token("12:99"), None);
        assert_eq!(parse_timestamp_token("not_a_time"), None);
    }

    #[test]
    fn test_parse_chapters_from_description() {
        let desc = "\
Check out this deep dive!
0:00 Intro
02:15 - Architecture Overview
10:45: Benchmarks & Profiling
1:01:05 Conclusion
Thanks for watching!";

        let chapters = parse_chapters_from_description(desc);
        assert_eq!(chapters.len(), 4);
        assert_eq!(chapters[0].start_secs, 0.0);
        assert_eq!(chapters[0].title, "Intro");
        assert_eq!(chapters[1].start_secs, 135.0);
        assert_eq!(chapters[1].title, "Architecture Overview");
        assert_eq!(chapters[2].start_secs, 645.0);
        assert_eq!(chapters[2].title, "Benchmarks & Profiling");
        assert_eq!(chapters[3].start_secs, 3665.0);
        assert_eq!(chapters[3].title, "Conclusion");
    }

    #[test]
    fn test_extract_timestamps_from_comment() {
        let comment = "Loved the part at 03:45 and also around (12:10)! Replayed 03:45 twice.";
        let stamps = extract_timestamps_from_text(comment);
        assert_eq!(stamps.len(), 2);
        assert_eq!(stamps[0], (225.0, "03:45".to_string()));
        assert_eq!(stamps[1], (730.0, "12:10".to_string()));
    }
}
