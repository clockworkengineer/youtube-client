# Local Privacy Mode (Zero-Account, Zero-Quota Operation)

**Local Privacy Mode** lets you use `youtube-client` (CLI) and `youtube-gui` (desktop app) **without a Google account, without OAuth2 credentials, and with zero YouTube Data API v3 quota usage**. Subscriptions, groups, Watch Later, playlists, and content filters are stored locally on your machine, while channel feeds, search, video metadata, and comments are fetched via public Atom/RSS feeds, an optional Invidious instance, and `yt-dlp`.

---

## 1. Enabling Local Privacy Mode

You can activate Local Privacy Mode in any of four ways (highest precedence first):

| Method | How to Enable |
| :--- | :--- |
| **CLI Flag** | Pass `--local` to any subcommand: `youtube-client --local search "rust lang"` |
| **Environment Variable** | Set `YOUTUBE_LOCAL_MODE=1` (or `true`) |
| **Desktop GUI (Login View)** | Click **"🔒 Continue Without Account (Local Privacy Mode)"** on the sign-in screen, or toggle **Local Privacy Mode** in **Settings** (`Ctrl+S` to save) |
| **Configuration File** | Set `"local_mode": true` in [`config.json`](CONFIGURATION.md) |

Optionally configure a preferred **Invidious instance** (e.g., `"invidious_instance": "https://inv.nadeko.net"`) for instant zero-quota search and comments without spawning `yt-dlp`.

---

## 2. How It Works Under the Hood

Local Privacy Mode is powered by `LocalPrivacyBackend` (`youtube-client-lib/src/local_backend.rs`) and its single-responsibility collaborators:

| Feature | Backing Component | Google API Quota |
| :--- | :--- | :---: |
| **Subscriptions, Groups & Local Playlists** | `LocalProfileStore` (`local_profile.json`, atomic writes via `utils/persistence.rs`) | `0` |
| **Watch Later** | Built-in local playlist (`local_watch_later`) automatically provisioned in `LocalProfileStore` | `0` |
| **Channel Uploads & New Videos Feed** | Concurrent YouTube Atom/RSS fetcher (`rss.rs` + `feed.rs`) | `0` |
| **Search & Comments** | `InvidiousClient` (`invidious.rs`) when `invidious_instance` is set, with automatic fallback to `YtDlpMetadataClient` (`ytdlp_metadata.rs`) for search | `0` |
| **Video Details & Chapters** | `YtDlpMetadataClient` (`yt-dlp --dump-single-json`) + `chapters.rs` description parser | `0` |
| **Dislike Counts** | Public Return YouTube Dislike API (`utils/ryd.rs`) | `0` |
| **Clickbait-Free Titles** | DeArrow community API (`dearrow.rs`) | `0` |
| **Sponsor Skipping** | SponsorBlock API (`sponsorblock.rs`) + MPV EDL / Rodio auto-skip | `0` |
| **Content Filtering** | `FeedFilterRules` (`feed_filter.rs`): hide `#shorts`, blocked keywords, and blocked channels | `0` |

---

## 3. Capability Matrix (`BackendCapabilities::local_privacy()`)

`LocalPrivacyBackend` advertises its exact runtime capabilities via `BackendCapabilities::local_privacy()` (`youtube-client-lib/src/traits/mod.rs`) so callers can inspect supported features upfront:

| Capability | Supported in Local Mode? | Notes |
| :--- | :---: | :--- |
| `can_manage_subscriptions` | **Yes** | Stored locally in `local_profile.json` with optional folder/group tags |
| `can_manage_playlists` | **Yes** | Full create, rename, add/remove video, delete, and Watch Later locally |
| `can_rate_videos` | No | Liking/disliking on YouTube requires a signed-in Google account |
| `can_post_comments` | No | Publishing comments on YouTube requires a signed-in Google account |
| `supports_search_filters` | Partial | Supports relevance/date ordering via `yt-dlp`; advanced API filters require OAuth/API key |
| `supports_pagination` | Local | Local subscriptions and playlists paginate in memory via `paginate_slice` |

---

## 4. Migrating Subscriptions into Local Mode

You can bring your existing subscriptions from **FreeTube**, **NewPipe**, **Google Takeout**, or any **OPML** RSS reader in a single command (see [Backup & Migration](BACKUP_AND_MIGRATION.md)):

```bash
# Auto-detect format (OPML, Takeout CSV, NewPipe JSON, or FreeTube .db)
youtube-client --local import-subscriptions --format auto subscriptions.db

# Export your local subscriptions to FreeTube NDJSON or OPML
youtube-client --local export-subscriptions --format freetube backup.db
youtube-client --local export-subscriptions --format opml backup.opml
```

In `youtube-gui`, use **Settings → Subscription Import / Export** to import or export with a file picker.

---

## 5. Content Filtering & Distraction-Free Viewing

Local Privacy Mode pairs naturally with feed hygiene settings in `config.json` or **Settings**:

- **`"hide_shorts": true`** — Hides YouTube Shorts (`#shorts` / `#short`) from channel uploads, feeds, and search results.
- **`"blocked_keywords": ["clickbait", "reaction"]`** — Case-insensitive filter across video titles and channel names.
- **`"dearrow_enabled": true`** — Replaces clickbait titles with community-curated DeArrow titles.
- **`"distraction_free_mode": true`** — Hides comments and engagement metrics in the GUI Video Details view.

---

## 6. Storage Location

Your local profile is stored atomically in `local_profile.json` inside your OS application data directory (see [Configuration](CONFIGURATION.md)):

- **Windows:** `%APPDATA%\youtube-client\local_profile.json`
- **macOS:** `~/Library/Application Support/youtube-client/local_profile.json`
- **Linux:** `~/.config/youtube-client/local_profile.json`
