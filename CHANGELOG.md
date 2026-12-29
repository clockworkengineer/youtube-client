# Changelog

All notable changes to the `youtube-client` workspace are documented in this file.
The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.4.0] - Native Theater Stage, Fast Stream Prefetch, UI Overhaul & SOLID/DRY Hardening

### Added
- **Native Win32 Theater Stage (`youtube-gui`, `youtube-client-lib`)**: Embedded MPV directly inside a dedicated Theater Stage window (`--wid`) with Picture-in-Picture, borderless layout, and thread-safe Win32 window lifecycle.
- **Fast Video Startup via Direct Stream Prefetching**: Pre-resolves `googlevideo.com` direct stream URLs in the background when opening Video Details and for the next queued track, launching MPV with `--ytdl=no` and `--audio-file` (~3s startup vs ~15s cold `yt-dlp` startup) with automatic cache eviction on error.
- **Nielsen 10-Heuristic UI Refactor**: Unified navigation bar with breadcrumbs, search popover, undo toasts, confirmation dialogs, 6-tab validated Settings, expanded `diagnose_error()` recovery hints, and searchable Help Center.
- **Cookies & Playback Diagnostics**: Added `scripts/setup-cookies.ps1`, IPv4 forcing (`force-ipv4`), H.264 (`avc1`) codec preference over broken VP9-in-HLS, deferred IPC seek retry for History Resume, and documentation for YouTube bot-check / Windows DPAPI cookies.

### Changed
- Completed full DRY and SOLID refactor across workspace crates (`GuiServices` DIP container, `ActionDispatcher` OCP registry, `StageEmbedder` LSP trait, `read_json_or_default`, `utils/process.rs`, and split playback IPC/diagnostics handlers).

## [0.3.0] - Local Privacy Mode, Market Leader Suite, DRY & SOLID Architecture, Test Coverage Expansion

### Added
- **Local Privacy Mode & Zero-Quota Suite (`youtube-client-lib`, `youtube-client`, `youtube-gui`)**:
  - Added `LocalPrivacyBackend`, `LocalProfileStore` (`local_profile.json` for local subscriptions, groups, Watch Later, and playlists), `FeedFilterRules` (`hide_shorts`, `blocked_keywords`, `blocked_channels`), concurrent Atom/RSS feed aggregation (`feed.rs`), `InvidiousClient`, and `YtDlpMetadataClient`.
  - Added `--local` CLI flag (`YOUTUBE_LOCAL_MODE`) and GUI Login / Settings toggle for account-free operation.
  - Added `FreeTubeDbFormat` (`.db` NDJSON) to `SubscriptionFormatRegistry` and CLI `export-subscriptions` / `import-subscriptions`.
- **Market Leader Desktop & Playback Enhancements (`youtube-gui`, `youtube-client-lib`)**:
  - Added **`Ctrl+K` Command Palette** (`ui/command_palette.rs`) with view switching, channel search, and direct YouTube URL / video ID quick actions.
  - Added **`PlaybackQueue` & Up Next Drawer** (`queue.rs`, `ui/queue_drawer.rs`) with reordering, history navigation, and repeat modes (`Off` / `All` / `One`).
  - Added **Theme Engine** (`theme.rs`) with 4 presets (`dark`, `light`, `oled`, `catppuccin`), **Distraction-Free Mode**, **DeArrow** clickbait-free titles (`dearrow.rs`), **Chapters & clickable comment timestamps** (`chapters.rs`), and **Dependency Health** probing (`check_dependency_health`).
  - Added **MPV IPC bi-directional sync** (`mpv_ipc.rs`), **Rodio playback speed presets** (`0.5x`–`2.0x`), **Rodio SponsorBlock auto-skip**, and **Pro Download Options** (`embed_subtitles`, `embed_metadata`, `sponsorblock_remove_downloads`, `proxy_url`).
