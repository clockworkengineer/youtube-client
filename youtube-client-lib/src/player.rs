//! # Extensible Media Player Abstraction & Registry (Open/Closed Principle)
//!
//! Provides the [`MediaPlayer`] trait and [`PlayerRegistry`], decoupling external media
//! player dispatching from hardcoded player strings and allowing new players to be added
//! without modifying existing code.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;

use crate::utils::append_to_log;

/// Options and environment flags passed to external media player launches.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlayOptions {
    /// Playback start offset in seconds.
    pub start_secs: Option<f32>,
    /// Path to a cookies file (e.g. Netscape cookies format).
    pub cookies_file: Option<PathBuf>,
    /// Browser name to extract cookies from (e.g. "chrome", "firefox").
    pub cookies_from_browser: Option<String>,
    /// Destination log file for capturing child process stdout/stderr.
    pub log_file: Option<PathBuf>,
    /// Optional window or media title.
    pub title: Option<String>,
    /// Optional MPV IPC server named pipe or UNIX domain socket path.
    pub ipc_pipe: Option<String>,
    /// Launch MPV in always-on-top Picture-in-Picture mini-player mode.
    pub pip_mode: bool,
    /// Exit external player automatically when playback reaches EOF (e.g. VLC `--play-and-exit`).
    pub play_and_exit: bool,
    /// Optional initial player volume (0.0 to 1.0, mapped to 0..100%).
    pub volume: Option<f32>,
    /// Optional initial playback speed multiplier (e.g. 1.0, 1.5).
    pub speed: Option<f32>,
    /// Run MPV in headless audio-only streaming mode (`--no-video --vid=no`).
    pub audio_only: bool,
    /// Enable dynamic loudness normalization filter (`dynaudnorm`).
    pub loudnorm: bool,
    /// Enable silence-trimming DSP filter (`silenceremove`).
    pub silence_trim: bool,
    /// Optional maximum vertical video resolution cap (e.g. `1080`, `720`, `2160`).
    pub max_resolution_height: Option<u32>,
    /// Optional native window handle (`--wid`) for child-window video embedding.
    pub embed_wid: Option<i64>,
    /// Optional MPV `--geometry=WxH+X+Y` placement for docked theater viewport alignment.
    pub window_geometry: Option<String>,
    /// Launch borderless always-on-top window (for docked theater stage overlay).
    pub borderless_ontop: bool,
    /// Optional pre-resolved direct audio stream URL passed via MPV `--audio-file=<url>`.
    pub audio_file: Option<String>,
    /// Skip MPV's `ytdl_hook` (`--ytdl=no`) when passing a pre-resolved direct stream URL.
    pub disable_ytdl: bool,
}

impl PlayOptions {
    /// Create default play options.
    pub fn new() -> Self {
        Self::default()
    }

    /// Set playback start offset in seconds.
    pub fn with_start_secs(mut self, start_secs: Option<f32>) -> Self {
        self.start_secs = start_secs;
        self
    }

    /// Set cookies file path.
    pub fn with_cookies_file(mut self, cookies_file: Option<PathBuf>) -> Self {
        self.cookies_file = cookies_file;
        self
    }

    /// Set browser name for cookie extraction.
    pub fn with_cookies_from_browser(mut self, browser: Option<String>) -> Self {
        self.cookies_from_browser = browser;
        self
    }

    /// Set log file path.
    pub fn with_log_file(mut self, log_file: Option<PathBuf>) -> Self {
        self.log_file = log_file;
        self
    }

    /// Set window or media title.
    pub fn with_title(mut self, title: Option<String>) -> Self {
        self.title = title;
        self
    }

    /// Set MPV IPC server socket / pipe path.
    pub fn with_ipc_pipe(mut self, ipc_pipe: impl Into<String>) -> Self {
        self.ipc_pipe = Some(ipc_pipe.into());
        self
    }

    /// Enable Picture-in-Picture (always-on-top mini-player) mode in MPV.
    pub fn with_pip_mode(mut self, pip_mode: bool) -> Self {
        self.pip_mode = pip_mode;
        self
    }

    /// Instruct the external player to exit automatically when playback finishes (e.g. VLC `--play-and-exit`).
    pub fn with_play_and_exit(mut self, play_and_exit: bool) -> Self {
        self.play_and_exit = play_and_exit;
        self
    }

    /// Set initial player volume (0.0 to 1.0).
    pub fn with_volume(mut self, volume: Option<f32>) -> Self {
        self.volume = volume;
        self
    }

    /// Set initial playback speed multiplier (0.25 to 3.0).
    pub fn with_speed(mut self, speed: Option<f32>) -> Self {
        self.speed = speed;
        self
    }

    /// Run MPV in headless audio-only streaming mode (`--no-video`).
    pub fn with_audio_only(mut self, audio_only: bool) -> Self {
        self.audio_only = audio_only;
        self
    }

