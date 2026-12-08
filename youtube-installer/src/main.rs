use std::path::{Path, PathBuf};

mod builder;
mod cli;
mod config_writer;
mod platform;
mod prompt;

use builder::build_release_binaries;
use cli::{InstallerArgs, InstallerMode, parse_args};
use config_writer::{get_global_config_dir, setup_global_config};
use platform::{configure_platform_environment, remove_platform_environment};
use prompt::{get_default_install_dir, prompt};

const ICON_ICO_BYTES: &[u8] = include_bytes!("../assets/icon.ico");
const ICON_PNG_BYTES: &[u8] = include_bytes!("../assets/icon.png");

fn bin_name(base: &str) -> String {
    if cfg!(target_os = "windows") {
        format!("{base}.exe")
    } else {
        base.to_string()
    }
}

fn copy_binary(src: &Path, install_dir: &Path, label: &str) -> anyhow::Result<()> {
    if !src.exists() {
        println!("❌ Error: {label} binary not found at {}", src.display());
        return Ok(());
    }
    let file_name = src
        .file_name()
        .ok_or_else(|| anyhow::anyhow!("Invalid {label} binary path: {}", src.display()))?;
    let dest = install_dir.join(file_name);
    if let Err(e) = std::fs::copy(src, &dest) {
        eprintln!(
            "❌ Error copying {label} to {}: {}. If the application is currently running, please close it and retry.",
            dest.display(),
            e
        );
        return Err(e.into());
    }
    println!("✓ Copied {label} to: {}", dest.display());
    Ok(())
}

fn run_uninstall(install_dir: &Path) -> anyhow::Result<()> {
    println!("====================================================");
    println!("         YouTube Client & GUI Uninstaller           ");
    println!("====================================================\n");
    println!("Target installation directory: {}", install_dir.display());

    for bin in ["youtube-client", "youtube-gui", "youtube-installer"] {
        let path = install_dir.join(bin_name(bin));
        if path.exists() && std::fs::remove_file(&path).is_ok() {
            println!("✓ Removed {}", path.display());
        }
    }

    for icon in ["icon.ico", "icon.png"] {
        let path = install_dir.join(icon);
        if path.exists() {
            let _ = std::fs::remove_file(&path);
        }
    }

    remove_platform_environment(install_dir);

    if install_dir.exists() {
        if let Ok(entries) = std::fs::read_dir(install_dir) {
            if entries.count() == 0 {
                let _ = std::fs::remove_dir(install_dir);
                println!(
                    "✓ Removed empty installation directory: {}",
                    install_dir.display()
                );
            }
        }
    }

    println!("\n====================================================");
    println!("🎉 Uninstallation completed successfully!");
    println!("====================================================");
    Ok(())
}

fn run_verify(install_dir: &Path) -> anyhow::Result<()> {
    println!("====================================================");
    println!("         YouTube Client & GUI Verification          ");
    println!("====================================================\n");
    println!(
        "Checking installation directory: {}\n",
        install_dir.display()
    );

    let cli_file = install_dir.join(bin_name("youtube-client"));
    if cli_file.exists() {
        println!("✓ CLI binary found: {}", cli_file.display());
        match std::process::Command::new(&cli_file).arg("--help").output() {
            Ok(out) if out.status.success() => {
                println!("  ✓ CLI binary executes successfully (--help tested)")
            }
            Ok(out) => println!("  ⚠️ CLI binary returned non-zero code: {:?}", out.status),
            Err(e) => println!("  ❌ Failed to execute CLI binary: {e}"),
        }
    } else {
        println!("❌ CLI binary NOT found: {}", cli_file.display());
    }

    let gui_file = install_dir.join(bin_name("youtube-gui"));
    if gui_file.exists() {
        println!("✓ GUI binary found: {}", gui_file.display());
    } else {
        println!("❌ GUI binary NOT found: {}", gui_file.display());
    }

    let installer_file = install_dir.join(bin_name("youtube-installer"));
    if installer_file.exists() {
        println!(
            "✓ Installer / Uninstaller found: {}",
            installer_file.display()
        );
    }

    for (icon, label) in [("icon.ico", "Application icon"), ("icon.png", "PNG icon")] {
        let path = install_dir.join(icon);
        if path.exists() {
            println!("✓ {label} found: {}", path.display());
        }
    }

    if let Some(config_dir) = get_global_config_dir() {
        let config_file = config_dir.join("config.json");
        if config_file.exists() {
            println!("✓ Global configuration found: {}", config_file.display());
        } else {
            println!(
                "ℹ️ Global configuration not initialized at {}",
                config_file.display()
            );
        }
    }

    println!("\n====================================================");
    println!("✓ Verification complete!");
    println!("====================================================");
    Ok(())
}

