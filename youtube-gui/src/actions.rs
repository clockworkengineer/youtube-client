use eframe::egui;
use std::sync::{Arc, Mutex};
use youtube_client_lib::utils::{DownloadStatus, get_download_path};
use youtube_client_lib::{
    ChannelDetails, Comment, Page, Video, VideoDetails, YoutubeBackend, YoutubeClient,
};

use crate::types::{AppState, View, lock_state};

pub async fn get_client_async(state: &Arc<Mutex<AppState>>) -> Result<YoutubeBackend, String> {
    {
        let s = lock_state(state);
        if let Some(mock) = &s.mock_backend {
            return Ok(YoutubeBackend::mock(mock.clone()));
        }
        if let Some(backend) = &s.cached_backend {
            return Ok(backend.clone());
        }
    }

    let cfg = youtube_client_lib::load_config();
    if cfg.local_mode.unwrap_or(false) {
        let active_profile = lock_state(state).active_profile.clone();
        let store = youtube_client_lib::LocalProfileStore::load_profile(&active_profile);
        let backend = YoutubeBackend::local(youtube_client_lib::LocalPrivacyBackend::new(store));
        let mut s = lock_state(state);
        s.cached_backend = Some(backend.clone());
        return Ok(backend);
    }

    let (client_id, client_secret) =
        youtube_client_lib::resolve_credentials(None, None, std::path::Path::new("config.json"))
            .map_err(|e| e.to_string())?;

    let token_cache_path = youtube_client_lib::resolve_token_cache_path();
    if !token_cache_path.exists() {
        return Err("Not signed in yet. Please sign in with your Google account.".to_string());
    }

    let has_scope = youtube_client_lib::check_token_cache_scopes(
        &token_cache_path,
        &[
            "https://www.googleapis.com/auth/youtube.readonly",
            "https://www.googleapis.com/auth/youtube",
            "https://www.googleapis.com/auth/youtube.force-ssl",
        ],
    );

    if !has_scope {
        return Err(
            "Authorization expired or missing permissions.\n\nPlease sign in again with Google."
                .to_string(),
        );
    }

    let client = YoutubeClient::builder()
        .with_credentials(&client_id, &client_secret)
        .with_token_cache(&token_cache_path)
        .with_scopes(youtube_client_lib::YOUTUBE_SCOPES)
        .with_default_cache()
        .build()
        .await
        .map_err(|e| format!("Authentication failed: {e}"))?;

    let backend = YoutubeBackend::live(client);
    {
        let mut s = lock_state(state);
        s.cached_backend = Some(backend.clone());
    }
    Ok(backend)
}

pub fn spawn_client_action<F, Fut, T>(
    state: Arc<Mutex<AppState>>,
    ctx: egui::Context,
    action_name: &'static str,
    f: F,
    on_complete: impl FnOnce(Result<T, String>, &mut AppState, &egui::Context) + Send + 'static,
) where
    F: FnOnce(YoutubeBackend) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = Result<T, String>> + Send + 'static,
    T: Send + 'static,
{
    let state_clone = state.clone();
    tokio::spawn(async move {
        let (res, is_local) = async {
            let client = get_client_async(&state_clone).await?;
            let local = client.is_local();
            Ok::<_, String>((f(client).await?, local))
        }
        .await
        .map(|(v, local)| (Ok(v), local))
        .unwrap_or_else(|e| (Err(e), false));

        let mut s = lock_state(&state_clone);
        if let Err(e) = &res {
            youtube_client_lib::utils::append_to_log(
                &s.log_file,
                "ERROR",
                &format!("Error during {action_name}: {e}"),
            );
        } else if !is_local {
            let cost = match action_name {
                "search_videos" => youtube_client_lib::costs::SEARCH,
                "rate_video"
                | "post_comment"
                | "add_to_playlist"
                | "remove_from_playlist"
                | "create_playlist"
                | "update_playlist"
                | "delete_playlist"
                | "unsubscribe"
                | "subscribe" => youtube_client_lib::costs::WRITE,
                "fetch_new_videos" => 1,
                _ => youtube_client_lib::costs::READ,
            };
            s.quota_tracker.record_cost(cost);
            let _ = s.quota_tracker.save_to_file(&s.quota_path);
        }
        on_complete(res, &mut s, &ctx);
    });
}

pub fn spawn_refresh_library(state: Arc<Mutex<AppState>>, ctx: egui::Context) {
    let downloads_dir = lock_state(&state).downloads_dir.clone();
    tokio::spawn(async move {
        let items = if downloads_dir.exists() {
            youtube_client_lib::utils::scan_downloaded_items(&downloads_dir)
        } else {
            Vec::new()
        };
        let mut s = lock_state(&state);
        s.library_items = items;
        ctx.request_repaint();
    });
}

pub fn spawn_fetch_subscriptions(state: Arc<Mutex<AppState>>, ctx: egui::Context) {
    spawn_client_action(
        state,
        ctx,
        "fetch_subscriptions",
        |client| async move {
            client
                .list_all_subscriptions(20)
                .await
                .map_err(|e| format!("Failed to fetch subscriptions: {e}"))
        },
        |res, s, ctx| {
            match res {
                Ok(subs) => {
                    s.subscriptions = Some(Ok(Arc::new(subs)));
                }
                Err(e) => {
                    s.subscriptions = Some(Err(e));
                    s.current_view = View::Login;
                }
            }
            ctx.request_repaint();
        },
    );
}

pub fn spawn_fetch_new_videos(state: Arc<Mutex<AppState>>, ctx: egui::Context) {
    spawn_client_action(
        state,
        ctx,
        "fetch_new_videos",
        |client| async move {
            let subs = client
                .list_all_subscriptions(20)
                .await
                .map_err(|e| format!("Failed to fetch subscriptions for new videos feed: {e}"))?;

            if subs.is_empty() {
                return Ok(Vec::new());
            }

            let cfg = youtube_client_lib::load_config();
            let mut filter_rules = client
                .local_store()
                .map(|s| s.filter_rules())
                .unwrap_or_default();
            if cfg.hide_shorts.unwrap_or(false) {
                filter_rules.hide_shorts = true;
            }
            if let Some(kws) = cfg.blocked_keywords {
                filter_rules.blocked_keywords.extend(kws);
            }

            // Primary: Concurrent zero-quota RSS aggregation across ALL subscribed channels
            let channel_ids: Vec<String> = subs.iter().map(|s| s.channel_id.clone()).collect();
            let http = youtube_client_lib::utils::default_http_client();
            let mut rss_videos = youtube_client_lib::fetch_subscription_feed_rss(
                &http,
                &channel_ids,
                youtube_client_lib::DEFAULT_FEED_CONCURRENCY,
                5,
                Some(&filter_rules),
            )
            .await;

            if !rss_videos.is_empty() || client.is_local() {
                let _ = client.enrich_videos_batch(&mut rss_videos).await;
                if filter_rules.hide_shorts {
                    rss_videos.retain(|v| !v.is_short());
                }
                return Ok(rss_videos);
            }

            // Fallback (e.g. Mock backend or offline RSS failure): query first 5 via API
            let client_arc = Arc::new(client);
            let mut handles = Vec::new();
            for sub in subs.into_iter().take(5) {
                let client_ref = client_arc.clone();
                handles.push(tokio::spawn(async move {
                    client_ref.list_videos(&sub.channel_id, 5).await.ok()
                }));
            }

            let mut all_videos = Vec::new();
            for handle in handles {
                if let Ok(Some(vids)) = handle.await {
                    all_videos.extend(vids);
                }
            }
            let _ = client_arc.enrich_videos_batch(&mut all_videos).await;
            all_videos.retain(|v| !filter_rules.should_hide(v));
            if filter_rules.hide_shorts {
                all_videos.retain(|v| !v.is_short());
            }
            all_videos.sort_by(|a, b| b.published_at.cmp(&a.published_at));
            Ok(all_videos)
        },
        |res, s, ctx| {
            s.last_feed_refresh = Some(std::time::Instant::now());
            match res {
                Ok(mut vids) => {
                    vids.retain(|v| !s.cleared_video_ids.contains(&v.id));
                    s.new_videos = Some(Ok(Arc::new(vids)));
                }
                Err(e) => {
                    s.new_videos = Some(Err(e));
                }
            }
            ctx.request_repaint();
        },
    );
}