    /// Configure initial audio DSP filters (dynamic loudness normalization & silence trimming).
    pub fn with_audio_dsp(mut self, loudnorm: bool, silence_trim: bool) -> Self {
        self.loudnorm = loudnorm;
        self.silence_trim = silence_trim;
        self
    }

    /// Constrain streamed video height (e.g. `Some(1080)`).
    pub fn with_max_resolution_height(mut self, max_height: Option<u32>) -> Self {
        self.max_resolution_height = max_height;
        self
    }

    /// Embed MPV inside a native window handle (`--wid`).
    pub fn with_embed_wid(mut self, wid: Option<i64>) -> Self {
        self.embed_wid = wid;
        self
    }

    /// Set MPV window geometry (`WxH+X+Y`) and optional borderless on-top mode.
    pub fn with_window_geometry(
        mut self,
        geometry: Option<String>,
        borderless_ontop: bool,
    ) -> Self {
        self.window_geometry = geometry;
        self.borderless_ontop = borderless_ontop;
        self
    }

    /// Attach a pre-resolved direct audio stream URL (`--audio-file=...`).
    pub fn with_direct_audio_file(mut self, audio_file: Option<String>) -> Self {
        self.audio_file = audio_file;
        self
    }

    /// Disable MPV's `ytdl_hook` (`--ytdl=no`) when passing pre-resolved direct stream URLs.
    pub fn with_disable_ytdl(mut self, disable_ytdl: bool) -> Self {
        self.disable_ytdl = disable_ytdl;
        self
    }
}

/// Pre-resolved direct stream URLs returned by `yt-dlp -g` for instant (`--ytdl=no`) MPV startup.
#[derive(Clone, Debug)]
pub struct ResolvedStreamUrls {
    pub video_url: String,
    pub audio_url: Option<String>,
    pub resolved_at: std::time::Instant,
}

impl ResolvedStreamUrls {
    /// YouTube direct stream URLs remain valid for ~6 hours; treat cache entries as fresh for 90 minutes.
    pub fn is_fresh(&self) -> bool {
        self.resolved_at.elapsed() < std::time::Duration::from_secs(90 * 60)
    }
}

/// Resolve direct `(video_url, audio_url)` via `yt-dlp --no-playlist -g` in the background so
/// subsequent MPV launches bypass `ytdl_hook` and start in ~2-3s instead of ~15s.
pub async fn resolve_direct_stream_urls(
    video_id: &str,
    max_height: u32,
    cookies_file: Option<&Path>,
    cookies_from_browser: Option<&str>,
) -> Result<ResolvedStreamUrls, String> {
    if !crate::utils::is_valid_video_id(video_id) {
        return Err(format!("Invalid video ID: {video_id}"));
    }
    let ytdlp_bin = crate::tool_manager::resolve_managed_or_system_tool("yt-dlp");
    let fmt = format!(
        "bestvideo[height<=?{max_height}][vcodec^=avc1]+bestaudio/bestvideo[height<=?{max_height}]+bestaudio/best[height<=?{max_height}]/best"
    );
    let url = format!("https://www.youtube.com/watch?v={video_id}");
    let mut cmd = crate::utils::hidden_tokio_command(&ytdlp_bin);
    cmd.arg("--no-playlist")
        .arg("--no-warnings")
        .arg("--force-ipv4")
        .arg("-f")
        .arg(&fmt)
        .arg("-S")
        .arg("proto:m3u8")
        .arg("-g");
    crate::utils::append_tokio_ytdlp_cookie_args(&mut cmd, cookies_file, cookies_from_browser);
    cmd.arg("--").arg(&url);

    let out = cmd
        .output()
        .await
        .map_err(|e| format!("Failed to run yt-dlp prefetch: {e}"))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(format!("yt-dlp prefetch failed: {stderr}"));
    }
    let lines: Vec<String> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(|l| l.trim().to_string())
        .filter(|l| l.starts_with("http://") || l.starts_with("https://"))
        .collect();
    let Some(video_url) = lines.first().cloned() else {
        return Err("yt-dlp prefetch returned no playable URLs".to_string());
    };
    let audio_url = lines.get(1).cloned();
    Ok(ResolvedStreamUrls {
        video_url,
        audio_url,
        resolved_at: std::time::Instant::now(),
    })
}

/// Configure child process logging and window suppression flags.
pub fn configure_process_logging(cmd: &mut Command, log_file: Option<&Path>) -> PathBuf {
    crate::utils::apply_hidden_window(cmd);

    let log_file_path = log_file
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| crate::config::resolve_log_file_path(None));

    if let Some(parent) = log_file_path.parent() {
        if !parent.as_os_str().is_empty() && !parent.exists() {
            let _ = std::fs::create_dir_all(parent);
        }
    }

    if let Ok(file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_file_path)
    {
        if let Ok(file_err) = file.try_clone() {
            cmd.stdout(Stdio::from(file));
            cmd.stderr(Stdio::from(file_err));
        } else {
            cmd.stdout(Stdio::from(file));
            cmd.stderr(Stdio::null());
        }
    } else {
        cmd.stdout(Stdio::null());
        cmd.stderr(Stdio::null());
    }

    log_file_path
}

