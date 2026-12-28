//! # MPV IPC Client (Named Pipes on Windows / Unix Domain Sockets on Unix)
//!
//! Provides bidirectional remote control over running MPV instances, allowing
//! play, pause, seek, volume control, and playback position tracking.

use crate::error::{Result, YoutubeError};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};

/// Maximum bytes read for a single MPV IPC JSON response line (64 KB).
const MAX_IPC_LINE_BYTES: u64 = 64 * 1024;

/// Batched playback status snapshot queried over a single MPV IPC connection.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MpvPollSnapshot {
    pub time_pos: Option<f64>,
    pub duration: Option<f64>,
    pub paused: Option<bool>,
    pub eof_reached: Option<bool>,
    pub path: Option<String>,
}

/// Metadata for a media elementary track (`video`, `audio`, or `sub`) reported by MPV `track-list`.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MpvTrack {
    pub id: i64,
    pub track_type: String,
    pub title: Option<String>,
    pub lang: Option<String>,
    pub codec: Option<String>,
    pub selected: bool,
}

impl MpvTrack {
    /// Human-readable display label for UI track selectors.
    pub fn display_label(&self) -> String {
        let mut parts = Vec::new();
        parts.push(format!("#{}", self.id));
        if let Some(ref lang) = self.lang {
            if !lang.is_empty() {
                parts.push(format!("[{lang}]"));
            }
        }
        if let Some(ref title) = self.title {
            if !title.is_empty() {
                parts.push(title.clone());
            }
        }
        if let Some(ref codec) = self.codec {
            if !codec.is_empty() {
                parts.push(format!("({codec})"));
            }
        }
        parts.join(" ")
    }
}

/// Build an MPV `--af` / `af` lavfi filter chain string for real-time audio DSP.
pub fn build_mpv_audio_filter_chain(loudnorm: bool, silence_trim: bool) -> String {
    let mut filters = Vec::new();
    if loudnorm {
        filters.push("lavfi=[dynaudnorm=f=150:g=15]");
    }
    if silence_trim {
        filters
            .push("lavfi=[silenceremove=stop_periods=-1:stop_duration=0.35:stop_threshold=-38dB]");
    }
    filters.join(",")
}