fn run_install(parsed: &InstallerArgs) -> anyhow::Result<()> {
    println!("====================================================");
    println!("   Welcome to the YouTube Client & GUI Installer!   ");
    println!("====================================================\n");

    let install_dir = if let Some(ref dir) = parsed.target_dir {
        println!("Using specified target directory: {}", dir.display());
        dir.clone()
    } else if parsed.unattended {
        let dir = get_default_install_dir();
        println!(
            "Unattended mode: using default directory: {}",
            dir.display()
        );
        dir
    } else {
        let default_dir = get_default_install_dir();
        let default_dir_str = default_dir.to_string_lossy();
        let install_dir_input = prompt("Enter installation directory", &default_dir_str);
        PathBuf::from(install_dir_input)
    };

    let (install_cli, install_gui) = if parsed.unattended {
        println!("Unattended mode: installing both CLI and GUI components.");
        (true, true)
    } else {
        println!("\nSelect components to install:");
        println!("  1. Both CLI Client and GUI Application (Recommended)");
        println!("  2. CLI Client Only");
        println!("  3. GUI Application Only");
        let component_choice = prompt("Select option (1-3)", "1");
        let cli = component_choice == "1" || component_choice == "2";
        let gui = component_choice == "1" || component_choice == "3";
        (cli, gui)
    };

    let (cli_src, gui_src) = build_release_binaries(install_cli, install_gui);
    std::fs::create_dir_all(&install_dir)?;

    if install_cli {
        copy_binary(&cli_src, &install_dir, "youtube-client")?;
    }

    if install_gui {
        copy_binary(&gui_src, &install_dir, "youtube-gui")?;
        for (file, bytes, label) in [
            ("icon.ico", ICON_ICO_BYTES, "application icon"),
            ("icon.png", ICON_PNG_BYTES, "PNG icon"),
        ] {
            let dest = install_dir.join(file);
            if std::fs::write(&dest, bytes).is_ok() {
                println!("✓ Installed {label}: {}", dest.display());
            }
        }
    }

    setup_global_config()?;

    if let Ok(current_exe) = std::env::current_exe() {
        let installer_dest = install_dir.join(bin_name("youtube-installer"));
        if current_exe != installer_dest && std::fs::copy(&current_exe, &installer_dest).is_ok() {
            println!(
                "✓ Installed uninstaller utility: {}",
                installer_dest.display()
            );
        }
    }

    configure_platform_environment(&install_dir, install_gui);

    println!("\n====================================================");
    println!("🎉 Installation completed successfully!");
    println!("====================================================");
    Ok(())
}

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let parsed = parse_args(&args);

    match parsed.mode {
        InstallerMode::Uninstall => {
            let dir = parsed.target_dir.unwrap_or_else(get_default_install_dir);
            run_uninstall(&dir)
        }
        InstallerMode::Verify => {
            let dir = parsed.target_dir.unwrap_or_else(get_default_install_dir);
            run_verify(&dir)
        }
        InstallerMode::Install => run_install(&parsed),
    }
}
