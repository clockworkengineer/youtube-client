# Developer & Testing Guide (v0.4.0)

This guide provides setup instructions, testing conventions, mocking architectures, static analysis requirements, and CI guidelines for developers contributing to the `youtube-client` workspace.

---

## Table of Contents

1. [Development Environment Setup](#development-environment-setup)
2. [Building the Workspace](#building-the-workspace)
3. [Testing Strategy & Test Suites](#testing-strategy--test-suites)
   - [Overview of the 134+ Passing Tests](#overview-of-the-134-passing-tests)
   - [In-Memory Mocking & `YoutubeBackend` Injection](#in-memory-mocking--youtubebackend-injection)
   - [OutputFormatter Testing](#outputformatter-testing)
   - [GUI Usability & State Unit Testing](#gui-usability--state-unit-testing)
4. [Static Analysis & Code Quality](#static-analysis--code-quality)
5. [SOLID & Usability Contribution Standards](#solid--usability-contribution-standards)
6. [Documentation Generation](#documentation-generation)

---

## Development Environment Setup

### Required Tools
* **Rust Toolchain:** Stable **1.85+** (Edition 2024, `rustup default stable`).
* **Components:** `rustfmt` and `clippy`:
  ```bash
  rustup component add rustfmt clippy
  ```

### Optional Runtime Dependencies
* `yt-dlp`: Needed for manual end-to-end media download and `🎧 Listen` audio extraction verification.
* `ffmpeg`: Used by `yt-dlp` for MP3 transcoding and high-resolution video/audio container muxing (when absent, `🎧 Listen` automatically falls back to native `.m4a`).
* `mpv` / `vlc`: For verifying external video player integration.

---

## Building the Workspace

Build all crates in debug mode:
```bash
cargo build --workspace
```

Build individual crate targets:
```bash
cargo build -p youtube-client-lib
cargo build -p youtube-client
cargo build -p youtube-gui
cargo build -p youtube-installer
```

---

## Testing Strategy & Test Suites

The workspace employs an exhaustive testing hierarchy combining isolated unit tests, in-memory simulated mocks, end-to-end CLI command parser validations, GUI state/usability tests, and format serialization tests.

### Overview of the 134+ Passing Tests

The test matrix consists of **134 automated tests + 1 doc-test** with **0 network or live credential dependencies** (see [Test Coverage Report](TEST_COVERAGE.md) for the complete per-file `cargo-llvm-cov` breakdown):

* **`youtube-client-lib` Unit & Integration Tests (96 tests):**
  - 55 unit tests covering `QuotaTracker`, `TtlCache` / `MetadataCache`, `PlayOptions` & `PlayerRegistry`, `SubscriptionFormatRegistry` (OPML, Takeout CSV, NewPipe JSON, FreeTube `.db`), `sponsorblock`, `dearrow`, `chapters`, `queue`, `feed`, `local_store`, `local_backend`, `rss`, `mpv_ipc`, `download`, `retry`, and `config`.
  - 19 integration tests in `tests/coverage_tests.rs` (including SOLID `BackendCapabilities`, `MemoryConfigStore`, `Config` projections, `PlayerCapabilities`, `paginate_slice`, and shared `utils/*` helpers), 14 in `tests/utils.rs`, 5 in `tests/sanitization_tests.rs`, and 3 in `tests/pagination_tests.rs`.
* **`youtube-client` CLI Tests (26 tests):**
  - 4 formatter unit tests (`TableFormatter`, `JsonFormatter`, `CsvFormatter`, `OutputFormat`).
  - 19 CLI parser & mock execution tests (`tests/cli_tests.rs`) + 3 exhaustive command/local-mode coverage tests (`tests/command_coverage_tests.rs`).
* **`youtube-gui` Unit & Headless Render Tests (6 tests):**
  - Headless rendering of all **12 GUI views** via `egui::Context::run`, full domain handler dispatch, async mock action tests, `AppState` & theme tests, `diagnose_error`, and progress parsing.
* **`youtube-installer` Unit Tests (5 tests):**
  - CLI argument parsing (`cli.rs`), `PlatformIntegrator` selection, Linux shell `PATH` export line, global config dir, and default install dir resolution.
* **Doc-tests (1 test):**
  - Executable quickstart verification in `youtube-client-lib/src/lib.rs`.

Run all tests across the workspace:
```bash
cargo test --workspace
```

---

### In-Memory Mocking & `YoutubeBackend` Injection

`youtube-client-lib` provides [`MockYoutubeClient`](../youtube-client-lib/src/testing/mod.rs), an in-memory test double implementing `YoutubeApiService`.

#### Testing CLI Commands with Mock Backend
You can test CLI commands end-to-end without network access using `CliContext::with_mock`:

```rust
use youtube_client::commands::{CliContext, execute_subscribe, execute_rate};
use youtube_client_lib::MockYoutubeClient;
use youtube_client_lib::models::Rating;

#[tokio::test]
async fn test_cli_mock_execution() {
    let mock = MockYoutubeClient::new();
    let ctx = CliContext::with_mock(mock.clone());

    // Execute subscribe subcommand
    execute_subscribe(&ctx, "UC_rust_lang".to_string()).await.unwrap();
    assert_eq!(mock.subscriptions.lock().unwrap().len(), 1);

    // Execute rate subcommand
    execute_rate(&ctx, "video_999".to_string(), Rating::Like).await.unwrap();
    assert_eq!(
        mock.video_ratings.lock().unwrap().get("video_999"),
        Some(&"like".to_string())
    );
}
```

#### Testing GUI State with Mock Backend
In `youtube-gui`, inject the mock backend directly into `AppState`:
```rust
let mock = MockYoutubeClient::new();
let state = AppState::with_mock_backend(mock);
assert!(state.backend.is_mock());
```

---

### OutputFormatter Testing

Formatters implement the [`OutputFormatter<T>`](../youtube-client/src/formatters.rs) trait, allowing pure string assertion tests without stdout capture:

```rust
use youtube_client::formatters::{OutputFormatter, TableFormatter};
use youtube_client_lib::models::Video;

#[test]
fn test_video_table_formatter() {
    let video = Video {
        id: "vid_1".to_string(),
        title: "Test".to_string(),
        description: "Desc".to_string(),
        published_at: "2026-01-01".to_string(),
        thumbnail_url: "http://thumb.jpg".to_string(),
        channel_title: "Rust".to_string(),
        channel_id: Some("UC_rust".to_string()),
        playlist_item_id: None,
    };

    let formatter = TableFormatter;
    let table = formatter.format_list(&[video]);
    assert!(table.contains("Index"));
    assert!(table.contains("Title"));
    assert!(table.contains("Video ID"));
}
```

---

### GUI Usability & State Unit Testing

Usability helpers in [`youtube-gui/src/views.rs`](../youtube-gui/src/views.rs) and state transitions in [`youtube-gui/src/types.rs`](../youtube-gui/src/types.rs) are pure functions testable without launching an OpenGL/winit window:

```rust
use youtube_gui::views::{diagnose_error, format_bytes};

#[test]
fn test_error_diagnosis_and_bytes() {
    let diag = diagnose_error("HTTP 403 Forbidden: quotaExceeded");
    assert!(diag.summary.to_lowercase().contains("quota"));
    assert_eq!(format_bytes(1_572_864), "1.5 MB");
}
```

---

## Static Analysis & Code Quality

### Code Formatting
Ensure all files adhere to `rustfmt` style standards:
```bash
cargo fmt --all -- --check
```

Auto-format all code:
```bash
cargo fmt --all
```

### Linter (Clippy)
All PRs and workspace builds enforce **zero warnings** with `-D warnings`:
```bash
cargo clippy --workspace --all-targets -- -D warnings
```

---

## SOLID & Usability Contribution Standards

When adding new features or refactoring existing modules:
1. **Single Responsibility (SRP):** Keep domain handlers focused. Place new UI actions into [`youtube-gui/src/handlers/`](../youtube-gui/src/handlers/) and new views into [`youtube-gui/src/views/`](../youtube-gui/src/views/), not in `main.rs`.
2. **Open/Closed (OCP):**
   - Add new media players by implementing [`MediaPlayer`](../youtube-client-lib/src/player.rs).
   - Add new subscription file formats by implementing [`SubscriptionFormat`](../youtube-client-lib/src/importers.rs).
   - Add new terminal formats by implementing [`OutputFormatter<T>`](../youtube-client/src/formatters.rs).
3. **Liskov Substitution (LSP):** Ensure any new operations added to `YoutubeApiService` are implemented identically by both `YoutubeClient` and `MockYoutubeClient`.
4. **Interface Segregation (ISP):** Group view rendering data into cohesive context objects (like `VideoDetailsContext`).
5. **Dependency Inversion (DIP):** Consumer crates must depend on `YoutubeBackend` or service traits, never on concrete Google API network structs.
6. **Jakob Nielsen's 10 Usability Heuristics:** Any new GUI destructive action must include a two-step confirmation flag in `AppState`, long-running tasks must show progress and support cancellation where applicable, and errors must route through `render_error_banner` (see [`docs/USABILITY_AND_SHORTCUTS.md`](USABILITY_AND_SHORTCUTS.md)).

---

## Documentation Generation

Build complete HTML documentation with `rustdoc`:
```bash
cargo doc --workspace --no-deps --open
```

Ensure all doc comments compile cleanly and intra-doc links resolve without warnings.