- **SOLID & DRY Architectural Refactoring Across All 4 Crates (`9fbea34`, `bd984a8`)**:
  - Segregated read vs. write service traits (`VideoReader`/`VideoMutator`, `CommentReader`/`CommentWriter`, `PlaylistReader`/`PlaylistMutator`, `SubscriptionReader`/`SubscriptionMutator`, `YoutubeReadService`) and added `BackendCapabilities`, `ConfigStore` (`FsConfigStore`/`MemoryConfigStore`), `ExternalOpener` (`SystemOpener`), and segregated `Config` projections (`AuthConfig`, `DownloadConfig`, `PlaybackConfig`, `UiConfig`).
  - Decomposed `youtube-client-lib/src/utils.rs` into 6 focused submodules (`utils/{validation,formatting,persistence,library_scanner,logging,ryd}.rs`), extracted `feed_filter.rs`, `invidious.rs`, and `ytdlp_metadata.rs`, and added generic `paginate_slice` / `paginate_stream` helpers.
  - Added `PlayerCapabilities` + extensible `PlayerArgStrategy` (`MpvArgStrategy`, `VlcArgStrategy`) and `YtDlpDownloader` (`MediaDownloader`).
  - Unified GUI Rodio and MPV transport controls behind `PlaybackController` / `HybridPlaybackController` (`playback_controller.rs`), extracted `theme.rs`, `constants.rs`, and `ui/{command_palette,player_dock,queue_drawer}.rs` from `main.rs`, and added `OutputFormat` (`Table`, `Json`, `Csv`) in `youtube-client`.
  - Refactored `youtube-installer` with `cli.rs` and `PlatformIntegrator` (`WindowsPlatform`, `LinuxPlatform`, `MacOsPlatform`) while preserving its minimal dependency footprint.
- **Expanded Test Suite & Coverage Documentation (`1454ff1`, `docs/TEST_COVERAGE.md`)**:
  - Grew workspace test suite to **134 automated tests + doctest** (including headless 12-view `egui` rendering tests, CLI exhaustive formatter/command tests, and `youtube-client-lib/tests/coverage_tests.rs`), raising line coverage from `22.16%` to **55%+** and documenting metrics in `docs/TEST_COVERAGE.md`.
- **6 New CLI Subcommands (23 Total in `youtube-client`)**:
  - `export-subscriptions`: Export all user subscriptions to OPML 2.0 XML, Google Takeout CSV, or NewPipe JSON (`--format`, `--output`).
  - `import-subscriptions`: Auto-detect and import subscriptions from OPML XML, Google Takeout CSV, or NewPipe JSON (`--format`, `--file`).
  - `playlist-remove-video`: Remove a specific item from a playlist by `playlist_item_id`.
  - `playlist-update`: Update an existing playlist's title and description.
  - `library`: Scan and filter downloaded offline media files (`--dir`, `--audio-only`, `--video-only`, `--json`).
  - `history`: Inspect, limit, remove items from, or clear local watch progress history (`--limit`, `--remove`, `--clear`, `--json`).
- **Expanded CLI Search & Download Filters (`youtube-client` & `youtube-client-lib`)**:
  - Added `--order`, `--duration`, and `--type` filter flags to `youtube-client search`.
  - Added `--resolution` (`2160p`..`360p`) and `--audio-quality` (`320`..`128` kbps) flags to `youtube-client download`.
- **Offline Media Library & Watch History GUI Views (`youtube-gui`)**:
  - Added dedicated **`📁 Library` (`Alt+4`)** view (`views/library_view.rs`) with `All` / `🎵 Audio` / `🎬 Video` filter tabs, instant filename search, total storage summary, one-click `▶ Play` / `🎧 Listen`, `📂 Show in Folder`, and confirmed file deletion.
  - Added dedicated **`⏱ History` (`Alt+5`)** view (`views/history_view.rs`) displaying chronological watch history with relative timestamps (`Watched 5m ago`), progress percentage bars, search filter, `▶ Resume`, `🔄 Restart`, and confirmed history clearing.
- **GUI Search Filter Bar, Recent Search Chips & Channel Header (`youtube-gui`)**:
  - Enhanced `search_view.rs` with interactive dropdowns for Sort Order, Duration, Content Type, and Upload Date presets (`Today`, `This Week`, `This Month`, `This Year`), plus clickable **Recent Searches** pills (`🕒 Recent:`) and a `100 quota units ⓘ` awareness badge.
  - Enhanced `channel_view.rs` with a rich Channel Header card displaying avatar, `@custom_url` handle, subscriber/view/video counts, description preview, and confirmed subscribe/unsubscribe controls.
