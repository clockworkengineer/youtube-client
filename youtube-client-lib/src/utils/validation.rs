//! Video/channel identifier validation, URL extraction, and cross-platform filename sanitization.

use std::path::Path;

/// Validate that a YouTube video ID contains only safe identifier characters (`[A-Za-z0-9_-]`)
/// and has a reasonable length (up to 64 characters) to prevent URL parameter injection
/// and path traversal.
pub fn is_valid_video_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && !id.starts_with('-')
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Validate that a YouTube channel ID or handle contains only safe characters (`[A-Za-z0-9_@-]`)
/// and has a reasonable length (between 1 and 128 characters).
pub fn is_valid_channel_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && !id.starts_with('-')
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '@')
}

/// Sanitize an arbitrary identifier string so it contains only `[A-Za-z0-9_-]`, preventing
/// path traversal (`../`) or separator injection in temporary filenames and IPC socket names.
pub fn sanitize_identifier(id: &str) -> String {
    let cleaned: String = id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(64)
        .collect();
    let trimmed = cleaned.trim_start_matches('-');
    if trimmed.is_empty() {
        "default_id".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Extract a YouTube video ID from a URL (`youtube.com/watch?v=...`, `youtu.be/...`,
/// `youtube.com/shorts/...`, `youtube.com/embed/...`, `youtube-client://...`) or raw 11-char ID.
pub fn extract_video_id_from_url(input: &str) -> Option<String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }

    if trimmed.len() == 11
        && !trimmed.contains('/')
        && !trimmed.contains('.')
        && is_valid_video_id(trimmed)
    {
        return Some(trimmed.to_string());
    }

    for marker in ["?v=", "&v="] {
        if let Some(pos) = trimmed.find(marker) {
            let after = &trimmed[pos + marker.len()..];
            let id = after.split(['&', '#', '/', '?']).next().unwrap_or("");
            if id.len() == 11 && is_valid_video_id(id) {
                return Some(id.to_string());
            }
        }
    }

    for marker in ["youtu.be/", "/shorts/", "/embed/", "/live/"] {
        if let Some(pos) = trimmed.find(marker) {
            let after = &trimmed[pos + marker.len()..];
            let id = after.split(['?', '&', '#', '/']).next().unwrap_or("");
            if id.len() == 11 && is_valid_video_id(id) {
                return Some(id.to_string());
            }
        }
    }

    None
}

/// Extract a YouTube video ID from a file path (expects a stem of length 11 or bracketed `[ID]`).
pub fn extract_video_id_from_path(path: &Path) -> Option<String> {
    let stem = path.file_stem()?.to_str()?;
    if stem.len() == 11 {
        return Some(stem.to_string());
    }
    let open_bracket = stem.rfind('[')?;
    let close_bracket = stem.rfind(']')?;
    if open_bracket < close_bracket && close_bracket == stem.len() - 1 {
        let id = &stem[open_bracket + 1..close_bracket];
        if id.len() == 11 {
            return Some(id.to_string());
        }
    }
    None
}

/// Windows reserved device names that cannot be used as filenames or stems.
const WINDOWS_RESERVED_NAMES: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Sanitize a filename for safe, cross-platform filesystem usage.
pub fn sanitize_filename(name: &str) -> String {
    let sanitized: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\0' => '_',
            _ => c,
        })
        .collect();

    let trimmed = sanitized.trim_end_matches([' ', '.']);
    let no_leading = trimmed.trim_start_matches(['-', ' ']);

    let effective_name = if no_leading.is_empty() {
        "unnamed"
    } else {
        no_leading
    };

    let stem = effective_name.split('.').next().unwrap_or(effective_name);
    let is_reserved = WINDOWS_RESERVED_NAMES
        .iter()
        .any(|&res| res.eq_ignore_ascii_case(stem));

    let mut result = if is_reserved {
        format!("{effective_name}_")
    } else {
        effective_name.to_string()
    };

    if result.chars().count() > 60 {
        result = result.chars().take(60).collect();
        result = result.trim_end_matches([' ', '.']).to_string();
    }

    if result.is_empty() {
        "unnamed".to_string()
    } else {
        result
    }
}
