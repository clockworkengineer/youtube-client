use eframe::egui;
use std::sync::{Arc, Mutex};

use crate::actions::{
    fetch_playlist_videos, fetch_search_results, fetch_videos, spawn_add_to_playlist,
    spawn_create_playlist, spawn_delete_playlist, spawn_download_clip,
    spawn_fetch_channel_playlists, spawn_fetch_comments, spawn_fetch_more_comments,
    spawn_fetch_new_videos, spawn_fetch_playlists, spawn_fetch_subscriptions,
    spawn_fetch_transcript, spawn_load_all_playlist_videos, spawn_load_more_channel_videos,
    spawn_load_more_playlist_videos, spawn_load_more_playlists, spawn_load_more_search_results,
    spawn_post_comment, spawn_rate_video, spawn_remove_from_playlist,
    spawn_request_search_suggestions, spawn_subscribe, spawn_unsubscribe,
};
use crate::types::{AppState, PendingAction, View, lock_state};

/// Handle YouTube media library, feed, playlist, comment, and subscription actions (Single Responsibility Principle).
pub fn handle_library_action(
    action: &PendingAction,
    state: &Arc<Mutex<AppState>>,
    ctx: &egui::Context,
) -> bool {
    match action {
        PendingAction::RetrySubscriptions => {
            {
                let mut s_lock = lock_state(state);
                s_lock.subscriptions = None;
            }
            spawn_fetch_subscriptions(state.clone(), ctx.clone());
            true
        }
        PendingAction::LoadNewVideos => {
            {
                let mut s_lock = lock_state(state);
                s_lock.new_videos = None;
                s_lock.current_view = View::NewVideos;
            }
            spawn_fetch_new_videos(state.clone(), ctx.clone());
            true
        }
        PendingAction::ClearAllNewVideos => {
            let mut s_lock = lock_state(state);
            let ids_to_clear: Vec<String> = match &s_lock.new_videos {
                Some(Ok(vids)) => vids.iter().map(|v| v.id.clone()).collect(),
                _ => Vec::new(),
            };
            let count = ids_to_clear.len();
            for id in ids_to_clear {
                s_lock.cleared_video_ids.insert(id);
            }
            s_lock.save_cleared_videos();
            s_lock.new_videos = Some(Ok(Arc::new(Vec::new())));
            s_lock.last_dismissed_video = None;
            s_lock.set_toast(
                format!("Cleared {count} videos from feed. Use 'Restore All' to undo."),
                false,
            );
            true
        }
        PendingAction::DismissNewVideo { video_id } => {
            let mut s_lock = lock_state(state);
            s_lock.cleared_video_ids.insert(video_id.clone());
            s_lock.last_dismissed_video = Some(video_id.clone());
            s_lock.save_cleared_videos();
            if let Some(Ok(ref mut vids)) = s_lock.new_videos {
                Arc::make_mut(vids).retain(|v| v.id != *video_id);
            }
            s_lock.set_toast("Video dismissed. Click '↩ Undo' to restore.", false);
            true
        }
        PendingAction::UndoDismissVideo => {
            let restored = {
                let mut s_lock = lock_state(state);
                if let Some(vid_id) = s_lock.last_dismissed_video.take() {
                    s_lock.cleared_video_ids.remove(&vid_id);
                    s_lock.save_cleared_videos();
                    s_lock.new_videos = None;
                    s_lock.set_toast("Restored dismissed video.", false);
                    true
                } else {
                    false
                }
            };
            if restored {
                spawn_fetch_new_videos(state.clone(), ctx.clone());
            }
            true
        }
        PendingAction::ResetClearedVideos => {
            {
                let mut s_lock = lock_state(state);
                s_lock.cleared_video_ids.clear();
                s_lock.last_dismissed_video = None;
                s_lock.save_cleared_videos();
                s_lock.new_videos = None;
                s_lock.set_toast("Restored all previously dismissed videos.", false);
            }
            spawn_fetch_new_videos(state.clone(), ctx.clone());
            true
        }
        PendingAction::LoadChannel {
            id,
            title,
            description,
        } => {
            {
                let mut s_lock = lock_state(state);
                s_lock.navigate_to(View::ChannelVideos {
                    channel_id: id.clone(),
                    channel_title: title.clone(),
                    channel_description: description.clone(),
                    channel_details: None,
                    videos: None,
                });
            }
            fetch_videos(ctx.clone(), state.clone(), id.clone(), title.clone());
            true
        }
        PendingAction::RetryVideos {
            id,
            title,
            description,
        } => {
            {
                let mut s_lock = lock_state(state);
                s_lock.current_view = View::ChannelVideos {
                    channel_id: id.clone(),
                    channel_title: title.clone(),
                    channel_description: description.clone(),
                    channel_details: None,
                    videos: None,
                };
            }
            fetch_videos(ctx.clone(), state.clone(), id.clone(), title.clone());
            true
        }
        PendingAction::Search { query, filter } => {
            let trimmed = query.trim().to_string();
            if trimmed.is_empty() {
                return true;
            }
            {
                let mut s_lock = lock_state(state);
                s_lock.record_search(&trimmed);
                s_lock.navigate_to(View::SearchResults {
                    query: trimmed.clone(),
                    videos: None,
                });
            }
            fetch_search_results(ctx.clone(), state.clone(), trimmed, filter.clone());
            true
        }
        PendingAction::RetrySearch { query, filter } => {
            {
                let mut s_lock = lock_state(state);
                s_lock.current_view = View::SearchResults {
                    query: query.clone(),
                    videos: None,
                };
            }
            fetch_search_results(ctx.clone(), state.clone(), query.clone(), filter.clone());
            true
        }
        PendingAction::ClearRecentSearches => {
            let mut s_lock = lock_state(state);
            s_lock.recent_searches.clear();
            s_lock.set_toast("Recent search history cleared.", false);
            true
        }
        PendingAction::LoadPlaylists => {
            let cache = {
                let mut s_lock = lock_state(state);
                let cached = s_lock.playlists.clone();
                s_lock.navigate_clear_history(View::Playlists {
                    playlists: cached.clone(),
                });
                cached
            };
            if cache.is_none() {
                spawn_fetch_playlists(state.clone(), ctx.clone());
            }
            true
        }
        PendingAction::RetryPlaylists => {
            {
                let mut s_lock = lock_state(state);
                s_lock.playlists = None;
                s_lock.current_view = View::Playlists { playlists: None };
            }
            spawn_fetch_playlists(state.clone(), ctx.clone());
            true
        }
        PendingAction::LoadPlaylistVideos { id, title } => {
            {
                let mut s_lock = lock_state(state);
                s_lock.navigate_to(View::PlaylistVideos {
                    playlist_id: id.clone(),
                    playlist_title: title.clone(),
                    videos: None,
                });
            }
            fetch_playlist_videos(ctx.clone(), state.clone(), id.clone(), title.clone());
            true
        }
        PendingAction::RetryPlaylistVideos { id, title } => {
            {
                let mut s_lock = lock_state(state);
                s_lock.current_view = View::PlaylistVideos {
                    playlist_id: id.clone(),
                    playlist_title: title.clone(),
                    videos: None,
                };
            }
            fetch_playlist_videos(ctx.clone(), state.clone(), id.clone(), title.clone());
            true
        }
        PendingAction::LoadVideoDetails { video } => {
            let cache = {
                let mut s_lock = lock_state(state);
                s_lock.playlist_action_status = None;
                s_lock.navigate_to(View::VideoDetails {
                    video: video.clone(),
                    details: None,
                    comments: None,
                    comments_next_page_token: None,
                    loading_more_comments: false,
                });
                s_lock.playlists.clone()
            };
            spawn_fetch_comments(state.clone(), ctx.clone(), video.clone());
            crate::actions::spawn_prefetch_stream_urls(state.clone(), video.id.clone());
            if cache.is_none() {
                spawn_fetch_playlists(state.clone(), ctx.clone());
            }
            true
        }
        PendingAction::RetryVideoDetails { video } => {
            let cache = {
                let mut s_lock = lock_state(state);
                s_lock.playlist_action_status = None;
                s_lock.current_view = View::VideoDetails {
                    video: video.clone(),
                    details: None,
                    comments: None,
                    comments_next_page_token: None,
                    loading_more_comments: false,
                };
                s_lock.playlists.clone()
            };
            spawn_fetch_comments(state.clone(), ctx.clone(), video.clone());
            crate::actions::spawn_prefetch_stream_urls(state.clone(), video.id.clone());
            if cache.is_none() {
                spawn_fetch_playlists(state.clone(), ctx.clone());
            }
            true
        }
        PendingAction::PostComment { video_id, text } => {
            spawn_post_comment(state.clone(), ctx.clone(), video_id.clone(), text.clone());
            true
        }
        PendingAction::LoadMoreComments {
            video_id,
            page_token,
        } => {
            spawn_fetch_more_comments(
                state.clone(),
                ctx.clone(),
                video_id.clone(),
                page_token.clone(),
            );
            true
        }
        PendingAction::CreatePlaylist { title, description } => {
            spawn_create_playlist(
                state.clone(),
                ctx.clone(),
                title.clone(),
                description.clone(),
            );
            true
        }
        PendingAction::DeletePlaylist { playlist_id } => {
            spawn_delete_playlist(state.clone(), ctx.clone(), playlist_id.clone());
            true
        }
        PendingAction::Subscribe { channel_id } => {
            spawn_subscribe(state.clone(), ctx.clone(), channel_id.clone());
            true
        }
        PendingAction::Unsubscribe { subscription_id } => {
            spawn_unsubscribe(state.clone(), ctx.clone(), subscription_id.clone());
            true
        }
        PendingAction::RateVideo { video_id, rating } => {
            spawn_rate_video(state.clone(), ctx.clone(), video_id.clone(), rating.clone());
            true
        }
        PendingAction::AddToPlaylist {
            playlist_id,
            playlist_title,
            video_id,
        } => {
            spawn_add_to_playlist(
                state.clone(),
                ctx.clone(),
                playlist_id.clone(),
                playlist_title.clone(),
                video_id.clone(),
            );
            true
        }
        PendingAction::RemoveFromPlaylist {
            playlist_id,
            playlist_title,
            playlist_item_id,
            video_id,
        } => {
            spawn_remove_from_playlist(
                state.clone(),
                ctx.clone(),
                playlist_id.clone(),
                playlist_title.clone(),
                playlist_item_id.clone(),
                video_id.clone(),
            );
            true
        }
        PendingAction::ExportSubscriptionsOpml => {
            let mut s_lock = lock_state(state);
            if let Some(Ok(ref subs)) = s_lock.subscriptions {
                let imports: Vec<youtube_client_lib::SubscriptionImport> = subs
                    .iter()
                    .map(youtube_client_lib::SubscriptionImport::from)
                    .collect();
                let opml = youtube_client_lib::export_subscriptions_to_opml(&imports);
                let export_path = s_lock.downloads_dir.join("youtube_subscriptions.opml");
                if let Err(e) = std::fs::create_dir_all(&s_lock.downloads_dir) {
                    s_lock.set_toast(format!("Failed to create directory: {e}"), true);
                } else {
                    match std::fs::write(&export_path, opml) {
                        Ok(_) => {
                            let count = imports.len();
                            s_lock.set_toast(
                                format!(
                                    "Exported {count} subscriptions to {}",
                                    export_path.display()
                                ),
                                false,
                            );
                        }
                        Err(e) => {
                            s_lock.set_toast(format!("Failed to write OPML file: {e}"), true);
                        }
                    }
                }
            } else {
                s_lock.set_toast("No subscriptions loaded yet to export.", true);
            }
            true
        }
        PendingAction::ImportSubscriptionsFile { path } => {
            let mut s_lock = lock_state(state);
            let registry = youtube_client_lib::SubscriptionFormatRegistry::with_defaults();
            match registry.import_file(path) {
                Ok(imported) => {
                    let count = imported.len();
                    if count == 0 {
                        s_lock.set_toast("No channels found in file.", true);
                    } else {
                        if let Some(ref backend) = s_lock.cached_backend {
                            if let Some(store) = backend.local_store() {
                                let _ = store.import_subscriptions(&imported);
                            }
                        }
                        let mut current = match s_lock.subscriptions.take() {
                            Some(Ok(subs)) => Arc::unwrap_or_clone(subs),
                            _ => Vec::new(),
                        };
                        for imp in imported {
                            if !current.iter().any(|s| s.channel_id == imp.channel_id) {
                                current.push(youtube_client_lib::Subscription {
                                    id: format!("import_{}", imp.channel_id),
                                    title: imp.channel_title,
                                    description: String::new(),
                                    channel_id: imp.channel_id,
                                    thumbnail_url: String::new(),
                                });
                            }
                        }
                        s_lock.subscriptions = Some(Ok(Arc::new(current)));
                        s_lock.set_toast(
                            format!(
                                "Imported {count} subscriptions from {}",
                                path.file_name().unwrap_or_default().to_string_lossy()
                            ),
                            false,
                        );
                    }
                }
                Err(e) => {
                    s_lock.set_toast(format!("Failed to import subscriptions: {e}"), true);
                }
            }
            true
        }
        PendingAction::DeleteDownloadedFile { path, video_id } => {
            let mut s_lock = lock_state(state);
            match std::fs::remove_file(path) {
                Ok(_) => {
                    if let Some(vid) = video_id {
                        s_lock.downloads.remove(vid);
                    }
                    s_lock.library_items.retain(|i| i.path != *path);
                    s_lock.set_toast(
                        format!(
                            "Deleted file: {}",
                            path.file_name().unwrap_or_default().to_string_lossy()
                        ),
                        false,
                    );
                }
                Err(e) => {
                    s_lock.set_toast(format!("Failed to delete file: {e}"), true);
                }
            }
            ctx.request_repaint();
            true
        }
        PendingAction::ClearHistory => {
            let mut s_lock = lock_state(state);
            s_lock.playback_positions.clear();
            s_lock.save_playback_positions();
            s_lock.set_toast("Watch history cleared.", false);
            ctx.request_repaint();
            true
        }
        PendingAction::RemoveHistoryItem { video_id } => {
            let mut s_lock = lock_state(state);
            if let Some(removed) = s_lock.playback_positions.remove(video_id) {
                let label = removed.title.clone().unwrap_or_else(|| video_id.clone());
                s_lock.pro.last_removed_history = Some((video_id.clone(), removed));
                s_lock.save_playback_positions();
                s_lock.set_toast_with_action(
                    format!("Removed '{label}' from watch history."),
                    false,
                    "↩ Undo",
                    PendingAction::UndoRemoveHistory,
                );
            }
            ctx.request_repaint();
            true
        }
        PendingAction::UndoRemoveHistory => {
            let mut s_lock = lock_state(state);
            if let Some((vid, prog)) = s_lock.pro.last_removed_history.take() {
                s_lock.playback_positions.insert(vid, prog);
                s_lock.save_playback_positions();
                s_lock.set_toast("Restored item to watch history.", false);
            }
            ctx.request_repaint();
            true
        }
        PendingAction::OpenFolder { path } => {
            let folder = resolve_folder_path(path);
            if !folder.exists() {
                let _ = std::fs::create_dir_all(&folder);
            }
            if let Err(e) = open_folder_native(&folder) {
                let mut s_lock = lock_state(state);
                s_lock.set_toast(format!("Failed to open folder: {e}"), true);
            }
            true
        }
        PendingAction::OpenFile { path } => {
            let file_path = resolve_absolute_path(path);
            if let Some(parent) = file_path.parent() {
                if !parent.as_os_str().is_empty() && !parent.exists() {
                    let _ = std::fs::create_dir_all(parent);
                }
            }
            if !file_path.exists() {
                let _ = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&file_path);
            }
            if let Err(e) = open_file_native(&file_path) {
                let mut s_lock = lock_state(state);
                s_lock.set_toast(format!("Failed to open file: {e}"), true);
            }
            true
        }
        PendingAction::ToggleWatched { video_id } => {
            let mut s_lock = lock_state(state);
            let now_watched = if s_lock.watched_video_ids.contains(video_id) {
                s_lock.watched_video_ids.remove(video_id);
                false
            } else {
                s_lock.watched_video_ids.insert(video_id.clone());
                s_lock.playback_positions.remove(video_id);
                s_lock.save_playback_positions();
                true
            };
            s_lock.save_watched_videos();
            s_lock.set_toast(
                if now_watched {
                    "Marked video as watched."
                } else {
                    "Marked video as unwatched."
                },
                false,
            );
            ctx.request_repaint();
            true
        }
        PendingAction::ToggleWatchLater { video } => {
            let store = youtube_client_lib::LocalProfileStore::load_default();
            let existing = store.list_playlist_videos(youtube_client_lib::WATCH_LATER_PLAYLIST_ID);
            let removed = if let Some(found) = existing.iter().find(|v| v.id == video.id) {
                if let Some(ref item_id) = found.playlist_item_id {
                    let _ = store.remove_from_playlist(item_id);
                }
                true
            } else {
                let _ = store.add_video_to_playlist(
                    youtube_client_lib::WATCH_LATER_PLAYLIST_ID,
                    video.clone(),
                );
                false
            };
            let mut s_lock = lock_state(state);
            s_lock.set_toast(
                if removed {
                    format!("Removed '{}' from Watch Later.", video.title)
                } else {
                    format!("Saved '{}' to Watch Later.", video.title)
                },
                false,
            );
            ctx.request_repaint();
            true
        }
        PendingAction::BlockChannel { channel_title } => {
            let trimmed = channel_title.trim();
            if !trimmed.is_empty() {
                let store = youtube_client_lib::LocalProfileStore::load_default();
                let mut rules = store.filter_rules();
                if !rules
                    .blocked_channels
                    .iter()
                    .any(|c| c.eq_ignore_ascii_case(trimmed))
                {
                    rules.blocked_channels.push(trimmed.to_string());
                    let _ = store.set_filter_rules(rules);
                }
                let mut s_lock = lock_state(state);
                if let Some(Ok(vids)) = &s_lock.new_videos {
                    let filtered: Vec<youtube_client_lib::Video> = vids
                        .iter()
                        .filter(|v| !v.channel_title.eq_ignore_ascii_case(trimmed))
                        .cloned()
                        .collect();
                    s_lock.new_videos = Some(Ok(Arc::new(filtered)));
                }
                s_lock.set_toast(format!("Blocked channel '{trimmed}' from feeds."), false);
                ctx.request_repaint();
            }
            true
        }
        PendingAction::CreateChannelGroup { name } => {
            let trimmed = name.trim();
            if !trimmed.is_empty() {
                let store = youtube_client_lib::LocalProfileStore::load_default();
                let _ = store.create_group(trimmed);
                let mut s_lock = lock_state(state);
                s_lock.set_toast(format!("Created channel group '{trimmed}'."), false);
                ctx.request_repaint();
            }
            true
        }
        PendingAction::AssignChannelGroup { channel_id, group } => {
            let store = youtube_client_lib::LocalProfileStore::load_default();
            let res = store.assign_channel_to_group(channel_id, group);
            let mut s_lock = lock_state(state);
            match res {
                Ok(()) => s_lock.set_toast(format!("Assigned channel to group '{group}'."), false),
                Err(e) => s_lock.set_toast(format!("Could not assign group: {e}"), true),
            }
            ctx.request_repaint();
            true
        }
        PendingAction::FetchTranscript { video_id, lang } => {
            spawn_fetch_transcript(state.clone(), ctx.clone(), video_id.clone(), lang.clone());
            true
        }
        PendingAction::DownloadClip {
            video,
            start,
            end,
            is_audio,
        } => {
            spawn_download_clip(
                state.clone(),
                ctx.clone(),
                video.clone(),
                start.clone(),
                end.clone(),
                *is_audio,
            );
            true
        }
        PendingAction::SubscribeByUrl { input } => {
            let trimmed = input.trim().to_string();
            if youtube_client_lib::utils::is_valid_channel_id(&trimmed) {
                spawn_subscribe(state.clone(), ctx.clone(), trimmed);
            } else if let Some(cid) = youtube_client_lib::extract_channel_id_from_url(&trimmed) {
                spawn_subscribe(state.clone(), ctx.clone(), cid);
            } else {
                // Resolve @handle or custom channel URL via yt-dlp without API quota
                let url = if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
                    trimmed
                } else if trimmed.starts_with('@') {
                    format!("https://www.youtube.com/{trimmed}")
                } else {
                    format!("https://www.youtube.com/@{trimmed}")
                };
                {
                    let mut s = lock_state(state);
                    s.set_toast(format!("Resolving channel '{url}'..."), false);
                }
                let state_clone = state.clone();
                let ctx_clone = ctx.clone();
                tokio::spawn(async move {
                    let res = youtube_client_lib::ytdlp_metadata::YtDlpMetadataClient::run_json(&[
                        "--playlist-items",
                        "1",
                        "--",
                        &url,
                    ])
                    .await;
                    match res {
                        Ok(val) => {
                            let cid = val
                                .get("channel_id")
                                .and_then(|v| v.as_str())
                                .or_else(|| val.get("uploader_id").and_then(|v| v.as_str()))
                                .map(|s| s.to_string());
                            if let Some(id) =
                                cid.filter(|id| youtube_client_lib::utils::is_valid_channel_id(id))
                            {
                                spawn_subscribe(state_clone, ctx_clone, id);
                            } else {
                                let mut s = lock_state(&state_clone);
                                s.set_toast(
                                    "Could not extract a YouTube Channel ID from that URL/handle.",
                                    true,
                                );
                                ctx_clone.request_repaint();
                            }
                        }
                        Err(e) => {
                            let mut s = lock_state(&state_clone);
                            s.set_toast(format!("Channel lookup failed: {e}"), true);
                            ctx_clone.request_repaint();
                        }
                    }
                });
            }
            true
        }
        PendingAction::SyncChannel {
            channel_id,
            is_audio,
            limit,
        } => {
            let cid = channel_id.clone();
            let audio = *is_audio;
            let lim = *limit;
            let base_dir = {
                let mut s = lock_state(state);
                s.set_toast(format!("Syncing latest {lim} uploads for {cid}..."), false);
                s.downloads_dir.clone()
            };
            let state_clone = state.clone();
            let ctx_clone = ctx.clone();
            tokio::spawn(async move {
                let http = youtube_client_lib::utils::default_http_client();
                let vids = match youtube_client_lib::fetch_channel_videos_via_rss(&http, &cid).await
                {
                    Ok(v) => v,
                    Err(e) => {
                        let mut s = lock_state(&state_clone);
                        s.set_toast(format!("Channel sync failed: {e}"), true);
                        ctx_clone.request_repaint();
                        return;
                    }
                };
                let archive = base_dir.join(format!(
                    "{}_sync_archive.txt",
                    youtube_client_lib::utils::sanitize_identifier(&cid)
                ));
                let format = if audio {
                    youtube_client_lib::download::DownloadFormat::Mp3
                } else {
                    youtube_client_lib::download::DownloadFormat::Mp4
                };
                let opts = youtube_client_lib::download::DownloadOptions::new(format)
                    .with_archive_file(archive)
                    .with_embed_metadata(true);
                let mut synced = 0usize;
                for v in vids.into_iter().take(lim) {
                    let out = youtube_client_lib::utils::get_download_path(
                        &base_dir,
                        &v.channel_title,
                        &v.title,
                        &v.id,
                        audio,
                    );
                    if let Some(p) = out.parent() {
                        let _ = std::fs::create_dir_all(p);
                    }
                    if youtube_client_lib::download::download_video_with_options(
                        &v.id,
                        &out,
                        &opts,
                        |_| {},
                    )
                    .await
                    .is_ok()
                    {
                        synced += 1;
                    }
                }
                {
                    let mut s = lock_state(&state_clone);
                    s.set_toast(format!("Channel sync finished ({synced} checked)."), false);
                }
                crate::actions::spawn_refresh_library(state_clone, ctx_clone);
            });
            true
        }
        PendingAction::SetChannelSpeed { channel_id, speed } => {
            let mut cfg = youtube_client_lib::load_config();
            cfg.set_channel_speed(channel_id.clone(), *speed);
            let _ = youtube_client_lib::save_config(&cfg);
            let mut s = lock_state(state);
            match speed {
                Some(sp) => {
                    s.channel_speeds.insert(channel_id.clone(), *sp);
                    s.set_toast(format!("Saved channel playback speed: {sp:.2}x"), false);
                }
                None => {
                    s.channel_speeds.remove(channel_id);
                    s.set_toast("Reset channel playback speed to global default.", false);
                }
            }
            ctx.request_repaint();
            true
        }
        PendingAction::UpdatePlaylist {
            playlist_id,
            title,
            description,
        } => {
            {
                let mut s = lock_state(state);
                s.set_toast(format!("Renaming playlist to '{title}'..."), false);
            }
            ctx.request_repaint();
            let pid = playlist_id.clone();
            let t = title.clone();
            let d = description.clone();
            crate::actions::spawn_client_action(
                state.clone(),
                ctx.clone(),
                "update_playlist",
                move |client| async move {
                    client
                        .update_playlist(&pid, &t, d.as_deref())
                        .await
                        .map_err(|e| format!("Failed to update playlist: {e}"))
                },
                |res, s, ctx| {
                    match res {
                        Ok(updated) => {
                            if let Some(Ok(ref mut pls)) = s.playlists {
                                if let Some(found) =
                                    Arc::make_mut(pls).iter_mut().find(|p| p.id == updated.id)
                                {
                                    found.title = updated.title.clone();
                                    found.description = updated.description.clone();
                                }
                            }
                            if let View::Playlists {
                                playlists: Some(Ok(pls)),
                            } = &mut s.current_view
                            {
                                if let Some(found) =
                                    Arc::make_mut(pls).iter_mut().find(|p| p.id == updated.id)
                                {
                                    found.title = updated.title.clone();
                                    found.description = updated.description.clone();
                                }
                            }
                            s.set_toast(format!("Renamed playlist to '{}'.", updated.title), false);
                        }
                        Err(e) => s.set_toast(e, true),
                    }
                    ctx.request_repaint();
                },
            );
            true
        }
        PendingAction::ExportPlaylistM3u8 { playlist_id, title } => {
            let pid = playlist_id.clone();
            let t = title.clone();
            let downloads_dir = lock_state(state).downloads_dir.clone();
            crate::actions::spawn_client_action(
                state.clone(),
                ctx.clone(),
                "export_playlist_m3u8",
                move |client| async move {
                    let vids = client
                        .list_playlist_videos(&pid, 200)
                        .await
                        .map_err(|e| format!("Failed to fetch playlist items: {e}"))?;
                    let content = youtube_client_lib::export_playlist_to_m3u8(&t, &vids);
                    let safe = youtube_client_lib::utils::sanitize_filename(&t);
                    let out = downloads_dir.join(format!("{safe}.m3u8"));
                    let _ = std::fs::create_dir_all(&downloads_dir);
                    std::fs::write(&out, content)
                        .map_err(|e| format!("Failed to write M3U8 file: {e}"))?;
                    Ok((out, vids.len()))
                },
                |res, s, ctx| {
                    match res {
                        Ok((path, count)) => s.set_toast(
                            format!("Exported {count} items to {}", path.display()),
                            false,
                        ),
                        Err(e) => s.set_toast(e, true),
                    }
                    ctx.request_repaint();
                },
            );
            true
        }
        PendingAction::ExportHistoryCsv => {
            let mut s = lock_state(state);
            let csv = youtube_client_lib::utils::export_watch_history_csv(&s.playback_positions);
            let out = s.downloads_dir.join("youtube_watch_history.csv");
            let _ = std::fs::create_dir_all(&s.downloads_dir);
            match std::fs::write(&out, csv) {
                Ok(()) => s.set_toast(
                    format!("Exported watch history CSV to {}", out.display()),
                    false,
                ),
                Err(e) => s.set_toast(format!("Failed to export watch history: {e}"), true),
            }
            ctx.request_repaint();
            true
        }
        PendingAction::LoadMoreChannelVideos {
            channel_id,
            page_token,
        } => {
            spawn_load_more_channel_videos(
                state.clone(),
                ctx.clone(),
                channel_id.clone(),
                page_token.clone(),
            );
            true
        }
        PendingAction::FetchChannelPlaylists { channel_id } => {
            spawn_fetch_channel_playlists(state.clone(), ctx.clone(), channel_id.clone());
            true
        }
        PendingAction::LoadMoreSearchResults {
            query,
            filter,
            page_token,
        } => {
            spawn_load_more_search_results(
                state.clone(),
                ctx.clone(),
                query.clone(),
                filter.clone(),
                page_token.clone(),
            );
            true
        }
        PendingAction::RequestSearchSuggestions { prefix } => {
            spawn_request_search_suggestions(state.clone(), ctx.clone(), prefix.clone());
            true
        }
        PendingAction::LoadMorePlaylists { page_token } => {
            spawn_load_more_playlists(state.clone(), ctx.clone(), page_token.clone());
            true
        }
        PendingAction::LoadMorePlaylistVideos {
            playlist_id,
            page_token,
        } => {
            spawn_load_more_playlist_videos(
                state.clone(),
                ctx.clone(),
                playlist_id.clone(),
                page_token.clone(),
            );
            true
        }
        PendingAction::LoadAllPlaylistVideos { playlist_id } => {
            spawn_load_all_playlist_videos(state.clone(), ctx.clone(), playlist_id.clone());
            true
        }
        PendingAction::ClonePlaylistToLocal { playlist_id, title } => {
            let pid = playlist_id.clone();
            let t = title.clone();
            let profile = {
                let mut s = lock_state(state);
                s.set_toast(format!("Backing up '{t}' to Local Playlists..."), false);
                s.active_profile.clone()
            };
            ctx.request_repaint();
            crate::actions::spawn_client_action(
                state.clone(),
                ctx.clone(),
                "clone_playlist_to_local",
                move |client| async move {
                    let vids = client
                        .list_playlist_videos(&pid, 50)
                        .await
                        .map_err(|e| format!("Failed to fetch playlist items: {e}"))?;
                    let store = youtube_client_lib::LocalProfileStore::load_profile(&profile);
                    let saved = store
                        .save_playlist_snapshot(&format!("{t} (Local Backup)"), "", vids)
                        .map_err(|e| format!("Failed to save local playlist backup: {e}"))?;
                    Ok(saved)
                },
                |res, s, ctx| {
                    match res {
                        Ok(pl) => s.set_toast(
                            format!(
                                "Backed up {} videos into local playlist '{}'.",
                                pl.video_count, pl.title
                            ),
                            false,
                        ),
                        Err(e) => s.set_toast(e, true),
                    }
                    ctx.request_repaint();
                },
            );
            true
        }
        PendingAction::OpenLocalOrSmartPlaylist {
            id,
            title,
            is_smart,
        } => {
            let mut s = lock_state(state);
            let store = youtube_client_lib::LocalProfileStore::load_profile(&s.active_profile);
            let vids = if *is_smart {
                let rules = store.list_smart_playlists();
                if let Some(rule) = rules.iter().find(|r| r.id == *id) {
                    let mut candidates: Vec<youtube_client_lib::Video> = match &s.new_videos {
                        Some(Ok(v)) => v.as_ref().clone(),
                        _ => Vec::new(),
                    };
                    for (vid, prog) in &s.playback_positions {
                        if !candidates.iter().any(|c| c.id == *vid) {
                            let mut v = youtube_client_lib::Video::new(
                                vid.clone(),
                                prog.title
                                    .clone()
                                    .unwrap_or_else(|| format!("Video ({vid})")),
                                "",
                                "",
                                prog.thumbnail_url.clone().unwrap_or_else(|| {
                                    format!("https://i.ytimg.com/vi/{vid}/hqdefault.jpg")
                                }),
                                prog.channel_title.clone().unwrap_or_default(),
                            );
                            if prog.duration_secs > 0.0 {
                                v.duration_seconds = Some(prog.duration_secs as u64);
                            }
                            v.channel_id = prog.channel_id.clone();
                            candidates.push(v);
                        }
                    }
                    let in_prog: std::collections::HashSet<String> = s
                        .playback_positions
                        .iter()
                        .filter(|(_, p)| p.position_secs > 5.0)
                        .map(|(k, _)| k.clone())
                        .collect();
                    rule.evaluate(&candidates, &s.watched_video_ids, &in_prog)
                } else {
                    Vec::new()
                }
            } else {
                store.list_playlist_videos(id)
            };
            s.pro.playlist_videos_next_page = None;
            s.pro.loading_more_playlist_videos = false;
            s.navigate_to(View::PlaylistVideos {
                playlist_id: id.clone(),
                playlist_title: title.clone(),
                videos: Some(Ok(Arc::new(vids))),
            });
            ctx.request_repaint();
            true
        }
        PendingAction::DeduplicatePlaylist { playlist_id } => {
            let mut s = lock_state(state);
            let mut removed_count = 0usize;
            if playlist_id.starts_with("local_") {
                let store = youtube_client_lib::LocalProfileStore::load_profile(&s.active_profile);
                if let Ok(n) = store.deduplicate_playlist(playlist_id) {
                    removed_count = n;
                }
            }
            if let View::PlaylistVideos {
                playlist_id: cur_id,
                videos: Some(Ok(list)),
                ..
            } = &mut s.current_view
            {
                if cur_id == playlist_id {
                    let v = Arc::make_mut(list);
                    let before = v.len();
                    let mut seen = std::collections::HashSet::new();
                    v.retain(|item| !item.id.trim().is_empty() && seen.insert(item.id.clone()));
                    removed_count = removed_count.max(before.saturating_sub(v.len()));
                }
            }
            s.set_toast(
                if removed_count > 0 {
                    format!("Removed {removed_count} duplicate/empty item(s) from playlist.")
                } else {
                    "No duplicate items found in this playlist.".to_string()
                },
                false,
            );
            ctx.request_repaint();
            true
        }
        PendingAction::ToggleMiniPlayerMode => {
            let target_size = {
                let mut s = lock_state(state);
                s.pro.mini_player_mode = !s.pro.mini_player_mode;
                if s.pro.mini_player_mode {
                    let cur = ctx
                        .input(|i| i.viewport().inner_rect.map(|r| [r.width(), r.height()]))
                        .unwrap_or([1180.0, 780.0]);
                    s.pro.saved_normal_window_size = Some(cur);
                    s.set_toast(
                        "Compact Mini-Player enabled (Ctrl+Shift+M to restore full window).",
                        false,
                    );
                    egui::vec2(520.0, 210.0)
                } else {
                    let [w, h] = s.pro.saved_normal_window_size.unwrap_or([1180.0, 780.0]);
                    s.set_toast("Restored full window layout.", false);
                    egui::vec2(w, h)
                }
            };
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(target_size));
            ctx.request_repaint();
            true
        }
        PendingAction::GenerateTranscriptDigest {
            video_id,
            video_title,
            question,
        } => {
            let cues_opt = {
                let mut s = lock_state(state);
                let c = s
                    .transcripts
                    .get(video_id)
                    .and_then(|r| r.as_ref().ok())
                    .cloned();
                if c.is_some() {
                    s.set_toast("Synthesizing transcript takeaways...", false);
                } else {
                    s.set_toast("Load the video transcript first.", true);
                }
                c
            };
            ctx.request_repaint();
            if let Some(cues) = cues_opt {
                let vid = video_id.clone();
                let title = video_title.clone();
                let q = question.clone();
                let state_clone = state.clone();
                let ctx_clone = ctx.clone();
                tokio::spawn(async move {
                    let http = youtube_client_lib::utils::default_http_client();
                    let digest = youtube_client_lib::generate_smart_transcript_digest(
                        &http,
                        None,
                        None,
                        &title,
                        &cues,
                        q.as_deref(),
                    )
                    .await;
                    let provider = digest.provider_label.clone();
                    let mut s = lock_state(&state_clone);
                    s.pro.transcript_digests.insert(vid, digest);
                    s.set_toast(format!("Transcript digest ready ({provider})."), false);
                    ctx_clone.request_repaint();
                });
            }
            true
        }
        PendingAction::LoadCommentReplies {
            video_id,
            parent_id,
        } => {
            let vid = video_id.clone();
            let pid = parent_id.clone();
            let pid_cb = parent_id.clone();
            crate::actions::spawn_client_action(
                state.clone(),
                ctx.clone(),
                "fetch_comment_replies",
                move |client| async move {
                    client
                        .fetch_comment_replies(&pid, 50)
                        .await
                        .map_err(|e| format!("Failed to fetch comment replies: {e}"))
                },
                move |res, s, ctx| {
                    match res {
                        Ok(replies) => {
                            if let View::VideoDetails {
                                video: cur_v,
                                comments: Some(Ok(list)),
                                ..
                            } = &mut s.current_view
                            {
                                if cur_v.id == vid {
                                    if let Some(thread) =
                                        Arc::make_mut(list).iter_mut().find(|c| c.id == pid_cb)
                                    {
                                        thread.replies = replies;
                                    }
                                }
                            }
                        }
                        Err(e) => s.set_toast(e, true),
                    }
                    ctx.request_repaint();
                },
            );
            true
        }
        _ => false,
    }
}