- **Video Details Enhancements & SponsorBlock Timeline Bar (`youtube-gui`)**:
  - Added selectable resolution (`📥 Download Video ▾`) and audio bitrate (`📥 Download Audio ▾`) menus in `details_view.rs` and default quality settings in `settings_view.rs`.
  - Added proportional, color-coded **SponsorBlock Timeline Visualization** with hover tooltips (`MM:SS – MM:SS`) for `sponsor`, `selfpromo`, `interaction`, `intro`, and `outro` segments.
  - Added collapsible **`📝 Video Description & Tags`** card and **`💬 Load More Comments`** pagination.
- **Jakob Nielsen's 10 Usability Heuristics Overhaul (`youtube-gui`)**:
  - Added global keyboard shortcut handling (`Alt+1..7` view switching, `Ctrl+F`/`/` search focus, `F5`/`Ctrl+R` view refresh, `Esc`/`Alt+Left` back/cancel, `Ctrl+S` save settings, `Space` audio play/pause).
  - Implemented automated plain-language error classification (`diagnose_error`) and actionable recovery banners (`render_error_banner`) with one-click `🔑 Re-authenticate`, `⚙ Open Settings`, `🔄 Retry`, and `📋 Copy Error` buttons.
  - Added two-step confirmation prompts for all destructive operations (unsubscribing, clearing all feeds, deleting offline files, clearing watch history, removing playlist items, disconnecting account, resetting quota).
  - Added `↩ Undo Dismiss (N)` stack in `🆕 New Videos` (`new_videos_view.rs`) and contextual `ⓘ` help badges (`help_badge`).
- **Zero-OAuth Public API Key & Headless Device-Code Authentication (`youtube-client-lib` & `youtube-client`)**:
  - Implemented `NoAuth` token provider and `--api-key` CLI flag for unauthenticated public queries.
  - Added `InteractiveFlowDelegate` and `--device-code` login flag for SSH and headless environments.
- **Asynchronous Pagination Streams, Batch Lookups & Disk Caching (`youtube-client-lib` & `youtube-gui`)**:
  - Implemented `stream_subscriptions`, `stream_videos`, `stream_search`, `stream_playlists`, and `stream_playlist_videos`.
  - Added `get_videos_batch` (up to 50 IDs per request), disk-backed `MetadataCache` (`cache.json`), and disk-backed GUI thumbnail caching (`thumbnails/`).
- **Security, Concurrency & Resource Hardening Across All Crates**:
  - Added strict allowlist identifier validators (`is_valid_video_id`, `is_valid_channel_id`, `sanitize_identifier`) across download, audio streaming, SponsorBlock, RSS, and MPV IPC entry points.
  - Hardened external media player launching with `--` end-of-options terminators and replaced Windows `cmd /C start` shell invocation with `rundll32.exe url.dll,FileProtocolHandler`.
  - Enforced atomic writes (`write_atomic`) and `0600` Unix permissions (`secure_sensitive_file`) for OAuth credentials in `config.json`.
  - Eliminated raw lock `.unwrap()` calls across `youtube-gui` and `youtube-client-lib` (`TtlCache`, `QuotaTracker`) and added `NaN`/bounds guards in `build_mpv_edl` and `format_table`.
  - Added recursion depth (`MAX_SCAN_DEPTH = 4`), file count (`MAX_SCANNED_FILES = 5,000`), and symlink skipping to directory scanners; capped in-memory audio, subprocess stdout/stderr, and thumbnail buffers; added automatic LRU pruning for `%TEMP%/youtube-client-audio`; and standardized pooled HTTP/IPC timeouts (`default_http_client`).
- **Comprehensive Documentation Suite Expansion (`docs/`)**:
  - Added [`docs/USABILITY_AND_SHORTCUTS.md`](docs/USABILITY_AND_SHORTCUTS.md) and [`docs/BACKUP_AND_MIGRATION.md`](docs/BACKUP_AND_MIGRATION.md), standardized all documentation filenames to `UPPERCASE.md`, and updated all guides to cover 23 CLI subcommands, 7 GUI views, and 90 automated tests.

### Fixed
- **Direct Audio Streaming (`🎧 Listen` / `PendingAction::StreamAudioDirect` in `youtube-gui`)**:
  - Fixed silent failures when streaming YouTube WebM/Opus audio by extracting and caching `rodio`-compatible `.mp3` streams (with automatic native `.m4a` fallback when `ffmpeg` is absent) into `%TEMP%/youtube-client-audio/<video_id>.mp3`.
  - Added real-time buffering percentage updates (`🎧 Buffering audio... (N%)`) and cooperative `CancellationToken` abort controls (`⏹ Cancel Audio`) in the header bar and Video Details view.
  - Added `has_active_track` state guard in `youtube-gui/src/player.rs` so the 200ms `rodio` polling timer does not prematurely clear the UI's `buffering` indicator while `yt-dlp` is extracting audio.