/// Helper to search for an executable in the system PATH or candidate paths.
pub fn find_executable(name: &str) -> Option<PathBuf> {
    let p = Path::new(name);
    if p.is_file() {
        return Some(p.to_path_buf());
    }

    // Check self-managed `<app_data_dir>/bin` directory first
    let managed = crate::tool_manager::managed_bin_dir()
        .join(crate::tool_manager::platform_binary_filename(name));
    if managed.is_file() {
        return Some(managed);
    }

    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
            #[cfg(target_os = "windows")]
            {
                let candidate_exe = dir.join(format!("{name}.exe"));
                if candidate_exe.is_file() {
                    return Some(candidate_exe);
                }
            }
        }
    }
    None
}

/// Feature capability flags advertised by a [`MediaPlayer`] (Liskov Substitution Principle).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PlayerCapabilities {
    pub supports_edl: bool,
    pub supports_ipc: bool,
    pub supports_cookies: bool,
    pub supports_start_time: bool,
    pub supports_title: bool,
}

/// Extensible strategy for translating [`PlayOptions`] into CLI arguments for a custom player (OCP).
pub trait PlayerArgStrategy: Send + Sync {
    fn matches(&self, executable_lower: &str) -> bool;
    fn apply_args(&self, cmd: &mut Command, target: &OsStr, opts: &PlayOptions);
    fn capabilities(&self) -> PlayerCapabilities;
}

/// Argument strategy for MPV-compatible executables.
#[derive(Clone, Copy, Debug, Default)]
pub struct MpvArgStrategy;

impl PlayerArgStrategy for MpvArgStrategy {
    fn matches(&self, executable_lower: &str) -> bool {
        executable_lower.contains("mpv")
    }

    fn apply_args(&self, cmd: &mut Command, target: &OsStr, opts: &PlayOptions) {
        apply_mpv_args(cmd, target, opts);
    }

    fn capabilities(&self) -> PlayerCapabilities {
        PlayerCapabilities {
            supports_edl: true,
            supports_ipc: true,
            supports_cookies: true,
            supports_start_time: true,
            supports_title: true,
        }
    }
}

/// Argument strategy for VLC-compatible executables.
#[derive(Clone, Copy, Debug, Default)]
pub struct VlcArgStrategy;

impl PlayerArgStrategy for VlcArgStrategy {
    fn matches(&self, executable_lower: &str) -> bool {
        executable_lower.contains("vlc")
    }

    fn apply_args(&self, cmd: &mut Command, _target: &OsStr, opts: &PlayOptions) {
        apply_vlc_args(cmd, opts);
    }

    fn capabilities(&self) -> PlayerCapabilities {
        PlayerCapabilities {
            supports_edl: false,
            supports_ipc: false,
            supports_cookies: false,
            supports_start_time: true,
            supports_title: true,
        }
    }
}

/// Trait defining an external media player integration (Open/Closed Principle).
pub trait MediaPlayer: Send + Sync {
    /// Unique machine identifier for the player (e.g. `"mpv"`, `"vlc"`).
    fn id(&self) -> &str;

    /// Human-friendly display name for user interfaces.
    fn display_name(&self) -> &str;

    /// Returns `true` if the player binary is detected and runnable on the current machine.
    fn is_available(&self) -> bool;

    /// Advertise which [`PlayOptions`] features this player honors.
    fn capabilities(&self) -> PlayerCapabilities {
        PlayerCapabilities::default()
    }

    /// Launch playback for a media target (URL or file path) using the given options.
    fn launch(&self, target: &OsStr, opts: &PlayOptions) -> Result<Child, String>;
}