pub fn spawn_login_and_auth(
    state: Arc<Mutex<AppState>>,
    ctx: egui::Context,
    id: String,
    secret: String,
) {
    {
        let mut s = lock_state(&state);
        s.logging_in = true;
        s.login_error = None;
        s.cached_backend = None;
    }
    let state_clone = state.clone();
    let ctx_clone = ctx.clone();
    tokio::spawn(async move {
        let res = async {
            let mut config = youtube_client_lib::load_config();
            config.client_id = Some(id.clone());
            config.client_secret = Some(secret.clone());
            youtube_client_lib::save_config(&config).map_err(|e| e.to_string())?;

            let token_cache_path = youtube_client_lib::resolve_token_cache_path();
            let client = YoutubeClient::new_oauth_with_scopes(
                &id,
                &secret,
                &token_cache_path,
                youtube_client_lib::YOUTUBE_SCOPES,
            )
            .await
            .map_err(|e| format!("OAuth initialization failed: {e}"))?;
            client
                .test_connection()
                .await
                .map_err(|e| format!("YouTube connection failed: {e}"))?;
            Ok(())
        }
        .await;

        let mut s = lock_state(&state_clone);
        if !s.logging_in {
            // Cancelled by user
            return;
        }
        s.logging_in = false;
        match res {
            Ok(_) => {
                s.cached_backend = None;
                s.current_view = View::Subscriptions;
                s.subscriptions = None;
                s.set_toast("Signed in successfully!", false);
                drop(s);
                spawn_fetch_subscriptions(state_clone, ctx_clone);
            }
            Err(e) => {
                s.login_error = Some(e);
                ctx_clone.request_repaint();
            }
        }
    });
}

pub fn spawn_default_login(state: Arc<Mutex<AppState>>, ctx: egui::Context) {
    {
        let mut s = lock_state(&state);
        s.logging_in = true;
        s.login_error = None;
        s.cached_backend = None;
    }
    let state_clone = state.clone();
    let ctx_clone = ctx.clone();
    tokio::spawn(async move {
        let res = async {
            let (client_id, client_secret) = youtube_client_lib::resolve_credentials(
                None,
                None,
                std::path::Path::new("config.json"),
            )
            .map_err(|e| format!("Could not resolve credentials: {e}"))?;

            let token_cache_path = youtube_client_lib::resolve_token_cache_path();
            let client = YoutubeClient::new_oauth_with_scopes(
                &client_id,
                &client_secret,
                &token_cache_path,
                youtube_client_lib::YOUTUBE_SCOPES,
            )
            .await
            .map_err(|e| format!("OAuth authentication failed: {e}"))?;

            client
                .test_connection()
                .await
                .map_err(|e| format!("YouTube connection failed: {e}"))?;
            Ok(())
        }
        .await;

        let mut s = lock_state(&state_clone);
        if !s.logging_in {
            // Cancelled by user
            return;
        }
        s.logging_in = false;
        match res {
            Ok(_) => {
                s.cached_backend = None;
                s.current_view = View::Subscriptions;
                s.subscriptions = None;
                s.set_toast("Signed in successfully!", false);
                drop(s);
                spawn_fetch_subscriptions(state_clone, ctx_clone);
            }
            Err(e) => {
                s.login_error = Some(e);
                ctx_clone.request_repaint();
            }
        }
    });
}

pub fn spawn_download(
    state: Arc<Mutex<AppState>>,
    ctx: egui::Context,
    video: Video,
    is_audio: bool,
    resolution: Option<youtube_client_lib::download::VideoResolution>,
    audio_bitrate: Option<youtube_client_lib::download::AudioBitrate>,
) {
    spawn_download_with_custom_format(state, ctx, video, is_audio, resolution, audio_bitrate, None);
}