- **Detached Background MPV Playback Prevention (`youtube-client-lib`)**:
  - Added `--force-window=immediate` to `MpvPlayer::launch` and `CustomExecutablePlayer::launch` in `youtube-client-lib/src/player.rs` so MPV immediately opens a visible window rather than playing audio detached in the background.

## [0.2.0] - SOLID Architectural Refactoring, Release Readiness & Modern Client Suite

### Added
- **Application State & Data Path Architecture (`youtube-client-lib`)**:
  - Centralized `resolve_app_data_path(file_name)` ensuring `cleared_videos.json`, `tokencache.json`, and `youtube-client.log` are stored in standard OS application data directories (`%APPDATA%/youtube-client` on Windows, `~/.config/youtube-client` on Linux/macOS) with automatic directory creation, eliminating data loss and permission errors when launched from shortcuts or non-terminal environments.
  - Implemented `secure_sensitive_file` enforcing `0600` permissions on Unix platforms for token caches.
  - Added `serde::Serialize` derive on `Config` struct to support dynamic configuration saving.
- **Native Settings View & Account Management (`youtube-gui`)**:
  - Added dedicated `Settings` view allowing graphical configuration of preferred media player (Auto, MPV, VLC, or custom path), download destination directory, YouTube cookies browser extraction (`chrome`, `firefox`, `edge`, `brave`), and active file locations.
  - Added one-click "Sign Out & Disconnect Account" button that safely purges token cache and resets view state to Login.
- **Media Download Progress Bar & Dependency Guidance (`youtube-gui`)**:
  - Added real-time percentage parsing (`parse_progress_percentage`) and smooth `egui::ProgressBar` rendering in both feed cards and Video Details view.
  - Added actionable error detection and tooltips when `yt-dlp` is missing with setup instructions (`winget install yt-dlp` / `brew install yt-dlp`).
- **Windows Installer & Release Packaging (`dist/windows/setup.iss`)**:
  - Added complete Inno Setup Windows installer script compiling standalone `youtube-client-setup-<version>.exe` with desktop shortcut task and PATH registration.
  - Updated `.github/workflows/release.yml` to automatically build and attach Windows setup executables alongside portable zip packages.
- **Return YouTube Dislike (RYD) Public API Integration**:
  - Integrated public `returnyoutubedislikeapi.com` API in `youtube-client-lib` with non-blocking async lookup and 3s connection timeout fallback.
  - Added `dislike_count` field to `VideoDetails` model across `youtube-client-lib`, mock testing fixtures, CLI `details` command, and GUI video details panel.
  - Restored community dislike metrics and dislike count display with explanatory hover tooltip in the GUI.
- **Audio Dock Interactive Seek & Scrubber (`youtube-gui`)**:
  - Upgraded embedded Rodio audio player thread with precise timeline tracking (`position_secs`, `duration_secs`) and `Seek`/`Skip` command handling.
  - Added interactive playback scrubber slider in bottom audio dock allowing instant drag-and-drop timeline scrubbing.
  - Added `⏪ 10s` and `⏩ 10s` instant skip buttons and elapsed/total duration readout (`MM:SS / MM:SS`).
- **Persistent Window Geometry & Session Restoration (`youtube-gui` & `youtube-client-lib`)**:
  - Added `window_pos`, `window_size`, and `window_maximized` fields to `Config` with centralized `save_config`.
  - Automatically captures window client size, screen position, and maximized state during GUI interaction, with debounced background saving and instant flushing on close request or app drop.
  - Restores exact window coordinates, dimensions, and maximized state on startup with screen boundary and minimum size guardrails.
