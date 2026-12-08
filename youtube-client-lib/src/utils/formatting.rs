//! Shared string, time, metric, file-size, date, and tabular formatting utilities.

use std::borrow::Cow;

/// Truncate a string to `max_chars`, adding an ellipsis if truncated.
pub fn truncate(s: &str, max_chars: usize) -> Cow<'_, str> {
    if s.chars().count() > max_chars {
        let mut truncated: String = s.chars().take(max_chars.saturating_sub(3)).collect();
        truncated.push_str("...");
        Cow::Owned(truncated)
    } else {
        Cow::Borrowed(s)
    }
}

/// Format tabular data into an aligned, column-padded String.
pub fn format_table<T>(
    headers: &[&str],
    widths: &[usize],
    items: &[T],
    row_formatter: impl Fn(&T, usize) -> Vec<String>,
) -> String {
    if items.is_empty() {
        return "No items found.".to_string();
    }

    let mut out = String::new();
    for (i, header) in headers.iter().enumerate() {
        let width = widths.get(i).copied().unwrap_or(12);
        out.push_str(&format!("{header:<width$} "));
    }
    out.push('\n');

    let col_count = headers.len().max(widths.len());
    let sum_widths: usize = (0..col_count)
        .map(|i| widths.get(i).copied().unwrap_or(12))
        .sum();
    let total_width = sum_widths.saturating_add(col_count.saturating_sub(1));
    out.push_str(&"-".repeat(total_width));
    out.push('\n');

    for (idx, item) in items.iter().enumerate() {
        let cols = row_formatter(item, idx);
        for (i, col) in cols.iter().enumerate() {
            let width = widths.get(i).copied().unwrap_or(12);
            out.push_str(&format!("{col:<width$} "));
        }
        out.push('\n');
    }
    out.trim_end_matches('\n').to_string()
}

/// Format and print tabular data to stdout.
pub fn print_table<T>(
    headers: &[&str],
    widths: &[usize],
    items: &[T],
    row_formatter: impl Fn(&T, usize) -> Vec<String>,
) {
    println!("{}", format_table(headers, widths, items, row_formatter));
}

/// Current Unix timestamp in seconds (UTC).
pub fn now_unix_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

/// Convert days since Unix epoch (1970-01-01) to Gregorian `(year, month, day)` using Howard Hinnant's algorithm.
pub fn unix_days_to_ymd(mut days: i64) -> (i64, u32, u32) {
    days += 719468;
    let era = if days >= 0 { days } else { days - 146096 } / 146097;
    let doe = (days - era * 146097) as u32;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    (y, m, d)
}

/// Format a Unix timestamp in seconds into an ISO 8601 / RFC 3339 UTC string (`YYYY-MM-DDTHH:MM:SSZ`).
pub fn format_unix_to_rfc3339(total_secs: u64) -> String {
    let sec = (total_secs % 60) as u32;
    let total_mins = total_secs / 60;
    let min = (total_mins % 60) as u32;
    let total_hours = total_mins / 60;
    let hour = (total_hours % 24) as u32;
    let (y, m, d) = unix_days_to_ymd((total_hours / 24) as i64);
    format!("{y:04}-{m:02}-{d:02}T{hour:02}:{min:02}:{sec:02}Z")
}

/// Format a playback duration in seconds as `MM:SS`.
pub fn format_time_mmss(secs: f32) -> String {
    let total = secs.max(0.0) as u32;
    format!("{:02}:{:02}", total / 60, total % 60)
}

/// Format a large numeric counter compactly (e.g. `1.2K`, `3.45M`, `1.20B`).
pub fn format_metric_compact(n: u64) -> String {
    if n >= 1_000_000_000 {
        format!("{:.2}B", n as f64 / 1_000_000_000.0)
    } else if n >= 1_000_000 {
        format!("{:.2}M", n as f64 / 1_000_000.0)
    } else if n >= 1_000 {
        format!("{:.1}K", n as f64 / 1_000.0)
    } else {
        n.to_string()
    }
}

/// Format a byte count into a human-readable size (`MB` / `GB`).
pub fn format_file_size(bytes: u64) -> String {
    let mb = (bytes as f64) / 1024.0 / 1024.0;
    if mb >= 1024.0 {
        format!("{:.2} GB", mb / 1024.0)
    } else {
        format!("{mb:.1} MB")
    }
}