fn resolve_absolute_path(path: &std::path::Path) -> std::path::PathBuf {
    if path.is_relative() {
        std::env::current_dir()
            .map(|cwd| cwd.join(path))
            .unwrap_or_else(|_| path.to_path_buf())
    } else {
        path.to_path_buf()
    }
}

fn resolve_folder_path(path: &std::path::Path) -> std::path::PathBuf {
    let abs = resolve_absolute_path(path);
    if abs.is_dir() {
        abs
    } else {
        match abs.parent() {
            Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
            _ => std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from(".")),
        }
    }
}

fn open_folder_native(folder: &std::path::Path) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        if std::process::Command::new("explorer")
            .arg(folder)
            .spawn()
            .is_ok()
        {
            return Ok(());
        }
    }
    open::that_detached(folder).map_err(|e| e.to_string())
}

fn open_file_native(file_path: &std::path::Path) -> Result<(), String> {
    if open::that_detached(file_path).is_ok() {
        return Ok(());
    }
    #[cfg(target_os = "windows")]
    {
        // `.log` files frequently have no default shell association on Windows (SE_ERR_NOASSOC).
        // Fall back to Notepad so diagnostic log files always open cleanly.
        if std::process::Command::new("notepad.exe")
            .arg(file_path)
            .spawn()
            .is_ok()
        {
            return Ok(());
        }
    }
    Err(format!(
        "No application could open '{}'",
        file_path.display()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_folder_path_handles_bare_relative_filename() {
        let folder = resolve_folder_path(std::path::Path::new("youtube-client.log"));
        assert!(!folder.as_os_str().is_empty());
        assert!(folder.is_absolute());
    }

    #[test]
    fn resolve_folder_path_returns_parent_for_file() {
        let tmp = std::env::temp_dir();
        let file = tmp.join("youtube-client-test.log");
        assert_eq!(resolve_folder_path(&file), tmp);
        assert_eq!(resolve_folder_path(&tmp), tmp);
    }
}