/// Apply standard MPV streaming, resume, title, IPC, and cookie flags to `cmd`.
fn apply_mpv_args(cmd: &mut Command, target: &OsStr, opts: &PlayOptions) {
    cmd.arg("--input-terminal=no");
    cmd.arg("--msg-level=all=warn");
    if opts.audio_only {
        cmd.arg("--no-video");
        cmd.arg("--vid=no");
        cmd.arg("--force-window=no");
    } else if let Some(wid) = opts.embed_wid {
        cmd.arg(format!("--wid={wid}"));
        cmd.arg("--force-window=immediate");
        cmd.arg("--keepaspect=yes");
        cmd.arg("--osc=yes");
        cmd.arg("--input-vo-keyboard=yes");
    } else {
        cmd.arg("--force-window=immediate");
    }
    if opts.ipc_pipe.is_some() || opts.start_secs.is_some() {
        cmd.arg("--no-resume-playback");
    } else {
        cmd.arg("--save-position-on-quit");
    }

    if let Some(start) = opts.start_secs {
        if start > 1.0 {
            cmd.arg(format!("--start={start:.1}"));
        }
    }

    if let Some(ref title) = opts.title {
        cmd.arg(format!("--force-media-title={title}"));
    }

    if let Some(vol) = opts.volume {
        let vol_pct = (vol * 100.0).clamp(0.0, 100.0);
        cmd.arg(format!("--volume={vol_pct:.0}"));
    }

    if let Some(spd) = opts.speed {
        let clamped = spd.clamp(0.25, 3.0);
        if (clamped - 1.0).abs() > 0.01 {
            cmd.arg(format!("--speed={clamped:.2}"));
        }
    }

    if let Some(ref pipe) = opts.ipc_pipe {
        cmd.arg(format!("--input-ipc-server={pipe}"));
        if !opts.play_and_exit {
            cmd.arg("--keep-open=yes");
        }
    }

    if !opts.audio_only && opts.embed_wid.is_none() {
        if opts.pip_mode {
            cmd.arg("--ontop");
            cmd.arg("--no-border");
            cmd.arg("--autofit=32%");
            cmd.arg("--geometry=100%:100%");
        } else {
            if opts.borderless_ontop {
                cmd.arg("--ontop");
                cmd.arg("--no-border");
                cmd.arg("--keepaspect-window=no");
            }
            if let Some(ref geom) = opts.window_geometry {
                cmd.arg(format!("--geometry={geom}"));
            }
        }
    }

    if opts.loudnorm || opts.silence_trim {
        let af = crate::mpv_ipc::build_mpv_audio_filter_chain(opts.loudnorm, opts.silence_trim);
        if !af.is_empty() {
            cmd.arg(format!("--af={af}"));
        }
    }

    let target_str = target.to_string_lossy();
    let is_url = target_str.starts_with("http://")
        || target_str.starts_with("https://")
        || target_str.starts_with("edl://");

    if is_url {
        // Reduce initial cache pause wait for faster time-to-first-frame.
        // Note: Do NOT pass ffmpeg `reconnect=1` / `http_persistent=0` here — on YouTube HLS
        // (m3u8) playlists, `reconnect=1` triggers bogus EOF reconnect loops on every chunk and
        // `http_persistent=0` triggers Google CDN TLS handshake resets (-0x7280).
        cmd.arg("--cache-pause-wait=0.5");

        if opts.disable_ytdl {
            // Direct pre-resolved stream URL: bypass ytdl_hook completely for ~3s startup!
            cmd.arg("--ytdl=no");
            if let Some(ref af) = opts.audio_file {
                cmd.arg(format!("--audio-file={af}"));
            }
        } else {
            let ytdlp_bin = crate::tool_manager::resolve_managed_or_system_tool("yt-dlp");
            if ytdlp_bin.is_file() {
                cmd.arg(format!(
                    "--script-opts-append=ytdl_hook-ytdl_path={}",
                    ytdlp_bin.display()
                ));
            }

            if opts.audio_only {
                cmd.arg("--ytdl-format=bestaudio/best");
            } else {
                let max_h = opts.max_resolution_height.unwrap_or(1080);
                // Prefer H.264 (`avc1`) first so HLS (`proto:m3u8`) selects clean H.264 (`itag=270`/`232`)
                // instead of YouTube's VP9-in-HLS (`itag=616`/`614`), which triggers FFmpeg `vp9: Invalid frame marker`
                // / `Profile 4 is not yet supported` corruption and stalls on seek in MPV 0.36.
                cmd.arg(format!(
                    "--ytdl-format=bestvideo[height<=?{max_h}][vcodec^=avc1]+bestaudio/bestvideo[height<=?{max_h}]+bestaudio/best[height<=?{max_h}]/best"
                ));
            }
            // Prefer HLS (m3u8) streams when available so MPV's top-level HTTP User-Agent
            // matches YouTube's stream URLs instead of hitting HTTP 403 on TVHTML5/ANDROID_VR DASH URLs,
            // skip playlist expansion, and force IPv4 so MPV 0.36's mbedTLS avoids IPv6 -0x7280 resets.
            cmd.arg("--ytdl-raw-options-append=no-playlist=");
            cmd.arg("--ytdl-raw-options-append=format-sort=proto:m3u8");
            cmd.arg("--ytdl-raw-options-append=force-ipv4=");
            if let Some(ref cf) = opts.cookies_file {
                cmd.arg(format!(
                    "--ytdl-raw-options-append=cookies={}",
                    cf.display()
                ));
            }
            if let Some(ref cb) = opts.cookies_from_browser {
                cmd.arg(format!(
                    "--ytdl-raw-options-append=cookies-from-browser={cb}"
                ));
            }
        }
    }
}

