//! # YouTube CLI Library Interface
//!
//! Provides CLI definition, subcommands, and execution dispatcher for `youtube-client`.

use clap::{CommandFactory, Parser, Subcommand, ValueEnum};
use std::path::PathBuf;

pub mod commands;
pub mod formatters;
pub use commands::*;
pub use formatters::*;

#[derive(Parser, Debug)]
#[command(
    name = "youtube-client",
    about = "High-performance YouTube API v3 CLI client",
    long_about = "A versatile YouTube command-line interface for querying feeds, searching videos, managing playlists, rating media, and downloading audio/video streams.\n\nEXAMPLES:\n  # Search videos with table output\n  youtube-client search --query \"Rust async programming\" --limit 5\n\n  # Stream subscriptions as JSON for piping to jq\n  youtube-client subscriptions --all --json | jq '.[].title'\n\n  # Download audio stream as MP3\n  youtube-client download --video-id dQw4w9WgXcQ --format mp3\n\n  # Rate a video\n  youtube-client rate --video-id dQw4w9WgXcQ --rating like"
)]
pub struct Cli {
    /// Path to config file containing client credentials
    #[arg(short, long, default_value = "config.json")]
    pub config: PathBuf,

    /// Path to store the cached token
    #[arg(short, long, default_value = "tokencache.json")]
    pub token_cache: PathBuf,

    /// Google OAuth2 Client ID
    #[arg(long, env = "GOOGLE_CLIENT_ID")]
    pub client_id: Option<String>,

    /// Google OAuth2 Client Secret
    #[arg(long, env = "GOOGLE_CLIENT_SECRET")]
    pub client_secret: Option<String>,

    /// Google Cloud API key for zero-OAuth public access (search, videos, details, comments)
    #[arg(long, env = "YOUTUBE_API_KEY")]
    pub api_key: Option<String>,

    /// Run in account-free Local Privacy Mode (zero Google OAuth / zero YouTube Data API quota)
    #[arg(long, env = "YOUTUBE_LOCAL_MODE", default_value_t = false)]
    pub local: bool,

    /// Path to client log file for subprocess and media trace output
    #[arg(short, long, env = "YOUTUBE_CLIENT_LOG_FILE")]
    pub log_file: Option<PathBuf>,

    /// Path to cookies.txt file for yt-dlp/MPV authentication
    #[arg(long, env = "YOUTUBE_COOKIES_FILE")]
    pub cookies: Option<PathBuf>,

    /// Extract cookies from browser (e.g. chrome, firefox, edge, brave)
    #[arg(long, env = "YOUTUBE_COOKIES_FROM_BROWSER")]
    pub cookies_from_browser: Option<String>,

    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Subcommand, Debug, Clone, PartialEq)]
pub enum Commands {
    /// Authenticate with Google OAuth2 and save the token cache
    Login {
        /// Use terminal interactive/device flow authentication instead of launching a local browser
        #[arg(long, default_value_t = false)]
        device_code: bool,
    },

    /// List your YouTube subscriptions
    Subscriptions {
        /// Limit the number of subscriptions to return
        #[arg(short, long, default_value_t = 20)]
        limit: u32,

        /// Resumption page token for pagination
        #[arg(long)]
        page_token: Option<String>,

        /// Fetch all subscription pages exhaustively
        #[arg(long, default_value_t = false)]
        all: bool,

        /// Output results as formatted JSON
        #[arg(long, default_value_t = false)]
        json: bool,
    },

    /// List uploads/videos from a specific YouTube channel
    Videos {
        /// The YouTube Channel ID (e.g. UC_x5XG1OV2P6uZZ5FSM9Ttw)
        #[arg(short, long)]
        channel_id: String,

        /// Limit the number of videos to return
        #[arg(short, long, default_value_t = 20)]
        limit: u32,

        /// Resumption page token for pagination
        #[arg(long)]
        page_token: Option<String>,

        /// Output results as formatted JSON
        #[arg(long, default_value_t = false)]
        json: bool,
    },

