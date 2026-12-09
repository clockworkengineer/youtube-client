# Workspace Test Coverage Report (`youtube-client`)

This document records the measured code coverage across all four workspace crates (`youtube-client-lib`, `youtube-client`, `youtube-gui`, and `youtube-installer`) using `cargo-llvm-cov` (`llvm-tools-preview`).

---

## 1. Executive Summary & Progression

| Metric | Baseline (Before Expansion) | After Pass 1 (Lib, CLI & Views) | After Coverage Pass 2 | **Current (Post-DRY & SOLID)** | Total Improvement |
| :--- | :---: | :---: | :---: | :---: | :---: |
| **Line Coverage** | `22.16%` (3,991 / 18,013) | `47.42%` (8,711 / 18,369) | `54.80%` (10,253 / 18,711) | **`55.35%`** (10,300 / 18,608) | **+33.19%** (2.50×) |
| **Function Coverage** | `28.73%` (518 / 1,803) | `55.41%` (1,004 / 1,812) | `61.70%` (1,121 / 1,817) | **`61.18%`** (1,166 / 1,906) | **+32.45%** |
| **Region Coverage** | `24.04%` (6,049 / 25,161) | `48.06%` (12,328 / 25,651) | `55.55%` (14,446 / 26,007) | **`55.63%`** (14,492 / 26,051) | **+31.59%** |

* **Quality Gate:** All **134 workspace tests + 1 doc-test** pass (`0` failures) and `cargo clippy --workspace --all-targets -- -D warnings` passes with `0` warnings.
* **100% Line Coverage Modules (16+ files):** `auth/mod.rs`, `error.rs`, `feed_filter.rs`, `models/page.rs`, `models/rating.rs`, `models/search_filter.rs`, `models/video.rs`, `utils/formatting.rs`, `handlers/navigation.rs`, `youtube-installer/src/cli.rs`, and CLI commands `channel.rs`, `details.rs`, `playlist_manage.rs`, `playlists.rs`, `rate.rs`, `search.rs`, `videos.rs`.

---

## 2. How to Reproduce Coverage Locally

Install `cargo-llvm-cov` and `llvm-tools-preview` once:
```bash
rustup component add llvm-tools-preview
cargo install cargo-llvm-cov
```

Run summary, HTML, or LCOV reports:
```bash
# Terminal per-file summary
cargo llvm-cov --workspace --summary-only

# Interactive HTML report (opens in browser)
cargo llvm-cov --workspace --html --open

# Export LCOV for CI / IDE gutters
cargo llvm-cov --workspace --lcov --output-path lcov.info
```

---

## 3. Per-Crate & Per-File Line Coverage Breakdown

### 3.1 `youtube-client-lib` (Core Library)

| Source File | Line Cover | Function Cover | Notes |
| :--- | :---: | :---: | :--- |
| `src/auth/mod.rs` | **100.00%** | 100.00% | `NoAuth` token provider |
| `src/error.rs` | **100.00%** | 100.00% | All `YoutubeError` variants & conversions |
| `src/models/page.rs` | **100.00%** | 100.00% | Pagination helpers |
| `src/models/rating.rs` | **100.00%** | 100.00% | `FromStr`, `Display`, `as_api_str` |
| `src/models/search_filter.rs` | **100.00%** | 100.00% | `SearchOrder`, `DurationFilter`, `SearchType` |
| `src/models/video.rs` | **100.00%** | 100.00% | `Video::new` |
| `src/lib.rs` | **97.88%** | 100.00% | Core crate exports & integration tests |
| `src/models/video_details.rs` | **97.73%** | 100.00% | ISO 8601 duration parsing & formatting |
| `src/chapters.rs` | **96.26%** | 100.00% | Chapter & inline timestamp parsing |
| `src/local_store.rs` | **96.09%** | 88.52% | Subscriptions, groups, Watch Later, filter rules |
| `src/dearrow.rs` | **95.52%** | 100.00% | DeArrow JSON parsing & validation |
| `src/queue.rs` | **93.06%** | 95.83% | Unified playback queue & repeat modes |
| `src/testing/mod.rs` | **90.48%** | 89.80% | `MockYoutubeClient` |
| `src/quota.rs` | **88.73%** | 73.33% | Daily UTC quota tracking & persistence |
| `src/sponsorblock.rs` | **85.38%** | 81.82% | SponsorBlock EDL builder & categories |
| `src/cache.rs` | **85.16%** | 74.51% | TTL & disk metadata cache |
| `src/importers.rs` | **82.98%** | 78.21% | OPML, Takeout CSV, NewPipe JSON, FreeTube DB |
| `src/rss.rs` | **81.65%** | 43.75% | Atom/RSS XML parser |
| `src/utils/{formatting,validation,persistence,library_scanner,logging,ryd}.rs` | **~80%+** | ~70%+ | Decomposed SRP utility submodules (`formatting.rs` at 100%) |
| `src/feed_filter.rs` | **100.00%** | 100.00% | `FeedFilterRules::should_hide` |
| `src/invidious.rs` / `src/ytdlp_metadata.rs` | *extracted* | *extracted* | Extracted `LocalPrivacyBackend` collaborators (`yt-dlp` JSON parsers tested) |
| `src/backend.rs` | **71.94%** | 88.60% | `YoutubeBackend` (`Local` & `Mock`) |
| `src/retry.rs` | **71.05%** | 100.00% | HTTP 403 quota & 503 exponential backoff retry |
| `src/feed.rs` | **70.37%** | 83.33% | Concurrent zero-quota RSS aggregator |
| `src/mpv_ipc.rs` | **70.00%** | 72.00% | Pipe path sanitization & IPC error paths |
| `src/config.rs` | **66.85%** | 87.10% | Multi-tier config resolution & serialization |
| `src/download.rs` | **64.78%** | 76.36% | Progress/ETA/speed parsing & `DownloadOptions` |
| `src/builder.rs` | **52.89%** | 70.00% | `YoutubeClientBuilder` fluent setters |
| `src/player.rs` | **52.72%** | 64.62% | `PlayerRegistry` & player adapters |
| `src/local_backend.rs` | **49.78%** | 49.22% | Local mode CRUD & `yt-dlp` JSON parsers |
| `src/client.rs` | `8.84%` | 10.40% | Live Google YouTube Data API v3 HTTP/OAuth calls |
| `src/audio.rs` / `src/auth/delegate.rs` | `0.00%` | 0.00% | Live Rodio device & OAuth browser redirect delegates |