/// Apply standard VLC start-offset, media-title, and play-and-exit flags to `cmd`.
fn apply_vlc_args(cmd: &mut Command, opts: &PlayOptions) {
    if opts.play_and_exit {
        cmd.arg("--play-and-exit");
    }

    if let Some(start) = opts.start_secs {
        if start > 1.0 {
            cmd.arg(format!("--start-time={start:.0}"));
        }
    }

    if let Some(ref title) = opts.title {
        cmd.arg(format!("--meta-title={title}"));
    }
}

/// MPV media player implementation.
#[derive(Clone, Debug, Default)]
pub struct MpvPlayer {
    executable: Option<PathBuf>,
}

impl MpvPlayer {
    pub fn new() -> Self {
        #[cfg(target_os = "windows")]
        let mut candidates = vec![
            PathBuf::from("mpv"),
            PathBuf::from("C:\\Program Files\\mpv\\mpv.exe"),
            PathBuf::from("C:\\Program Files (x86)\\mpv\\mpv.exe"),
        ];
        #[cfg(target_os = "windows")]
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            candidates.push(PathBuf::from(local).join("Programs\\mpv\\mpv.exe"));
        }

        #[cfg(target_os = "macos")]
        let candidates = [
            PathBuf::from("mpv"),
            PathBuf::from("/Applications/mpv.app/Contents/MacOS/mpv"),
            PathBuf::from("/opt/homebrew/bin/mpv"),
        ];

        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        let candidates = [PathBuf::from("mpv")];

        let mut found = None;
        for c in &candidates {
            if let Some(path) = find_executable(&c.to_string_lossy()) {
                found = Some(path);
                break;
            }
        }
        Self { executable: found }
    }

    /// Return the resolved executable path if MPV was found.
    pub fn executable_path(&self) -> Option<&Path> {
        self.executable.as_deref()
    }
}

impl MediaPlayer for MpvPlayer {
    fn id(&self) -> &str {
        "mpv"
    }

    fn display_name(&self) -> &str {
        "MPV"
    }

    fn is_available(&self) -> bool {
        self.executable.is_some()
    }

    fn capabilities(&self) -> PlayerCapabilities {
        MpvArgStrategy.capabilities()
    }

    fn launch(&self, target: &OsStr, opts: &PlayOptions) -> Result<Child, String> {
        let exe = self
            .executable
            .as_ref()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|| "mpv".to_string());

        let mut cmd = Command::new(&exe);
        apply_mpv_args(&mut cmd, target, opts);

        configure_process_logging(&mut cmd, opts.log_file.as_deref());
        cmd.arg("--").arg(target);

        cmd.spawn()
            .map_err(|e| format!("Failed to spawn MPV ({exe}): {e}"))
    }
}

/// VLC media player implementation.
#[derive(Clone, Debug, Default)]
pub struct VlcPlayer {
    executable: Option<PathBuf>,
}

impl VlcPlayer {
    pub fn new() -> Self {
        #[cfg(target_os = "windows")]
        let mut candidates = vec![
            PathBuf::from("vlc"),
            PathBuf::from("C:\\Program Files\\VideoLAN\\VLC\\vlc.exe"),
            PathBuf::from("C:\\Program Files (x86)\\VideoLAN\\VLC\\vlc.exe"),
        ];
        #[cfg(target_os = "windows")]
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            candidates.push(PathBuf::from(local).join("Programs\\VideoLAN\\VLC\\vlc.exe"));
        }

        #[cfg(target_os = "macos")]
        let candidates = [
            PathBuf::from("vlc"),
            PathBuf::from("/Applications/VLC.app/Contents/MacOS/VLC"),
        ];

        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        let candidates = [PathBuf::from("vlc")];

        let mut found = None;
        for c in &candidates {
            if let Some(path) = find_executable(&c.to_string_lossy()) {
                found = Some(path);
                break;
            }
        }

        Self { executable: found }
    }

    /// Return the resolved executable path if VLC was found.
    pub fn executable_path(&self) -> Option<&Path> {
        self.executable.as_deref()
    }
}

impl MediaPlayer for VlcPlayer {
    fn id(&self) -> &str {
        "vlc"
    }

    fn display_name(&self) -> &str {
        "VLC"
    }

    fn is_available(&self) -> bool {
        self.executable.is_some()
    }

    fn capabilities(&self) -> PlayerCapabilities {
        VlcArgStrategy.capabilities()
    }

    fn launch(&self, target: &OsStr, opts: &PlayOptions) -> Result<Child, String> {
        let exe = self
            .executable
            .as_ref()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|| "vlc".to_string());

        let mut cmd = Command::new(&exe);
        apply_vlc_args(&mut cmd, opts);

        configure_process_logging(&mut cmd, opts.log_file.as_deref());
        cmd.arg("--").arg(target);

        cmd.spawn()
            .map_err(|e| format!("Failed to spawn VLC ({exe}): {e}"))
    }
}