pub fn spawn_download_with_custom_format(
    state: Arc<Mutex<AppState>>,
    ctx: egui::Context,
    video: Video,
    is_audio: bool,
    resolution: Option<youtube_client_lib::download::VideoResolution>,
    audio_bitrate: Option<youtube_client_lib::download::AudioBitrate>,
    custom_format: Option<String>,
) {
    let video_id = video.id.clone();
    let video_title = video.title.clone();
    let cancel_token = tokio_util::sync::CancellationToken::new();
    let semaphore = {
        let mut s = lock_state(&state);
        if let Some(old) = s
            .download_cancel_tokens
            .insert(video_id.clone(), cancel_token.clone())
        {
            old.cancel();
        }
        s.downloads.insert(
            video_id.clone(),
            DownloadStatus::Downloading {
                progress: "Queued...".to_string(),
            },
        );
        s.download_metadata
            .insert(video_id.clone(), (video_title.clone(), is_audio));
        let kind = if is_audio {
            "audio (MP3)"
        } else {
            "video (MP4)"
        };
        s.set_toast(format!("Queued {kind} download: {}", video.title), false);
        s.download_semaphore.clone()
    };
    let state_clone = state.clone();
    let ctx_clone = ctx.clone();
    tokio::spawn(async move {
        let permit = tokio::select! {
            _ = cancel_token.cancelled() => {
                let mut s = lock_state(&state_clone);
                s.download_cancel_tokens.remove(&video_id);
                s.downloads.remove(&video_id);
                s.set_toast(format!("Download cancelled: {video_title}"), false);
                ctx_clone.request_repaint();
                return;
            }
            p = semaphore.acquire_owned() => match p {
                Ok(permit) => permit,
                Err(_) => return,
            }
        };

        let res: Result<std::path::PathBuf, String> = async {
            let (downloads_base, log_file) = {
                let mut s = lock_state(&state_clone);
                s.downloads.insert(
                    video_id.clone(),
                    DownloadStatus::Downloading {
                        progress: "Starting...".to_string(),
                    },
                );
                s.pro.persistent_downloads.upsert(
                    &video.id,
                    &video.title,
                    &video.channel_title,
                    is_audio,
                    custom_format.clone(),
                    None,
                    youtube_client_lib::QueuedDownloadState::Downloading,
                );
                if !s.pro.persistent_downloads_path.as_os_str().is_empty() {
                    let _ = s
                        .pro
                        .persistent_downloads
                        .save_to_file(&s.pro.persistent_downloads_path);
                }
                (s.downloads_dir.clone(), s.log_file.clone())
            };
            ctx_clone.request_repaint();

            let output_path = get_download_path(
                &downloads_base,
                &video.channel_title,
                &video.title,
                &video.id,
                is_audio,
            );

            if let Some(parent) = output_path.parent() {
                if !parent.exists() {
                    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                }
            }

            let client = get_client_async(&state_clone)
                .await
                .map_err(|e| e.to_string())?;

            let format = if let Some(ref cf) = custom_format {
                youtube_client_lib::download::DownloadFormat::Custom(cf.clone())
            } else if is_audio {
                youtube_client_lib::download::DownloadFormat::Mp3
            } else {
                youtube_client_lib::download::DownloadFormat::Mp4
            };
            let config = youtube_client_lib::load_config();
            let mut options = youtube_client_lib::download::DownloadOptions::new(format)
                .with_log_file(log_file)
                .with_cancellation_token(cancel_token.clone())
                .with_embed_subtitles(!is_audio && config.embed_subtitles.unwrap_or(false))
                .with_embed_metadata(config.embed_metadata.unwrap_or(true));

            if config.sponsorblock_remove_downloads.unwrap_or(false) {
                let cats = config
                    .sponsorblock_categories
                    .as_ref()
                    .map(|v| v.join(","))
                    .unwrap_or_else(|| "sponsor,selfpromo".to_string());
                options = options.with_sponsorblock_remove(cats);
            }
            if let Some(ref proxy) = config.proxy_url {
                options = options.with_proxy(proxy);
            }
            if let Some(ref rate) = config.download_rate_limit {
                options = options.with_rate_limit(rate);
            }

            if let Some(res) = resolution {
                options = options.with_resolution(res);
            } else if let Some(ref r) = config.preferred_resolution {
                options = options.with_resolution(
                    youtube_client_lib::download::VideoResolution::from_str_loose(r),
                );
            }

            if let Some(ab) = audio_bitrate {
                options = options.with_audio_bitrate(ab);
            } else if let Some(ref a) = config.preferred_audio_bitrate {
                options = options.with_audio_bitrate(
                    youtube_client_lib::download::AudioBitrate::from_str_loose(a),
                );
            }

            let state_inner = state_clone.clone();
            let ctx_inner = ctx_clone.clone();
            let vid_id = video_id.clone();
            client
                .download_video_with_options(&video_id, &output_path, &options, move |prog| {
                    let mut s = lock_state(&state_inner);
                    s.downloads.insert(
                        vid_id.clone(),
                        DownloadStatus::Downloading {
                            progress: prog.format_rich_status(),
                        },
                    );
                    ctx_inner.request_repaint();
                })
                .await
                .map_err(|e| e.to_string())?;

            Ok(output_path)
        }
        .await;
        drop(permit);

        let mut s = lock_state(&state_clone);
        s.download_cancel_tokens.remove(&video_id);
        let completed = match res {
            Ok(path) => {
                s.pro
                    .persistent_downloads
                    .mark_finished(&video_id, path.clone());
                s.downloads.insert(video_id, DownloadStatus::Finished(path));
                s.set_toast(format!("Download complete: {video_title}"), false);
                crate::os_integration::notify_desktop("Download Complete", &video_title);
                true
            }
            Err(_) if cancel_token.is_cancelled() => {
                s.pro.persistent_downloads.mark_paused(&video_id);
                s.downloads.remove(&video_id);
                s.set_toast(
                    format!("Download paused (resumable in Downloads): {video_title}"),
                    false,
                );
                false
            }
            Err(e) => {
                s.pro.persistent_downloads.mark_failed(&video_id, e.clone());
                s.downloads
                    .insert(video_id, DownloadStatus::Failed(e.clone()));
                s.set_toast(format!("Download failed: {e}"), true);
                false
            }
        };
        if !s.pro.persistent_downloads_path.as_os_str().is_empty() {
            let _ = s
                .pro
                .persistent_downloads
                .save_to_file(&s.pro.persistent_downloads_path);
        }
        drop(s);
        if completed {
            spawn_refresh_library(state_clone, ctx_clone.clone());
        }
        ctx_clone.request_repaint();
    });
}

pub fn fetch_videos(
    ctx: egui::Context,
    state: Arc<Mutex<AppState>>,
    channel_id: String,
    _channel_title: String,
) {
    {
        let mut s = lock_state(&state);
        s.pro.channel_videos_next_page = None;
        s.pro.loading_more_channel_videos = false;
        if s.pro.channel_playlists_for_id.as_deref() != Some(channel_id.as_str()) {
            s.pro.channel_playlists = None;
            s.pro.channel_playlists_for_id = None;
        }
    }
    let channel_id_clone = channel_id.clone();
    spawn_client_action(
        state,
        ctx,
        "fetch_videos",
        move |client| async move {
            let details_res = client
                .get_channel_details(&channel_id)
                .await
                .map_err(|e| format!("Failed to fetch channel stats: {e}"));

            let videos_page_res = match client.list_videos_page(&channel_id, 25, None).await {
                Ok(mut page) => {
                    let _ = client.enrich_videos_batch(&mut page.items).await;
                    Ok(page)
                }
                Err(err) => {
                    let http = youtube_client_lib::utils::default_http_client();
                    if let Ok(mut rss_vids) =
                        youtube_client_lib::fetch_channel_videos_via_rss(&http, &channel_id).await
                    {
                        if !rss_vids.is_empty() {
                            let _ = client.enrich_videos_batch(&mut rss_vids).await;
                            Ok(Page::new(rss_vids, None))
                        } else {
                            Err(format!("Failed to fetch videos: {err}"))
                        }
                    } else {
                        Err(format!("Failed to fetch videos: {err}"))
                    }
                }
            };
            Ok((details_res, videos_page_res))
        },
        move |res: Result<
            (Result<ChannelDetails, String>, Result<Page<Video>, String>),
            String,
        >,
              s,
              ctx| {
            if let View::ChannelVideos {
                channel_id: current_id,
                channel_title: current_title,
                channel_description: current_desc,
                ..
            } = &s.current_view
            {
                if current_id == &channel_id_clone {
                    let (channel_details, videos, next_tok) = match res {
                        Ok((d, Ok(page))) => (
                            Some(d.map(Arc::new)),
                            Some(Ok(Arc::new(page.items))),
                            page.next_page_token,
                        ),
                        Ok((d, Err(ve))) => (Some(d.map(Arc::new)), Some(Err(ve)), None),
                        Err(e) => (Some(Err(e.clone())), Some(Err(e)), None),
                    };
                    s.pro.channel_videos_next_page = next_tok;
                    s.pro.loading_more_channel_videos = false;
                    s.current_view = View::ChannelVideos {
                        channel_id: channel_id_clone,
                        channel_title: current_title.clone(),
                        channel_description: current_desc.clone(),
                        channel_details,
                        videos,
                    };
                }
            }
            ctx.request_repaint();
        },
    );
}

pub fn spawn_load_more_channel_videos(
    state: Arc<Mutex<AppState>>,
    ctx: egui::Context,
    channel_id: String,
    page_token: String,
) {
    {
        let mut s = lock_state(&state);
        s.pro.loading_more_channel_videos = true;
    }
    ctx.request_repaint();
    let cid_clone = channel_id.clone();
    spawn_client_action(
        state,
        ctx,
        "fetch_more_channel_videos",
        move |client| async move {
            let mut page = client
                .list_videos_page(&channel_id, 25, Some(&page_token))
                .await
                .map_err(|e| format!("Failed to load more channel videos: {e}"))?;
            let _ = client.enrich_videos_batch(&mut page.items).await;
            Ok(page)
        },
        move |res, s, ctx| {
            s.pro.loading_more_channel_videos = false;
            if let View::ChannelVideos {
                channel_id: current_id,
                videos: Some(Ok(list)),
                ..
            } = &mut s.current_view
            {
                if current_id == &cid_clone {
                    match res {
                        Ok(page) => {
                            let vec_mut = Arc::make_mut(list);
                            for item in page.items {
                                if !vec_mut.iter().any(|v| v.id == item.id) {
                                    vec_mut.push(item);
                                }
                            }
                            s.pro.channel_videos_next_page = page.next_page_token;
                        }
                        Err(e) => s.set_toast(e, true),
                    }
                }
            }
            ctx.request_repaint();
        },
    );
}

