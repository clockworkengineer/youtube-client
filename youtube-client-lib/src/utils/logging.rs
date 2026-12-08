//! Buffered file-handle-cached client logging utilities.

use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use super::formatting::{now_unix_secs, unix_days_to_ymd};

fn format_current_timestamp() -> String {
    let total_secs = now_unix_secs();
    let sec = (total_secs % 60) as u32;
    let total_mins = total_secs / 60;
    let min = (total_mins % 60) as u32;
    let total_hours = total_mins / 60;
    let hour = (total_hours % 24) as u32;
    let (y, m, d) = unix_days_to_ymd((total_hours / 24) as i64);
    format!("{y:04}-{m:02}-{d:02} {hour:02}:{min:02}:{sec:02}")
}

static LOG_WRITERS: Mutex<Option<HashMap<PathBuf, BufWriter<File>>>> = Mutex::new(None);

/// Append a line with a timestamp and prefix to a log file, caching open file handles.
pub fn append_to_log(path: &Path, prefix: &str, message: &str) {
    append_lines_to_log(path, prefix, &[message]);
}

/// Append multiple lines to a log file in a single buffered operation.
pub fn append_lines_to_log(path: &Path, prefix: &str, lines: &[&str]) {
    if lines.is_empty() {
        return;
    }

    let now = format_current_timestamp();
    let mut payload = Vec::new();
    for line in lines {
        payload.extend_from_slice(format!("[{now}] [{prefix}] {line}\n").as_bytes());
    }

    let mut lock = LOG_WRITERS.lock().unwrap_or_else(|p| p.into_inner());
    let map = lock.get_or_insert_with(HashMap::new);
    if let std::collections::hash_map::Entry::Vacant(v) = map.entry(path.to_path_buf()) {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() && !parent.exists() {
                let _ = std::fs::create_dir_all(parent);
            }
        }
        if let Ok(file) = OpenOptions::new().create(true).append(true).open(path) {
            v.insert(BufWriter::new(file));
        }
    }

    if let Some(writer) = map.get_mut(path) {
        if writer
            .write_all(&payload)
            .and_then(|_| writer.flush())
            .is_err()
        {
            map.remove(path);
        }
    }
}
