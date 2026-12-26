//! Opt-In Transcript Digest, Key Takeaways & Grounded Video Q&A (`digest.rs`, SRP).
//!
//! Supports an optional local Ollama LLM endpoint (`http://localhost:11434`) for completely
//! private on-device AI summarization, with an instant zero-network deterministic extractive
//! fallback so every user gets clickable `[MM:SS]` takeaways and transcript Q&A out of the box.

use reqwest::Client;
use serde::{Deserialize, Serialize};

use crate::transcript::TranscriptCue;
use crate::utils::format_time_mmss;

/// A timestamped key takeaway extracted or synthesized from a video transcript.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DigestPoint {
    pub timestamp_secs: f64,
    pub timestamp_label: String,
    pub text: String,
}

/// Result of summarizing or querying a video's transcript.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TranscriptDigest {
    pub provider_label: String,
    pub key_points: Vec<DigestPoint>,
    pub answer: Option<String>,
}

/// Deterministic offline extractive summarizer & Q&A engine over [`TranscriptCue`]s.
///
/// Segments the transcript into `max_points` chronological windows and selects the most
/// information-dense cue cluster per window, or ranks cues matching `question` keywords.
pub fn build_extractive_digest(
    cues: &[TranscriptCue],
    max_points: usize,
    question: Option<&str>,
) -> TranscriptDigest {
    if cues.is_empty() || max_points == 0 {
        return TranscriptDigest {
            provider_label: "Offline Extractive Engine".into(),
            key_points: Vec::new(),
            answer: None,
        };
    }

    let points_target = max_points.min(cues.len()).max(1);
    let chunk_size = (cues.len() / points_target).max(1);
    let mut key_points = Vec::with_capacity(points_target);

    for chunk in cues.chunks(chunk_size).take(points_target) {
        if let Some(best_idx) = chunk
            .iter()
            .enumerate()
            .max_by_key(|(_, c)| score_sentence_density(&c.text))
            .map(|(i, _)| i)
        {
            let anchor = &chunk[best_idx];
            let mut combined = anchor.text.trim().to_string();
            if combined.len() < 75 {
                if let Some(next) = chunk.get(best_idx + 1) {
                    combined.push(' ');
                    combined.push_str(next.text.trim());
                }
            }
            key_points.push(DigestPoint {
                timestamp_secs: anchor.start_secs,
                timestamp_label: format_time_mmss(anchor.start_secs as f32),
                text: combined,
            });
        }
    }

    let answer = question
        .map(str::trim)
        .filter(|q| !q.is_empty())
        .map(|q| answer_question_from_cues(cues, q));

    TranscriptDigest {
        provider_label: "Offline Extractive Digest (Zero-Cloud)".into(),
        key_points,
        answer,
    }
}

fn score_sentence_density(text: &str) -> usize {
    let words: Vec<&str> = text.split_whitespace().collect();
    let unique_long = words.iter().filter(|w| w.len() >= 5).count();
    unique_long * 8 + text.len().min(140)
}

fn answer_question_from_cues(cues: &[TranscriptCue], question: &str) -> String {
    let stop_words = [
        "what", "when", "where", "which", "does", "this", "that", "with", "from", "about", "have",
        "they", "their", "video", "explain", "how", "why", "the", "and", "for",
    ];
    let terms: Vec<String> = question
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.len() >= 3 && !stop_words.contains(w))
        .map(ToString::to_string)
        .collect();

    if terms.is_empty() {
        return "Try asking with specific topic keywords mentioned in the video.".into();
    }

    let mut scored: Vec<(usize, usize)> = cues
        .iter()
        .enumerate()
        .filter_map(|(idx, cue)| {
            let lower = cue.text.to_lowercase();
            let hits = terms.iter().filter(|t| lower.contains(t.as_str())).count();
            (hits > 0).then_some((hits * 100 + cue.text.len().min(80), idx))
        })
        .collect();

    scored.sort_by_key(|a| std::cmp::Reverse(a.0));
    if scored.is_empty() {
        return format!("No direct transcript matches found for \"{question}\".");
    }

    let mut excerpts = Vec::new();
    for &(_, idx) in scored.iter().take(3) {
        let start_i = idx.saturating_sub(1);
        let end_i = (idx + 1).min(cues.len() - 1);
        let ts = format_time_mmss(cues[idx].start_secs as f32);
        let snippet = cues[start_i..=end_i]
            .iter()
            .map(|c| c.text.trim())
            .collect::<Vec<_>>()
            .join(" ");
        excerpts.push(format!("• [{ts}] {snippet}"));
    }
    excerpts.join("\n")
}

/// Generate a transcript digest using a local Ollama server (`http://localhost:11434`) if reachable,
/// falling back cleanly to [`build_extractive_digest`].
pub async fn generate_smart_transcript_digest(
    http_client: &Client,
    ollama_base_url: Option<&str>,
    ollama_model: Option<&str>,
    video_title: &str,
    cues: &[TranscriptCue],
    question: Option<&str>,
) -> TranscriptDigest {
    let mut base = build_extractive_digest(cues, 6, question);
    let url_base = ollama_base_url
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("http://127.0.0.1:11434");
    let model = ollama_model
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("llama3.2");

    // Compact transcript context (~6,000 chars max for fast local inference)
    let mut transcript_excerpt = String::new();
    for cue in cues {
        let line = format!(
            "[{}] {}\n",
            format_time_mmss(cue.start_secs as f32),
            cue.text.trim()
        );
        if transcript_excerpt.len() + line.len() > 6_000 {
            break;
        }
        transcript_excerpt.push_str(&line);
    }

    let prompt = if let Some(q) = question.map(str::trim).filter(|q| !q.is_empty()) {
        format!(
            "Answer the question concisely with [MM:SS] citations using ONLY this transcript for '{video_title}'.\nQuestion: {q}\n\nTranscript:\n{transcript_excerpt}"
        )
    } else {
        format!(
            "Give 5 concise bullet takeaways with [MM:SS] timestamps from this transcript for '{video_title}':\n\n{transcript_excerpt}"
        )
    };

    let endpoint = format!("{}/api/generate", url_base.trim_end_matches('/'));
    let payload = serde_json::json!({
        "model": model,
        "prompt": prompt,
        "stream": false
    });

    if let Ok(resp) = http_client
        .post(&endpoint)
        .timeout(std::time::Duration::from_secs(12))
        .json(&payload)
        .send()
        .await
    {
        if resp.status().is_success() {
            if let Ok(val) = resp.json::<serde_json::Value>().await {
                if let Some(text) = val
                    .get("response")
                    .and_then(|r| r.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    base.provider_label = format!("Local Ollama ({model})");
                    base.answer = Some(text.to_string());
                }
            }
        }
    }

    base
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_extractive_digest_and_grounded_qa() {
        let cues = vec![
            TranscriptCue {
                start_secs: 5.0,
                end_secs: 10.0,
                text: "Welcome back everyone.".into(),
            },
            TranscriptCue {
                start_secs: 45.0,
                end_secs: 55.0,
                text:
                    "Tokio uses a work-stealing multi-threaded async scheduler for high throughput."
                        .into(),
            },
            TranscriptCue {
                start_secs: 120.0,
                end_secs: 130.0,
                text:
                    "Zero-cost futures compile into compact state machines without heap allocation."
                        .into(),
            },
        ];

        let digest = build_extractive_digest(&cues, 2, Some("How does Tokio schedule tasks?"));
        assert_eq!(digest.key_points.len(), 2);
        let ans = digest.answer.unwrap();
        assert!(ans.contains("00:45"));
        assert!(ans.contains("work-stealing"));
    }
}