pub fn spawn_fetch_channel_playlists(
    state: Arc<Mutex<AppState>>,
    ctx: egui::Context,
    channel_id: String,
) {
    {
        let mut s = lock_state(&state);
        s.pro.channel_playlists_for_id = Some(channel_id.clone());
        s.pro.channel_playlists = None;
    }
    ctx.request_repaint();
    let cid_clone = channel_id.clone();
    spawn_client_action(
        state,
        ctx,
        "fetch_channel_playlists",
        move |client| async move {
            let page = client
                .list_channel_playlists_page(&channel_id, 50, None)
                .await
                .map_err(|e| format!("Failed to load channel playlists: {e}"))?;
            Ok(page.items)
        },
        move |res, s, ctx| {
            if s.pro.channel_playlists_for_id.as_deref() == Some(cid_clone.as_str()) {
                s.pro.channel_playlists = Some(res.map(Arc::new));
            }
            ctx.request_repaint();
        },
    );
}

pub fn fetch_search_results(
    ctx: egui::Context,
    state: Arc<Mutex<AppState>>,
    query: String,
    filter: Option<youtube_client_lib::SearchFilter>,
) {
    {
        let mut s = lock_state(&state);
        s.pro.search_entities.clear();
        s.pro.search_next_page = None;
        s.pro.loading_more_search = false;
        s.pro.search_suggestions.clear();
    }
    let query_clone = query.clone();
    spawn_client_action(
        state,
        ctx,
        "search_videos",
        move |client| async move {
            let mut page = client
                .search_entities_page_with_filter(&query, 25, None, filter.as_ref())
                .await
                .map_err(|e| format!("Failed to search YouTube: {e}"))?;
            let mut video_batch: Vec<Video> = page
                .items
                .iter()
                .filter_map(|it| match it {
                    youtube_client_lib::SearchResultItem::Video(v) => Some(v.clone()),
                    _ => None,
                })
                .collect();
            if !video_batch.is_empty() {
                let _ = client.enrich_videos_batch(&mut video_batch).await;
                let enriched_map: std::collections::HashMap<String, Video> =
                    video_batch.into_iter().map(|v| (v.id.clone(), v)).collect();
                for it in &mut page.items {
                    if let youtube_client_lib::SearchResultItem::Video(v) = it {
                        if let Some(enr) = enriched_map.get(&v.id) {
                            *v = enr.clone();
                        }
                    }
                }
            }
            Ok(page)
        },
        move |res, s, ctx| {
            if let View::SearchResults {
                query: current_q,
                videos: _,
            } = &s.current_view
            {
                if current_q == &query_clone {
                    match res {
                        Ok(page) => {
                            let vids: Vec<Video> = page
                                .items
                                .iter()
                                .filter_map(|it| match it {
                                    youtube_client_lib::SearchResultItem::Video(v) => {
                                        Some(v.clone())
                                    }
                                    _ => None,
                                })
                                .collect();
                            s.pro.search_entities = page.items;
                            s.pro.search_next_page = page.next_page_token;
                            s.pro.loading_more_search = false;
                            s.current_view = View::SearchResults {
                                query: query_clone,
                                videos: Some(Ok(Arc::new(vids))),
                            };
                        }
                        Err(e) => {
                            s.pro.search_entities.clear();
                            s.pro.search_next_page = None;
                            s.pro.loading_more_search = false;
                            s.current_view = View::SearchResults {
                                query: query_clone,
                                videos: Some(Err(e)),
                            };
                        }
                    }
                }
            }
            ctx.request_repaint();
        },
    );
}

pub fn spawn_load_more_search_results(
    state: Arc<Mutex<AppState>>,
    ctx: egui::Context,
    query: String,
    filter: Option<youtube_client_lib::SearchFilter>,
    page_token: String,
) {
    {
        let mut s = lock_state(&state);
        s.pro.loading_more_search = true;
    }
    ctx.request_repaint();
    let query_clone = query.clone();
    spawn_client_action(
        state,
        ctx,
        "search_videos",
        move |client| async move {
            let mut page = client
                .search_entities_page_with_filter(&query, 25, Some(&page_token), filter.as_ref())
                .await
                .map_err(|e| format!("Failed to load more search results: {e}"))?;
            let mut video_batch: Vec<Video> = page
                .items
                .iter()
                .filter_map(|it| match it {
                    youtube_client_lib::SearchResultItem::Video(v) => Some(v.clone()),
                    _ => None,
                })
                .collect();
            if !video_batch.is_empty() {
                let _ = client.enrich_videos_batch(&mut video_batch).await;
                let enriched_map: std::collections::HashMap<String, Video> =
                    video_batch.into_iter().map(|v| (v.id.clone(), v)).collect();
                for it in &mut page.items {
                    if let youtube_client_lib::SearchResultItem::Video(v) = it {
                        if let Some(enr) = enriched_map.get(&v.id) {
                            *v = enr.clone();
                        }
                    }
                }
            }
            Ok(page)
        },
        move |res, s, ctx| {
            s.pro.loading_more_search = false;
            if let View::SearchResults {
                query: current_q,
                videos,
            } = &mut s.current_view
            {
                if current_q == &query_clone {
                    match res {
                        Ok(page) => {
                            let new_vids: Vec<Video> = page
                                .items
                                .iter()
                                .filter_map(|it| match it {
                                    youtube_client_lib::SearchResultItem::Video(v) => {
                                        Some(v.clone())
                                    }
                                    _ => None,
                                })
                                .collect();
                            s.pro.search_entities.extend(page.items);
                            s.pro.search_next_page = page.next_page_token;
                            if let Some(Ok(list)) = videos {
                                Arc::make_mut(list).extend(new_vids);
                            }
                        }
                        Err(e) => s.set_toast(e, true),
                    }
                }
            }
            ctx.request_repaint();
        },
    );
}

pub fn spawn_request_search_suggestions(
    state: Arc<Mutex<AppState>>,
    ctx: egui::Context,
    prefix: String,
) {
    let clean = prefix.trim().to_string();
    {
        let mut s = lock_state(&state);
        if clean.len() < 2 {
            s.pro.last_suggest_prefix.clear();
            s.pro.search_suggestions.clear();
            return;
        }
        if s.pro.last_suggest_prefix == clean {
            return;
        }
        s.pro.last_suggest_prefix = clean.clone();
        if s.mock_backend.is_some() {
            s.pro.search_suggestions = vec![format!("{clean} tutorial"), format!("{clean} rust")];
            return;
        }
    }
    tokio::spawn(async move {
        let cfg = youtube_client_lib::load_config();
        let http = youtube_client_lib::utils::default_http_client();
        let sugs = youtube_client_lib::fetch_search_suggestions(
            &http,
            &clean,
            cfg.invidious_instance.as_deref(),
            8,
        )
        .await;
        let mut s = lock_state(&state);
        if s.pro.last_suggest_prefix == clean {
            s.pro.search_suggestions = sugs;
            ctx.request_repaint();
        }
    });
}