/// IINA media player for macOS.
#[derive(Clone, Debug, Default)]
pub struct IinaPlayer {
    executable: Option<PathBuf>,
}

impl IinaPlayer {
    pub fn new() -> Self {
        #[allow(unused_mut)]
        let mut found = find_executable("iina");
        #[cfg(target_os = "macos")]
        if found.is_none() {
            let app_path = Path::new("/Applications/IINA.app/Contents/MacOS/IINA");
            if app_path.is_file() {
                found = Some(app_path.to_path_buf());
            }
        }
        Self { executable: found }
    }
}

impl MediaPlayer for IinaPlayer {
    fn id(&self) -> &str {
        "iina"
    }

    fn display_name(&self) -> &str {
        "IINA"
    }

    fn is_available(&self) -> bool {
        self.executable.is_some()
    }

    fn capabilities(&self) -> PlayerCapabilities {
        PlayerCapabilities {
            supports_start_time: true,
            ..PlayerCapabilities::default()
        }
    }

    fn launch(&self, target: &OsStr, opts: &PlayOptions) -> Result<Child, String> {
        let exe = self
            .executable
            .as_ref()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|| "iina".to_string());

        let mut cmd = Command::new(&exe);

        if let Some(start) = opts.start_secs {
            if start > 1.0 {
                cmd.arg(format!("--mpv-start={start:.1}"));
            }
        }

        configure_process_logging(&mut cmd, opts.log_file.as_deref());
        cmd.arg("--").arg(target);

        cmd.spawn()
            .map_err(|e| format!("Failed to spawn IINA ({exe}): {e}"))
    }
}

/// Custom user-specified executable or script player with pluggable argument strategies (OCP).
#[derive(Clone)]
pub struct CustomExecutablePlayer {
    executable: String,
    strategies: Vec<Arc<dyn PlayerArgStrategy>>,
}

impl std::fmt::Debug for CustomExecutablePlayer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CustomExecutablePlayer")
            .field("executable", &self.executable)
            .field("strategies_count", &self.strategies.len())
            .finish()
    }
}

impl CustomExecutablePlayer {
    pub fn new(executable: impl Into<String>) -> Self {
        Self {
            executable: executable.into(),
            strategies: vec![Arc::new(MpvArgStrategy), Arc::new(VlcArgStrategy)],
        }
    }

    /// Register an additional [`PlayerArgStrategy`] without modifying `CustomExecutablePlayer`.
    pub fn with_strategy(mut self, strategy: Arc<dyn PlayerArgStrategy>) -> Self {
        self.strategies.push(strategy);
        self
    }

    fn matched_strategy(&self) -> Option<&Arc<dyn PlayerArgStrategy>> {
        let lower = self.executable.to_lowercase();
        self.strategies.iter().find(|s| s.matches(&lower))
    }
}

impl MediaPlayer for CustomExecutablePlayer {
    fn id(&self) -> &str {
        "custom"
    }

    fn display_name(&self) -> &str {
        "Custom Player"
    }

    fn is_available(&self) -> bool {
        !self.executable.is_empty()
            && (Path::new(&self.executable).is_file()
                || find_executable(&self.executable).is_some())
    }

    fn capabilities(&self) -> PlayerCapabilities {
        self.matched_strategy()
            .map(|s| s.capabilities())
            .unwrap_or_default()
    }

    fn launch(&self, target: &OsStr, opts: &PlayOptions) -> Result<Child, String> {
        let mut cmd = Command::new(&self.executable);

        if let Some(strategy) = self.matched_strategy() {
            strategy.apply_args(&mut cmd, target, opts);
        }

        configure_process_logging(&mut cmd, opts.log_file.as_deref());
        cmd.arg("--").arg(target);

        cmd.spawn()
            .map_err(|e| format!("Failed to spawn custom player ({}): {e}", self.executable))
    }
}

/// System default file/URL handler (fallback via standard desktop launcher).
#[derive(Clone, Debug, Default)]
pub struct SystemDefaultPlayer;

impl MediaPlayer for SystemDefaultPlayer {
    fn id(&self) -> &str {
        "system"
    }

    fn display_name(&self) -> &str {
        "System Default"
    }

    fn is_available(&self) -> bool {
        true
    }

