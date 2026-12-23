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