pub fn spawn_fetch_playlists(state: Arc<Mutex<AppState>>, ctx: egui::Context) {
    {
        let mut s = lock_state(&state);
        s.pro.playlists_next_page = None;
        s.pro.loading_more_playlists = false;
    }
    spawn_client_action(
        state,
        ctx,
        "fetch_playlists",
        |client| async move {
            client
                .list_playlists_page(50, None)
                .await
                .map_err(|e| format!("Failed to fetch playlists: {e}"))
        },
        |res, s, ctx| {
            let mapped = match res {
                Ok(page) => {
                    s.pro.playlists_next_page = page.next_page_token;
                    Ok(Arc::new(page.items))
                }
                Err(e) => {
                    s.pro.playlists_next_page = None;
                    Err(e)
                }
            };
            s.pro.loading_more_playlists = false;
            s.playlists = Some(mapped.clone());
            if let View::Playlists { playlists: _ } = &s.current_view {
                s.current_view = View::Playlists {
                    playlists: Some(mapped),
                };
            }
            ctx.request_repaint();
        },
    );
}

pub fn spawn_load_more_playlists(
    state: Arc<Mutex<AppState>>,
    ctx: egui::Context,
    page_token: String,
) {
    {
        let mut s = lock_state(&state);
        s.pro.loading_more_playlists = true;
    }
    ctx.request_repaint();
    spawn_client_action(
        state,
        ctx,
        "fetch_more_playlists",
        move |client| async move {
            client
                .list_playlists_page(50, Some(&page_token))
                .await
                .map_err(|e| format!("Failed to load more playlists: {e}"))
        },
        |res, s, ctx| {
            s.pro.loading_more_playlists = false;
            match res {
                Ok(page) => {
                    s.pro.playlists_next_page = page.next_page_token;
                    if let Some(Ok(list)) = &mut s.playlists {
                        let v = Arc::make_mut(list);
                        for pl in page.items.iter() {
                            if !v.iter().any(|p| p.id == pl.id) {
                                v.push(pl.clone());
                            }
                        }
                    }
                    if let View::Playlists {
                        playlists: Some(Ok(list)),
                    } = &mut s.current_view
                    {
                        let v = Arc::make_mut(list);
                        for pl in page.items {
                            if !v.iter().any(|p| p.id == pl.id) {
                                v.push(pl);
                            }
                        }
                    }
                }
                Err(e) => s.set_toast(e, true),
            }
            ctx.request_repaint();
        },
    );
}

pub fn fetch_playlist_videos(
    ctx: egui::Context,
    state: Arc<Mutex<AppState>>,
    playlist_id: String,
    _playlist_title: String,
) {
    {
        let mut s = lock_state(&state);
        s.pro.playlist_videos_next_page = None;
        s.pro.loading_more_playlist_videos = false;
    }
    let playlist_id_clone = playlist_id.clone();
    spawn_client_action(
        state,
        ctx,
        "fetch_playlist_videos",
        move |client| async move {
            let mut page = client
                .list_playlist_videos_page(&playlist_id, 50, None)
                .await
                .map_err(|e| format!("Failed to fetch playlist videos: {e}"))?;
            let _ = client.enrich_videos_batch(&mut page.items).await;
            Ok(page)
        },
        move |res, s, ctx| {
            if let View::PlaylistVideos {
                playlist_id: current_id,
                playlist_title: current_title,
                videos: _,
            } = &s.current_view
            {
                if current_id == &playlist_id_clone {
                    let mapped = match res {
                        Ok(page) => {
                            s.pro.playlist_videos_next_page = page.next_page_token;
                            Ok(Arc::new(page.items))
                        }
                        Err(e) => {
                            s.pro.playlist_videos_next_page = None;
                            Err(e)
                        }
                    };
                    s.pro.loading_more_playlist_videos = false;
                    s.current_view = View::PlaylistVideos {
                        playlist_id: playlist_id_clone,
                        playlist_title: current_title.clone(),
                        videos: Some(mapped),
                    };
                }
            }
            ctx.request_repaint();
        },
    );
}

pub fn spawn_load_more_playlist_videos(
    state: Arc<Mutex<AppState>>,
    ctx: egui::Context,
    playlist_id: String,
    page_token: String,
) {
    {
        let mut s = lock_state(&state);
        s.pro.loading_more_playlist_videos = true;
    }
    ctx.request_repaint();
    let pid_clone = playlist_id.clone();
    spawn_client_action(
        state,
        ctx,
        "fetch_more_playlist_videos",
        move |client| async move {
            let mut page = client
                .list_playlist_videos_page(&playlist_id, 50, Some(&page_token))
                .await
                .map_err(|e| format!("Failed to load more playlist videos: {e}"))?;
            let _ = client.enrich_videos_batch(&mut page.items).await;
            Ok(page)
        },
        move |res, s, ctx| {
            s.pro.loading_more_playlist_videos = false;
            if let View::PlaylistVideos {
                playlist_id: current_id,
                videos: Some(Ok(list)),
                ..
            } = &mut s.current_view
            {
                if current_id == &pid_clone {
                    match res {
                        Ok(page) => {
                            Arc::make_mut(list).extend(page.items);
                            s.pro.playlist_videos_next_page = page.next_page_token;
                        }
                        Err(e) => s.set_toast(e, true),
                    }
                }
            }
            ctx.request_repaint();
        },
    );
}

pub fn spawn_load_all_playlist_videos(
    state: Arc<Mutex<AppState>>,
    ctx: egui::Context,
    playlist_id: String,
) {
    let start_token = {
        let mut s = lock_state(&state);
        let tok = s.pro.playlist_videos_next_page.clone();
        if tok.is_none() {
            return;
        }
        s.pro.loading_more_playlist_videos = true;
        tok
    };
    ctx.request_repaint();
    let pid_clone = playlist_id.clone();
    spawn_client_action(
        state,
        ctx,
        "fetch_all_playlist_videos",
        move |client| async move {
            let mut collected = Vec::new();
            let mut token = start_token;
            let mut pages = 0usize;
            while let Some(tok) = token.clone() {
                if pages >= 20 {
                    break;
                }
                let page = client
                    .list_playlist_videos_page(&playlist_id, 50, Some(&tok))
                    .await
                    .map_err(|e| format!("Failed to fetch remaining playlist items: {e}"))?;
                collected.extend(page.items);
                token = page.next_page_token.filter(|t| !t.is_empty());
                pages += 1;
            }
            if !collected.is_empty() {
                let _ = client.enrich_videos_batch(&mut collected).await;
            }
            Ok((collected, token))
        },
        move |res, s, ctx| {
            s.pro.loading_more_playlist_videos = false;
            if let View::PlaylistVideos {
                playlist_id: current_id,
                videos: Some(Ok(list)),
                ..
            } = &mut s.current_view
            {
                if current_id == &pid_clone {
                    match res {
                        Ok((more, next_tok)) => {
                            let added = more.len();
                            Arc::make_mut(list).extend(more);
                            s.pro.playlist_videos_next_page = next_tok;
                            s.set_toast(
                                format!("Loaded {added} additional playlist items."),
                                false,
                            );
                        }
                        Err(e) => s.set_toast(e, true),
                    }
                }
            }
            ctx.request_repaint();
        },
    );
}

