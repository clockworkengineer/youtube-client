//! Power-user CLI commands: `transcript`, `doctor`, `feed`, `watch-later`, `groups`, `playlist-add-video`.

use crate::commands::context::CliContext;
use crate::formatters::select_formatter;
use youtube_client_lib::{
    DEFAULT_FEED_CONCURRENCY, LocalProfileStore, Video, WATCH_LATER_PLAYLIST_ID,
    fetch_subscription_feed_rss, fetch_transcript_via_ytdlp, format_transcript_srt,
    format_transcript_text, search_cues,
    utils::{check_dependency_health, default_http_client, update_yt_dlp},
};

pub async fn execute_transcript(
    video_id: String,
    lang: String,
    search: Option<String>,
    format: String,
) -> anyhow::Result<()> {
    let cues = fetch_transcript_via_ytdlp(&video_id, &lang).await?;
    let filtered: Vec<_> = match search.as_deref() {
        Some(q) if !q.trim().is_empty() => search_cues(&cues, q).into_iter().cloned().collect(),
        _ => cues,
    };

    if filtered.is_empty() {
        println!("No transcript cues found for '{video_id}'.");
        return Ok(());
    }

    match format.trim().to_ascii_lowercase().as_str() {
        "srt" => println!("{}", format_transcript_srt(&filtered)),
        "json" => println!("{}", serde_json::to_string_pretty(&filtered)?),
        _ => println!("{}", format_transcript_text(&filtered)),
    }
    Ok(())
}

pub async fn execute_doctor(do_update: bool) -> anyhow::Result<()> {
    let health = check_dependency_health();
    println!("YouTube Client Dependency Health:");
    for (name, path) in [
        ("yt-dlp", health.yt_dlp),
        ("ffmpeg", health.ffmpeg),
        ("mpv", health.mpv),
        ("vlc", health.vlc),
    ] {
        match path {
            Some(p) => println!("  ✓ {name:<8} {}", p.display()),
            None => println!("  ✗ {name:<8} not found"),
        }
    }

    if do_update {
        println!("\nUpdating yt-dlp...");
        match update_yt_dlp().await {
            Ok(msg) => println!("✓ {msg}"),
            Err(e) => anyhow::bail!("yt-dlp update failed: {e}"),
        }
    }
    Ok(())
}

pub async fn execute_feed(ctx: &CliContext, limit: usize, json: bool) -> anyhow::Result<()> {
    let client = ctx.get_client().await?;
    let subs = client.list_all_subscriptions(20).await?;
    let channel_ids: Vec<String> = subs.into_iter().map(|s| s.channel_id).collect();
    let http = default_http_client();
    let store = LocalProfileStore::load_default();
    let rules = store.filter_rules();
    let mut videos = fetch_subscription_feed_rss(
        &http,
        &channel_ids,
        DEFAULT_FEED_CONCURRENCY,
        5,
        Some(&rules),
    )
    .await;
    if limit > 0 && videos.len() > limit {
        videos.truncate(limit);
    }
    let formatter = select_formatter::<Video>(json);
    println!("{}", formatter.format_list(&videos));
    Ok(())
}

pub async fn execute_watch_later(
    action: String,
    video_id: Option<String>,
    title: Option<String>,
    json: bool,
) -> anyhow::Result<()> {
    let store = LocalProfileStore::load_default();
    match action.trim().to_ascii_lowercase().as_str() {
        "list" | "ls" => {
            let vids = store.list_playlist_videos(WATCH_LATER_PLAYLIST_ID);
            let formatter = select_formatter::<Video>(json);
            println!("{}", formatter.format_list(&vids));
        }
        "add" => {
            let vid = video_id.ok_or_else(|| anyhow::anyhow!("--video-id is required for add"))?;
            let video = Video::new(
                vid.clone(),
                title.unwrap_or_else(|| format!("YouTube Video ({vid})")),
                "",
                "",
                format!("https://i.ytimg.com/vi/{vid}/hqdefault.jpg"),
                "",
            );
            store.add_video_to_playlist(WATCH_LATER_PLAYLIST_ID, video)?;
            println!("✓ Added {vid} to Watch Later.");
        }
        "remove" | "rm" => {
            let vid =
                video_id.ok_or_else(|| anyhow::anyhow!("--video-id is required for remove"))?;
            let vids = store.list_playlist_videos(WATCH_LATER_PLAYLIST_ID);
            if let Some(found) = vids.iter().find(|v| v.id == vid) {
                if let Some(ref item_id) = found.playlist_item_id {
                    store.remove_from_playlist(item_id)?;
                    println!("✓ Removed {vid} from Watch Later.");
                    return Ok(());
                }
            }
            println!("Video {vid} was not found in Watch Later.");
        }
        other => anyhow::bail!("Unknown watch-later action '{other}'. Use list, add, or remove."),
    }
    Ok(())
}

pub async fn execute_groups(
    action: String,
    name: Option<String>,
    channel_id: Option<String>,
) -> anyhow::Result<()> {
    let store = LocalProfileStore::load_default();
    match action.trim().to_ascii_lowercase().as_str() {
        "list" | "ls" => {
            let groups = store.list_groups();
            if groups.is_empty() {
                println!("No channel groups configured.");
            } else {
                for g in groups {
                    let count = store.list_subscriptions(Some(&g)).len();
                    println!("  📁 {g} ({count} channels)");
                }
            }
        }
        "create" | "add" => {
            let g = name.ok_or_else(|| anyhow::anyhow!("--name is required for create"))?;
            store.create_group(&g)?;
            println!("✓ Created channel group '{g}'.");
        }
        "assign" => {
            let g = name.ok_or_else(|| anyhow::anyhow!("--name is required for assign"))?;
            let ch =
                channel_id.ok_or_else(|| anyhow::anyhow!("--channel-id is required for assign"))?;
            store.assign_channel_to_group(&ch, &g)?;
            println!("✓ Assigned channel {ch} to group '{g}'.");
        }
        other => anyhow::bail!("Unknown groups action '{other}'. Use list, create, or assign."),
    }
    Ok(())
}

