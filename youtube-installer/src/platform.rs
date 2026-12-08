//! OS-specific environment integration via [`PlatformIntegrator`] (Open/Closed & DIP).

use std::path::{Path, PathBuf};
use std::process::Command;

/// Abstract OS integration strategy for PATH, shortcuts, and registry registration.
pub trait PlatformIntegrator {
    #[cfg_attr(not(test), allow(dead_code))]
    fn name(&self) -> &'static str;
    fn configure(&self, install_dir: &Path, install_gui: bool);
    fn remove(&self, install_dir: &Path);
}

/// Return the [`PlatformIntegrator`] matching the current compilation target.
pub fn current_platform() -> Box<dyn PlatformIntegrator> {
    if cfg!(target_os = "windows") {
        Box::new(WindowsPlatform)
    } else if cfg!(target_os = "linux") {
        Box::new(LinuxPlatform)
    } else {
        Box::new(MacOsPlatform)
    }
}

pub fn configure_platform_environment(install_dir: &Path, install_gui: bool) {
    current_platform().configure(install_dir, install_gui);
}

pub fn remove_platform_environment(install_dir: &Path) {
    current_platform().remove(install_dir);
}

pub struct WindowsPlatform;

impl PlatformIntegrator for WindowsPlatform {
    fn name(&self) -> &'static str {
        "windows"
    }

    fn configure(&self, install_dir: &Path, install_gui: bool) {
        println!("\nSetting up environment PATH variable...");
        let install_path_str = install_dir.to_string_lossy().to_string();
        let add_path_script = format!(
            "$oldPath = [Environment]::GetEnvironmentVariable('Path', 'User'); \
             if ($oldPath -notlike '*{}*') {{ \
                 [Environment]::SetEnvironmentVariable('Path', $oldPath + ';{}', 'User'); \
                 Write-Host '✓ Added to user PATH' \
             }} else {{ \
                 Write-Host '✓ PATH already configured' \
             }}",
            install_path_str.replace('\\', "\\\\"),
            install_path_str.replace('\\', "\\\\")
        );
        let _ = Command::new("powershell")
            .arg("-Command")
            .arg(&add_path_script)
            .status();

        if install_gui {
            let icon_ico_path = install_dir.join("icon.ico");
            let icon_ico_str = icon_ico_path.to_string_lossy().replace('\\', "\\\\");
            let gui_exe_path = install_dir.join("youtube-gui.exe");
            let gui_exe_str = gui_exe_path.to_string_lossy().replace('\\', "\\\\");
            let install_dir_str = install_dir.to_string_lossy().replace('\\', "\\\\");

            if let Some(home) = std::env::var_os("USERPROFILE") {
                let start_menu = PathBuf::from(home)
                    .join("AppData")
                    .join("Roaming")
                    .join("Microsoft")
                    .join("Windows")
                    .join("Start Menu")
                    .join("Programs");
                if start_menu.exists() {
                    let shortcut_path = start_menu.join("YouTube Client GUI.lnk");
                    println!("Creating Start Menu shortcut with custom icon...");
                    let shortcut_script = format!(
                        "$WshShell = New-Object -ComObject WScript.Shell; \
                         $Shortcut = $WshShell.CreateShortcut('{}'); \
                         $Shortcut.TargetPath = '{}'; \
                         $Shortcut.WorkingDirectory = '{}'; \
                         $Shortcut.IconLocation = '{},0'; \
                         $Shortcut.Save()",
                        shortcut_path.to_string_lossy().replace('\\', "\\\\"),
                        gui_exe_str,
                        install_dir_str,
                        icon_ico_str
                    );
                    let shortcut_status = Command::new("powershell")
                        .arg("-Command")
                        .arg(&shortcut_script)
                        .status();
                    if shortcut_status.is_ok_and(|s| s.success()) {
                        println!("✓ Created Start Menu shortcut!");
                    }
                }
            }

            let desktop_script = format!(
                "$WshShell = New-Object -ComObject WScript.Shell; \
                 $desktop = [Environment]::GetFolderPath('Desktop'); \
                 if ($desktop) {{ \
                     $Shortcut = $WshShell.CreateShortcut(\"$desktop\\YouTube Client GUI.lnk\"); \
                     $Shortcut.TargetPath = '{gui_exe_str}'; \
                     $Shortcut.WorkingDirectory = '{install_dir_str}'; \
                     $Shortcut.IconLocation = '{icon_ico_str},0'; \
                     $Shortcut.Save(); \
                     Write-Host '✓ Created Desktop shortcut!' \
                 }}"
            );
            let _ = Command::new("powershell")
                .arg("-Command")
                .arg(&desktop_script)
                .status();

            let installer_exe_path = install_dir.join("youtube-installer.exe");
            let installer_exe_str = installer_exe_path.to_string_lossy().replace('\\', "\\\\");
            let reg_script = format!(
                "$regKey = 'HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\YouTubeClient'; \
                 if (-not (Test-Path $regKey)) {{ New-Item -Path $regKey -Force | Out-Null }}; \
                 Set-ItemProperty -Path $regKey -Name 'DisplayName' -Value 'YouTube Client'; \
                 Set-ItemProperty -Path $regKey -Name 'DisplayVersion' -Value '{}'; \
                 Set-ItemProperty -Path $regKey -Name 'Publisher' -Value 'clockworkengineer'; \
                 Set-ItemProperty -Path $regKey -Name 'DisplayIcon' -Value '{icon_ico_str},0'; \
                 Set-ItemProperty -Path $regKey -Name 'InstallLocation' -Value '{install_dir_str}'; \
                 Set-ItemProperty -Path $regKey -Name 'UninstallString' -Value '\"{installer_exe_str}\" --uninstall'; \
                 Write-Host '✓ Registered in Windows Installed Apps'",
                env!("CARGO_PKG_VERSION")
            );
            let _ = Command::new("powershell")
                .arg("-Command")
                .arg(&reg_script)
                .status();
        }
    }

    fn remove(&self, install_dir: &Path) {
        println!("Removing environment PATH entry...");
        let install_path_str = install_dir.to_string_lossy().to_string();
        let remove_path_script = format!(
            "$path = [Environment]::GetEnvironmentVariable('Path', 'User'); \
             if ($path) {{ \
                 $parts = $path.Split(';') | Where-Object {{ $_ -ne '{}' -and $_ -ne '' }}; \
                 [Environment]::SetEnvironmentVariable('Path', ($parts -join ';'), 'User'); \
                 Write-Host '✓ Removed from user PATH' \
             }}",
            install_path_str.replace('\\', "\\\\")
        );
        let _ = Command::new("powershell")
            .arg("-Command")
            .arg(&remove_path_script)
            .status();

        if let Some(home) = std::env::var_os("USERPROFILE") {
            let shortcut_path = PathBuf::from(home)
                .join("AppData")
                .join("Roaming")
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs")
                .join("YouTube Client GUI.lnk");
            if shortcut_path.exists() && std::fs::remove_file(&shortcut_path).is_ok() {
                println!("✓ Removed Start Menu shortcut.");
            }
        }

        let remove_desktop_script = "\
            $desktop = [Environment]::GetFolderPath('Desktop'); \
            if ($desktop) { \
                $file = \"$desktop\\YouTube Client GUI.lnk\"; \
                if (Test-Path $file) { Remove-Item -Force $file; Write-Host '✓ Removed Desktop shortcut.' } \
            }";
        let _ = Command::new("powershell")
            .arg("-Command")
            .arg(remove_desktop_script)
            .status();

        let remove_reg_script = "\
            $regKey = 'HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\YouTubeClient'; \
            if (Test-Path $regKey) { Remove-Item -Path $regKey -Recurse -Force; Write-Host '✓ Removed from Windows Installed Apps.' }";
        let _ = Command::new("powershell")
            .arg("-Command")
            .arg(remove_reg_script)
            .status();
    }
}