    /// Search for videos across YouTube
    Search {
        /// The search query
        #[arg(short, long)]
        query: String,

        /// Limit the number of results to return
        #[arg(short, long, default_value_t = 20)]
        limit: u32,

        /// Sort order (relevance, date, view-count, rating, title)
        #[arg(long)]
        order: Option<String>,

        /// Video duration filter (any, short, medium, long)
        #[arg(long)]
        duration: Option<String>,

        /// Content type filter (video, channel, playlist, all)
        #[arg(long = "type")]
        content_type: Option<String>,

        /// Resumption page token for pagination
        #[arg(long)]
        page_token: Option<String>,

        /// Output results as formatted JSON
        #[arg(long, default_value_t = false)]
        json: bool,
    },

    /// Rate a YouTube video (like, dislike, or remove rating)
    Rate {
        /// The YouTube Video ID
        #[arg(short, long)]
        video_id: String,

        /// The rating to apply
        #[arg(short, long, value_enum)]
        rating: CliRating,
    },

    /// List your playlists or retrieve items within a specific playlist
    Playlists {
        /// Limit the number of playlists or items to return
        #[arg(short, long, default_value_t = 25)]
        limit: u32,

        /// Optional Playlist ID to list video items from
        #[arg(short, long)]
        playlist_id: Option<String>,

        /// Output results as formatted JSON
        #[arg(long, default_value_t = false)]
        json: bool,
    },

    /// Download a YouTube video by ID
    Download {
        /// The YouTube Video ID (e.g. dQw4w9WgXcQ)
        #[arg(short, long)]
        video_id: String,

        /// Output path for the downloaded media (default: `<video_id>.<ext>`)
        #[arg(short, long)]
        output: Option<PathBuf>,

        /// Format to download: mp4, mp3, bestaudio, or custom format string
        #[arg(short, long, default_value = "mp4")]
        format: String,

        /// Video quality constraint (e.g. 1080p, 720p)
        #[arg(short, long)]
        quality: Option<String>,

        /// Video target resolution constraint (e.g. 2160p, 1080p, 720p, 480p)
        #[arg(long)]
        resolution: Option<String>,

        /// Audio quality constraint in kbps (e.g. 320, 256, 192, 128)
        #[arg(long)]
        audio_quality: Option<String>,

        /// Clip start timestamp (e.g. 01:15) for partial download (`--download-sections`)
        #[arg(long)]
        start: Option<String>,

        /// Clip end timestamp (e.g. 02:45) for partial download (`--download-sections`)
        #[arg(long)]
        end: Option<String>,

        /// Maximum download rate (e.g. 5M, 500K)
        #[arg(long)]
        limit_rate: Option<String>,

        /// Download archive file to skip previously downloaded videos (`--download-archive`)
        #[arg(long)]
        archive: Option<PathBuf>,

        /// Embed English subtitles into the downloaded video
        #[arg(long, default_value_t = false)]
        embed_subs: bool,

        /// Embed metadata, chapters, and thumbnail into the downloaded file
        #[arg(long, default_value_t = false)]
        embed_metadata: bool,

        /// Comma-separated SponsorBlock categories to cut out permanently (e.g. sponsor,selfpromo)
        #[arg(long)]
        sponsorblock_remove: Option<String>,

        /// Additional arguments passed directly to yt-dlp
        #[arg(long = "arg", allow_hyphen_values = true)]
        additional_args: Vec<String>,
    },

    /// Play a downloaded media file locally
    Play {
        /// Path to the downloaded media file
        #[arg(short, long)]
        file: PathBuf,

        /// Open using the system default media player instead of decoding audio locally
        #[arg(short, long)]
        system: bool,
    },

    /// Fetch rich video details (views, likes, comments, duration, tags)
    Details {
        /// The YouTube Video ID
        #[arg(short, long)]
        video_id: String,

        /// Output results as formatted JSON
        #[arg(long, default_value_t = false)]
        json: bool,
    },

    /// Fetch channel profile and statistics (subscribers, views, video counts)
    Channel {
        /// The YouTube Channel ID
        #[arg(short, long)]
        channel_id: String,

        /// Output results as formatted JSON
        #[arg(long, default_value_t = false)]
        json: bool,
    },

    /// List top comment threads on a video
    Comments {
        /// The YouTube Video ID
        #[arg(short, long)]
        video_id: String,

        /// Maximum comments to list
        #[arg(short, long, default_value_t = 20)]
        limit: u32,

        /// Output results as formatted JSON
        #[arg(long, default_value_t = false)]
        json: bool,
    },