    fn launch(&self, target: &OsStr, opts: &PlayOptions) -> Result<Child, String> {
        let target_str = target.to_string_lossy();
        let is_valid_url = (target_str.starts_with("http://")
            || target_str.starts_with("https://"))
            && !target_str
                .chars()
                .any(|c| c.is_control() || c == '"' || c == '\'');
        let is_existing_file = Path::new(target).exists();

        if !is_valid_url && !is_existing_file {
            return Err(format!(
                "Refusing to launch untrusted or non-existent target in system default handler: {target_str}"
            ));
        }

        #[cfg(target_os = "windows")]
        {
            let mut cmd = Command::new("rundll32.exe");
            cmd.arg("url.dll,FileProtocolHandler").arg(target);
            configure_process_logging(&mut cmd, opts.log_file.as_deref());
            cmd.spawn()
                .map_err(|e| format!("Failed to launch default Windows handler: {e}"))
        }

        #[cfg(target_os = "macos")]
        {
            let mut cmd = Command::new("open");
            cmd.arg("--").arg(target);
            configure_process_logging(&mut cmd, opts.log_file.as_deref());
            cmd.spawn()
                .map_err(|e| format!("Failed to launch macOS 'open': {e}"))
        }

        #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
        {
            let mut cmd = Command::new("xdg-open");
            cmd.arg("--").arg(target);
            configure_process_logging(&mut cmd, opts.log_file.as_deref());
            cmd.spawn()
                .map_err(|e| format!("Failed to launch 'xdg-open': {e}"))
        }
    }
}

/// Registry of available media players allowing dynamic player discovery, selection,
/// and prioritized fallback dispatching without code modification (Open/Closed Principle).
#[derive(Clone, Default)]
pub struct PlayerRegistry {
    players: Vec<Arc<dyn MediaPlayer>>,
}

impl PlayerRegistry {
    /// Create an empty registry.
    pub fn new() -> Self {
        Self {
            players: Vec::new(),
        }
    }

    /// Construct a registry populated with default system players in priority order.
    pub fn with_defaults() -> Self {
        let mut registry = Self::new();

        // 1. Check user-configured player from config.json
        if let Some(user_player) = crate::utils::get_configured_player_path() {
            registry.register(Arc::new(CustomExecutablePlayer::new(user_player)));
        }

        // 2. Add standard known players
        registry.register(Arc::new(MpvPlayer::new()));
        registry.register(Arc::new(VlcPlayer::new()));

        #[cfg(target_os = "macos")]
        registry.register(Arc::new(IinaPlayer::new()));

        // 3. Fallback to system default desktop handler
        registry.register(Arc::new(SystemDefaultPlayer));

        registry
    }

    /// Register a new media player implementation.
    pub fn register(&mut self, player: Arc<dyn MediaPlayer>) {
        self.players.push(player);
    }

    /// Retrieve a player by its unique ID.
    pub fn get_player(&self, id: &str) -> Option<Arc<dyn MediaPlayer>> {
        self.players.iter().find(|p| p.id() == id).cloned()
    }

    /// Returns all registered players.
    pub fn all_players(&self) -> &[Arc<dyn MediaPlayer>] {
        &self.players
    }

    /// Returns only the registered players that are installed and available on this machine.
    pub fn available_players(&self) -> Vec<Arc<dyn MediaPlayer>> {
        self.players
            .iter()
            .filter(|p| p.is_available())
            .cloned()
            .collect()
    }

    /// Returns the highest-priority available player.
    pub fn default_player(&self) -> Option<Arc<dyn MediaPlayer>> {
        self.players.iter().find(|p| p.is_available()).cloned()
    }

    /// Launch playback by iterating registered players in priority order until one succeeds.
    pub fn launch(&self, target: &OsStr, opts: &PlayOptions) -> Result<(), String> {
        self.launch_child(target, opts).map(|_| ())
    }