pub fn spawn_fetch_comments(state: Arc<Mutex<AppState>>, ctx: egui::Context, video: Video) {
    let video_clone = video.clone();
    let vid_id = video.id.clone();

    // Also fetch SponsorBlock segments in parallel if SponsorBlock is enabled
    let config = youtube_client_lib::load_config();
    if config.sponsorblock_enabled.unwrap_or(true) {
        let sb_state = state.clone();
        let sb_ctx = ctx.clone();
        let sb_vid_id = vid_id.clone();
        let sb_cats = config.sponsorblock_categories.clone();
        tokio::spawn(async move {
            let http = youtube_client_lib::utils::default_http_client();
            let cat_refs: Option<Vec<&str>> = sb_cats
                .as_ref()
                .map(|v| v.iter().map(|s| s.as_str()).collect());
            if let Ok(segments) = youtube_client_lib::sponsorblock::fetch_skip_segments(
                &http,
                &sb_vid_id,
                cat_refs.as_deref(),
            )
            .await
            {
                let mut s = lock_state(&sb_state);
                s.sponsor_segments.insert(sb_vid_id, segments);
                sb_ctx.request_repaint();
            }
        });
    }

    // Also fetch DeArrow clean title in parallel if enabled
    if config.dearrow_enabled.unwrap_or(true) {
        let da_state = state.clone();
        let da_ctx = ctx.clone();
        let da_vid_id = vid_id.clone();
        tokio::spawn(async move {
            let http = youtube_client_lib::utils::default_http_client();
            if let Ok(Some(branding)) =
                youtube_client_lib::dearrow::fetch_dearrow_branding(&http, &da_vid_id).await
            {
                if let Some(clean_title) = branding.title {
                    let mut s = lock_state(&da_state);
                    s.dearrow_titles.insert(da_vid_id, clean_title);
                    da_ctx.request_repaint();
                }
            }
        });
    }

    // Also fetch related videos via configured Invidious failover pool if not in Distraction-Free Mode
    if !config.distraction_free_mode.unwrap_or(false) {
        let mut mirrors = Vec::new();
        if let Some(ref primary) = config.invidious_instance {
            if !primary.trim().is_empty() {
                mirrors.push(primary.clone());
            }
        }
        if let Some(ref extras) = config.invidious_instances {
            mirrors.extend(extras.iter().cloned());
        }
        if !mirrors.is_empty() {
            let rel_state = state.clone();
            let rel_ctx = ctx.clone();
            let rel_vid = vid_id.clone();
            tokio::spawn(async move {
                let http = youtube_client_lib::utils::default_http_client();
                let pool = youtube_client_lib::InvidiousPool::new(http, mirrors);
                if let Some(vids) = pool.fetch_related_videos(&rel_vid, 8).await {
                    let mut s = lock_state(&rel_state);
                    s.related_videos.insert(rel_vid, vids);
                    rel_ctx.request_repaint();
                }
            });
        }
    }

    spawn_client_action(
        state,
        ctx,
        "fetch_video_details_and_comments",
        move |client| async move {
            let details_res = client
                .fetch_video_details(&vid_id)
                .await
                .map_err(|e| e.to_string());
            let comments_res = client
                .fetch_comments_page(&vid_id, 20, None)
                .await
                .map_err(|e| e.to_string());
            Ok((details_res, comments_res))
        },
        move |res: Result<
            (Result<VideoDetails, String>, Result<Page<Comment>, String>),
            String,
        >,
              s,
              ctx| {
            if let View::VideoDetails {
                video: current_video,
                ..
            } = &s.current_view
            {
                if current_video.id == video_clone.id {
                    let (details, comments, next_token) = match res {
                        Ok((d, Ok(page))) => (
                            Some(d.map(Arc::new)),
                            Some(Ok(Arc::new(page.items))),
                            page.next_page_token,
                        ),
                        Ok((d, Err(c_err))) => (Some(d.map(Arc::new)), Some(Err(c_err)), None),
                        Err(e) => (Some(Err(e.clone())), Some(Err(e)), None),
                    };
                    s.current_view = View::VideoDetails {
                        video: video_clone,
                        details,
                        comments,
                        comments_next_page_token: next_token,
                        loading_more_comments: false,
                    };
                }
            }
            ctx.request_repaint();
        },
    );
}

pub fn spawn_fetch_more_comments(
    state: Arc<Mutex<AppState>>,
    ctx: egui::Context,
    video_id: String,
    page_token: String,
) {
    {
        let mut s = lock_state(&state);
        if let View::VideoDetails {
            video: current_video,
            loading_more_comments,
            ..
        } = &mut s.current_view
        {
            if current_video.id == video_id {
                *loading_more_comments = true;
            }
        }
    }

    let vid_clone = video_id.clone();
    spawn_client_action(
        state,
        ctx,
        "fetch_more_comments",
        move |client| async move {
            client
                .fetch_comments_page(&video_id, 20, Some(&page_token))
                .await
                .map_err(|e| format!("Failed to load more comments: {e}"))
        },
        move |res, s, ctx| {
            if let View::VideoDetails {
                video: current_video,
                comments: Some(Ok(list)),
                comments_next_page_token,
                loading_more_comments,
                ..
            } = &mut s.current_view
            {
                if current_video.id == vid_clone {
                    *loading_more_comments = false;
                    match res {
                        Ok(page) => {
                            Arc::make_mut(list).extend(page.items);
                            *comments_next_page_token = page.next_page_token;
                        }
                        Err(err) => {
                            s.set_toast(err, true);
                        }
                    }
                }
            }
            ctx.request_repaint();
        },
    );
}

pub fn spawn_post_comment(
    state: Arc<Mutex<AppState>>,
    ctx: egui::Context,
    video_id: String,
    text: String,
) {
    let video_id_clone = video_id.clone();
    spawn_client_action(
        state,
        ctx,
        "post_comment",
        move |client| async move {
            client
                .post_comment(&video_id, &text)
                .await
                .map_err(|e| format!("Failed to post comment: {e}"))
        },
        move |res, s, ctx| {
            match res {
                Ok(new_comment) => {
                    if let View::VideoDetails {
                        video: current_video,
                        comments: Some(Ok(list)),
                        ..
                    } = &mut s.current_view
                    {
                        if current_video.id == video_id_clone {
                            Arc::make_mut(list).insert(0, new_comment);
                        }
                    }
                    s.set_toast("Comment posted successfully!", false);
                }
                Err(err) => {
                    s.set_toast(err, true);
                }
            }
            ctx.request_repaint();
        },
    );
}

pub fn spawn_create_playlist(
    state: Arc<Mutex<AppState>>,
    ctx: egui::Context,
    title: String,
    description: Option<String>,
) {
    let title_clone = title.clone();
    spawn_client_action(
        state.clone(),
        ctx.clone(),
        "create_playlist",
        move |client| async move {
            client
                .create_playlist(&title, description.as_deref())
                .await
                .map_err(|e| format!("Failed to create playlist: {e}"))
        },
        move |res, s, ctx| {
            match res {
                Ok(new_pl) => {
                    if let Some(Ok(list)) = &mut s.playlists {
                        Arc::make_mut(list).insert(0, new_pl.clone());
                    }
                    if let View::Playlists {
                        playlists: Some(Ok(list)),
                    } = &mut s.current_view
                    {
                        Arc::make_mut(list).insert(0, new_pl);
                    }
                    s.set_toast(format!("Playlist '{title_clone}' created!"), false);
                }
                Err(err) => {
                    s.set_toast(err, true);
                }
            }
            ctx.request_repaint();
        },
    );
}