/// Parse MPV's `track-list` JSON property data array into [`MpvTrack`] items.
pub fn parse_mpv_track_list(data: &Value) -> Vec<MpvTrack> {
    let Some(arr) = data.as_array() else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let id = item.get("id")?.as_i64()?;
            let track_type = item.get("type")?.as_str()?.to_string();
            let title = item
                .get("title")
                .and_then(|v| v.as_str())
                .map(ToString::to_string);
            let lang = item
                .get("lang")
                .and_then(|v| v.as_str())
                .map(ToString::to_string);
            let codec = item
                .get("codec")
                .and_then(|v| v.as_str())
                .map(ToString::to_string);
            let selected = item
                .get("selected")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            Some(MpvTrack {
                id,
                track_type,
                title,
                lang,
                codec,
                selected,
            })
        })
        .collect()
}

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
        let mut replies = self.send_commands_internal(&[command], false)?;
        replies
            .pop()
            .ok_or_else(|| YoutubeError::Media("No command reply received from MPV IPC".into()))
    }

    /// Send multiple commands over a single IPC pipe/socket connection and return their replies in order.
    fn send_commands_internal(
        &self,
        commands: &[&[&str]],
        retry_transient_not_found: bool,
    ) -> Result<Vec<Value>> {
        if commands.is_empty() {
            return Ok(Vec::new());
        }

        let mut payload = String::new();
        for (idx, cmd) in commands.iter().enumerate() {
            let cmd_obj = json!({
                "command": cmd,
                "request_id": idx + 1,
            });
            payload.push_str(&cmd_obj.to_string());
            payload.push('\n');
        }

        let read_replies = |mut reader: Box<dyn BufRead>| -> Result<Vec<Value>> {
            let expected = commands.len();
            let mut results: Vec<Option<Value>> = vec![None; expected];
            let mut received = 0usize;
            let max_lines = 32 + expected * 16;

            for _ in 0..max_lines {
                let mut resp_line = String::new();
                let n = (&mut reader)
                    .take(MAX_IPC_LINE_BYTES)
                    .read_line(&mut resp_line)
                    .map_err(|e| {
                        YoutubeError::Media(format!("Failed to read MPV IPC response: {e}"))
                    })?;
                if n == 0 {
                    return Err(YoutubeError::Media(
                        "MPV IPC connection closed before response".to_string(),
                    ));
                }
                if let Ok(val) = serde_json::from_str::<Value>(&resp_line) {
                    // Skip unsolicited MPV event notifications (e.g. {"event":"property-change"})
                    if val.get("event").is_some() && val.get("error").is_none() {
                        continue;
                    }
                    let slot = val
                        .get("request_id")
                        .and_then(|id| id.as_u64())
                        .and_then(|id| (id as usize).checked_sub(1))
                        .filter(|&i| i < expected)
                        .or_else(|| results.iter().position(|r| r.is_none()));
                    if let Some(i) = slot {
                        if results[i].is_none() {
                            received += 1;
                        }
                        results[i] = Some(val);
                        if received >= expected {
                            return Ok(results
                                .into_iter()
                                .map(|opt| opt.unwrap_or(Value::Null))
                                .collect());
                        }
                    }
                }
            }
            Err(YoutubeError::Media(
                "No command reply received from MPV IPC".to_string(),
            ))
        };

        #[cfg(windows)]
        {
            use std::fs::OpenOptions;
            let mut file = {
                let mut attempt = 0;
                loop {
                    match OpenOptions::new()
                        .read(true)
                        .write(true)
                        .open(&self.pipe_path)
                    {
                        Ok(f) => break f,
                        Err(e)
                            if attempt < 6
                                && (e.raw_os_error() == Some(231)
                                    || (retry_transient_not_found
                                        && e.raw_os_error() == Some(2))) =>
                        {
                            // ERROR_PIPE_BUSY (231) or transient ERROR_FILE_NOT_FOUND (2) while MPV
                            // recreates its named pipe instance after the previous client disconnected.
                            attempt += 1;
                            std::thread::sleep(std::time::Duration::from_millis(20));
                        }
                        Err(e) => {
                            return Err(YoutubeError::Media(format!(
                                "Failed to connect to MPV IPC pipe: {e}"
                            )));
                        }
                    }
                }
            };

            file.write_all(payload.as_bytes())
                .map_err(|e| YoutubeError::Media(format!("Failed to write to MPV IPC: {e}")))?;

            read_replies(Box::new(BufReader::new(file)))
        }

        #[cfg(not(windows))]
        {
            let _ = retry_transient_not_found;
            use std::os::unix::net::UnixStream;
            use std::time::Duration;
            let mut stream = UnixStream::connect(&self.pipe_path).map_err(|e| {
                YoutubeError::Media(format!("Failed to connect to MPV IPC socket: {e}"))
            })?;
            let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
            let _ = stream.set_write_timeout(Some(Duration::from_secs(3)));

            stream
                .write_all(payload.as_bytes())
                .map_err(|e| YoutubeError::Media(format!("Failed to write to MPV IPC: {e}")))?;

            read_replies(Box::new(BufReader::new(stream)))
        }
    }

    /// Poll playback position, duration, pause state, EOF status, and loaded path in one IPC connection.
    pub fn poll_snapshot(&self) -> Result<MpvPollSnapshot> {
        let replies = self.send_commands_internal(
            &[
                &["get_property", "time-pos"],
                &["get_property", "duration"],
                &["get_property", "pause"],
                &["get_property", "eof-reached"],
                &["get_property", "path"],
            ],
            true,
        )?;
        Ok(MpvPollSnapshot {
            time_pos: replies
                .first()
                .and_then(|r| r.get("data"))
                .and_then(|d| d.as_f64()),
            duration: replies
                .get(1)
                .and_then(|r| r.get("data"))
                .and_then(|d| d.as_f64()),
            paused: replies
                .get(2)
                .and_then(|r| r.get("data"))
                .and_then(|d| d.as_bool()),
            eof_reached: replies
                .get(3)
                .and_then(|r| r.get("data"))
                .and_then(|d| d.as_bool()),
            path: replies
                .get(4)
                .and_then(|r| r.get("data"))
                .and_then(|d| d.as_str())
                .map(|s| s.to_string()),
        })
    }

    /// Replace the active file/URL in a running MPV window, updating its title, volume, speed,
    /// and unpausing in a single batched IPC connection so Windows named-pipe recreation cannot race.
    pub fn replace_media(
        &self,
        target: &str,
        title: Option<&str>,
        volume_pct: Option<f64>,
        speed: Option<f64>,
    ) -> Result<()> {
        let vol_str = volume_pct.map(|v| format!("{:.0}", v.clamp(0.0, 100.0)));
        let spd_str = speed.map(|s| format!("{:.2}", s.clamp(0.25, 4.0)));
        let mut cmds_owned: Vec<Vec<&str>> = Vec::with_capacity(5);
        if let Some(t) = title {
            cmds_owned.push(vec!["set_property", "force-media-title", t]);
        }
        cmds_owned.push(vec!["loadfile", target, "replace"]);
        cmds_owned.push(vec!["set_property", "pause", "no"]);
        if let Some(ref v) = vol_str {
            cmds_owned.push(vec!["set_property", "volume", v.as_str()]);
        }
        if let Some(ref sp) = spd_str {
            cmds_owned.push(vec!["set_property", "speed", sp.as_str()]);
        }
        let cmd_slices: Vec<&[&str]> = cmds_owned.iter().map(|v| v.as_slice()).collect();
        let replies = self.send_commands_internal(&cmd_slices, true)?;
        let loadfile_idx = usize::from(title.is_some());
        if let Some(err_str) = replies
            .get(loadfile_idx)
            .and_then(|r| r.get("error"))
            .and_then(|e| e.as_str())
        {
            if err_str != "success" {
                return Err(YoutubeError::Media(format!(
                    "MPV loadfile returned error: {err_str}"
                )));
            }
        }
        Ok(())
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
        let _ = self.send_commands_internal(&[&["seek", &sec_str, "relative"]], true)?;
        Ok(())
    }

    /// Seek to an absolute timestamp in seconds, retrying transient Windows named-pipe
    /// recreation and verifying that MPV accepted the seek (`"error": "success"`).
    pub fn seek_absolute(&self, seconds: f64) -> Result<()> {
        let sec_str = format!("{seconds:.2}");
        let replies = self.send_commands_internal(&[&["seek", &sec_str, "absolute"]], true)?;
        if let Some(err) = replies
            .first()
            .and_then(|r| r.get("error"))
            .and_then(|e| e.as_str())
        {
            if err != "success" {
                return Err(YoutubeError::Media(format!(
                    "MPV seek_absolute returned error: {err}"
                )));
            }
        }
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

    /// Query the currently loaded media path or URL (`path`) in MPV.
    pub fn get_path(&self) -> Result<Option<String>> {
        let res = self.send_command(&["get_property", "path"])?;
        Ok(res
            .get("data")
            .and_then(|d| d.as_str())
            .map(|s| s.to_string()))
    }

    /// Override MPV's displayed window/media title (`force-media-title`).
    pub fn set_media_title(&self, title: &str) -> Result<()> {
        let _ = self.send_command(&["set_property", "force-media-title", title])?;
        Ok(())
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

    /// Apply or clear real-time audio DSP filters (dynamic loudness normalization & silence trimming).
    pub fn set_audio_dsp(&self, loudnorm: bool, silence_trim: bool) -> Result<()> {
        let chain = build_mpv_audio_filter_chain(loudnorm, silence_trim);
        let _ = self.send_command(&["set_property", "af", &chain])?;
        Ok(())
    }

    /// Query available video, audio, and subtitle tracks loaded in MPV.
    pub fn list_tracks(&self) -> Result<Vec<MpvTrack>> {
        let res = self.send_command(&["get_property", "track-list"])?;
        Ok(res
            .get("data")
            .map(parse_mpv_track_list)
            .unwrap_or_default())
    }

    /// Switch active audio track (`aid`) by MPV track ID.
    pub fn set_audio_track(&self, track_id: i64) -> Result<()> {
        let id_str = track_id.to_string();
        let _ = self.send_command(&["set_property", "aid", &id_str])?;
        Ok(())
    }

    /// Switch active subtitle track (`sid`), or pass `None` to disable subtitles (`no`).
    pub fn set_subtitle_track(&self, track_id: Option<i64>) -> Result<()> {
        match track_id {
            Some(id) => {
                let id_str = id.to_string();
                let _ = self.send_command(&["set_property", "sid", &id_str])?;
            }
            None => {
                let _ = self.send_command(&["set_property", "sid", "no"])?;
            }
        }
        Ok(())
    }

    /// Configure or clear hardware/native A–B loop points inside MPV (`ab-loop-a` / `ab-loop-b`).
    pub fn set_ab_loop(&self, point_a: Option<f64>, point_b: Option<f64>) -> Result<()> {
        let a_str = point_a
            .map(|v| format!("{v:.2}"))
            .unwrap_or_else(|| "no".to_string());
        let b_str = point_b
            .map(|v| format!("{v:.2}"))
            .unwrap_or_else(|| "no".to_string());
        let _ = self.send_commands_internal(
            &[
                &["set_property", "ab-loop-a", &a_str],
                &["set_property", "ab-loop-b", &b_str],
            ],
            true,
        )?;
        Ok(())
    }

    /// Restore standard OS window borders and disable always-on-top pinning when undocking from Theater Stage.
    pub fn undock_to_normal_window(&self) -> Result<()> {
        let _ = self.send_commands_internal(
            &[
                &["set_property", "ontop", "no"],
                &["set_property", "border", "yes"],
                &["set_property", "keepaspect-window", "yes"],
            ],
            true,
        )?;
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

    #[test]
    fn test_audio_dsp_filter_chain_and_track_list_parser() {
        assert_eq!(build_mpv_audio_filter_chain(false, false), "");
        assert!(build_mpv_audio_filter_chain(true, false).contains("dynaudnorm"));
        assert!(build_mpv_audio_filter_chain(true, true).contains("silenceremove"));

        let sample = serde_json::json!([
            {"id": 1, "type": "video", "codec": "av1", "selected": true},
            {"id": 2, "type": "audio", "lang": "en", "title": "Original", "codec": "opus", "selected": true},
            {"id": 3, "type": "sub", "lang": "en", "title": "English CC", "selected": false}
        ]);
        let tracks = parse_mpv_track_list(&sample);
        assert_eq!(tracks.len(), 3);
        assert_eq!(tracks[1].lang.as_deref(), Some("en"));
        assert!(tracks[1].display_label().contains("[en]"));
    }
}
