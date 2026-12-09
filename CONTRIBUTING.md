# Contributing to `youtube-client`

Thank you for your interest in contributing! This repository is a 4-crate Rust workspace (`edition = "2024"`, MSRV **Rust 1.85+**):

- `youtube-client-lib` — Core async library (YouTube Data API v3, Local Privacy Mode, RSS, Invidious, yt-dlp, SponsorBlock, DeArrow, Chapters, Queue, MPV IPC, Rodio audio)
- `youtube-client` — Command-line interface (`clap`)
- `youtube-gui` — Cross-platform desktop GUI (`eframe` / `egui`)
- `youtube-installer` — Standalone zero-library-dependency cross-platform installer

For full environment setup, mocking patterns, and test suite architecture, see [docs/DEVELOPMENT_AND_TESTING.md](docs/DEVELOPMENT_AND_TESTING.md) and [docs/SOLID_ARCHITECTURE.md](docs/SOLID_ARCHITECTURE.md).

---

## Prerequisites

- **Rust 1.85+** (`rustup update stable`)
- **Optional runtime tools** (for live streaming/download integration): `yt-dlp`, `ffmpeg`, `mpv` (or `vlc`)
- **Optional coverage tool:** `cargo install cargo-llvm-cov` + `rustup component add llvm-tools-preview`

---

## Architectural Guidelines

1. **Keep `youtube-installer` lightweight:** Do **not** add `youtube-client-lib` or heavy crates to `youtube-installer/Cargo.toml` — it intentionally stays minimal (`anyhow` + `serde_json`) to keep the release binary ~483 KB.
2. **Follow SOLID & DRY principles:**
   - Program against segregated traits (`VideoReader`, `VideoMutator`, `ConfigStore`, `MediaDownloader`, `MediaPlayer`, `PlaybackController`, `PlatformIntegrator`).
   - Reuse shared primitives in `youtube-client-lib/src/utils/` (`formatting`, `validation`, `persistence`, `library_scanner`, `logging`, `ryd`) and `youtube-client-lib/src/models/page.rs` (`paginate_slice`, `paginate_stream`).
   - Never call `load_config()` synchronously inside a 60fps `egui` render loop — read cached snapshots from `AppState`.
3. **Preserve `config.json` backwards compatibility:** All new fields on `Config` must be `Option<T>` (or `#[serde(default)]`) so existing user configurations load cleanly without migration.
4. **Use relative links in documentation:** Never commit machine-specific absolute `file:///` paths in Markdown files.

---

## Pull Request Verification Gate

Before opening a pull request, run the full workspace verification gate and ensure every command passes with **zero warnings and zero failures**:

```bash
# 1. Code formatting
cargo fmt --all -- --check

# 2. Strict linting across all targets (libs, bins, examples, tests)
cargo clippy --workspace --all-targets -- -D warnings

# 3. Full unit, integration, headless GUI, and doc test suite
cargo test --workspace

# 4. Rustdoc link & build verification
cargo doc --workspace --no-deps
```

When adding new features or bug fixes, include unit or integration tests using `MockYoutubeClient` / `MemoryConfigStore` and update relevant docs under `docs/` and `CHANGELOG.md`.