pub fn spawn_delete_playlist(state: Arc<Mutex<AppState>>, ctx: egui::Context, playlist_id: String) {
    {
        let mut s = lock_state(&state);
        s.set_toast("Deleting playlist...", false);
    }
    ctx.request_repaint();
    let pid_clone = playlist_id.clone();
    spawn_client_action(
        state,
        ctx,
        "delete_playlist",
        move |client| async move {
            client
                .delete_playlist(&playlist_id)
                .await
                .map_err(|e| format!("Failed to delete playlist: {e}"))
        },
        move |res, s, ctx| {
            match res {
                Ok(()) => {
                    if let Some(Ok(list)) = &mut s.playlists {
                        Arc::make_mut(list).retain(|p| p.id != pid_clone);
                    }
                    if let View::Playlists {
                        playlists: Some(Ok(list)),
                    } = &mut s.current_view
                    {
                        Arc::make_mut(list).retain(|p| p.id != pid_clone);
                    }
                    s.set_toast("Playlist deleted.", false);
                }
                Err(err) => {
                    s.set_toast(err, true);
                }
            }
            ctx.request_repaint();
        },
    );
}

pub fn spawn_subscribe(state: Arc<Mutex<AppState>>, ctx: egui::Context, channel_id: String) {
    let state_clone = state.clone();
    spawn_client_action(
        state,
        ctx,
        "subscribe",
        move |client| async move {
            client
                .subscribe_to_channel(&channel_id)
                .await
                .map_err(|e| format!("Failed to subscribe: {e}"))
        },
        move |res, s, ctx| match res {
            Ok(_) => {
                s.set_toast("Subscribed to channel!", false);
                spawn_fetch_subscriptions(state_clone, ctx.clone());
            }
            Err(err) => {
                s.set_toast(err, true);
                ctx.request_repaint();
            }
        },
    );
}

pub fn spawn_unsubscribe(state: Arc<Mutex<AppState>>, ctx: egui::Context, subscription_id: String) {
    let state_clone = state.clone();
    spawn_client_action(
        state,
        ctx,
        "unsubscribe",
        move |client| async move {
            client
                .unsubscribe_from_channel(&subscription_id)
                .await
                .map_err(|e| format!("Failed to unsubscribe: {e}"))
        },
        move |res, s, ctx| match res {
            Ok(()) => {
                s.set_toast("Unsubscribed from channel.", false);
                spawn_fetch_subscriptions(state_clone, ctx.clone());
            }
            Err(err) => {
                s.set_toast(err, true);
                ctx.request_repaint();
            }
        },
    );
}

pub fn spawn_rate_video(
    state: Arc<Mutex<AppState>>,
    ctx: egui::Context,
    video_id: String,
    rating: String,
) {
    spawn_client_action(
        state,
        ctx,
        "rate_video",
        move |client| async move {
            client
                .rate_video(&video_id, &rating)
                .await
                .map_err(|e| format!("Failed to rate: {e}"))?;
            Ok((video_id, rating))
        },
        move |res, s, ctx| {
            match res {
                Ok((vid, rat)) => {
                    youtube_client_lib::utils::append_to_log(
                        &s.log_file,
                        "INFO",
                        &format!("Successfully rated video {vid} as {rat}"),
                    );
                    let msg = match rat.as_str() {
                        "like" => "Liked video 👍",
                        "dislike" => "Disliked video 👎",
                        _ => "Removed video rating",
                    };
                    s.set_toast(msg, false);
                }
                Err(err) => {
                    s.set_toast(err, true);
                }
            }
            ctx.request_repaint();
        },
    );
}

pub fn spawn_add_to_playlist(
    state: Arc<Mutex<AppState>>,
    ctx: egui::Context,
    playlist_id: String,
    playlist_title: String,
    video_id: String,
) {
    let pid_clone = playlist_id.clone();
    spawn_client_action(
        state,
        ctx,
        "add_to_playlist",
        move |client| async move {
            client
                .add_to_playlist(&playlist_id, &video_id)
                .await
                .map_err(|e| format!("Failed to add to playlist: {e}"))?;
            Ok(format!("Added to '{playlist_title}'"))
        },
        move |res, s, ctx| {
            match &res {
                Ok(msg) => {
                    if let Some(Ok(pls)) = &mut s.playlists {
                        if let Some(found) =
                            Arc::make_mut(pls).iter_mut().find(|p| p.id == pid_clone)
                        {
                            found.video_count += 1;
                        }
                    }
                    for hist in &mut s.view_history {
                        if let View::Playlists {
                            playlists: Some(Ok(pls)),
                        } = hist
                        {
                            if let Some(found) =
                                Arc::make_mut(pls).iter_mut().find(|p| p.id == pid_clone)
                            {
                                found.video_count += 1;
                            }
                        }
                    }
                    s.set_toast(msg.clone(), false);
                }
                Err(err) => s.set_toast(err.clone(), true),
            }
            s.playlist_action_status = Some(res);
            ctx.request_repaint();
        },
    );
}

pub fn spawn_remove_from_playlist(
    state: Arc<Mutex<AppState>>,
    ctx: egui::Context,
    playlist_id: String,
    playlist_title: String,
    playlist_item_id: String,
    video_id: String,
) {
    {
        let mut s = lock_state(&state);
        s.set_toast(format!("Removing video from '{playlist_title}'..."), false);
    }
    ctx.request_repaint();
    let pid_clone = playlist_id.clone();
    let pitem_clone = playlist_item_id.clone();
    let vid_clone = video_id.clone();
    spawn_client_action(
        state,
        ctx,
        "remove_from_playlist",
        move |client| async move {
            client
                .remove_from_playlist(&playlist_item_id)
                .await
                .map_err(|e| format!("Failed to remove from playlist: {e}"))?;
            Ok(format!("Removed video from '{playlist_title}'"))
        },
        move |res, s, ctx| {
            match res {
                Ok(msg) => {
                    let keep_item = |v: &Video| {
                        if !pitem_clone.is_empty() && v.playlist_item_id.is_some() {
                            v.playlist_item_id.as_deref() != Some(pitem_clone.as_str())
                        } else {
                            v.id != vid_clone
                        }
                    };
                    match &mut s.current_view {
                        View::PlaylistVideos {
                            playlist_id: current_id,
                            videos: Some(Ok(list)),
                            ..
                        } if current_id == &pid_clone => {
                            Arc::make_mut(list).retain(keep_item);
                        }
                        View::VideoDetails {
                            video: current_video,
                            ..
                        } if current_video.playlist_item_id.as_deref()
                            == Some(pitem_clone.as_str()) =>
                        {
                            current_video.playlist_item_id = None;
                        }
                        _ => {}
                    }
                    for hist in &mut s.view_history {
                        match hist {
                            View::PlaylistVideos {
                                playlist_id: hist_id,
                                videos: Some(Ok(list)),
                                ..
                            } if hist_id == &pid_clone => {
                                Arc::make_mut(list).retain(keep_item);
                            }
                            View::Playlists {
                                playlists: Some(Ok(pls)),
                            } => {
                                if let Some(found) =
                                    Arc::make_mut(pls).iter_mut().find(|p| p.id == pid_clone)
                                {
                                    found.video_count = found.video_count.saturating_sub(1);
                                }
                            }
                            _ => {}
                        }
                    }
                    if let Some(Ok(pls)) = &mut s.playlists {
                        if let Some(found) =
                            Arc::make_mut(pls).iter_mut().find(|p| p.id == pid_clone)
                        {
                            found.video_count = found.video_count.saturating_sub(1);
                        }
                    }
                    s.playlist_action_status = Some(Ok(msg.clone()));
                    s.set_toast(msg, false);
                }
                Err(err) => {
                    s.playlist_action_status = Some(Err(err.clone()));
                    s.set_toast(err, true);
                }
            }
            ctx.request_repaint();
        },
    );
}

