//! # MPV IPC Client (Named Pipes on Windows / Unix Domain Sockets on Unix)
//!
//! Provides bidirectional remote control over running MPV instances, allowing
//! play, pause, seek, volume control, and playback position tracking.

use crate::error::{Result, YoutubeError};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};

/// Maximum bytes read for a single MPV IPC JSON response line (64 KB).
const MAX_IPC_LINE_BYTES: u64 = 64 * 1024;

/// An IPC client for sending commands and querying properties from a running MPV player.
pub struct MpvIpcClient {
    pipe_path: String,
}

impl MpvIpcClient {
    /// Create a new IPC client targeting the specified named pipe or UNIX domain socket.
    pub fn new(pipe_path: impl Into<String>) -> Self {
        Self {
            pipe_path: pipe_path.into(),
        }
    }

    /// Generate a platform-appropriate default IPC socket/pipe path for an instance ID.
    pub fn generate_pipe_path(instance_id: &str) -> String {
        let safe_id = crate::utils::sanitize_identifier(instance_id);
        #[cfg(windows)]
        {
            format!(r"\\.\pipe\mpv-ipc-{safe_id}")
        }
        #[cfg(not(windows))]
        {
            format!("/tmp/mpv-ipc-{safe_id}.sock")
        }
    }

    /// Returns the target IPC pipe path.
    pub fn pipe_path(&self) -> &str {
        &self.pipe_path
    }

    /// Send a command array to MPV and parse the JSON response.
    pub fn send_command(&self, command: &[&str]) -> Result<Value> {
        let cmd_obj = json!({
            "command": command
        });
        let mut line = cmd_obj.to_string();
        line.push('\n');

        #[cfg(windows)]
        {
            use std::fs::OpenOptions;
            let mut file = OpenOptions::new()
                .read(true)
                .write(true)
                .open(&self.pipe_path)
                .map_err(|e| {
                    YoutubeError::Media(format!("Failed to connect to MPV IPC pipe: {e}"))
                })?;

            file.write_all(line.as_bytes())
                .map_err(|e| YoutubeError::Media(format!("Failed to write to MPV IPC: {e}")))?;

            let mut reader = BufReader::new(file);
            for _ in 0..32 {
                let mut resp_line = String::new();
                let n = (&mut reader)
                    .take(MAX_IPC_LINE_BYTES)
                    .read_line(&mut resp_line)
                    .map_err(|e| {
                        YoutubeError::Media(format!("Failed to read MPV IPC response: {e}"))
                    })?;
                if n == 0 {
                    return Err(YoutubeError::Media(
                        "MPV IPC pipe closed before response".to_string(),
                    ));
                }
                if let Ok(val) = serde_json::from_str::<Value>(&resp_line) {
                    // Skip unsolicited MPV event notifications (e.g. {"event":"property-change"})
                    if val.get("event").is_some() && val.get("error").is_none() {
                        continue;
                    }
                    return Ok(val);
                }
            }
            Err(YoutubeError::Media(
                "No command reply received from MPV IPC".to_string(),
            ))
        }

        #[cfg(not(windows))]
        {
            use std::os::unix::net::UnixStream;
            use std::time::Duration;
            let mut stream = UnixStream::connect(&self.pipe_path).map_err(|e| {
                YoutubeError::Media(format!("Failed to connect to MPV IPC socket: {e}"))
            })?;
            let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
            let _ = stream.set_write_timeout(Some(Duration::from_secs(3)));

            stream
                .write_all(line.as_bytes())
                .map_err(|e| YoutubeError::Media(format!("Failed to write to MPV IPC: {e}")))?;

            let mut reader = BufReader::new(stream);
            for _ in 0..32 {
                let mut resp_line = String::new();
                let n = (&mut reader)
                    .take(MAX_IPC_LINE_BYTES)
                    .read_line(&mut resp_line)
                    .map_err(|e| {
                        YoutubeError::Media(format!("Failed to read MPV IPC response: {e}"))
                    })?;
                if n == 0 {
                    return Err(YoutubeError::Media(
                        "MPV IPC socket closed before response".to_string(),
                    ));
                }
                if let Ok(val) = serde_json::from_str::<Value>(&resp_line) {
                    if val.get("event").is_some() && val.get("error").is_none() {
                        continue;
                    }
                    return Ok(val);
                }
            }
            Err(YoutubeError::Media(
                "No command reply received from MPV IPC".to_string(),
            ))
        }
    }

