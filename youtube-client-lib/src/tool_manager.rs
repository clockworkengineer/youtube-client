//! Self-Managed Portable Media Binary Updater & Stream Auth Assistant (SRP).
//!
//! Manages portable `yt-dlp` installations inside `<app_data_dir>/bin` so users never have
//! to manually edit system `PATH`, and provides a 1-click stream authentication diagnostic.

use std::path::PathBuf;

use crate::config::{resolve_app_data_path, resolve_cookies_file, resolve_cookies_from_browser};

/// Return the managed portable binaries directory (`<app_data_dir>/bin`).
pub fn managed_bin_dir() -> PathBuf {
    resolve_app_data_path("bin")
}

/// Platform-appropriate filename for a managed binary (e.g. `yt-dlp.exe` on Windows).
pub fn platform_binary_filename(base_name: &str) -> String {
    if cfg!(target_os = "windows") && !base_name.ends_with(".exe") {
        format!("{base_name}.exe")
    } else {
        base_name.to_string()
    }
}

/// Official GitHub release asset URL for standalone portable `yt-dlp` on the current OS/arch.
pub const fn ytdlp_official_download_url() -> &'static str {
    #[cfg(target_os = "windows")]
    {
        "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe"
    }
    #[cfg(target_os = "macos")]
    {
        "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp_macos"
    }
    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    {
        "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp_linux_aarch64"
    }
    #[cfg(all(
        not(target_os = "windows"),
        not(target_os = "macos"),
        not(all(target_os = "linux", target_arch = "aarch64"))
    ))]
    {
        "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp"
    }
}

/// Resolve a tool executable preferring the self-managed `<app_data_dir>/bin` directory,
/// falling back to system `PATH`.
pub fn resolve_managed_or_system_tool(base_name: &str) -> PathBuf {
    let managed = managed_bin_dir().join(platform_binary_filename(base_name));
    if managed.is_file() {
        return managed;
    }
    crate::player::find_executable(base_name).unwrap_or_else(|| PathBuf::from(base_name))
}

/// Download or update the standalone portable `yt-dlp` binary inside `managed_bin_dir()`.
pub async fn install_or_update_portable_ytdlp(
    http_client: &reqwest::Client,
) -> std::result::Result<(PathBuf, String), String> {
    let bin_dir = managed_bin_dir();
    std::fs::create_dir_all(&bin_dir).map_err(|e| {
        format!(
            "Failed to create managed bin directory {}: {e}",
            bin_dir.display()
        )
    })?;

    let dest = bin_dir.join(platform_binary_filename("yt-dlp"));
    let tmp = bin_dir.join(format!("{}.part", platform_binary_filename("yt-dlp")));

    let resp = http_client
        .get(ytdlp_official_download_url())
        .send()
        .await
        .map_err(|e| format!("Failed to download yt-dlp release: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!(
            "GitHub release download returned HTTP {}",
            resp.status()
        ));
    }

    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("Failed reading yt-dlp binary payload: {e}"))?;

    if bytes.len() < 100_000 {
        return Err("Downloaded yt-dlp payload was unexpectedly small; aborting update.".into());
    }

    std::fs::write(&tmp, &bytes)
        .map_err(|e| format!("Failed writing temporary yt-dlp binary: {e}"))?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755));
    }

    std::fs::rename(&tmp, &dest).map_err(|e| {
        format!(
            "Failed installing portable yt-dlp to {}: {e}",
            dest.display()
        )
    })?;

    // Query installed version
    let mut cmd = tokio::process::Command::new(&dest);
    cmd.arg("--version");
    #[cfg(windows)]
    cmd.creation_flags(0x08000000);

    let ver = cmd
        .output()
        .await
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_else(|| "installed".to_string());

    Ok((dest, ver))
}

/// Detect whether Firefox is installed on the host OS (recommended for seamless cookie extraction on Windows).
pub fn detect_firefox_available() -> bool {
    if crate::player::find_executable("firefox").is_some() {
        return true;
    }
    #[cfg(target_os = "windows")]
    {
        let candidates = [
            r"C:\Program Files\Mozilla Firefox\firefox.exe",
            r"C:\Program Files (x86)\Mozilla Firefox\firefox.exe",
        ];
        if candidates.iter().any(|p| std::path::Path::new(p).is_file()) {
            return true;
        }
    }
    false
}

/// Run a live `yt-dlp --simulate` stream authentication diagnostic using the active cookie configuration.
pub async fn test_youtube_stream_auth(
    sample_video_id: &str,
) -> std::result::Result<String, String> {
    let vid = if crate::utils::is_valid_video_id(sample_video_id) {
        sample_video_id
    } else {
        "jNQXAC9IVRw" // "Me at the zoo" public benchmark video
    };
    let ytdlp = resolve_managed_or_system_tool("yt-dlp");
    let mut cmd = tokio::process::Command::new(&ytdlp);
    cmd.arg("--simulate")
        .arg("--no-warnings")
        .arg("--no-playlist")
        .arg("--print")
        .arg("%(title)s [%(resolution)s]");

    if let Some(cf) = resolve_cookies_file(None) {
        cmd.arg("--cookies").arg(cf);
    } else if let Some(cb) = resolve_cookies_from_browser(None) {
        cmd.arg("--cookies-from-browser").arg(cb);
    }

    cmd.arg("--")
        .arg(format!("https://www.youtube.com/watch?v={vid}"));

    #[cfg(windows)]
    cmd.creation_flags(0x08000000);

    let out = cmd
        .output()
        .await
        .map_err(|e| format!("Could not run yt-dlp ({}): {e}", ytdlp.display()))?;

    if out.status.success() {
        let info = String::from_utf8_lossy(&out.stdout).trim().to_string();
        Ok(format!("Stream check OK — resolved {info}"))
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let lower = err.to_ascii_lowercase();
        if lower.contains("dpapi") || lower.contains("could not copy chrome cookie") {
            Err("Windows Chromium cookie database is DPAPI-locked. Use Firefox in 'Cookies from Browser' or export a cookies.txt file.".into())
        } else if lower.contains("not a bot") || lower.contains("sign in to confirm") {
            Err("YouTube requested bot verification. Configure Firefox cookies or a Netscape cookies.txt file in Settings.".into())
        } else {
            Err(err
                .lines()
                .last()
                .unwrap_or("yt-dlp stream check failed")
                .to_string())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_managed_tool_paths_and_urls() {
        let dir = managed_bin_dir();
        assert!(dir.ends_with("bin"));
        let url = ytdlp_official_download_url();
        assert!(url.starts_with("https://github.com/yt-dlp/yt-dlp/releases/"));
    }
}