    /// Post a new comment to a YouTube video
    CommentPost {
        /// The YouTube Video ID
        #[arg(short, long)]
        video_id: String,

        /// The text of the comment to post
        #[arg(short, long)]
        text: String,
    },

    /// Subscribe to a YouTube channel
    Subscribe {
        /// The YouTube Channel ID to subscribe to
        #[arg(short, long)]
        channel_id: String,
    },

    /// Unsubscribe from a YouTube channel
    Unsubscribe {
        /// The subscription ID to remove
        #[arg(short, long)]
        subscription_id: String,
    },

    /// Export your YouTube subscriptions to OPML, Google Takeout CSV, NewPipe JSON, or FreeTube DB
    ExportSubscriptions {
        /// Output format: opml, csv, json, or freetube
        #[arg(short, long, default_value = "opml")]
        format: String,

        /// Output file path
        #[arg(short, long)]
        output: PathBuf,
    },

    /// Import YouTube subscriptions from an OPML, Google Takeout CSV, NewPipe JSON, or FreeTube DB file
    ImportSubscriptions {
        /// Input format: auto, opml, csv, json, or freetube
        #[arg(short, long, default_value = "auto")]
        format: String,

        /// Path to the backup file to import
        #[arg(long, short = 'i', alias = "input")]
        file: PathBuf,
    },

    /// Create a new playlist
    PlaylistCreate {
        /// Title of the new playlist
        #[arg(short, long)]
        title: String,

        /// Optional description for the playlist
        #[arg(short, long)]
        description: Option<String>,
    },

    /// Delete a playlist owned by your account
    PlaylistDelete {
        /// The playlist ID to delete
        #[arg(short, long)]
        playlist_id: String,
    },

    /// Remove an item/video from a playlist
    PlaylistRemoveVideo {
        /// The unique playlist item ID (from playlist listing)
        #[arg(short, long)]
        playlist_item_id: String,
    },

    /// Update playlist title and/or description
    PlaylistUpdate {
        /// The playlist ID to update
        #[arg(short, long)]
        playlist_id: String,

        /// New title for the playlist
        #[arg(short, long)]
        title: String,

        /// Optional new description for the playlist
        #[arg(short, long)]
        description: Option<String>,
    },

    /// Browse downloaded offline audio and video media files
    Library {
        /// Optional directory path to scan (defaults to configured downloads directory)
        #[arg(short, long)]
        dir: Option<PathBuf>,

        /// Filter for audio files only (.mp3, .m4a, etc.)
        #[arg(long, conflicts_with = "video_only")]
        audio_only: bool,

        /// Filter for video files only (.mp4, .mkv, etc.)
        #[arg(long, conflicts_with = "audio_only")]
        video_only: bool,

        /// Output results as formatted JSON
        #[arg(long, default_value_t = false)]
        json: bool,
    },

    /// View or manage persistent video watch progress history
    History {
        /// Clear the entire watch progress history
        #[arg(long)]
        clear: bool,

        /// Remove a specific video ID from watch history
        #[arg(short, long)]
        remove: Option<String>,

        /// Limit the number of history entries displayed
        #[arg(short, long)]
        limit: Option<usize>,

        /// Optional path to playback_positions.json
        #[arg(short, long)]
        file: Option<PathBuf>,

        /// Output results as formatted JSON
        #[arg(long, default_value_t = false)]
        json: bool,
    },

    /// Generate shell auto-completion scripts
    Completions {
        /// Shell to generate completions for
        #[arg(value_enum)]
        shell: clap_complete::Shell,
    },

    /// Fetch, search, or export a video's timed transcript (txt, srt, json)
    Transcript {
        /// The YouTube Video ID
        #[arg(short, long)]
        video_id: String,

        /// Subtitle language code (default: en)
        #[arg(long, default_value = "en")]
        lang: String,

        /// Optional keyword filter to search within the transcript
        #[arg(short, long)]
        search: Option<String>,

        /// Output format: txt, srt, or json
        #[arg(short, long, default_value = "txt")]
        format: String,
    },

    /// Check external media dependencies (yt-dlp, ffmpeg, mpv, vlc) and optionally update yt-dlp
    Doctor {
        /// Run `yt-dlp -U` to self-update yt-dlp to the latest release
        #[arg(long, default_value_t = false)]
        update: bool,
    },