    /// Launch playback and return the spawned [`Child`] process handle for exit monitoring.
    pub fn launch_child(&self, target: &OsStr, opts: &PlayOptions) -> Result<Child, String> {
        let target_str = target.to_string_lossy();
        let log_file_path = opts
            .log_file
            .clone()
            .unwrap_or_else(|| crate::config::resolve_log_file_path(None));

        for player in &self.players {
            if !player.is_available() {
                continue;
            }

            match player.launch(target, opts) {
                Ok(child) => {
                    append_to_log(
                        &log_file_path,
                        "INFO",
                        &format!(
                            "Launched media player '{}' for target: {target_str}",
                            player.display_name()
                        ),
                    );
                    return Ok(child);
                }
                Err(err) => {
                    append_to_log(
                        &log_file_path,
                        "WARN",
                        &format!("Player '{}' failed to launch: {err}", player.display_name()),
                    );
                }
            }
        }

        append_to_log(
            &log_file_path,
            "ERROR",
            &format!("No media players succeeded for target: {target_str}"),
        );
        Err("No media players succeeded.".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct MockPlayer {
        id: &'static str,
        name: &'static str,
        available: bool,
    }

    impl MediaPlayer for MockPlayer {
        fn id(&self) -> &str {
            self.id
        }

        fn display_name(&self) -> &str {
            self.name
        }

        fn is_available(&self) -> bool {
            self.available
        }

        fn launch(&self, _target: &OsStr, _opts: &PlayOptions) -> Result<Child, String> {
            if self.available {
                // Return dummy child process on Windows or Unix
                #[cfg(target_os = "windows")]
                let child = Command::new("cmd").arg("/C").arg("exit 0").spawn().unwrap();
                #[cfg(not(target_os = "windows"))]
                let child = Command::new("true").spawn().unwrap();
                Ok(child)
            } else {
                Err("Player not installed".to_string())
            }
        }
    }

    #[test]
    fn test_player_registry_discovery() {
        let mut registry = PlayerRegistry::new();
        registry.register(Arc::new(MockPlayer {
            id: "fake_inactive",
            name: "Inactive Player",
            available: false,
        }));
        registry.register(Arc::new(MockPlayer {
            id: "fake_active",
            name: "Active Player",
            available: true,
        }));

        assert_eq!(registry.all_players().len(), 2);
        let avail = registry.available_players();
        assert_eq!(avail.len(), 1);
        assert_eq!(avail[0].id(), "fake_active");

        let default_player = registry.default_player().unwrap();
        assert_eq!(default_player.id(), "fake_active");

        let res = registry.launch(OsStr::new("https://example.com/test"), &PlayOptions::new());
        assert!(res.is_ok());
    }

    #[test]
    fn test_play_options_fluent_builder() {
        let opts = PlayOptions::new()
            .with_start_secs(Some(42.5))
            .with_title(Some("Test Video".to_string()))
            .with_cookies_from_browser(Some("firefox".to_string()));

        assert_eq!(opts.start_secs, Some(42.5));
        assert_eq!(opts.title, Some("Test Video".to_string()));
        assert_eq!(opts.cookies_from_browser, Some("firefox".to_string()));
    }

    #[test]
    fn test_apply_mpv_args_url_hls_and_ipc_flags() {
        let opts = PlayOptions::new()
            .with_ipc_pipe(r"\\.\pipe\mpv-ipc-test")
            .with_title(Some("Playlist Track 1".to_string()))
            .with_start_secs(Some(15.0))
            .with_cookies_from_browser(Some("firefox".to_string()));

        let mut cmd = Command::new("mpv");
        apply_mpv_args(
            &mut cmd,
            OsStr::new("https://www.youtube.com/watch?v=CsioM3GaAAY"),
            &opts,
        );

        let args: Vec<String> = cmd
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();

        assert!(args.contains(&"--input-terminal=no".to_string()));
        assert!(args.contains(&"--msg-level=all=warn".to_string()));
        assert!(!args.contains(&"--no-terminal".to_string()));
        assert!(args.contains(&"--no-resume-playback".to_string()));
        assert!(!args.contains(&"--save-position-on-quit".to_string()));
        assert!(args.contains(&"--keep-open=yes".to_string()));
        assert!(args.contains(&"--start=15.0".to_string()));
        assert!(args.contains(&"--force-media-title=Playlist Track 1".to_string()));
        assert!(args.contains(&"--ytdl-raw-options-append=format-sort=proto:m3u8".to_string()));
        assert!(args.contains(&"--ytdl-raw-options-append=force-ipv4=".to_string()));
        assert!(args.contains(&"--ytdl-format=bestvideo[height<=?1080][vcodec^=avc1]+bestaudio/bestvideo[height<=?1080]+bestaudio/best[height<=?1080]/best".to_string()));
        assert!(args.contains(&"--cache-pause-wait=0.5".to_string()));
        assert!(!args.contains(&"--demuxer-lavf-o-append=reconnect=1".to_string()));
        assert!(!args.contains(&"--demuxer-lavf-o-append=http_persistent=0".to_string()));
        assert!(
            args.contains(&"--ytdl-raw-options-append=cookies-from-browser=firefox".to_string())
        );

        // Local file without IPC keeps --save-position-on-quit and omits ytdl URL flags
        let mut local_cmd = Command::new("mpv");
        apply_mpv_args(&mut local_cmd, OsStr::new("video.mp4"), &PlayOptions::new());
        let local_args: Vec<String> = local_cmd
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert!(local_args.contains(&"--save-position-on-quit".to_string()));
        assert!(
            !local_args.contains(&"--ytdl-raw-options-append=format-sort=proto:m3u8".to_string())
        );

        // Pre-resolved direct stream URL bypasses ytdl_hook with --ytdl=no and --audio-file=...
        let direct_opts = PlayOptions::new()
            .with_disable_ytdl(true)
            .with_direct_audio_file(Some("https://rr1.googlevideo.com/audio.m3u8".to_string()));
        let mut direct_cmd = Command::new("mpv");
        apply_mpv_args(
            &mut direct_cmd,
            OsStr::new("https://rr1.googlevideo.com/video.m3u8"),
            &direct_opts,
        );
        let direct_args: Vec<String> = direct_cmd
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert!(direct_args.contains(&"--ytdl=no".to_string()));
        assert!(
            direct_args
                .contains(&"--audio-file=https://rr1.googlevideo.com/audio.m3u8".to_string())
        );
        assert!(
            !direct_args.contains(&"--ytdl-raw-options-append=format-sort=proto:m3u8".to_string())
        );
    }
}