pub struct LinuxPlatform;

impl PlatformIntegrator for LinuxPlatform {
    fn name(&self) -> &'static str {
        "linux"
    }

    fn configure(&self, install_dir: &Path, install_gui: bool) {
        ensure_linux_path_in_shell_rc(install_dir);

        if install_gui {
            if let Some(home) = std::env::var_os("HOME") {
                let apps_dir = PathBuf::from(home)
                    .join(".local")
                    .join("share")
                    .join("applications");
                if apps_dir.exists() {
                    let desktop_file_path = apps_dir.join("youtube-gui.desktop");
                    let gui_path = install_dir.join("youtube-gui");
                    let icon_png_path = install_dir.join("icon.png");
                    let desktop_content = format!(
                        "[Desktop Entry]\n\
                         Type=Application\n\
                         Name=YouTube Client GUI\n\
                         Comment=Native YouTube Desktop client\n\
                         Exec={}\n\
                         Icon={}\n\
                         Terminal=false\n\
                         Categories=Utility;AudioVideo;\n",
                        gui_path.display(),
                        icon_png_path.display()
                    );
                    if std::fs::write(&desktop_file_path, desktop_content).is_ok() {
                        println!(
                            "✓ Created desktop entry with custom icon in {}",
                            desktop_file_path.display()
                        );
                    }
                }
            }
        }
    }

    fn remove(&self, _install_dir: &Path) {
        if let Some(home) = std::env::var_os("HOME") {
            let desktop_file_path = PathBuf::from(home)
                .join(".local")
                .join("share")
                .join("applications")
                .join("youtube-gui.desktop");
            if desktop_file_path.exists() && std::fs::remove_file(&desktop_file_path).is_ok() {
                println!("✓ Removed desktop entry.");
            }
        }
    }
}