    /// Fetch zero-quota aggregated New Videos RSS feed across your subscriptions
    Feed {
        /// Maximum number of videos to display
        #[arg(short, long, default_value_t = 25)]
        limit: usize,

        /// Output results as formatted JSON
        #[arg(long, default_value_t = false)]
        json: bool,
    },

    /// Manage your local Watch Later queue (list, add, remove)
    WatchLater {
        /// Action: list, add, or remove
        #[arg(default_value = "list")]
        action: String,

        /// Video ID (required for add/remove)
        #[arg(short, long)]
        video_id: Option<String>,

        /// Optional video title (for add)
        #[arg(short, long)]
        title: Option<String>,

        /// Output results as formatted JSON (for list)
        #[arg(long, default_value_t = false)]
        json: bool,
    },

    /// Manage Local Privacy Mode channel groups/folders (list, create, assign)
    Groups {
        /// Action: list, create, or assign
        #[arg(default_value = "list")]
        action: String,

        /// Group name (required for create/assign)
        #[arg(short, long)]
        name: Option<String>,

        /// Channel ID (required for assign)
        #[arg(short, long)]
        channel_id: Option<String>,
    },

    /// Add a video to an existing playlist
    PlaylistAddVideo {
        /// Target Playlist ID
        #[arg(short, long)]
        playlist_id: String,

        /// Video ID to add
        #[arg(short, long)]
        video_id: String,
    },

    /// Export a portable JSON backup of your entire workspace (config, local profile, queue, bookmarks)
    Backup {
        /// Destination backup JSON file path
        #[arg(short, long, default_value = "youtube_workspace_backup.json")]
        output: PathBuf,
    },

    /// Restore a portable workspace backup JSON file
    Restore {
        /// Source backup JSON file path
        #[arg(short, long)]
        input: PathBuf,
    },

    /// Inspect or modify the persistent Up Next playback queue (list, add, shuffle, clear)
    Queue {
        /// Action: list, add, shuffle, or clear
        #[arg(default_value = "list")]
        action: String,

        /// Video ID (required for add)
        #[arg(short, long)]
        video_id: Option<String>,

        /// Optional video title (for add)
        #[arg(short, long)]
        title: Option<String>,

        /// Queue as audio-only track (for add)
        #[arg(long, default_value_t = false)]
        audio: bool,

        /// Output results as formatted JSON (for list)
        #[arg(long, default_value_t = false)]
        json: bool,
    },

    /// Incrementally download new uploads from a channel using yt-dlp's download archive
    SyncChannel {
        /// The YouTube Channel ID to sync
        #[arg(short, long)]
        channel_id: String,

        /// Optional target downloads directory
        #[arg(short, long)]
        output_dir: Option<PathBuf>,

        /// Download as MP3 audio (podcast mode) instead of MP4 video
        #[arg(long, default_value_t = false)]
        audio_only: bool,

        /// Maximum latest RSS uploads to check (0 = all in RSS feed)
        #[arg(short, long, default_value_t = 5)]
        limit: usize,
    },
}

#[derive(ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum CliRating {
    Like,
    Dislike,
    None,
}

impl From<CliRating> for youtube_client_lib::models::Rating {
    fn from(r: CliRating) -> Self {
        match r {
            CliRating::Like => youtube_client_lib::models::Rating::Like,
            CliRating::Dislike => youtube_client_lib::models::Rating::Dislike,
            CliRating::None => youtube_client_lib::models::Rating::None,
        }
    }
}

