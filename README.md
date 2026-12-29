# YouTube Client Workspace (v0.4.0)

[![CI](https://github.com/clockworkengineer/youtube-client/actions/workflows/ci.yml/badge.svg)](https://github.com/clockworkengineer/youtube-client/actions/workflows/ci.yml)
[![Version: 0.4.0](https://img.shields.io/badge/version-0.4.0-orange.svg)](Cargo.toml)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Tests: 134 Passed](https://img.shields.io/badge/tests-134%20passed-brightgreen.svg)](docs/TEST_COVERAGE.md)
[![CLI: 23 Subcommands](https://img.shields.io/badge/CLI-23%20subcommands-blue.svg)](docs/CLI_REFERENCE.md)

A modular, high-performance Rust workspace engineered under **SOLID Clean Architecture** and **Jakob Nielsen's 10 Usability Heuristics**, providing YouTube Data API v3 integration, a native 60 FPS desktop GUI application (`youtube-gui`), a 23-subcommand CLI client (`youtube-client`), and a cross-platform system installer (`youtube-installer`).

---

## Workspace Structure

```mermaid
graph TD
    subgraph "Workspace Crates"
        LIB["youtube-client-lib<br/>(Core API, Models, Traits, Audio, Download, Quota, Cache, SponsorBlock)"]
        CLI["youtube-client<br/>(23 CLI Subcommands, OutputFormatters, Completions)"]
        GUI["youtube-gui<br/>(egui Desktop App, 7 Views, Audio Dock, Usability Heuristics)"]
        INST["youtube-installer<br/>(Cross-Platform Setup, Verify, Uninstall)"]
    end

    CLI -->|Depends on| LIB
    GUI -->|Depends on| LIB
    INST -->|Deploys| CLI
    INST -->|Deploys| GUI
```

* **[`youtube-client-lib`](youtube-client-lib/)**: Core asynchronous library handling YouTube Data API v3 authentication (OAuth2 & API Key), **Local Privacy Mode** (zero-account, zero-quota RSS + `LocalProfileStore` + `InvidiousClient` + `YtDlpMetadataClient`), segregated Reader/Mutator traits, `BackendCapabilities`, `ConfigStore`, filtered search, playlists, comments, quality-controlled media downloads (`DownloadOptions` & `YtDlpDownloader`), background audio decoding, API quota budget tracking, SponsorBlock, DeArrow, Chapters, `PlaybackQueue`, MPV IPC control, and pluggable player/importer registries.
* **[`youtube-gui`](youtube-gui/)**: Fast, lightweight native desktop application built with `egui` and `eframe`. Features **Local Privacy Mode**, **Distraction-Free Mode**, **`Ctrl+K` Command Palette**, **Up Next `PlaybackQueue` Drawer**, **Theme Engine** (`dark`, `light`, `oled`, `catppuccin`), **DeArrow** clickbait-free titles, **Chapters & clickable comment timestamps**, **MPV IPC bi-directional sync**, unified `HybridPlaybackController`, Rodio playback speed (`0.5x`–`2.0x`) & SponsorBlock auto-skip, `🎧 Listen` audio streaming, SponsorBlock timeline visualization, resolution/bitrate download pickers, Dependency Health checks, and Jakob Nielsen's 10 usability heuristics.
* **[`youtube-client`](youtube-client/)**: Feature-rich CLI application exposing **23 subcommands** plus `--local` (`YOUTUBE_LOCAL_MODE`) zero-quota operation, pluggable `OutputFormat` formatters (`TableFormatter`, `JsonFormatter`, `CsvFormatter`), FreeTube/OPML/CSV/NewPipe subscription migration, shell auto-completions, and structured piping.
* **[`youtube-installer`](youtube-installer/)**: Lightweight, zero-`youtube-client-lib`-dependency cross-platform installation utility (`PlatformIntegrator` trait) supporting standalone pre-built distributions, automated deployments (`--yes`), Windows Add/Remove Programs integration, health verification (`--verify`), and clean uninstallation (`--uninstall`).

---

## SOLID Clean Architecture Highlights

The workspace is refactored across 5 distinct SOLID phases:
1. **Interface Segregation & Liskov Substitution (ISP & LSP):** Core services are split into narrow Reader/Mutator traits (`VideoReader`/`VideoMutator`, `SubscriptionReader`/`SubscriptionMutator`, `PlaylistReader`/`PlaylistMutator`, `CommentReader`/`CommentWriter`, `YoutubeReadService`), with `BackendCapabilities`, `ConfigStore` (`FsConfigStore`/`MemoryConfigStore`), `ExternalOpener`, and segregated `Config` projections (`AuthConfig`, `DownloadConfig`, `PlaybackConfig`, `UiConfig`).
2. **Pluggable Media Players & Unified Playback (OCP & LSP):** External media players implement `MediaPlayer` + `PlayerCapabilities` + `PlayerArgStrategy` (`MpvArgStrategy`, `VlcArgStrategy`), while `youtube-gui` unifies Rodio and external MPV IPC controls behind `PlaybackController` / `HybridPlaybackController`.
3. **Multi-Format Subscription Importers (OCP & Strategy Pattern):** `SubscriptionFormatRegistry` supports importing and exporting subscriptions across OPML XML, Google Takeout CSV, NewPipe JSON, and **FreeTube `.db` NDJSON** (`FreeTubeDbFormat`).
4. **Decoupled GUI Shell & Domain Handlers (SRP & ISP):** GUI event dispatching is partitioned into 6 domain handlers (`auth`, `navigation`, `playback`, `download`, `settings`, `library`), modular shell widgets (`ui/command_palette.rs`, `ui/player_dock.rs`, `ui/queue_drawer.rs`, `theme.rs`, `constants.rs`), and 12 view modules.
5. **Decoupled CLI Formatters & Installer Platforms (SRP & OCP):** Terminal presentation uses `OutputFormatter<T>` / `OutputFormat` (`Table`, `Json`, `Csv`), and `youtube-installer` abstracts OS setup behind `PlatformIntegrator` (`WindowsPlatform`, `LinuxPlatform`, `MacOsPlatform`) + `cli.rs`.

See [SOLID Architecture Specification](docs/SOLID_ARCHITECTURE.md) for complete details.

---

## Quick Start

### 1. Build or Install via Installer

Run the interactive installer to compile release binaries and configure system shortcuts and `PATH`:
```bash
cargo run --bin youtube-installer
```
Or perform an unattended automated install:
```bash
cargo run --bin youtube-installer -- --yes
```
Alternatively, on Windows, download and execute the standalone installer `youtube-client-setup-0.4.0.exe` built via Inno Setup.

### 2. Run the Native GUI App

```bash
cargo run --bin youtube-gui
```

### 3. Run the CLI Client

```bash
# Authenticate
cargo run --bin youtube-client -- login

# Search videos with sort and duration filters
cargo run --bin youtube-client -- search --query "Rust async" --order view-count --duration medium --limit 5

# Stream all subscriptions as JSON for piping to jq
cargo run --bin youtube-client -- subscriptions --all --json | jq '.[].title'

# Export subscriptions to OPML XML
cargo run --bin youtube-client -- export-subscriptions --output subscriptions.opml

# Download 320 kbps MP3 audio track
cargo run --bin youtube-client -- download --video-id dQw4w9WgXcQ --format mp3 --audio-quality 320

# Browse offline downloaded media library and watch history
cargo run --bin youtube-client -- library
cargo run --bin youtube-client -- history --limit 10
```

---

## Key Features

* 🔒 **Local Privacy Mode (Zero Google Account / Zero Quota)**: Run CLI (`--local`) and GUI completely without Google OAuth using `LocalProfileStore` (`local_profile.json`), concurrent RSS feeds, optional Invidious instances, `yt-dlp` metadata extraction, feed filters (`hide_shorts`, `blocked_keywords`), and FreeTube `.db` import/export. See [Local Privacy Mode Guide](docs/LOCAL_PRIVACY_MODE.md).
* 🔐 **OAuth2 & API Key Access**: Secure browser-based authentication, headless device-code flow (`--device-code`), and zero-OAuth read-only access via `--api-key`.
* ⚡ **Command Palette (`Ctrl+K`), Playback Queue & Theme Engine**: Instant keyboard navigation & YouTube URL pasting (`Ctrl+K`), collapsible Up Next `PlaybackQueue` drawer with repeat modes, and 4 built-in themes (`dark`, `light`, `oled`, `catppuccin`).
* 🧘 **Distraction-Free Mode, DeArrow & Interactive Chapters**: Hide comments/metrics for focused viewing, replace clickbait titles via DeArrow, and jump directly to parsed description chapters or clickable comment timestamps.
* 🛡️ **SponsorBlock Timeline, MPV IPC Sync & Rodio Auto-Skip**: Visualizes color-coded SponsorBlock segments on Video Details, skips natively in MPV (`edl://`) with live bi-directional IPC sync, and auto-skips in Rodio with `0.5x`–`2.0x` playback speed control.
* 🎧 **One-Click `🎧 Listen` Audio Streaming & Dock**: Extracts and caches compatible `.mp3` / `.m4a` streams into `%TEMP%/youtube-client-audio/` with live buffering percentages (`🎧 Buffering audio... (N%)`), cooperative `CancellationToken` aborting (`⏹ Cancel Audio`), timeline scrubbing, and `⏪ 10s` / `⏩ 10s` skip controls.
* 📁 **Offline Media Library & Watch History Views**: Dedicated GUI tabs (`📁 Library` `Alt+4`, `⏱ History` `Alt+5`) and CLI subcommands (`library`, `history`) for managing local downloads and resuming watched videos.
* 🔍 **Advanced Search Filters & Recent Search Chips**: Filter searches by Sort Order, Duration, Resource Type, and Upload Date presets, with clickable recent search pills (`🕒 Recent:`).
* 📥 **Pro Download Manager**: Selectable resolution (`best`, `2160p`..`360p`), audio bitrate (`best`, `320k`..`128k`), embedded subtitles/metadata/chapters, SponsorBlock segment removal, and HTTP/SOCKS5 proxy support.
* 🧭 **Jakob Nielsen's 10 Usability Heuristics**: Plain-language error diagnosis banners with one-click recovery actions (`diagnose_error`), two-step destructive confirmation prompts, `↩ Undo Dismiss` stack, contextual `ⓘ` help badges, and global keyboard shortcuts (`Ctrl+K`, `Alt+1..7`, `Ctrl+F`/`/`, `F5`/`Ctrl+R`, `Space`, `Esc`, `Ctrl+S`).
* 👍 **Return YouTube Dislike (RYD) Integration**: Non-blocking public API lookup displaying restored community dislike counts and like/dislike ratios across CLI details and GUI cards.
* 📊 **API Quota Budget Tracking & Zero-Quota RSS Fallback**: Tracks daily 10,000-unit usage with UTC rollover and automatically falls back to public YouTube Atom XML feeds (`quick-xml`) when quota is exhausted.
* 🧪 **134 Automated Tests & Coverage Tracking**: Comprehensive unit, integration, headless 12-view GUI, and doc-tests executing with 0 live API credentials using `MockYoutubeClient` and `MemoryConfigStore` (see [Test Coverage Report](docs/TEST_COVERAGE.md)).

---

## Documentation Index

The `docs/` directory contains 14 comprehensive specifications and user guides (plus [CONTRIBUTING.md](CONTRIBUTING.md)):

| Guide | Description |
| :--- | :--- |
| 🔒 [Local Privacy Mode Guide](docs/LOCAL_PRIVACY_MODE.md) | Zero-account, zero-Google-quota setup (`--local`, `LocalProfileStore`, RSS, Invidious, yt-dlp, FreeTube migration, capabilities). |
| 📖 [CLI Reference Manual](docs/CLI_REFERENCE.md) | Exhaustive guide to all **23 subcommands**, `--local` mode, filter flags, `OutputFormat` (Table/JSON/CSV), and `jq` pipelining. |
| 🖥️ [Desktop GUI User Guide](docs/GUI_USER_GUIDE.md) | Tour of the **7 primary GUI views**, Local Privacy Mode, `Ctrl+K` Command Palette, Queue drawer, Themes, Chapters, DeArrow, SponsorBlock, and Settings. |
| ⌨️ [Usability Heuristics & Shortcuts Guide](docs/USABILITY_AND_SHORTCUTS.md) | Jakob Nielsen's 10 Usability Heuristics mapping, global keyboard shortcuts (`Ctrl+K`, `Alt+1..7`, `Ctrl+F`, `F5`), error diagnosis, and confirmation safeguards. |
| 📦 [Subscription Backup & Migration Guide](docs/BACKUP_AND_MIGRATION.md) | Exporting, previewing, and migrating subscriptions across OPML XML, Google Takeout CSV, NewPipe JSON, and FreeTube `.db` via CLI & GUI. |
| ⚙️ [Configuration & Secrets Guide](docs/CONFIGURATION.md) | 6-tier configuration hierarchy, complete **27-field `config.json` schema**, ISP config projections, `ConfigStore`, and persistent state files. |
| 🔑 [Google OAuth2 Credentials Setup](docs/GOOGLE_SETUP.md) | Step-by-step setup in Google Cloud Console with all required API scopes. |
| 🎥 [Video & Audio Playback Guide](docs/VIDEO_PLAYBACK.md) | Configuring MPV, VLC, IINA, `PlayerCapabilities`/`PlayerArgStrategy`, MPV IPC sync, `HybridPlaybackController`, SponsorBlock EDL & Rodio speed/auto-skip. |
| 💿 [Installation & Packaging Guide](docs/INSTALLATION_AND_PACKAGING.md) | Using `youtube-installer`, Inno Setup Windows installer, and GitHub Actions release workflows. |
| 🏗️ [Architecture & Design Specification](docs/ARCHITECTURE.md) | Workspace design, component topology, concurrency model, and 10 quality attributes. |
| 🏛️ [SOLID Architecture Specification](docs/SOLID_ARCHITECTURE.md) | In-depth breakdown of the SOLID architecture, segregated traits, design patterns, and extension recipes. |
| 📊 [Caching & API Quota Guide](docs/CACHING_AND_QUOTA.md) | YouTube API quota economics across all 23 subcommands, Local Privacy Mode (`0` quota), `QuotaTracker`, TTL cache, and RSS fallback. |
| 🛠️ [Developer & Testing Guide](docs/DEVELOPMENT_AND_TESTING.md) | Environment setup (`Rust 1.85+` / Edition 2024), **134 passing tests**, `MockYoutubeClient`, headless GUI tests, Clippy standards, and CI pipelines. |
| 📈 [Test Coverage Report](docs/TEST_COVERAGE.md) | `cargo-llvm-cov` workspace coverage breakdown, per-file metrics, and complete test suite inventory. |

---

## Support & Donation

If you find this project useful and want to support its ongoing development, consider buying me a coffee!

[!["Buy Me A Coffee"](https://img.shields.io/badge/Buy_Me_A_Coffee-FFDD00?style=for-the-badge&logo=buy-me-a-coffee&logoColor=black)](https://buymeacoffee.com/roberttizz1)

[☕ Support on Buy Me a Coffee](https://buymeacoffee.com/roberttizz1)
