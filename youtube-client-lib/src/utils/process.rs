//! Cross-platform hidden subprocess builders and shared `yt-dlp` argument helpers (DRY).

use std::ffi::OsStr;
use std::path::Path;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Apply Windows `CREATE_NO_WINDOW` flag to prevent console window flashes on GUI builds.
pub fn apply_hidden_window(cmd: &mut std::process::Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    {
        let _ = cmd;
    }
}

/// Construct a `std::process::Command` with Windows `CREATE_NO_WINDOW` applied.
pub fn hidden_command(program: impl AsRef<OsStr>) -> std::process::Command {
    let mut cmd = std::process::Command::new(program);
    apply_hidden_window(&mut cmd);
    cmd
}

/// Construct a `tokio::process::Command` with Windows `CREATE_NO_WINDOW` applied.
pub fn hidden_tokio_command(program: impl AsRef<OsStr>) -> tokio::process::Command {
    let mut cmd = tokio::process::Command::new(program);
    #[cfg(windows)]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Append `--cookies` / `--cookies-from-browser` flags to a `std::process::Command`.
pub fn append_ytdlp_cookie_args(
    cmd: &mut std::process::Command,
    cookies_file: Option<&Path>,
    cookies_from_browser: Option<&str>,
) {
    if let Some(cf) = cookies_file {
        cmd.arg("--cookies").arg(cf);
    }
    if let Some(cb) = cookies_from_browser {
        if !cb.trim().is_empty() {
            cmd.arg("--cookies-from-browser").arg(cb);
        }
    }
}

/// Append `--cookies` / `--cookies-from-browser` flags to a `tokio::process::Command`.
pub fn append_tokio_ytdlp_cookie_args(
    cmd: &mut tokio::process::Command,
    cookies_file: Option<&Path>,
    cookies_from_browser: Option<&str>,
) {
    if let Some(cf) = cookies_file {
        cmd.arg("--cookies").arg(cf);
    }
    if let Some(cb) = cookies_from_browser {
        if !cb.trim().is_empty() {
            cmd.arg("--cookies-from-browser").arg(cb);
        }
    }
}