/// Execute the CLI command.
pub async fn run(cli: Cli) -> anyhow::Result<()> {
    let ctx = CliContext {
        client_id: cli.client_id,
        client_secret: cli.client_secret,
        api_key: cli.api_key,
        local_mode: cli.local,
        config: cli.config,
        token_cache: cli.token_cache,
        log_file: cli.log_file,
        cookies_file: cli.cookies,
        cookies_from_browser: cli.cookies_from_browser,
        mock_client: None,
    };

    match cli.command {
        Commands::Completions { shell } => {
            let mut cmd = Cli::command();
            clap_complete::generate(shell, &mut cmd, "youtube-client", &mut std::io::stdout());
            Ok(())
        }
        Commands::Login { device_code } => execute_login(&ctx, device_code).await,
        Commands::Subscriptions {
            limit,
            page_token,
            all,
            json,
        } => execute_subscriptions(&ctx, limit, page_token, all, json).await,
        Commands::Videos {
            channel_id,
            limit,
            page_token,
            json,
        } => execute_videos(&ctx, channel_id, limit, page_token, json).await,
        Commands::Search {
            query,
            limit,
            order,
            duration,
            content_type,
            page_token,
            json,
        } => {
            execute_search(
                &ctx,
                query,
                limit,
                order,
                duration,
                content_type,
                page_token,
                json,
            )
            .await
        }
        Commands::Rate { video_id, rating } => execute_rate(&ctx, video_id, rating.into()).await,
        Commands::Playlists {
            limit,
            playlist_id,
            json,
        } => execute_playlists(&ctx, limit, playlist_id, json).await,
        Commands::Download {
            video_id,
            output,
            format,
            quality,
            resolution,
            audio_quality,
            start,
            end,
            limit_rate,
            archive,
            embed_subs,
            embed_metadata,
            sponsorblock_remove,
            additional_args,
        } => {
            execute_download(
                &ctx,
                video_id,
                output,
                format,
                quality,
                resolution,
                audio_quality,
                start,
                end,
                limit_rate,
                archive,
                embed_subs,
                embed_metadata,
                sponsorblock_remove,
                additional_args,
            )
            .await
        }
        Commands::Play { file, system } => execute_play(file, system).await,
        Commands::Details { video_id, json } => execute_details(&ctx, video_id, json).await,
        Commands::Channel { channel_id, json } => execute_channel(&ctx, channel_id, json).await,
        Commands::Comments {
            video_id,
            limit,
            json,
        } => execute_comments(&ctx, video_id, limit, json).await,
        Commands::CommentPost { video_id, text } => {
            execute_comment_post(&ctx, video_id, text).await
        }
        Commands::Subscribe { channel_id } => execute_subscribe(&ctx, channel_id).await,
        Commands::Unsubscribe { subscription_id } => {
            execute_unsubscribe(&ctx, subscription_id).await
        }
        Commands::ExportSubscriptions { format, output } => {
            execute_export_subscriptions(&ctx, format, output).await
        }
        Commands::ImportSubscriptions { format, file } => {
            execute_import_subscriptions(&ctx, format, file).await
        }
        Commands::PlaylistCreate { title, description } => {
            execute_playlist_create(&ctx, title, description).await
        }
        Commands::PlaylistDelete { playlist_id } => {
            execute_playlist_delete(&ctx, playlist_id).await
        }
        Commands::PlaylistRemoveVideo { playlist_item_id } => {
            execute_playlist_remove_video(&ctx, playlist_item_id).await
        }
        Commands::PlaylistUpdate {
            playlist_id,
            title,
            description,
        } => execute_playlist_update(&ctx, playlist_id, title, description).await,
        Commands::Library {
            dir,
            audio_only,
            video_only,
            json,
        } => execute_library(&ctx, dir, audio_only, video_only, json).await,
        Commands::History {
            clear,
            remove,
            limit,
            file,
            json,
        } => execute_history(&ctx, clear, remove, limit, file, json).await,
        Commands::Transcript {
            video_id,
            lang,
            search,
            format,
        } => execute_transcript(video_id, lang, search, format).await,
        Commands::Doctor { update } => execute_doctor(update).await,
        Commands::Feed { limit, json } => execute_feed(&ctx, limit, json).await,
        Commands::WatchLater {
            action,
            video_id,
            title,
            json,
        } => execute_watch_later(action, video_id, title, json).await,
        Commands::Groups {
            action,
            name,
            channel_id,
        } => execute_groups(action, name, channel_id).await,
        Commands::PlaylistAddVideo {
            playlist_id,
            video_id,
        } => execute_playlist_add_video(&ctx, playlist_id, video_id).await,
        Commands::Backup { output } => execute_backup(output).await,
        Commands::Restore { input } => execute_restore(input).await,
        Commands::Queue {
            action,
            video_id,
            title,
            audio,
            json,
        } => execute_queue(action, video_id, title, audio, json).await,
        Commands::SyncChannel {
            channel_id,
            output_dir,
            audio_only,
            limit,
        } => execute_sync_channel(channel_id, output_dir, audio_only, limit).await,
    }
}