- **Persistent Playback Progress Tracking & Resume Playback (`youtube-gui` & `youtube-client-lib`)**:
  - Added `PlaybackProgress` tracking storing exact watched timestamp (`position_secs`, `duration_secs`, `updated_at`) per video ID in `%APPDATA%/youtube-client/playback_positions.json` (or `~/.config/youtube-client/playback_positions.json`) using atomic tempfile writes.
  - Embedded audio worker continuously syncs playback progress every 200ms with debounced auto-saving every 3s, instant saving on Pause, Stop, or application exit, and auto-removal upon completion.
  - Feed cards and Video Details view visually display watch progress via a red progress bar under thumbnails and a `⏱ Watched to MM:SS` badge.
  - Action buttons in both feeds and Video Details offer instant `▶ Resume (MM:SS)` or `↺ Start` controls for local audio, local video, and streaming via external players (`--start` for MPV and `--start-time` for VLC).
- **API Quota Budget Tracking & Management (`youtube-client-lib` & `youtube-gui`)**:
  - Added `QuotaTracker` accurately modeling YouTube Data API v3 unit costs (search = 100u, reads = 1u, writes = 50u) with daily UTC rollover and atomic JSON persistence to `%APPDATA%/youtube-client/api_quota.json`.
  - Automatically captures API usage in GUI client actions, logging consumption and warning against quota exhaustion.
  - Added real-time visual Quota Budget card in Settings view with a dynamic color gauge and breakdown of searches, read queries, and mutations.
- **Cross-Platform Subscription Interoperability (`youtube-client-lib` & `youtube-gui`)**:
  - Added bidirectional export and import utilities for standard OPML XML (compatible with FreeTube, NewPipe, Feedly, and RSS readers), Google Takeout CSV (`subscriptions.csv`), and NewPipe backup JSON.
  - Added one-click "Export Subscriptions to OPML" in the Settings view saving directly to the user's downloads directory.
  - Added "Import Subscriptions (OPML / CSV)" in the Settings view with automatic format detection and deduplicating channel merge into active subscriptions.
- **In-Memory Metadata & Channel Cache with TTL (`youtube-client-lib`)**:
  - Added thread-safe `MetadataCache` and `TtlCache<K, V>` providing configurable time-to-live expiration for video metadata (30m) and channel summaries (2h), slashing redundant API calls and conserving quota.
  - Integrated `MetadataCache` and `QuotaTracker` directly into `YoutubeClient` and `YoutubeClientBuilder`, enabling transparent cache lookups and automatic cost accounting.
- **Zero-Quota Public Channel RSS Feed Fallback (`youtube-client-lib` & `youtube-gui`)**:
  - Added `fetch_channel_videos_via_rss` and `parse_youtube_rss_xml` parsing YouTube's public Atom/RSS XML feeds for channel uploads with zero API keys and 0 quota units.
  - Automatic fallback in GUI channel browsing if API requests fail or quota limits are reached.
- **SOLID Architecture Phase 1: Dependency Inversion in GUI & CLI Clients (`youtube-client-lib`, `youtube-gui`, `youtube-client`)**:
  - Introduced composite `YoutubeApiService` trait combining domain service abstractions (`VideoService + SubscriptionService + PlaylistService + CommentService + Send + Sync`) with blanket implementation.
  - Introduced `YoutubeBackend` (`Live(Arc<YoutubeClient>)` vs `Mock(MockYoutubeClient)`) adapter implementing all service traits, pagination, and media downloading, enabling full Liskov substitution without runtime trait boxing.
  - Decoupled `CliContext` in `youtube-client` to vend `YoutubeBackend` and added `with_mock(...)` constructor for offline integration testing without live credentials.
  - Decoupled GUI asynchronous client actions (`get_client_async` and `spawn_client_action`) to operate on `YoutubeBackend`, with pluggable `mock_backend` injection support in `AppState`.
  - Added end-to-end integration tests verifying mock backend injection and CLI command dispatching.
- **SOLID Architecture Phase 2: Pluggable Media Players & Registry (Open/Closed Principle) (`youtube-client-lib`)**:
  - Introduced the [`MediaPlayer`](youtube-client-lib/src/player.rs) trait and [`PlayOptions`](youtube-client-lib/src/player.rs) struct, encapsulating player-specific command-line arguments, start offsets, cookies, and process logging.
  - Provided pluggable implementations for `MpvPlayer`, `VlcPlayer`, `IinaPlayer`, `CustomExecutablePlayer`, and `SystemDefaultPlayer`.
  - Introduced [`PlayerRegistry`](youtube-client-lib/src/player.rs) for prioritized player auto-discovery and extensible registration without modifying library dispatch code.
  - Refactored `launch_external_player_with_options` in `utils.rs` to delegate completely to `PlayerRegistry`, eliminating hardcoded string matching.
