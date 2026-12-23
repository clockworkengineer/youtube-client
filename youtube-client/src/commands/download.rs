use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;
use youtube_client_lib::download::{DownloadFormat, DownloadOptions};
use youtube_client_lib::download_video_with_options;

#[allow(clippy::too_many_arguments)]
pub async fn execute_download(
    ctx: &crate::commands::context::CliContext,
    video_id: String,
    output: Option<PathBuf>,
    format_str: String,
    quality: Option<String>,
    resolution: Option<String>,
    audio_quality: Option<String>,
    start: Option<String>,
    end: Option<String>,
    limit_rate: Option<String>,
    archive: Option<PathBuf>,
    embed_subs: bool,
    embed_metadata: bool,
    sponsorblock_remove: Option<String>,
    additional_args: Vec<String>,
) -> anyhow::Result<()> {
    let format = match format_str.to_lowercase().as_str() {
        "mp3" => DownloadFormat::Mp3,
        "bestaudio" | "audio" => DownloadFormat::BestAudio,
        "mp4" | "video" => DownloadFormat::Mp4,
        custom => DownloadFormat::Custom(custom.to_string()),
    };

    let default_ext = match format {
        DownloadFormat::Mp3 => "mp3",
        DownloadFormat::BestAudio => "m4a",
        _ => "mp4",
    };

    let out_path = output.unwrap_or_else(|| PathBuf::from(format!("{video_id}.{default_ext}")));

    println!("Downloading video {video_id}...");
    println!("  Format: {format:?}");
    println!("  Target: {out_path:?}");

    let mut options = DownloadOptions::new(format);
    if let Some(ref log) = ctx.log_file {
        options = options.with_log_file(log);
    }
    if let Some(ref cf) = ctx.cookies_file {
        options = options.with_cookies_file(cf);
    }
    if let Some(ref cb) = ctx.cookies_from_browser {
        options = options.with_cookies_from_browser(cb);
    }
    if let Some(res) = resolution.or(quality) {
        options = options.with_quality(res);
    }
    if let Some(aq) = audio_quality {
        let bitrate = youtube_client_lib::download::AudioBitrate::from_str_loose(&aq);
        options = options.with_audio_bitrate(bitrate);
    }
    if start.is_some() || end.is_some() {
        let s = start.unwrap_or_else(|| "0:00".to_string());
        let e = end.unwrap_or_else(|| "inf".to_string());
        options = options.with_sections(format!("*{s}-{e}"));
    }
    if let Some(rate) = limit_rate {
        options = options.with_rate_limit(rate);
    }
    if let Some(arch) = archive {
        options = options.with_archive_file(arch);
    }
    options = options
        .with_embed_subtitles(embed_subs)
        .with_embed_metadata(embed_metadata);
    if let Some(cats) = sponsorblock_remove {
        options = options.with_sponsorblock_remove(cats);
    }
    for arg in additional_args {
        options = options.with_arg(arg);
    }

    // Throttled terminal progress updates (at most every 100ms) to prevent stdout thrashing
    let last_print = Arc::new(AtomicU64::new(0));
    let start_instant = Instant::now();

    download_video_with_options(&video_id, &out_path, &options, move |prog| {
        let now_ms = start_instant.elapsed().as_millis() as u64;
        let prev = last_print.load(Ordering::Relaxed);
        if now_ms.saturating_sub(prev) >= 100 || prog.contains("100%") {
            last_print.store(now_ms, Ordering::Relaxed);
            print!("\r{prog}");
            let _ = std::io::stdout().flush();
        }
    })
    .await?;

    println!("\n✓ Download completed successfully! Saved to {out_path:?}");
    Ok(())
}