### 3.2 `youtube-client` (CLI)

| Source File | Line Cover | Function Cover | Notes |
| :--- | :---: | :---: | :--- |
| `src/commands/channel.rs` | **100.00%** | 100.00% | Table & JSON execution via mock |
| `src/commands/details.rs` | **100.00%** | 100.00% | Table & JSON execution via mock |
| `src/commands/playlist_manage.rs` | **100.00%** | 100.00% | Create, update, remove-video, delete |
| `src/commands/playlists.rs` | **100.00%** | 100.00% | List playlists & playlist videos |
| `src/commands/rate.rs` | **100.00%** | 100.00% | Like/dislike/none rating |
| `src/commands/search.rs` | **100.00%** | 100.00% | Filtered search (table & JSON) |
| `src/commands/videos.rs` | **100.00%** | 100.00% | Channel uploads (table & JSON) |
| `src/commands/comments.rs` | **93.94%** | 100.00% | List & post comments |
| `src/commands/history.rs` | **91.18%** | 40.00% | List, remove, clear watch history |
| `src/commands/subscriptions.rs` | **89.74%** | 100.00% | Paged & `--all` streaming |
| `src/formatters.rs` | **85.43%** | 74.00% | `TableFormatter`, `CsvFormatter`, `JsonFormatter` |
| `src/commands/library.rs` | **77.78%** | 75.00% | Audio/video/all offline library listing |
| `src/commands/subscription_manage.rs` | **68.52%** | 50.00% | Subscribe, unsubscribe, OPML/CSV/JSON import/export |
| `src/commands/context.rs` | `33.33%` | 60.00% | Mock & LocalPrivacyBackend context resolution |
| `src/commands/download.rs` / `login.rs` / `play.rs` | `0.00%` | 0.00% | Live subprocess / browser OAuth entry points |

### 3.3 `youtube-gui` (Desktop GUI)