- **SOLID Architecture Phase 3: Pluggable Subscription Importers (Strategy Pattern) (`youtube-client-lib` & `youtube-gui`)**:
  - Introduced [`SubscriptionFormat`](youtube-client-lib/src/importers.rs) strategy trait defining format identifiers, display names, default extensions, content detection (`can_parse`), parsing, and serialization.
  - Implemented concrete strategies for [`OpmlFormat`](youtube-client-lib/src/importers.rs), [`TakeoutCsvFormat`](youtube-client-lib/src/importers.rs), and [`NewPipeJsonFormat`](youtube-client-lib/src/importers.rs).
  - Introduced [`SubscriptionFormatRegistry`](youtube-client-lib/src/importers.rs) with prioritized auto-detection and multi-format fallback.
  - Decoupled GUI `ImportSubscriptionsFile` in `main.rs` to delegate directly to `registry.import_file(&path)`, eliminating 15 lines of ad-hoc format inspection and matching.
- **SOLID Architecture Phase 4: Decomposition of GUI God Object & View Parameter Decoupling (Single Responsibility & Interface Segregation Principles) (`youtube-gui` & `youtube-client-lib`)**:
  - Decomposed the 420-line monolithic `handle_pending_action` in `youtube-gui/src/main.rs` into dedicated, modular domain handlers under [`youtube-gui/src/handlers/`](youtube-gui/src/handlers/):
    - [`auth.rs`](youtube-gui/src/handlers/auth.rs): Authentication, OAuth login trigger, and account disconnection.
    - [`navigation.rs`](youtube-gui/src/handlers/navigation.rs): View routing, history back-navigation, and view state initialization.
    - [`playback.rs`](youtube-gui/src/handlers/playback.rs): Embedded Rodio audio dispatch, external player launching, and browser URL opening.
    - [`download.rs`](youtube-gui/src/handlers/download.rs): Asynchronous media downloading via `yt-dlp` and progress tracking.
    - [`settings.rs`](youtube-gui/src/handlers/settings.rs): Settings persistence and runtime directory synchronization.
    - [`library.rs`](youtube-gui/src/handlers/library.rs): Subscriptions, channels, playlists, video details, comments, ratings, and OPML/CSV/JSON imports/exports.
  - Replaced the 12-parameter function signature of `render_details_view` with a cohesive [`VideoDetailsContext`](youtube-gui/src/views/details_view.rs), eliminating parameter sprawl and adhering to Interface Segregation.
  - Derived `PartialEq` and `Eq` across core models ([`Video`](youtube-client-lib/src/models/video.rs), [`Subscription`](youtube-client-lib/src/models/subscription.rs), [`Playlist`](youtube-client-lib/src/models/playlist.rs), [`Comment`](youtube-client-lib/src/models/comment.rs)) in `youtube-client-lib` for model consistency.
  - Re-exported `utils` at `youtube-client-lib` crate root.
- **SOLID Architecture Phase 5: CLI Output Formatting & Command Handler Decoupling (Open/Closed & Single Responsibility Principles) (`youtube-client` & `youtube-client-lib`)**:
  - Introduced [`OutputFormatter<T>`](youtube-client/src/formatters.rs) trait in `youtube-client/src/formatters.rs` defining clean contracts for rendering individual items, lists, and paginated pages with continuation tokens.
  - Implemented pluggable format strategies:
    - [`JsonFormatter`](youtube-client/src/formatters.rs): Generic pretty-printed JSON serialization for any `serde::Serialize` model.
    - [`CsvFormatter`](youtube-client/src/formatters.rs): RFC-4180 compliant CSV output with escaping for `Video`, `Subscription`, `Playlist`, and `Comment`.
    - [`TableFormatter`](youtube-client/src/formatters.rs): Aligned tabular layouts and cards for `Video`, `Subscription`, `Playlist`, `Comment`, `VideoDetails`, and `ChannelDetails`.
  - Added pure string table formatter [`format_table`](youtube-client-lib/src/utils.rs) in `youtube-client-lib/src/utils.rs` separating formatting from terminal stdout printing.
  - Refactored CLI commands (`subscriptions`, `videos`, `search`, `details`, `channel`, `comments`, `playlists`) to delegate rendering to formatters via `select_formatter`, reducing command boilerplate and isolating terminal presentation from API queries.
  - Added unit test suite covering JSON, CSV, Table, and paginated rendering strategies.
