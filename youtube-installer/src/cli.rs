//! CLI argument parsing for `youtube-installer` (Single Responsibility Principle).

use std::path::PathBuf;

/// Execution mode requested by the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstallerMode {
    Install,
    Uninstall,
    Verify,
}

/// Parsed installer CLI arguments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallerArgs {
    pub mode: InstallerMode,
    pub unattended: bool,
    pub target_dir: Option<PathBuf>,
}

/// Parse command-line arguments into [`InstallerArgs`].
pub fn parse_args(args: &[String]) -> InstallerArgs {
    let unattended = args.iter().any(|a| a == "-y" || a == "--yes");
    let target_dir = args
        .windows(2)
        .find(|w| w[0] == "--target-dir")
        .map(|w| PathBuf::from(&w[1]));

    let mode = if args.iter().any(|a| a == "--uninstall") {
        InstallerMode::Uninstall
    } else if args.iter().any(|a| a == "--verify") {
        InstallerMode::Verify
    } else {
        InstallerMode::Install
    };

    InstallerArgs {
        mode,
        unattended,
        target_dir,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_args_detects_modes_and_target_dir() {
        let install = parse_args(&["installer".into(), "-y".into()]);
        assert_eq!(install.mode, InstallerMode::Install);
        assert!(install.unattended);
        assert!(install.target_dir.is_none());

        let uninstall = parse_args(&[
            "installer".into(),
            "--uninstall".into(),
            "--target-dir".into(),
            "/opt/yt".into(),
        ]);
        assert_eq!(uninstall.mode, InstallerMode::Uninstall);
        assert_eq!(uninstall.target_dir, Some(PathBuf::from("/opt/yt")));

        let verify = parse_args(&["installer".into(), "--verify".into()]);
        assert_eq!(verify.mode, InstallerMode::Verify);
    }
}