| Source File | Line Cover | Function Cover | Notes |
| :--- | :---: | :---: | :--- |
| `src/handlers/navigation.rs` | **100.00%** | 100.00% | All navigation & library refresh actions |
| `src/types.rs` | **97.14%** | 91.67% | `AppState`, LRU thumbnail eviction, history stack |
| `src/handlers/mod.rs` | **92.31%** | 100.00% | Top-level action dispatcher |
| `src/handlers/library.rs` | **86.27%** | 66.67% | Subscriptions, feeds, playlists, details, OPML |
| `src/views/about_view.rs` | **84.00%** | 78.57% | Headless `egui` render |
| `src/views/settings_view.rs` | **79.51%** | 91.04% | Headless render + `reset_to_defaults` |
| `src/views/subscriptions_view.rs` | **75.50%** | 78.57% | Loading, error, populated, filtered renders |
| `src/handlers/download.rs` | **71.43%** | 100.00% | Single, cancel, and playlist batch downloads |
| `src/views/library_view.rs` | **70.08%** | 88.89% | Offline MP3/MP4 rendering |
| `src/views/playlists_view.rs` | **70.04%** | 85.71% | Headless render |
| `src/views/new_videos_view.rs` | **66.01%** | 85.71% | Loading, populated, undo & cleared count |
| `src/views.rs` | **65.65%** | 89.29% | Video cards across all `DownloadStatus` states |
| `src/views/playlist_videos_view.rs` | **64.00%** | 60.00% | Batch download & video list render |
| `src/views/channel_view.rs` | **61.70%** | 87.50% | Channel stats & uploads render |
| `src/actions.rs` | **57.85%** | 61.94% | Async `MockYoutubeClient` action tasks |
| `src/views/history_view.rs` | **57.48%** | 59.09% | Rich watch history metadata render |
| `src/views/login_view.rs` | **48.94%** | 57.14% | OAuth & Local Privacy Mode login render |
| `src/views/details_view.rs` | **46.31%** | 65.12% | DeArrow, SponsorBlock, Chapters, Comments |
| `src/views/search_view.rs` | **43.30%** | 41.18% | Filters & recent search chips render |
| `src/main.rs` | `37.99%` | 23.33% | Theme engine & tests (`eframe::run_native` excluded) |
| `src/player.rs` | `0.00%` | 0.00% | Hardware Rodio audio output thread |

### 3.4 `youtube-installer`

| Source File | Line Cover | Function Cover | Notes |
| :--- | :---: | :---: | :--- |
| `src/cli.rs` | **100.00%** | 100.00% | CLI mode & `--target-dir` argument parsing |
| `src/prompt.rs` | `24.14%` | 50.00% | Linux default install dir resolution |
| `src/config_writer.rs` | `19.57%` | 50.00% | Global config directory path resolution |
| `src/platform.rs` | `8.80%` | 26.32% | `PlatformIntegrator` selection & PATH export formatting |
| `src/builder.rs` / `src/main.rs` | `0.00%` | 0.00% | Live `cargo build --release` & interactive CLI |

---

## 4. Test Suite Inventory (134 Tests + 1 Doc-Test)

* `youtube-client-lib/src/*.rs`: 55 unit tests (cache, chapters, dearrow, download, feed, importers, local_backend, local_store, mpv_ipc, player, queue, quota, rss, sponsorblock, config, backend).
* `youtube-client-lib/tests/coverage_tests.rs`: 19 comprehensive offline library tests (models, errors, retry 403/503, builder, `NoAuth`, local backend, player registry, MPV IPC error paths, DRY utils/pagination, SOLID capabilities/`MemoryConfigStore`/`Config` projections/`PlayerCapabilities`).
* `youtube-client-lib/tests/utils.rs`: 14 utility, history, URL extraction, and directory bound tests.
* `youtube-client-lib/tests/sanitization_tests.rs`: 5 security & Windows reserved filename tests.
* `youtube-client-lib/tests/pagination_tests.rs`: 3 async stream pagination tests.
* `youtube-client/src/formatters.rs`: 4 unit tests (`TableFormatter`, `JsonFormatter`, `CsvFormatter`).
* `youtube-client/tests/cli_tests.rs`: 19 clap CLI argument parsing & mock injection tests.
* `youtube-client/tests/command_coverage_tests.rs`: 3 exhaustive CLI command & formatter execution tests.
* `youtube-gui/src/main.rs` & `views.rs`: 6 unit, headless `egui` 12-view rendering, async `MockYoutubeClient` action, and domain handler tests.
* `youtube-installer`: 5 CLI parsing, `PlatformIntegrator`, prompt, and config directory tests.
* Doc-tests: 1 executable quickstart test in `youtube-client-lib/src/lib.rs`.

---

## 5. Remaining Uncovered Boundaries & Path Toward 85%+

The remaining uncovered lines are primarily live external I/O, OS, and hardware boundaries:
1. **Google YouTube Data API v3 HTTP/OAuth (`youtube-client-lib/src/client.rs`):** Requires injecting a mock `hyper` connector or local HTTP test server (`wiremock`) to simulate YouTube Data API JSON responses.
2. **External Subprocess & IPC Streams (`youtube-gui/src/handlers/playback.rs`, `youtube-client-lib/src/download.rs`, `mpv_ipc.rs`):** Requires a trait-abstracted process runner / in-memory named pipe mock to test live `yt-dlp` and MPV IPC polling loops.
3. **Hardware Audio Engine (`youtube-gui/src/player.rs`, `youtube-client-lib/src/audio.rs`):** Requires abstracting `rodio::DeviceSinkBuilder` behind a mockable audio sink trait so playback/seek/SponsorBlock skip loops can run without a physical sound card.
4. **OS Installer Operations (`youtube-installer`):** Requires abstracting Windows Registry / shortcut creation and `cargo` invocation behind an `OsEnvironment` trait.
