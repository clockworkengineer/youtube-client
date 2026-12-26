//! Interactive Video Transcript & Subtitle Engine (SRP).
//!
//! Parses WebVTT (`.vtt`) subtitles into timestamped [`TranscriptCue`] items, supports
//! full-text search, plain-text / SRT export, and zero-quota fetching via `yt-dlp`.

use serde::{Deserialize, Serialize};

use crate::error::{Result, YoutubeError};
use crate::utils::is_valid_video_id;

/// A single timed subtitle / transcript line.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TranscriptCue {
    pub start_secs: f64,
    pub end_secs: f64,
    pub text: String,
}

/// Parse a WebVTT timestamp (`HH:MM:SS.mmm` or `MM:SS.mmm`) into seconds.
pub fn parse_vtt_timestamp(raw: &str) -> Option<f64> {
    let cleaned = raw.trim().replace(',', ".");
    let parts: Vec<&str> = cleaned.split(':').collect();
    match parts.as_slice() {
        [mm, ss] => {
            let m: f64 = mm.parse().ok()?;
            let s: f64 = ss.parse().ok()?;
            Some(m * 60.0 + s)
        }
        [hh, mm, ss] => {
            let h: f64 = hh.parse().ok()?;
            let m: f64 = mm.parse().ok()?;
            let s: f64 = ss.parse().ok()?;
            Some(h * 3600.0 + m * 60.0 + s)
        }
        _ => None,
    }
}

/// Strip inline WebVTT tags (`<c>`, `<00:01:02.000>`, `<b>`, etc.) and collapse whitespace.
fn clean_vtt_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut in_tag = false;
    for ch in raw.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&nbsp;", " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Parse WebVTT content into deduplicated, chronological [`TranscriptCue`]s.
pub fn parse_vtt(content: &str) -> Vec<TranscriptCue> {
    let mut cues: Vec<TranscriptCue> = Vec::new();
    let lines: Vec<&str> = content.lines().collect();
    let mut i = 0;

    while i < lines.len() {
        let line = lines[i].trim();
        if let Some((start_str, rest)) = line.split_once("-->") {
            let end_token = rest.split_whitespace().next().unwrap_or("");
            if let (Some(start_secs), Some(end_secs)) = (
                parse_vtt_timestamp(start_str),
                parse_vtt_timestamp(end_token),
            ) {
                i += 1;
                let mut text_parts = Vec::new();
                while i < lines.len() && !lines[i].trim().is_empty() {
                    let cleaned = clean_vtt_text(lines[i]);
                    if !cleaned.is_empty() {
                        text_parts.push(cleaned);
                    }
                    i += 1;
                }
                let text = text_parts.join(" ");
                if !text.is_empty() {
                    let duplicate = cues
                        .last()
                        .is_some_and(|prev| prev.text.eq_ignore_ascii_case(&text));
                    if !duplicate {
                        cues.push(TranscriptCue {
                            start_secs,
                            end_secs,
                            text,
                        });
                    }
                }
                continue;
            }
        }
        i += 1;
    }

    cues
}

/// Filter transcript cues by case-insensitive substring query.
pub fn search_cues<'a>(cues: &'a [TranscriptCue], query: &str) -> Vec<&'a TranscriptCue> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return cues.iter().collect();
    }
    cues.iter()
        .filter(|c| c.text.to_lowercase().contains(&q))
        .collect()
}

/// Format transcript cues as clean plain text with `[MM:SS]` prefixes.
pub fn format_transcript_text(cues: &[TranscriptCue]) -> String {
    cues.iter()
        .map(|c| {
            format!(
                "[{}] {}",
                crate::utils::format_time_mmss(c.start_secs as f32),
                c.text
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn format_srt_time(secs: f64) -> String {
    let total_ms = (secs.max(0.0) * 1000.0).round() as u64;
    let ms = total_ms % 1000;
    let total_s = total_ms / 1000;
    let s = total_s % 60;
    let m = (total_s / 60) % 60;
    let h = total_s / 3600;
    format!("{h:02}:{m:02}:{s:02},{ms:03}")
}

/// Format transcript cues as standard SubRip (`.srt`).
pub fn format_transcript_srt(cues: &[TranscriptCue]) -> String {
    let mut out = String::new();
    for (idx, cue) in cues.iter().enumerate() {
        out.push_str(&format!(
            "{}\n{} --> {}\n{}\n\n",
            idx + 1,
            format_srt_time(cue.start_secs),
            format_srt_time(cue.end_secs),
            cue.text
        ));
    }
    out
}

/// Fetch video subtitles/auto-captions via `yt-dlp` into a temporary directory and parse them.
pub async fn fetch_transcript_via_ytdlp(video_id: &str, lang: &str) -> Result<Vec<TranscriptCue>> {
    if !is_valid_video_id(video_id) {
        return Err(YoutubeError::InvalidInput(format!(
            "Invalid video ID '{video_id}'"
        )));
    }
    let tmp = tempfile::tempdir().map_err(YoutubeError::Io)?;
    let out_tmpl = tmp.path().join("%(id)s.%(ext)s");
    let url = format!("https://www.youtube.com/watch?v={video_id}");
    let lang_arg = if lang.trim().is_empty() {
        "en"
    } else {
        lang.trim()
    };

    let ytdlp_bin = crate::tool_manager::resolve_managed_or_system_tool("yt-dlp");
    let mut cmd = tokio::process::Command::new(ytdlp_bin);
    cmd.args([
        "--skip-download",
        "--write-subs",
        "--write-auto-subs",
        "--sub-format",
        "vtt",
        "--sub-langs",
        lang_arg,
        "--no-warnings",
        "-o",
    ])
    .arg(&out_tmpl)
    .arg("--")
    .arg(&url);

    #[cfg(windows)]
    cmd.creation_flags(0x08000000);

    let output = match cmd.output().await {
        Ok(o) => o,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(YoutubeError::YtDlpMissing(e.to_string()));
        }
        Err(e) => return Err(YoutubeError::Io(e)),
    };

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(YoutubeError::Other(format!(
            "Failed to fetch transcript: {}",
            stderr.trim()
        )));
    }

    if let Ok(entries) = std::fs::read_dir(tmp.path()) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("vtt"))
            {
                let raw = std::fs::read_to_string(&p).map_err(YoutubeError::Io)?;
                return Ok(parse_vtt(&raw));
            }
        }
    }

    Ok(Vec::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_vtt_search_and_export() {
        let sample = "WEBVTT\n\n00:00:01.000 --> 00:00:04.500\n<c>Hello</c> Rust &amp; YouTube!\n\n00:00:04.500 --> 00:00:08.000\nHello Rust &amp; YouTube!\n\n00:01:05.250 --> 00:01:10.000\nZero-quota transcripts work offline.\n";
        let cues = parse_vtt(sample);
        assert_eq!(cues.len(), 2); // consecutive duplicate collapsed
        assert_eq!(cues[0].text, "Hello Rust & YouTube!");
        assert!((cues[1].start_secs - 65.25).abs() < 1e-6);

        let hits = search_cues(&cues, "offline");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].text, "Zero-quota transcripts work offline.");

        let txt = format_transcript_text(&cues);
        assert!(txt.contains("[00:01] Hello Rust & YouTube!"));
        assert!(txt.contains("[01:05] Zero-quota transcripts work offline."));

        let srt = format_transcript_srt(&cues);
        assert!(srt.contains("1\n00:00:01,000 --> 00:00:04,500"));
        assert!(srt.contains("2\n00:01:05,250 --> 00:01:10,000"));
    }
}