- **CI Hygiene & Build Reproducibility**:
  - Resolved clippy dead code error in `youtube-installer/src/prompt.rs`.
  - Fixed code formatting in `youtube-installer/src/platform.rs`.
  - Committed `Cargo.lock` to ensure deterministic builds across platforms.

## [0.1.3] - Professional Product Polish, Standalone Installer & Release Automation

### Added
- **Multi-Platform CI/CD & GitHub Release Automation**:
  - Added `.github/workflows/ci.yml` matrix checking `ubuntu-latest`, `windows-latest`, and `macos-latest` with `cargo test`, `cargo fmt --check`, and `cargo clippy -- -D warnings`.
  - Added `.github/workflows/release.yml` automating binary packaging, SHA256 checksum generation, and GitHub Release deployment on `v*` tag pushes.
- **Standalone Installer & Windows System Integration (`youtube-installer`)**:
  - Pre-built binary detection allowing non-developer end users to install immediately from downloaded zip releases without requiring `cargo` or Rust.
  - Windows "Add/Remove Programs" registration in `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\YouTubeClient` with custom icon, publisher, version, and clean uninstaller string.
  - Local installation of uninstaller utility (`youtube-installer.exe`) in installation directory.
- **CLI Shell Auto-Completions (`youtube-client`)**:
  - Added `completions` subcommand supporting `bash`, `zsh`, `fish`, `powershell`, and `elvish` via `clap_complete`.
- **Desktop GUI UX Polish (`youtube-gui`)**:
  - Non-intrusive in-app toast notification banner providing real-time feedback for media streaming, player fallbacks, downloads, and user actions.
  - Persistent volume configuration and muted state.
  - Complete elimination of console window and console trace leakage.
- **Code Quality & Ergonomics**:
  - Resolved all 85+ Clippy warnings across the entire workspace, reaching zero-warning strict hygiene with `-D warnings`.
  - Boxed large error variants in `YoutubeError` to reduce enum size and optimize `Result` stack usage.

## [0.1.2] - Complete Feature Set Implementation & Comprehensive Documentation Suite

### Added
- **Extended YouTube API V3 Models & Core Library (`youtube-client-lib`)**:
  - `VideoDetails`: Comprehensive model with engagement metrics (view count, like count, comment count), ISO 8601 duration parser (`parse_iso8601_duration`), formatted duration (`format_duration`), and topic tags.
  - `ChannelDetails`: Channel profile model with subscriber count, total video count, and cumulative view counts.
  - `fetch_video_details(&self, video_id: &str)` on `YoutubeClient` and `VideoService`.
  - `get_channel_details(&self, channel_id: &str)` on `YoutubeClient`.
  - `post_comment(&self, video_id: &str, text: &str)` on `YoutubeClient` and `CommentService`.
  - `delete_playlist(&self, playlist_id: &str)` on `YoutubeClient` and `PlaylistService`.
  - Full mock support in `MockYoutubeClient` for all new services and endpoints.
- **CLI Feature Expansion (`youtube-client`)**:
  - `details <VIDEO_ID>`: Display comprehensive video statistics and engagement metrics with `--json` option.
  - `channel <CHANNEL_ID>`: Display channel subscriber, video, and view count metrics with `--json` option.
  - `comments <VIDEO_ID>`: List top-level video comments with author details and like counts.
  - `comment-post <VIDEO_ID> <TEXT>`: Interactive and headless posting of comments to YouTube videos.
  - `subscribe <CHANNEL_ID>` and `unsubscribe <SUBSCRIPTION_ID>`: Direct channel subscription management.
  - `playlist-create <TITLE> [--description <DESC>]`: Direct creation of custom YouTube playlists.
  - `playlist-delete <PLAYLIST_ID>`: Removal of custom playlists with confirmation prompt and `-y` flag.
  - 8 new automated integration tests covering all added CLI subcommands.
- **Native GUI Enhancements (`youtube-gui`)**:
  - `VideoDetails` view enriched with statistics badges (views, likes, comments, duration), clickable channel link navigating to channel feed, and interactive comment submission form.
  - `Playlists` view upgraded with "➕ Create New Playlist" inline form and per-playlist "🗑 Delete" button.
  - `Subscriptions` view upgraded with real-time channel title & ID filter search box.
  - Audio playback panel upgraded with volume slider (`0%` to `100%`) and quick mute/unmute toggle.