    /// Toggle playback pause state.
    pub fn toggle_pause(&self) -> Result<()> {
        let _ = self.send_command(&["cycle", "pause"])?;
        Ok(())
    }

    /// Set pause state directly.
    pub fn set_pause(&self, paused: bool) -> Result<()> {
        let val = if paused { "yes" } else { "no" };
        let _ = self.send_command(&["set_property", "pause", val])?;
        Ok(())
    }

    /// Seek relative seconds (e.g. +10.0 or -10.0).
    pub fn seek_relative(&self, seconds: f64) -> Result<()> {
        let sec_str = format!("{seconds}");
        let _ = self.send_command(&["seek", &sec_str, "relative"])?;
        Ok(())
    }

    /// Seek to an absolute timestamp in seconds.
    pub fn seek_absolute(&self, seconds: f64) -> Result<()> {
        let sec_str = format!("{seconds:.2}");
        let _ = self.send_command(&["seek", &sec_str, "absolute"])?;
        Ok(())
    }

    /// Get current playback position in seconds if playing.
    pub fn get_time_pos(&self) -> Result<Option<f64>> {
        let res = self.send_command(&["get_property", "time-pos"])?;
        Ok(res.get("data").and_then(|d| d.as_f64()))
    }

    /// Get total media duration in seconds if known.
    pub fn get_duration(&self) -> Result<Option<f64>> {
        let res = self.send_command(&["get_property", "duration"])?;
        Ok(res.get("data").and_then(|d| d.as_f64()))
    }

    /// Query whether MPV is currently paused.
    pub fn get_pause(&self) -> Result<Option<bool>> {
        let res = self.send_command(&["get_property", "pause"])?;
        Ok(res.get("data").and_then(|d| d.as_bool()))
    }

    /// Query whether MPV has reached end-of-file (`eof-reached`).
    pub fn get_eof_reached(&self) -> Result<Option<bool>> {
        let res = self.send_command(&["get_property", "eof-reached"])?;
        Ok(res.get("data").and_then(|d| d.as_bool()))
    }

    /// Set playback speed multiplier (e.g. 0.5, 1.0, 1.5, 2.0).
    pub fn set_speed(&self, speed: f64) -> Result<()> {
        let clamped = speed.clamp(0.25, 4.0);
        let speed_str = format!("{clamped:.2}");
        let _ = self.send_command(&["set_property", "speed", &speed_str])?;
        Ok(())
    }

    /// Load a new file or URL into the running MPV instance (`mode`: `"replace"` or `"append-play"`).
    pub fn loadfile(&self, target: &str, mode: &str) -> Result<()> {
        let _ = self.send_command(&["loadfile", target, mode])?;
        Ok(())
    }

    /// Set player volume (0.0 to 100.0).
    pub fn set_volume(&self, volume: f64) -> Result<()> {
        let vol_str = format!("{volume}");
        let _ = self.send_command(&["set_property", "volume", &vol_str])?;
        Ok(())
    }

    /// Quit MPV process cleanly.
    pub fn quit(&self) -> Result<()> {
        let _ = self.send_command(&["quit"])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_generate_pipe_path() {
        let path = MpvIpcClient::generate_pipe_path("test-123");
        assert!(path.contains("test-123"));
        #[cfg(windows)]
        assert!(path.starts_with(r"\\.\pipe\"));
        #[cfg(not(windows))]
        assert!(path.starts_with("/tmp/"));

        let traversal = MpvIpcClient::generate_pipe_path("../../evil/socket");
        assert!(!traversal.contains(".."));
        assert!(traversal.contains("evilsocket"));
    }
}