fn get_thumbnail_cache_path(url: &str) -> std::path::PathBuf {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};

    let cache_dir = youtube_client_lib::config::get_global_config_dir()
        .map(|d| d.join("thumbnails"))
        .unwrap_or_else(|| std::path::PathBuf::from("thumbnails"));

    let mut hasher = DefaultHasher::new();
    url.hash(&mut hasher);
    let hash_val = hasher.finish();
    cache_dir.join(format!("{hash_val:016x}.bin"))
}

const MAX_THUMBNAIL_BYTES: usize = 10 * 1024 * 1024;

pub fn fetch_thumbnail(
    ctx: egui::Context,
    state: Arc<Mutex<AppState>>,
    http_client: reqwest::Client,
    channel_id: String,
    url: String,
) {
    tokio::spawn(async move {
        let success = async {
            let cache_path = get_thumbnail_cache_path(&url);
            let bytes = if cache_path.exists() {
                let meta = tokio::fs::metadata(&cache_path).await.ok()?;
                if meta.len() > MAX_THUMBNAIL_BYTES as u64 {
                    return None;
                }
                tokio::fs::read(&cache_path).await.ok()
            } else {
                let response = http_client.get(&url).send().await.ok()?;
                if response
                    .content_length()
                    .is_some_and(|len| len > MAX_THUMBNAIL_BYTES as u64)
                {
                    return None;
                }
                let fetched = response.bytes().await.ok()?;
                if fetched.len() > MAX_THUMBNAIL_BYTES {
                    return None;
                }
                if let Some(parent) = cache_path.parent() {
                    let _ = tokio::fs::create_dir_all(parent).await;
                }
                let _ = tokio::fs::write(&cache_path, &fetched).await;
                Some(fetched.to_vec())
            }?;
            if bytes.len() > MAX_THUMBNAIL_BYTES {
                return None;
            }

            let (size, pixels) = tokio::task::spawn_blocking(move || {
                let img = image::load_from_memory(&bytes).ok()?;
                let size = [img.width() as usize, img.height() as usize];
                let rgba = img.to_rgba8();
                Some((size, rgba.into_raw()))
            })
            .await
            .ok()
            .flatten()?;

            let color_image = egui::ColorImage::from_rgba_unmultiplied(size, &pixels);

            let texture = ctx.load_texture(
                format!("thumb_{channel_id}"),
                color_image,
                Default::default(),
            );

            let mut s = lock_state(&state);
            if let Some(t) = s.thumbnails.get_mut(&channel_id) {
                t.texture = Some(texture);
                t.loading = false;
            }
            ctx.request_repaint();
            Some(())
        }
        .await;

        if success.is_none() {
            let mut s = lock_state(&state);
            if let Some(t) = s.thumbnails.get_mut(&channel_id) {
                t.loading = false;
            }
        }
    });
}

pub fn spawn_fetch_transcript(
    state: Arc<Mutex<AppState>>,
    ctx: egui::Context,
    video_id: String,
    lang: String,
) {
    tokio::spawn(async move {
        let res = youtube_client_lib::fetch_transcript_via_ytdlp(&video_id, &lang)
            .await
            .map_err(|e| e.to_string());
        let mut s = lock_state(&state);
        match &res {
            Ok(cues) => s.set_toast(format!("Loaded transcript ({} cues)", cues.len()), false),
            Err(e) => s.set_toast(format!("Transcript unavailable: {e}"), true),
        }
        s.transcripts.insert(video_id, res);
        ctx.request_repaint();
    });
}

pub fn spawn_download_clip(
    state: Arc<Mutex<AppState>>,
    ctx: egui::Context,
    video: Video,
    start: String,
    end: String,
    is_audio: bool,
) {
    let section = format!("*{}-{}", start.trim(), end.trim());
    let video_id = video.id.clone();
    let video_title = video.title.clone();
    let (downloads_base, log_file) = {
        let mut s = lock_state(&state);
        s.set_toast(format!("Downloading clip ({start}–{end})..."), false);
        (s.downloads_dir.clone(), s.log_file.clone())
    };
    tokio::spawn(async move {
        let ext = if is_audio { "mp3" } else { "mp4" };
        let safe_title = youtube_client_lib::utils::sanitize_filename(&video_title);
        let safe_range = format!("{start}_{end}").replace(':', "-");
        let clip_dir = downloads_base.join("Clips");
        let _ = std::fs::create_dir_all(&clip_dir);
        let out_path = clip_dir.join(format!("{safe_title}_{safe_range}_[{video_id}].{ext}"));

        let format = if is_audio {
            youtube_client_lib::download::DownloadFormat::Mp3
        } else {
            youtube_client_lib::download::DownloadFormat::Mp4
        };
        let config = youtube_client_lib::load_config();
        let mut opts = youtube_client_lib::download::DownloadOptions::new(format)
            .with_log_file(log_file)
            .with_sections(section)
            .with_embed_metadata(config.embed_metadata.unwrap_or(true));
        if let Some(ref rate) = config.download_rate_limit {
            opts = opts.with_rate_limit(rate);
        }
        if let Some(ref proxy) = config.proxy_url {
            opts = opts.with_proxy(proxy);
        }

        let res = youtube_client_lib::download::download_video_with_options(
            &video_id,
            &out_path,
            &opts,
            |_| {},
        )
        .await;
        let mut s = lock_state(&state);
        match res {
            Ok(()) => {
                s.set_toast(
                    format!(
                        "Saved clip to {}",
                        out_path.file_name().unwrap_or_default().to_string_lossy()
                    ),
                    false,
                );
                drop(s);
                spawn_refresh_library(state.clone(), ctx.clone());
            }
            Err(e) => {
                s.set_toast(format!("Clip download failed: {e}"), true);
            }
        }
        ctx.request_repaint();
    });
}

/// Silently pre-resolve direct `(video_url, audio_url)` via `yt-dlp -g` in the background
/// so pressing Play, replaying after Stop, popping out, or advancing a playlist starts MPV
/// in ~2-3s (`--ytdl=no`) instead of waiting ~15s for `ytdl_hook`.
pub fn spawn_prefetch_stream_urls(state: Arc<Mutex<AppState>>, video_id: String) {
    if !youtube_client_lib::utils::is_valid_video_id(&video_id) {
        return;
    }
    let key = {
        let mut s = lock_state(&state);
        if s.mock_backend.is_some() {
            return;
        }
        let max_h = s.pro.stream_max_height.unwrap_or(1080);
        let k = (video_id.clone(), max_h);
        if s.pro
            .resolved_streams
            .get(&k)
            .is_some_and(|cached| cached.is_fresh())
        {
            return;
        }
        if !s.pro.prefetching_streams.insert(k.clone()) {
            return;
        }
        k
    };

    tokio::spawn(async move {
        let cf = youtube_client_lib::config::resolve_cookies_file(None);
        let cb = if cf.is_none() {
            youtube_client_lib::config::resolve_cookies_from_browser(None)
        } else {
            None
        };
        let res = youtube_client_lib::player::resolve_direct_stream_urls(
            &key.0,
            key.1,
            cf.as_deref(),
            cb.as_deref(),
        )
        .await;
        let mut s = lock_state(&state);
        s.pro.prefetching_streams.remove(&key);
        if let Ok(resolved) = res {
            if s.pro.resolved_streams.len() >= 32 {
                if let Some(oldest) = s
                    .pro
                    .resolved_streams
                    .iter()
                    .min_by_key(|(_, v)| v.resolved_at)
                    .map(|(k, _)| k.clone())
                {
                    s.pro.resolved_streams.remove(&oldest);
                }
            }
            s.pro.resolved_streams.insert(key, resolved);
        }
    });
}