pub struct MacOsPlatform;

impl PlatformIntegrator for MacOsPlatform {
    fn name(&self) -> &'static str {
        "macos"
    }

    fn configure(&self, install_dir: &Path, _install_gui: bool) {
        let path_var = std::env::var("PATH").unwrap_or_default();
        let install_path_str = install_dir.to_string_lossy();
        if !path_var.contains(&*install_path_str) {
            println!("\n⚠️  Please make sure '{install_path_str}' is added to your PATH.");
            println!(
                "   You can do this by adding the following line to your ~/.bashrc or ~/.zshrc:"
            );
            println!("   export PATH=\"$PATH:{install_path_str}\"");
        }
    }

    fn remove(&self, _install_dir: &Path) {}
}

fn linux_path_export_line(install_dir: &Path) -> String {
    format!("export PATH=\"$PATH:{}\"", install_dir.display())
}

fn ensure_linux_path_in_shell_rc(install_dir: &Path) -> bool {
    let Some(home) = std::env::var_os("HOME") else {
        return false;
    };

    let home_dir = PathBuf::from(home);
    let profiles = [
        home_dir.join(".profile"),
        home_dir.join(".bashrc"),
        home_dir.join(".zshrc"),
    ];

    let export_line = linux_path_export_line(install_dir);
    let target = profiles
        .iter()
        .find(|path| path.exists())
        .unwrap_or(&profiles[0]);

    if let Ok(existing) = std::fs::read_to_string(target) {
        if existing
            .lines()
            .any(|line| line.trim() == export_line.trim())
        {
            println!("✓ PATH already configured in {}", target.display());
            return true;
        }
    }

    let mut content = String::new();
    if target.exists() {
        content = std::fs::read_to_string(target).unwrap_or_default();
    }

    if !content.is_empty() && !content.ends_with('\n') {
        content.push('\n');
    }
    content.push_str(&export_line);
    content.push('\n');

    if std::fs::write(target, content).is_ok() {
        println!("✓ Added install directory to PATH in {}", target.display());
        println!("   Start a new shell or run: source {}", target.display());
        return true;
    }

    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linux_path_export_line_includes_install_dir() {
        let install_dir = PathBuf::from("/home/test-user/.local/bin");
        let line = linux_path_export_line(&install_dir);
        assert_eq!(line, "export PATH=\"$PATH:/home/test-user/.local/bin\"");
    }

    #[test]
    fn current_platform_returns_valid_name() {
        let p = current_platform();
        assert!(matches!(p.name(), "windows" | "linux" | "macos"));
    }
}
