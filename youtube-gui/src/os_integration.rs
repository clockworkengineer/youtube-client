//! Native Desktop OS Integration: File/Folder Pickers, Notifications & Mini-Player (SRP).
//!
//! Uses lightweight zero-C-dependency native OS dialogs (`System.Windows.Forms` on Windows,
//! `osascript` on macOS, `zenity`/`kdialog` on Linux) on background threads so the `egui`
//! event loop never blocks and zero extra native C toolchains are required.

use std::path::PathBuf;

/// Open a native OS folder selection dialog asynchronously.
pub async fn pick_folder_native(title: &str) -> Option<PathBuf> {
    let prompt = title.replace('\'', "");
    tokio::task::spawn_blocking(move || {
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            let script = format!(
                "Add-Type -AssemblyName System.Windows.Forms; \
                 $d = New-Object System.Windows.Forms.FolderBrowserDialog; \
                 $d.Description = '{prompt}'; \
                 $d.ShowNewFolderButton = $true; \
                 if ($d.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) {{ Write-Output $d.SelectedPath }}"
            );
            let out = std::process::Command::new("powershell")
                .args(["-NoProfile", "-STA", "-Command", &script])
                .creation_flags(0x08000000)
                .output()
                .ok()?;
            let path_str = String::from_utf8_lossy(&out.stdout).trim().to_string();
            (!path_str.is_empty()).then(|| PathBuf::from(path_str))
        }
        #[cfg(target_os = "macos")]
        {
            let script = format!(
                "POSIX path of (choose folder with prompt \"{}\")",
                prompt.replace('"', "")
            );
            let out = std::process::Command::new("osascript")
                .args(["-e", &script])
                .output()
                .ok()?;
            let path_str = String::from_utf8_lossy(&out.stdout).trim().to_string();
            (!path_str.is_empty()).then(|| PathBuf::from(path_str))
        }
        #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
        {
            let out = std::process::Command::new("zenity")
                .args(["--file-selection", "--directory", "--title", &prompt])
                .output()
                .or_else(|_| {
                    std::process::Command::new("kdialog")
                        .args(["--getexistingdirectory", "."])
                        .output()
                })
                .ok()?;
            let path_str = String::from_utf8_lossy(&out.stdout).trim().to_string();
            (!path_str.is_empty()).then(|| PathBuf::from(path_str))
        }
    })
    .await
    .ok()
    .flatten()
}

/// Open a native OS file selection dialog asynchronously (`filter` uses Windows dialog syntax, e.g. `"All Files (*.*)|*.*"`).
pub async fn pick_file_native(title: &str, win_filter: &str) -> Option<PathBuf> {
    let prompt = title.replace('\'', "");
    let filt = win_filter.replace('\'', "");
    tokio::task::spawn_blocking(move || {
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            let script = format!(
                "Add-Type -AssemblyName System.Windows.Forms; \
                 $f = New-Object System.Windows.Forms.OpenFileDialog; \
                 $f.Title = '{prompt}'; \
                 $f.Filter = '{filt}'; \
                 if ($f.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) {{ Write-Output $f.FileName }}"
            );
            let out = std::process::Command::new("powershell")
                .args(["-NoProfile", "-STA", "-Command", &script])
                .creation_flags(0x08000000)
                .output()
                .ok()?;
            let path_str = String::from_utf8_lossy(&out.stdout).trim().to_string();
            (!path_str.is_empty()).then(|| PathBuf::from(path_str))
        }
        #[cfg(target_os = "macos")]
        {
            let _ = filt;
            let script = format!(
                "POSIX path of (choose file with prompt \"{}\")",
                prompt.replace('"', "")
            );
            let out = std::process::Command::new("osascript")
                .args(["-e", &script])
                .output()
                .ok()?;
            let path_str = String::from_utf8_lossy(&out.stdout).trim().to_string();
            (!path_str.is_empty()).then(|| PathBuf::from(path_str))
        }
        #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
        {
            let _ = filt;
            let out = std::process::Command::new("zenity")
                .args(["--file-selection", "--title", &prompt])
                .output()
                .or_else(|_| {
                    std::process::Command::new("kdialog")
                        .args(["--getopenfilename", "."])
                        .output()
                })
                .ok()?;
            let path_str = String::from_utf8_lossy(&out.stdout).trim().to_string();
            (!path_str.is_empty()).then(|| PathBuf::from(path_str))
        }
    })
    .await
    .ok()
    .flatten()
}

/// Dispatch a lightweight non-blocking native desktop notification when supported by the OS.
pub fn notify_desktop(title: &str, body: &str) {
    let t = title.replace(['\'', '"', '\n'], " ");
    let b = body.replace(['\'', '"', '\n'], " ");
    std::thread::spawn(move || {
        #[cfg(target_os = "macos")]
        {
            let _ = std::process::Command::new("osascript")
                .args([
                    "-e",
                    &format!("display notification \"{b}\" with title \"{t}\""),
                ])
                .status();
        }
        #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
        {
            let _ = std::process::Command::new("notify-send")
                .args([&t, &b])
                .status();
        }
        #[cfg(target_os = "windows")]
        {
            let _ = (&t, &b);
        }
    });
}