- **Installer & Environment Lifecycle (`youtube-installer`)**:
  - `--verify` flag to validate binary integrity, executable status, and global configuration setup.
  - `--uninstall` flag to cleanly remove binaries, Start Menu shortcuts, desktop entries, and user PATH modifications.

## [0.1.1] - Quality Attributes Architecture Refactor

This milestone refactored the entire workspace to implement the **10 Attributes of a Well-Written Software Library & System**:

### Added
- **API Ergonomics & Types (`youtube-client-lib`)**:
  - Strongly typed `Rating` enum (`Like`, `Dislike`, `None`) with `FromStr` and `Display` implementations.
  - Generic `Page<T>` pagination model with `.has_more()`, `.len()`, `.is_empty()`, and helper constructors.
  - `YoutubeClientBuilder` fluent builder pattern for configuring credentials, scopes, and custom OAuth delegates.
  - `DownloadFormat` enum (`Mp4`, `Mp3`, `BestAudio`, `Custom(String)`) and `DownloadOptions` struct for fine-grained media downloads.
  - Granular `YoutubeError` enum with specialized error variants (`Auth`, `Api`, `Network`, `RateLimit`, `Download`, `Io`, `Json`, `InvalidInput`).
  - Unit test mocking harness `MockYoutubeClient` implementing `VideoService`, `PlaylistService`, `SubscriptionService`, `CommentService`, and `MediaDownloader`.
- **Reliability & Resilience**:
  - `retry_api_call` with exponential backoff, randomized jitter, and quota-exceeded detection.
  - Atomic JSON file writing via temporary file replacement (`write_json_atomically`) to prevent corruption from abrupt terminations or power loss.
  - Hardened filename sanitization protecting against Windows reserved device names (`CON`, `PRN`, `AUX`, `NUL`, `COM1-9`, `LPT1-9`), CLI injection flags (leading dashes), Unicode length limits, and null bytes.
- **Cross-Platform Support**:
  - Standardized configuration directories across macOS (`~/Library/Application Support`), Linux (`$XDG_CONFIG_HOME`), and Windows (`APPDATA`).
  - Cross-platform media player path detection (`#[cfg(target_os)]`) supporting Windows (`mpv.exe`, `vlc.exe`), macOS (`/Applications/VLC.app`), and Linux (`/usr/bin/mpv`, `/usr/bin/vlc`).
- **Performance & UI Responsiveness (`youtube-gui`)**:
  - Texture LRU cache with eviction tracking (`VecDeque`) to prevent unbounded VRAM growth.
  - Eliminated unconditional 60 FPS state vector clones in `eframe::update()`, replacing with on-demand view state extraction and poisoned lock recovery.
- **CLI Client Overhaul (`youtube-client`)**:
  - Expanded command suite with `search`, `rate`, and `playlists` subcommands.
  - Added `--json` flag to `subscriptions`, `videos`, `search`, and `playlists` for shell piping and scripting.
  - Added `--all` exhaustive pagination and `--page-token` resumption tokens.
  - Added `DownloadFormat` options (`--format mp3|mp4|bestaudio`), quality constraints, and custom yt-dlp arguments.
  - Encapsulated command arguments into `CliContext` with `YoutubeClientBuilder` integration.
  - Added automated CLI integration test suite (`tests/cli_tests.rs`) with `clap::Command::debug_assert`.
- **GUI & Installer Improvements**:
  - Moved media downloads scanning in `youtube-gui` to a background task, ensuring sub-16ms startup latency.
  - Hardened `youtube-installer` with pre-flight `cargo` detection and unattended mode (`--yes` / `-y` and `--target-dir`).
- **Modular Library Architecture**:
  - Decomposed the 994-line monolithic `youtube-client-lib/src/lib.rs` into focused modules: `client`, `builder`, `download`, `audio`, `retry`, `error`, `models`, `traits`, `utils`, `config`, and `testing`.
  - Converted `youtube-client-lib` default features to `[]` (opt-in), reducing compile times and unnecessary dependencies for headless consumers.
- **Removed**:
  - Dead dependency `rusty_ytdl = "0.7.4"` removed from workspace root and crates, eliminating redundant compilation overhead.