pub async fn execute_playlist_add_video(
    ctx: &CliContext,
    playlist_id: String,
    video_id: String,
) -> anyhow::Result<()> {
    let client = ctx.get_client().await?;
    client.add_to_playlist(&playlist_id, &video_id).await?;
    println!("✓ Added video {video_id} to playlist {playlist_id}.");
    Ok(())
}

pub async fn execute_backup(output: std::path::PathBuf) -> anyhow::Result<()> {
    let backup = youtube_client_lib::WorkspaceBackup::capture_default(false);
    backup
        .save_to_file(&output)
        .map_err(|e| anyhow::anyhow!(e))?;
    println!(
        "✓ Exported portable workspace backup to {}",
        output.display()
    );
    Ok(())
}

pub async fn execute_restore(input: std::path::PathBuf) -> anyhow::Result<()> {
    let backup = youtube_client_lib::WorkspaceBackup::load_from_file(&input)
        .map_err(|e| anyhow::anyhow!(e))?;
    backup
        .restore_to_default()
        .map_err(|e| anyhow::anyhow!(e))?;
    println!("✓ Restored workspace backup from {}", input.display());
    Ok(())
}

pub async fn execute_queue(
    action: String,
    video_id: Option<String>,
    title: Option<String>,
    audio: bool,
    json: bool,
) -> anyhow::Result<()> {
    let queue_path = youtube_client_lib::resolve_app_data_path("playback_queue.json");
    let mut queue = youtube_client_lib::PlaybackQueue::load_from_file(&queue_path);
    match action.trim().to_ascii_lowercase().as_str() {
        "list" | "ls" => {
            if json {
                println!("{}", serde_json::to_string_pretty(queue.items())?);
            } else if queue.is_empty() {
                println!("Playback queue is empty.");
            } else {
                for (idx, item) in queue.items().iter().enumerate() {
                    let kind = if item.is_audio { "Audio" } else { "Video" };
                    println!(
                        "  {:>2}. [{}] {} ({})",
                        idx + 1,
                        kind,
                        item.title,
                        item.video_id
                    );
                }
            }
        }
        "add" => {
            let vid = video_id.ok_or_else(|| anyhow::anyhow!("--video-id is required for add"))?;
            let video = Video::new(
                vid.clone(),
                title.unwrap_or_else(|| format!("YouTube Video ({vid})")),
                "",
                "",
                format!("https://i.ytimg.com/vi/{vid}/hqdefault.jpg"),
                "",
            );
            queue.push_back(youtube_client_lib::QueueItem::from_video(&video, audio));
            queue
                .save_to_file(&queue_path)
                .map_err(|e| anyhow::anyhow!(e))?;
            println!(
                "✓ Added {vid} to playback queue ({} items total).",
                queue.len()
            );
        }
        "shuffle" => {
            queue.shuffle();
            queue
                .save_to_file(&queue_path)
                .map_err(|e| anyhow::anyhow!(e))?;
            println!("✓ Shuffled playback queue ({} items).", queue.len());
        }
        "clear" => {
            queue.clear();
            queue
                .save_to_file(&queue_path)
                .map_err(|e| anyhow::anyhow!(e))?;
            println!("✓ Cleared playback queue.");
        }
        other => anyhow::bail!("Unknown queue action '{other}'. Use list, add, shuffle, or clear."),
    }
    Ok(())
}

pub async fn execute_sync_channel(
    channel_id: String,
    output_dir: Option<std::path::PathBuf>,
    audio_only: bool,
    limit: usize,
) -> anyhow::Result<()> {
    let base_dir = output_dir.unwrap_or_else(|| {
        let cfg = youtube_client_lib::load_config();
        std::path::PathBuf::from(cfg.downloads_dir.unwrap_or_else(|| "downloads".to_string()))
    });
    std::fs::create_dir_all(&base_dir)?;
    let archive_path = base_dir.join(format!(
        "{}_sync_archive.txt",
        youtube_client_lib::utils::sanitize_identifier(&channel_id)
    ));

    let http = default_http_client();
    let videos = youtube_client_lib::fetch_channel_videos_via_rss(&http, &channel_id)
        .await
        .map_err(|e| anyhow::anyhow!("Failed to fetch channel RSS feed: {e}"))?;

    let to_sync: Vec<Video> = if limit > 0 {
        videos.into_iter().take(limit).collect()
    } else {
        videos
    };

    println!(
        "Syncing {} video(s) from channel {} (archive: {})...",
        to_sync.len(),
        channel_id,
        archive_path.display()
    );

    let format = if audio_only {
        youtube_client_lib::download::DownloadFormat::Mp3
    } else {
        youtube_client_lib::download::DownloadFormat::Mp4
    };
    let opts = youtube_client_lib::download::DownloadOptions::new(format)
        .with_archive_file(archive_path)
        .with_embed_metadata(true);

    for v in &to_sync {
        let out_path = youtube_client_lib::utils::get_download_path(
            &base_dir,
            &v.channel_title,
            &v.title,
            &v.id,
            audio_only,
        );
        if let Some(parent) = out_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        println!("  → Syncing: {} ({})", v.title, v.id);
        if let Err(e) = youtube_client_lib::download::download_video_with_options(
            &v.id,
            &out_path,
            &opts,
            |_| {},
        )
        .await
        {
            eprintln!("  ⚠ Failed to sync {}: {e}", v.id);
        }
    }
    println!("✓ Channel sync complete.");
    Ok(())
}
