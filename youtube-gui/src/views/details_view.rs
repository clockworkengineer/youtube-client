use eframe::egui;
use std::sync::{Arc, Mutex, mpsc::Sender};
use youtube_client_lib::utils::{DownloadStatus, format_metric_compact as format_metric};
use youtube_client_lib::{Comment, Playlist, Video, VideoDetails};

use crate::types::{AppState, PendingAction, PlayerCommand, PlayerState, lock_state};
use crate::views::{get_or_fetch_thumbnail, help_badge, render_error_banner};

/// Encapsulated view context for rendering video details, eliminating parameter sprawl (ISP & Clean Architecture).
pub struct VideoDetailsContext<'a> {
    pub video: &'a Video,
    pub details: &'a Option<Result<Arc<VideoDetails>, String>>,
    pub comments: &'a Option<Result<Arc<Vec<Comment>>, String>>,
    pub comments_next_page_token: &'a Option<String>,
    pub loading_more_comments: bool,
    pub player_state: &'a PlayerState,
    pub playlists: &'a Option<Result<Arc<Vec<Playlist>>, String>>,
    pub playlist_action_status: &'a Option<Result<String, String>>,
    pub comment_input: &'a mut String,
}

pub fn render_details_view(
    state: &Arc<Mutex<AppState>>,
    http_client: &reqwest::Client,
    audio_tx: &Sender<PlayerCommand>,
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    vctx: VideoDetailsContext<'_>,
) -> Option<PendingAction> {
    let VideoDetailsContext {
        video,
        details,
        comments,
        comments_next_page_token,
        loading_more_comments,
        player_state,
        playlists,
        playlist_action_status,
        comment_input,
    } = vctx;

    let mut action = None;

    ui.horizontal(|ui| {
        if ui
            .button("⬅ Back")
            .on_hover_text("Return to previous screen (Esc / Alt+Left)")
            .clicked()
        {
            action = Some(PendingAction::GoBack);
        }
        ui.add_space(10.0);
        ui.heading(
            egui::RichText::new("🎬 Video Details")
                .size(22.0)
                .strong()
                .color(egui::Color32::WHITE),
        );
        ui.add_space(16.0);
        if ui
            .button("🔄 Refresh")
            .on_hover_text("Reload video statistics and comments (F5)")
            .clicked()
        {
            action = Some(PendingAction::RetryVideoDetails {
                video: video.clone(),
            });
        }
    });
    ui.add_space(12.0);

    let (
        download_status,
        playback_progress,
        sponsor_segments,
        dearrow_title,
        distraction_free,
        parent_playlist,
        docked_theater,
        mpv_is_docked,
        stage_host,
    ) = {
        let s_lock = lock_state(state);
        let parent_pl = s_lock.view_history.iter().rev().find_map(|v| match v {
            crate::types::View::PlaylistVideos {
                playlist_id,
                playlist_title,
                ..
            } => Some((playlist_id.clone(), playlist_title.clone())),
            _ => None,
        });
        (
            s_lock
                .downloads
                .get(&video.id)
                .cloned()
                .unwrap_or(DownloadStatus::NotStarted),
            s_lock.playback_positions.get(&video.id).cloned(),
            s_lock
                .sponsor_segments
                .get(&video.id)
                .cloned()
                .unwrap_or_default(),
            s_lock.dearrow_titles.get(&video.id).cloned(),
            s_lock.distraction_free_mode,
            parent_pl,
            s_lock.pro.docked_theater_mode,
            s_lock.pro.mpv_is_docked,
            s_lock.pro.stage_host.clone(),
        )
    };

    let mut active_stage_rect = None;
    if docked_theater {
        let is_playing_this =
            player_state.is_video_active() && player_state.matches_video(&video.id, &video.title);
        let cur_or_saved = if is_playing_this && player_state.position_secs > 1.0 {
            Some(player_state.position_secs)
        } else {
            playback_progress
                .as_ref()
                .filter(|p| p.position_secs > 5.0)
                .map(|p| p.position_secs)
        };
        let (stage_rect, stage_act) = crate::embedded_mpv::render_docked_theater_stage(
            ui,
            ctx,
            &stage_host,
            &video.id,
            dearrow_title.as_deref().unwrap_or(&video.title),
            is_playing_this,
            !player_state.playing,
            mpv_is_docked,
            cur_or_saved,
        );
        if stage_rect.is_positive() {
            active_stage_rect = Some(stage_rect);
        }
        if let Some(a) = stage_act {
            action = Some(a);
        }
        ui.add_space(8.0);
    }
    let make_stream_action = |start_secs: Option<f32>| -> PendingAction {
        if let Some(rect) = active_stage_rect {
            PendingAction::StreamVideoDocked {
                video_id: video.id.clone(),
                start_secs,
                embed_wid: stage_host.recreate_embed_wid(ctx, rect),
                geometry: crate::embedded_mpv::compute_theater_mpv_geometry(ctx, rect),
            }
        } else {
            PendingAction::StreamVideo {
                video_id: video.id.clone(),
                start_secs,
            }
        }
    };

    // Wrap entire details body in a vertical ScrollArea so controls & panels never overflow off-screen
    egui::ScrollArea::vertical()
        .id_source(("video_details_body_scroll", &video.id))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let full_row_w = ui.available_width();
            ui.horizontal(|ui| {
                let right_col_w = if docked_theater {
                    (full_row_w - 8.0).max(240.0)
                } else {
                    let texture = get_or_fetch_thumbnail(
                        state,
                        http_client,
                        ctx,
                        &video.id,
                        &video.thumbnail_url,
                    );
                    ui.vertical(|ui| {
                        if let Some(tex) = &texture {
                            let img = egui::Image::from_texture(tex)
                                .max_width(200.0)
                                .max_height(150.0)
                                .sense(egui::Sense::click());
                            let img_response = ui.add(img);
                            if img_response.clicked() {
                                let start = playback_progress.as_ref().map(|p| p.position_secs);
                                action = Some(PendingAction::StreamVideo {
                                    video_id: video.id.clone(),
                                    start_secs: start,
                                });
                            }
                            if img_response.hovered() {
                                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                                img_response
                                    .on_hover_text("Click to stream video in external player");
                            }
                        } else {
                            let (rect, _response) = ui
                                .allocate_exact_size(egui::vec2(200.0, 150.0), egui::Sense::hover());
                            ui.painter()
                                .rect_filled(rect, 4.0, egui::Color32::from_rgb(50, 53, 60));
                        }

                        if let Some(ref prog) = playback_progress {
                            if prog.duration_secs > 0.0 && prog.position_secs > 2.0 {
                                let pct =
                                    (prog.position_secs / prog.duration_secs).clamp(0.0, 1.0);
                                ui.add(
                                    egui::ProgressBar::new(pct)
                                        .desired_width(200.0)
                                        .desired_height(4.0)
                                        .fill(egui::Color32::from_rgb(255, 60, 60)),
                                );
                                let m = (prog.position_secs as u32) / 60;
                                let s = (prog.position_secs as u32) % 60;
                                let dur_m = (prog.duration_secs as u32) / 60;
                                let dur_s = (prog.duration_secs as u32) % 60;
                                ui.label(
                                    egui::RichText::new(format!(
                                        "⏱ Watched: {m:02}:{s:02} / {dur_m:02}:{dur_s:02}"
                                    ))
                                    .size(11.0)
                                    .color(egui::Color32::from_rgb(255, 120, 120)),
                                );
                            }
                        }
                    });
                    ui.add_space(20.0);
                    (full_row_w - 232.0).max(220.0)
                };

                ui.vertical(|ui| {
                    // Explicit max width ensures `horizontal_wrapped` wraps action buttons cleanly inside the viewport!
                    ui.set_max_width(right_col_w);
                    let display_title = dearrow_title.as_deref().unwrap_or(&video.title);
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new(display_title)
                        .size(18.0)
                        .strong()
                        .color(egui::Color32::WHITE),
                )
                .on_hover_text(format!("Video ID: {}", video.id));
                if dearrow_title.is_some() {
                    ui.label(
                        egui::RichText::new("🎯 DeArrow")
                            .size(11.0)
                            .color(egui::Color32::from_rgb(130, 220, 170)),
                    )
                    .on_hover_text(format!("Original YouTube title:\n{}", video.title));
                }
            });
            ui.add_space(6.0);

            // Channel link and published timestamp
            ui.horizontal(|ui| {
                if let Some(Ok(d)) = details {
                    if ui
                        .link(
                            egui::RichText::new(format!("👤 {}", d.channel_title))
                                .strong()
                                .color(egui::Color32::from_rgb(120, 180, 255)),
                        )
                        .on_hover_text(format!("Open channel: {}", d.channel_title))
                        .clicked()
                    {
                        action = Some(PendingAction::LoadChannel {
                            id: d.channel_id.clone(),
                            title: d.channel_title.clone(),
                            description: String::new(),
                        });
                    }
                    ui.separator();
                } else if !video.channel_title.is_empty() {
                    ui.label(
                        egui::RichText::new(format!("👤 {}", video.channel_title))
                            .color(egui::Color32::from_rgb(180, 180, 190)),
                    );
                    ui.separator();
                }

                let date_clean = if video.published_at.len() >= 10 {
                    &video.published_at[..10]
                } else {
                    &video.published_at
                };
                ui.label(
                    egui::RichText::new(format!("📅 Published {date_clean}"))
                        .size(12.0)
                        .color(egui::Color32::from_rgb(160, 160, 170)),
                )
                .on_hover_text(format!("Full timestamp: {}", video.published_at));
            });

            // Statistics badges if details are loaded (hidden in Distraction-Free Mode)
            if !distraction_free {
                if let Some(Ok(d)) = details {
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            egui::RichText::new(format!("👁 {} views", format_metric(d.view_count)))
                                .size(12.0)
                                .color(egui::Color32::from_rgb(200, 200, 210)),
                        )
                        .on_hover_text(format!("{} views", d.view_count));
                        ui.separator();
                        ui.label(
                            egui::RichText::new(format!("👍 {} likes", format_metric(d.like_count)))
                                .size(12.0)
                                .color(egui::Color32::from_rgb(200, 200, 210)),
                        )
                        .on_hover_text(format!("{} likes", d.like_count));
                        if let Some(dislikes) = d.dislike_count {
                            ui.separator();
                            ui.label(
                                egui::RichText::new(format!(
                                    "👎 {} dislikes",
                                    format_metric(dislikes)
                                ))
                                .size(12.0)
                                .color(egui::Color32::from_rgb(200, 200, 210)),
                            )
                            .on_hover_text(format!(
                                "{dislikes} dislikes (Crowd-sourced from Return YouTube Dislike API)"
                            ));
                        }
                        ui.separator();
                        ui.label(
                            egui::RichText::new(format!("⏱ {}", d.duration_formatted))
                                .size(12.0)
                                .color(egui::Color32::from_rgb(200, 200, 210)),
                        );
                        ui.separator();
                        ui.label(
                            egui::RichText::new(format!(
                                "💬 {} comments",
                                format_metric(d.comment_count)
                            ))
                            .size(12.0)
                            .color(egui::Color32::from_rgb(200, 200, 210)),
                        );
                    });
                }
            }

            if !sponsor_segments.is_empty() {
                ui.add_space(6.0);
                let total_dur = details
                    .as_ref()
                    .and_then(|res| res.as_ref().ok())
                    .map(|d| d.duration_seconds as f64)
                    .unwrap_or_else(|| {
                        sponsor_segments
                            .iter()
                            .map(|s| s.end_secs)
                            .fold(0.0_f64, f64::max)
                    });

                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(format!(
                                "🛡 SponsorBlock: {} segment(s) detected",
                                sponsor_segments.len()
                            ))
                            .size(12.0)
                            .strong()
                            .color(egui::Color32::from_rgb(100, 220, 120)),
                        );
                        help_badge(
                            ui,
                            "SponsorBlock crowd-sourced segments are highlighted on the bar below and automatically skipped when streaming in MPV.",
                        );
                    });

                    if total_dur > 0.0 {
                        ui.add_space(2.0);
                        let bar_width = 340.0_f32;
                        let bar_height = 8.0_f32;
                        let (bar_rect, bar_resp) = ui.allocate_exact_size(
                            egui::vec2(bar_width, bar_height),
                            egui::Sense::hover(),
                        );
                        ui.painter().rect_filled(
                            bar_rect,
                            3.0,
                            egui::Color32::from_rgb(55, 60, 70),
                        );

                        for seg in &sponsor_segments {
                            let start_ratio = (seg.start_secs / total_dur).clamp(0.0, 1.0) as f32;
                            let end_ratio = (seg.end_secs / total_dur).clamp(0.0, 1.0) as f32;
                            let seg_min_x = bar_rect.min.x + start_ratio * bar_width;
                            let seg_max_x = (bar_rect.min.x + end_ratio * bar_width)
                                .max(seg_min_x + 2.0)
                                .min(bar_rect.max.x);
                            let seg_rect = egui::Rect::from_min_max(
                                egui::pos2(seg_min_x, bar_rect.min.y),
                                egui::pos2(seg_max_x, bar_rect.max.y),
                            );
                            let color = match seg.category {
                                youtube_client_lib::SegmentCategory::Sponsor => {
                                    egui::Color32::from_rgb(0, 212, 0)
                                }
                                youtube_client_lib::SegmentCategory::Selfpromo => {
                                    egui::Color32::from_rgb(255, 255, 0)
                                }
                                youtube_client_lib::SegmentCategory::Interaction => {
                                    egui::Color32::from_rgb(204, 0, 255)
                                }
                                youtube_client_lib::SegmentCategory::Intro => {
                                    egui::Color32::from_rgb(0, 255, 255)
                                }
                                youtube_client_lib::SegmentCategory::Outro => {
                                    egui::Color32::from_rgb(2, 2, 237)
                                }
                                youtube_client_lib::SegmentCategory::Preview => {
                                    egui::Color32::from_rgb(0, 143, 214)
                                }
                                youtube_client_lib::SegmentCategory::MusicOfftopic => {
                                    egui::Color32::from_rgb(255, 153, 0)
                                }
                                youtube_client_lib::SegmentCategory::Other => {
                                    egui::Color32::from_rgb(180, 180, 180)
                                }
                            };
                            ui.painter().rect_filled(seg_rect, 2.0, color);
                        }

                        let hover_summary = sponsor_segments
                            .iter()
                            .map(|seg| {
                                let sm = (seg.start_secs as u32) / 60;
                                let ss = (seg.start_secs as u32) % 60;
                                let em = (seg.end_secs as u32) / 60;
                                let es = (seg.end_secs as u32) % 60;
                                format!(
                                    "• {}: {:02}:{:02} – {:02}:{:02}",
                                    seg.category.display_name(),
                                    sm,
                                    ss,
                                    em,
                                    es
                                )
                            })
                            .collect::<Vec<_>>()
                            .join("\n");
                        bar_resp.on_hover_text(hover_summary);
                    }
                });
            }

            ui.add_space(10.0);

            ui.horizontal_wrapped(|ui| {
                match &download_status {
                    DownloadStatus::NotStarted => {
                        ui.menu_button("📥 Download Video ▾", |ui| {
                            let resolutions = [
                                youtube_client_lib::download::VideoResolution::Best,
                                youtube_client_lib::download::VideoResolution::Res2160p,
                                youtube_client_lib::download::VideoResolution::Res1440p,
                                youtube_client_lib::download::VideoResolution::Res1080p,
                                youtube_client_lib::download::VideoResolution::Res720p,
                                youtube_client_lib::download::VideoResolution::Res480p,
                                youtube_client_lib::download::VideoResolution::Res360p,
                            ];
                            for res in resolutions {
                                if ui.button(res.as_str()).clicked() {
                                    action = Some(PendingAction::SpawnDownload {
                                        video: video.clone(),
                                        is_audio: false,
                                        resolution: Some(res),
                                        audio_bitrate: None,
                                    });
                                    ui.close_menu();
                                }
                            }
                        });

                        ui.menu_button("📥 Download Audio ▾", |ui| {
                            let bitrates = [
                                youtube_client_lib::download::AudioBitrate::Best,
                                youtube_client_lib::download::AudioBitrate::Kbps320,
                                youtube_client_lib::download::AudioBitrate::Kbps256,
                                youtube_client_lib::download::AudioBitrate::Kbps192,
                                youtube_client_lib::download::AudioBitrate::Kbps128,
                            ];
                            for br in bitrates {
                                if ui.button(br.as_str()).clicked() {
                                    action = Some(PendingAction::SpawnDownload {
                                        video: video.clone(),
                                        is_audio: true,
                                        resolution: None,
                                        audio_bitrate: Some(br),
                                    });
                                    ui.close_menu();
                                }
                            }
                        });

                        let is_this_media =
                            player_state.matches_video(&video.id, &video.title);
                        let is_this_audio = is_this_media
                            && player_state.active_backend
                                == crate::types::ActiveBackend::InternalAudio;
                        if player_state.buffering && is_this_audio {
                            ui.spinner();
                            if ui
                                .button(
                                    egui::RichText::new("⏹ Cancel Audio")
                                        .color(egui::Color32::from_rgb(255, 160, 100)),
                                )
                                .clicked()
                            {
                                action = Some(PendingAction::MpvQuit);
                            }
                        } else if is_this_audio && player_state.is_audio_loaded() {
                            if ui
                                .button(
                                    egui::RichText::new("⏹ Stop Audio")
                                        .color(egui::Color32::from_rgb(255, 100, 100))
                                        .strong(),
                                )
                                .clicked()
                            {
                                action = Some(PendingAction::MpvQuit);
                            }
                        } else if ui
                            .button("🎧 Listen (Stream Audio)")
                            .on_hover_text("Stream audio directly into app")
                            .clicked()
                        {
                            action = Some(PendingAction::StreamAudioDirect {
                                video_id: video.id.clone(),
                                title: video.title.clone(),
                                start_secs: playback_progress.as_ref().map(|p| p.position_secs),
                            });
                        }
                    }
                    DownloadStatus::Downloading { progress } => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            if let Some(fraction) =
                                crate::views::parse_progress_percentage(progress)
                            {
                                ui.add(
                                    egui::ProgressBar::new(fraction)
                                        .show_percentage()
                                        .desired_width(120.0),
                                );
                            } else {
                                ui.label(progress);
                            }
                        });
                    }
                    DownloadStatus::Finished(_) => {
                        let path_opt = match &download_status {
                            DownloadStatus::Finished(path) => Some(path),
                            _ => None,
                        };
                        let is_mp3 = path_opt
                            .map(|p| p.extension().map(|ext| ext == "mp3").unwrap_or(false))
                            .unwrap_or(false);

                        let is_this_media =
                            player_state.matches_video(&video.id, &video.title);
                        if is_mp3 {
                            let is_playing_audio = is_this_media
                                && player_state.active_backend
                                    == crate::types::ActiveBackend::InternalAudio
                                && player_state.is_audio_loaded();
                            if is_playing_audio {
                                if ui
                                    .button(
                                        egui::RichText::new("⏹ Stop Audio")
                                            .color(egui::Color32::from_rgb(255, 100, 100))
                                            .strong(),
                                    )
                                    .clicked()
                                {
                                    action = Some(PendingAction::MpvQuit);
                                }
                            } else if is_this_media && player_state.is_video_active() {
                            if ui
                                .button(
                                    egui::RichText::new("⏹ Stop Video")
                                        .color(egui::Color32::from_rgb(255, 100, 100))
                                        .strong(),
                                )
                                .on_hover_text("Stop video playback and close media player")
                                .clicked()
                            {
                                action = Some(PendingAction::MpvQuit);
                            }
                        } else if let Some(prog) = &playback_progress {
                                if prog.position_secs > 5.0 {
                                    let mins = (prog.position_secs / 60.0).floor() as u64;
                                    let secs = (prog.position_secs % 60.0).floor() as u64;
                                    if ui
                                        .button(
                                            egui::RichText::new(format!(
                                                "▶ Resume Audio ({mins:02}:{secs:02})"
                                            ))
                                            .color(egui::Color32::from_rgb(100, 255, 100))
                                            .strong(),
                                        )
                                        .clicked()
                                    {
                                        if let Some(path) = path_opt {
                                            action = Some(PendingAction::PlayLocal {
                                                path: path.clone(),
                                                title: video.title.clone(),
                                                video_id: Some(video.id.clone()),
                                                start_secs: Some(prog.position_secs),
                                            });
                                        }
                                    }
                                    if ui
                                        .button(
                                            egui::RichText::new("↺ Start")
                                                .color(egui::Color32::from_rgb(180, 220, 180)),
                                        )
                                        .clicked()
                                    {
                                        if let Some(path) = path_opt {
                                            action = Some(PendingAction::PlayLocal {
                                                path: path.clone(),
                                                title: video.title.clone(),
                                                video_id: Some(video.id.clone()),
                                                start_secs: Some(0.0),
                                            });
                                        }
                                    }
                                } else if ui
                                    .button(
                                        egui::RichText::new("▶ Play Local Audio")
                                            .color(egui::Color32::from_rgb(100, 255, 100))
                                            .strong(),
                                    )
                                    .clicked()
                                {
                                    if let Some(path) = path_opt {
                                        action = Some(PendingAction::PlayLocal {
                                            path: path.clone(),
                                            title: video.title.clone(),
                                            video_id: Some(video.id.clone()),
                                            start_secs: None,
                                        });
                                    }
                                }
                            } else if ui
                                .button(
                                    egui::RichText::new("▶ Play Local Audio")
                                        .color(egui::Color32::from_rgb(100, 255, 100))
                                        .strong(),
                                )
                                .clicked()
                            {
                                if let Some(path) = path_opt {
                                    action = Some(PendingAction::PlayLocal {
                                        path: path.clone(),
                                        title: video.title.clone(),
                                        video_id: Some(video.id.clone()),
                                        start_secs: None,
                                    });
                                }
                            }
                        } else if is_this_media && player_state.is_video_active() {
                            if ui
                                .button(
                                    egui::RichText::new("⏹ Stop Video")
                                        .color(egui::Color32::from_rgb(255, 100, 100))
                                        .strong(),
                                )
                                .on_hover_text("Stop video playback and close media player")
                                .clicked()
                            {
                                action = Some(PendingAction::MpvQuit);
                            }
                        } else if let Some(prog) = &playback_progress {
                            if prog.position_secs > 5.0 {
                                let mins = (prog.position_secs / 60.0).floor() as u64;
                                let secs = (prog.position_secs % 60.0).floor() as u64;
                                if ui
                                    .button(
                                        egui::RichText::new(format!(
                                            "▶ Resume Video ({mins:02}:{secs:02})"
                                        ))
                                        .color(egui::Color32::from_rgb(100, 255, 100))
                                        .strong(),
                                    )
                                    .clicked()
                                {
                                    if let Some(path) = path_opt {
                                        action = Some(PendingAction::PlayLocal {
                                            path: path.clone(),
                                            title: video.title.clone(),
                                            video_id: Some(video.id.clone()),
                                            start_secs: Some(prog.position_secs),
                                        });
                                    }
                                }
                                if ui
                                    .button(
                                        egui::RichText::new("↺ Start")
                                            .color(egui::Color32::from_rgb(180, 220, 180)),
                                    )
                                    .clicked()
                                {
                                    if let Some(path) = path_opt {
                                        action = Some(PendingAction::PlayLocal {
                                            path: path.clone(),
                                            title: video.title.clone(),
                                            video_id: Some(video.id.clone()),
                                            start_secs: Some(0.0),
                                        });
                                    }
                                }
                            } else if ui
                                .button(
                                    egui::RichText::new("▶ Play Local Video")
                                        .color(egui::Color32::from_rgb(100, 255, 100))
                                        .strong(),
                                )
                                .clicked()
                            {
                                if let Some(path) = path_opt {
                                    action = Some(PendingAction::PlayLocal {
                                        path: path.clone(),
                                        title: video.title.clone(),
                                        video_id: Some(video.id.clone()),
                                        start_secs: None,
                                    });
                                }
                            }
                        } else if ui
                            .button(
                                egui::RichText::new("▶ Play Local Video")
                                    .color(egui::Color32::from_rgb(100, 255, 100))
                                    .strong(),
                            )
                            .clicked()
                        {
                            if let Some(path) = path_opt {
                                action = Some(PendingAction::PlayLocal {
                                    path: path.clone(),
                                    title: video.title.clone(),
                                    video_id: Some(video.id.clone()),
                                    start_secs: None,
                                });
                            }
                        }
                    }
                    DownloadStatus::Failed(err) => {
                        let is_missing_ytdlp = err.contains("yt-dlp");
                        if ui.button("🔄 Retry Video").clicked() {
                            action = Some(PendingAction::SpawnDownload {
                                video: video.clone(),
                                is_audio: false,
                                resolution: None,
                                audio_bitrate: None,
                            });
                        }
                        if ui.button("🔄 Retry Audio").clicked() {
                            action = Some(PendingAction::SpawnDownload {
                                video: video.clone(),
                                is_audio: true,
                                resolution: None,
                                audio_bitrate: None,
                            });
                        }
                        let fail_text = if is_missing_ytdlp {
                            "⚠ yt-dlp missing (Install via winget / brew)"
                        } else {
                            "⚠ Download failed"
                        };
                        ui.label(egui::RichText::new(fail_text).color(egui::Color32::LIGHT_RED))
                            .on_hover_text(err);
                    }
                }

                ui.add_space(6.0);

                if player_state.matches_video(&video.id, &video.title)
                    && player_state.is_video_active()
                {
                    if ui
                        .button(
                            egui::RichText::new("⏹ Stop Video")
                                .color(egui::Color32::from_rgb(255, 100, 100))
                                .strong(),
                        )
                        .on_hover_text("Stop video playback and close media player")
                        .clicked()
                    {
                        action = Some(PendingAction::MpvQuit);
                    }
                    if ui
                        .button(
                            egui::RichText::new("↺ Restart Stream")
                                .color(egui::Color32::from_rgb(255, 180, 180)),
                        )
                        .clicked()
                    {
                        action = Some(make_stream_action(Some(0.0)));
                    }
                } else if let Some(prog) = &playback_progress {
                    if prog.position_secs > 5.0 {
                        let mins = (prog.position_secs / 60.0).floor() as u64;
                        let secs = (prog.position_secs % 60.0).floor() as u64;
                        if ui
                            .button(
                                egui::RichText::new(format!(
                                    "📺 Resume Stream ({mins:02}:{secs:02})"
                                ))
                                .color(egui::Color32::from_rgb(255, 100, 100))
                                .strong(),
                            )
                            .clicked()
                        {
                            action = Some(make_stream_action(Some(prog.position_secs)));
                        }
                        if ui
                            .button(
                                egui::RichText::new("↺ Stream Start")
                                    .color(egui::Color32::from_rgb(255, 180, 180)),
                            )
                            .clicked()
                        {
                            action = Some(make_stream_action(Some(0.0)));
                        }
                    } else if ui
                        .button(
                            egui::RichText::new("📺 Stream Video")
                                .color(egui::Color32::from_rgb(255, 100, 100))
                                .strong(),
                        )
                        .clicked()
                    {
                        action = Some(make_stream_action(None));
                    }
                } else if ui
                    .button(
                        egui::RichText::new("📺 Stream Video")
                            .color(egui::Color32::from_rgb(255, 100, 100))
                            .strong(),
                    )
                    .clicked()
                {
                    action = Some(make_stream_action(None));
                }

                if ui
                    .selectable_label(
                        docked_theater,
                        egui::RichText::new("🎬 Theater Stage")
                            .color(egui::Color32::from_rgb(135, 220, 175))
                            .strong(),
                    )
                    .on_hover_text(
                        "Toggle in-window 16:9 Docked Theater Stage above video details & transcript",
                    )
                    .clicked()
                {
                    action = Some(PendingAction::ToggleDockedTheater);
                }

                if ui
                    .button(
                        egui::RichText::new("🪟 PiP")
                            .color(egui::Color32::from_rgb(200, 170, 255))
                            .strong(),
                    )
                    .on_hover_text(
                        "Open in floating borderless Picture-in-Picture window (MPV --ontop)",
                    )
                    .clicked()
                {
                    let start = playback_progress
                        .as_ref()
                        .filter(|p| p.position_secs > 5.0)
                        .map(|p| p.position_secs);
                    action = Some(PendingAction::StreamVideoPip {
                        video_id: video.id.clone(),
                        start_secs: start,
                    });
                }

                if ui
                    .button(
                        egui::RichText::new("🌐 Watch in Browser")
                            .color(egui::Color32::from_rgb(100, 180, 255))
                            .strong(),
                    )
                    .clicked()
                {
                    action = Some(PendingAction::OpenInBrowser {
                        url: format!("https://www.youtube.com/watch?v={}", video.id),
                    });
                }

                {
                    let cur_secs = if player_state.current_video_id.as_deref()
                        == Some(video.id.as_str())
                    {
                        player_state.position_secs.floor() as u64
                    } else {
                        playback_progress
                            .as_ref()
                            .map(|p| p.position_secs.floor() as u64)
                            .unwrap_or(0)
                    };
                    let share_url = if cur_secs > 0 {
                        format!("https://youtu.be/{}?t={cur_secs}", video.id)
                    } else {
                        format!("https://youtu.be/{}", video.id)
                    };
                    let btn_label = if cur_secs > 0 {
                        format!(
                            "🔗 Copy @{}",
                            youtube_client_lib::utils::format_time_mmss(cur_secs as f32)
                        )
                    } else {
                        "🔗 Copy Link".to_string()
                    };
                    if ui
                        .button(btn_label)
                        .on_hover_text(format!("Copy {share_url}"))
                        .clicked()
                    {
                        ui.output_mut(|o| o.copied_text = share_url);
                    }
                }
            });

            ui.add_space(8.0);

            ui.horizontal_wrapped(|ui| {
                ui.label("Rate:");
                if ui
                    .button("👍 Like")
                    .on_hover_text("Like this video on YouTube")
                    .clicked()
                {
                    action = Some(PendingAction::RateVideo {
                        video_id: video.id.clone(),
                        rating: "like".to_string(),
                    });
                }
                if ui
                    .button("👎 Dislike")
                    .on_hover_text("Dislike this video on YouTube")
                    .clicked()
                {
                    action = Some(PendingAction::RateVideo {
                        video_id: video.id.clone(),
                        rating: "dislike".to_string(),
                    });
                }

                ui.separator();
                if ui
                    .button("🔬 Inspect Formats")
                    .on_hover_text(
                        "Inspect all exact codecs (AV1/VP9/H.264), FPS, HDR, dubbed audio languages & subtitles via yt-dlp",
                    )
                    .clicked()
                {
                    action = Some(PendingAction::InspectVideoFormats {
                        video_id: video.id.clone(),
                    });
                }

                ui.separator();
                ui.label("📂 Add to Playlist:");
                match playlists {
                    None => {
                        ui.spinner();
                    }
                    Some(Err(_)) => {
                        ui.colored_label(
                            egui::Color32::from_rgb(255, 100, 100),
                            "Playlists unavailable",
                        );
                    }
                    Some(Ok(items)) => {
                        egui::ComboBox::from_id_source("add_to_playlist_cb")
                            .selected_text("Select Playlist...")
                            .show_ui(ui, |ui| {
                                for playlist in items.iter() {
                                    if ui.selectable_label(false, &playlist.title).clicked() {
                                        action = Some(PendingAction::AddToPlaylist {
                                            playlist_id: playlist.id.clone(),
                                            playlist_title: playlist.title.clone(),
                                            video_id: video.id.clone(),
                                        });
                                    }
                                }
                            });
                    }
                }

                if let (Some((pl_id, pl_title)), Some(item_id)) =
                    (&parent_playlist, &video.playlist_item_id)
                {
                    if ui
                        .button(
                            egui::RichText::new(format!("🗑 Remove from '{pl_title}'"))
                                .color(egui::Color32::from_rgb(255, 130, 130)),
                        )
                        .on_hover_text(format!("Remove this video from playlist '{pl_title}'"))
                        .clicked()
                    {
                        action = Some(PendingAction::RemoveFromPlaylist {
                            playlist_id: pl_id.clone(),
                            playlist_title: pl_title.clone(),
                            playlist_item_id: item_id.clone(),
                            video_id: video.id.clone(),
                        });
                    }
                }

                if let Some(status) = playlist_action_status {
                    ui.add_space(6.0);
                    match status {
                        Ok(msg) => {
                            ui.colored_label(egui::Color32::from_rgb(100, 255, 100), msg);
                        }
                        Err(err) => {
                            ui.colored_label(egui::Color32::from_rgb(255, 100, 100), err);
                        }
                    }
                }
            });

            // Stream Format & Codec Matrix Inspector Panel (Phase 3)
            let (inspecting_this, matrix_opt) = {
                let s = lock_state(state);
                let is_this =
                    s.pro.inspecting_formats_for.as_deref() == Some(video.id.as_str());
                (
                    is_this,
                    if is_this {
                        s.pro.inspected_formats.clone()
                    } else {
                        None
                    },
                )
            };
            if inspecting_this {
                ui.add_space(8.0);
                ui.group(|ui| {
                    ui.label(
                        egui::RichText::new("🔬 Stream Format, Codec & Dub Matrix")
                            .strong()
                            .color(egui::Color32::from_rgb(140, 215, 255)),
                    );
                    match matrix_opt {
                        None => {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label("Querying YouTube adaptive stream manifest...");
                            });
                        }
                        Some(Err(e)) => {
                            ui.colored_label(egui::Color32::from_rgb(255, 110, 110), e);
                        }
                        Some(Ok(matrix)) => {
                            if !matrix.subtitles.is_empty() {
                                let langs = matrix
                                    .subtitles
                                    .iter()
                                    .take(10)
                                    .map(|s| {
                                        if s.is_auto {
                                            format!("{} (auto)", s.lang)
                                        } else {
                                            s.lang.clone()
                                        }
                                    })
                                    .collect::<Vec<_>>()
                                    .join(", ");
                                ui.label(
                                    egui::RichText::new(format!("💬 Subtitles available: {langs}"))
                                        .small()
                                        .color(egui::Color32::LIGHT_GRAY),
                                );
                            }
                            egui::ScrollArea::vertical()
                                .id_source("format_matrix_scroll")
                                .max_height(180.0)
                                .show(ui, |ui| {
                                    for fmt in matrix.formats.iter().take(25) {
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                egui::RichText::new(fmt.summary_label())
                                                    .monospace()
                                                    .size(11.5),
                                            );
                                            if ui.small_button("⬇ Download").clicked() {
                                                action =
                                                    Some(PendingAction::SpawnCustomFormatDownload {
                                                        video: video.clone(),
                                                        format_selector: fmt.ytdlp_selector(),
                                                        is_audio: fmt.is_audio_only(),
                                                    });
                                            }
                                        });
                                    }
                                });
                        }
                    }
                });
            }
        });
    });

    // Video Description & Tags section (Heuristic 1 & 2)
    let full_desc = details
        .as_ref()
        .and_then(|r| r.as_ref().ok())
        .map(|d| d.description.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(video.description.as_str());

    let tags: &[String] = details
        .as_ref()
        .and_then(|r| r.as_ref().ok())
        .map(|d| d.tags.as_slice())
        .unwrap_or(&[]);

    // Interactive Video Chapters parsed from description
    let chapters = youtube_client_lib::parse_chapters_from_description(full_desc);
    if !chapters.is_empty() {
        ui.add_space(10.0);
        ui.collapsing(format!("📑 Chapters ({})", chapters.len()), |ui| {
            ui.horizontal_wrapped(|ui| {
                for ch in &chapters {
                    if ui
                        .small_button(format!("⏱ {}  {}", ch.timestamp_label, ch.title))
                        .on_hover_text(format!("Jump to {} ({})", ch.title, ch.timestamp_label))
                        .clicked()
                    {
                        if let Some(a) =
                            jump_to_timestamp(&video.id, ch.start_secs, player_state, audio_tx)
                        {
                            action = Some(a);
                        }
                    }
                }
            });
        });
    }

    // Personal Timestamp Bookmarks & Notes
    let video_bookmarks = {
        let s_lock = lock_state(state);
        s_lock.bookmarks.list(&video.id).to_vec()
    };
    let bm_input_id = ui.make_persistent_id(("bookmark_note_input", &video.id));
    let mut bm_note = ui
        .data_mut(|d| d.get_temp::<String>(bm_input_id))
        .unwrap_or_default();
    ui.add_space(6.0);
    ui.collapsing(
        format!("🔖 Timestamp Bookmarks ({})", video_bookmarks.len()),
        |ui| {
            ui.horizontal(|ui| {
                let cur_pos = if player_state.current_video_id.as_deref() == Some(video.id.as_str())
                {
                    player_state.position_secs
                } else {
                    playback_progress
                        .as_ref()
                        .map(|p| p.position_secs)
                        .unwrap_or(0.0)
                };
                ui.add(
                    egui::TextEdit::singleline(&mut bm_note)
                        .hint_text("Optional note for this timestamp...")
                        .desired_width(220.0),
                );
                if ui
                    .small_button(format!(
                        "+ Bookmark ({})",
                        youtube_client_lib::utils::format_time_mmss(cur_pos)
                    ))
                    .clicked()
                {
                    action = Some(PendingAction::AddBookmark {
                        video_id: video.id.clone(),
                        position_secs: cur_pos,
                        label: bm_note.trim().to_string(),
                    });
                    bm_note.clear();
                }
                if !video_bookmarks.is_empty()
                    && ui
                        .small_button("📋 Copy Markdown")
                        .on_hover_text("Copy all bookmarks for this video as Markdown notes")
                        .clicked()
                {
                    let md = lock_state(state)
                        .bookmarks
                        .export_markdown(&video.id, &video.title);
                    ui.output_mut(|o| o.copied_text = md);
                }
            });
            if !video_bookmarks.is_empty() {
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    for (idx, bm) in video_bookmarks.iter().enumerate() {
                        let ts = youtube_client_lib::utils::format_time_mmss(bm.position_secs);
                        if ui
                            .small_button(format!("🔖 {ts}  {}", bm.label))
                            .on_hover_text("Jump to bookmarked timestamp")
                            .clicked()
                        {
                            if let Some(a) = jump_to_timestamp(
                                &video.id,
                                bm.position_secs as f64,
                                player_state,
                                audio_tx,
                            ) {
                                action = Some(a);
                            }
                        }
                        if ui
                            .small_button("✖")
                            .on_hover_text("Remove bookmark")
                            .clicked()
                        {
                            action = Some(PendingAction::RemoveBookmark {
                                video_id: video.id.clone(),
                                index: idx,
                            });
                        }
                    }
                });
            }
        },
    );
    ui.data_mut(|d| d.insert_temp(bm_input_id, bm_note));

    // Interactive Searchable Karaoke-Synced Transcript + Study Digest
    let (transcript_state, digest_opt) = {
        let s_lock = lock_state(state);
        (
            s_lock.transcripts.get(&video.id).cloned(),
            s_lock.pro.transcript_digests.get(&video.id).cloned(),
        )
    };
    let tr_query_id = ui.make_persistent_id(("transcript_search_q", &video.id));
    let tr_follow_id = ui.make_persistent_id(("transcript_follow_live", &video.id));
    let tr_ask_id = ui.make_persistent_id(("transcript_ask_q", &video.id));
    let mut tr_query = ui
        .data_mut(|d| d.get_temp::<String>(tr_query_id))
        .unwrap_or_default();
    let mut tr_follow_live = ui
        .data_mut(|d| d.get_temp::<bool>(tr_follow_id))
        .unwrap_or(true);
    let mut tr_ask_input = ui
        .data_mut(|d| d.get_temp::<String>(tr_ask_id))
        .unwrap_or_default();
    let live_pos_this = if player_state.matches_video(&video.id, &video.title) {
        Some(player_state.position_secs as f64)
    } else {
        None
    };

    ui.add_space(6.0);
    let tr_title = match &transcript_state {
        Some(Ok(cues)) => format!(
            "📜 Live Karaoke Transcript & Study Digest ({} cues)",
            cues.len()
        ),
        _ => "📜 Live Karaoke Transcript & Study Digest".to_string(),
    };
    ui.collapsing(tr_title, |ui| match &transcript_state {
        None => {
            if ui
                .button("📥 Load Transcript (English)")
                .on_hover_text("Fetch YouTube captions via yt-dlp without using API quota")
                .clicked()
            {
                action = Some(PendingAction::FetchTranscript {
                    video_id: video.id.clone(),
                    lang: "en".to_string(),
                });
            }
        }
        Some(Err(err)) => {
            ui.colored_label(egui::Color32::from_rgb(255, 130, 130), err);
            if ui.small_button("🔄 Retry Transcript").clicked() {
                action = Some(PendingAction::FetchTranscript {
                    video_id: video.id.clone(),
                    lang: "en".to_string(),
                });
            }
        }
        Some(Ok(cues)) => {
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut tr_query)
                        .hint_text("Search transcript text...")
                        .desired_width(180.0),
                );
                ui.checkbox(&mut tr_follow_live, "🎯 Follow Live");
                if ui.small_button("📋 Copy Text").clicked() {
                    let text = youtube_client_lib::format_transcript_text(cues);
                    ui.output_mut(|o| o.copied_text = text);
                }
                if ui.small_button("📄 Copy SRT").clicked() {
                    let srt = youtube_client_lib::format_transcript_srt(cues);
                    ui.output_mut(|o| o.copied_text = srt);
                }
                if ui
                    .small_button("📝 Copy Study Notes (.md)")
                    .on_hover_text("Copy Markdown document combining Video URL, Bookmarks, Takeaways & Transcript")
                    .clicked()
                {
                    let mut md = format!(
                        "# {}\n- URL: https://www.youtube.com/watch?v={}\n\n",
                        video.title, video.id
                    );
                    let bm_md = lock_state(state)
                        .bookmarks
                        .export_markdown(&video.id, &video.title);
                    if !bm_md.trim().is_empty() {
                        md.push_str(&bm_md);
                        md.push('\n');
                    }
                    if let Some(ref dg) = digest_opt {
                        md.push_str("## Key Takeaways\n");
                        for pt in &dg.key_points {
                            md.push_str(&format!("- **[{}]** {}\n", pt.timestamp_label, pt.text));
                        }
                        md.push('\n');
                    }
                    md.push_str("## Transcript\n");
                    md.push_str(&youtube_client_lib::format_transcript_text(cues));
                    ui.output_mut(|o| o.copied_text = md);
                }
                if ui
                    .small_button(
                        egui::RichText::new("🧠 Key Takeaways")
                            .color(egui::Color32::from_rgb(145, 225, 175)),
                    )
                    .on_hover_text("Generate clickable [MM:SS] takeaways (uses Local Ollama if running, or instant offline extractive engine)")
                    .clicked()
                {
                    action = Some(PendingAction::GenerateTranscriptDigest {
                        video_id: video.id.clone(),
                        video_title: video.title.clone(),
                        question: None,
                    });
                }
            });

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut tr_ask_input)
                        .hint_text("Ask a question about this video's transcript...")
                        .desired_width(280.0),
                );
                let can_ask = !tr_ask_input.trim().is_empty();
                if ui
                    .add_enabled(can_ask, egui::Button::new("🔎 Ask Video"))
                    .clicked()
                {
                    action = Some(PendingAction::GenerateTranscriptDigest {
                        video_id: video.id.clone(),
                        video_title: video.title.clone(),
                        question: Some(tr_ask_input.trim().to_string()),
                    });
                }
            });

            if let Some(ref dg) = digest_opt {
                ui.add_space(4.0);
                ui.group(|ui| {
                    ui.label(
                        egui::RichText::new(format!("🧠 Digest — {}", dg.provider_label))
                            .strong()
                            .size(12.0)
                            .color(egui::Color32::from_rgb(140, 225, 175)),
                    );
                    if let Some(ref ans) = dg.answer {
                        ui.label(egui::RichText::new(ans).size(12.0));
                        ui.separator();
                    }
                    for pt in &dg.key_points {
                        ui.horizontal_wrapped(|ui| {
                            if ui
                                .small_button(format!("⏱ {}", pt.timestamp_label))
                                .clicked()
                            {
                                if let Some(a) = jump_to_timestamp(
                                    &video.id,
                                    pt.timestamp_secs,
                                    player_state,
                                    audio_tx,
                                ) {
                                    action = Some(a);
                                }
                            }
                            ui.label(egui::RichText::new(&pt.text).size(12.0));
                        });
                    }
                });
            }

            ui.add_space(4.0);
            let matches = youtube_client_lib::search_cues(cues, &tr_query);
            let active_idx = live_pos_this.and_then(|pos| {
                matches
                    .iter()
                    .enumerate()
                    .rfind(|(_, c)| c.start_secs <= pos + 0.25)
                    .map(|(i, _)| i)
            });
            egui::ScrollArea::vertical()
                .id_source(("transcript_scroll", &video.id))
                .max_height(195.0)
                .show(ui, |ui| {
                    for (idx, cue) in matches.iter().take(300).enumerate() {
                        let is_active_cue = active_idx == Some(idx);
                        let row = ui.horizontal_wrapped(|ui| {
                            let ts =
                                youtube_client_lib::utils::format_time_mmss(cue.start_secs as f32);
                            let btn_label = if is_active_cue {
                                format!("▶ {ts}")
                            } else {
                                format!("⏱ {ts}")
                            };
                            if ui
                                .small_button(btn_label)
                                .on_hover_text("Jump to this transcript cue")
                                .clicked()
                            {
                                if let Some(a) = jump_to_timestamp(
                                    &video.id,
                                    cue.start_secs,
                                    player_state,
                                    audio_tx,
                                ) {
                                    action = Some(a);
                                }
                            }
                            let txt = if is_active_cue {
                                egui::RichText::new(&cue.text)
                                    .strong()
                                    .color(egui::Color32::from_rgb(125, 245, 165))
                            } else {
                                egui::RichText::new(&cue.text)
                            };
                            ui.label(txt);
                        });
                        if is_active_cue && tr_follow_live && player_state.playing && tr_query.is_empty() {
                            row.response.scroll_to_me(Some(egui::Align::Center));
                        }
                    }
                });
        }
    });
    ui.data_mut(|d| {
        d.insert_temp(tr_query_id, tr_query);
        d.insert_temp(tr_follow_id, tr_follow_live);
        d.insert_temp(tr_ask_id, tr_ask_input);
    });

    // Visual Timeline Range Clipper & 2-Click Clip Downloader (--download-sections)
    let clip_start_id = ui.make_persistent_id(("clip_start", &video.id));
    let clip_end_id = ui.make_persistent_id(("clip_end", &video.id));
    let mut clip_start = ui
        .data_mut(|d| d.get_temp::<String>(clip_start_id))
        .unwrap_or_else(|| "00:00".to_string());
    let mut clip_end = ui
        .data_mut(|d| d.get_temp::<String>(clip_end_id))
        .unwrap_or_else(|| "00:30".to_string());
    ui.add_space(6.0);
    ui.collapsing("✂ Visual Timeline Clipper (Time Range)", |ui| {
        let cur_pos = if player_state.current_video_id.as_deref() == Some(video.id.as_str()) {
            player_state.position_secs
        } else {
            playback_progress
                .as_ref()
                .map(|p| p.position_secs)
                .unwrap_or(0.0)
        };
        let total_dur_f = details
            .as_ref()
            .and_then(|r| r.as_ref().ok())
            .map(|d| d.duration_seconds as f32)
            .or_else(|| video.duration_seconds.map(|d| d as f32))
            .unwrap_or(player_state.duration_secs)
            .max(30.0);

        let mut start_s = youtube_client_lib::parse_timestamp_token(&clip_start)
            .map(|v| v as f32)
            .unwrap_or(0.0)
            .clamp(0.0, total_dur_f);
        let mut end_s = youtube_client_lib::parse_timestamp_token(&clip_end)
            .map(|v| v as f32)
            .unwrap_or((start_s + 30.0).min(total_dur_f))
            .clamp(0.0, total_dur_f);

        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("Drag Range:")
                    .small()
                    .color(egui::Color32::GRAY),
            );
            if ui
                .add(
                    egui::Slider::new(&mut start_s, 0.0..=total_dur_f)
                        .text("Start")
                        .show_value(false),
                )
                .changed()
            {
                if end_s <= start_s + 1.0 {
                    end_s = (start_s + 5.0).min(total_dur_f);
                    clip_end = youtube_client_lib::utils::format_time_mmss(end_s);
                }
                clip_start = youtube_client_lib::utils::format_time_mmss(start_s);
            }
            if ui
                .add(
                    egui::Slider::new(&mut end_s, 0.0..=total_dur_f)
                        .text("End")
                        .show_value(false),
                )
                .changed()
            {
                if end_s <= start_s {
                    start_s = (end_s - 5.0).max(0.0);
                    clip_start = youtube_client_lib::utils::format_time_mmss(start_s);
                }
                clip_end = youtube_client_lib::utils::format_time_mmss(end_s);
            }
        });

        ui.horizontal_wrapped(|ui| {
            ui.label("Start:");
            ui.add(egui::TextEdit::singleline(&mut clip_start).desired_width(68.0));
            if ui
                .small_button("⏱ Now")
                .on_hover_text("Set clip start to current playback time")
                .clicked()
            {
                clip_start = youtube_client_lib::utils::format_time_mmss(cur_pos);
            }
            ui.label("End:");
            ui.add(egui::TextEdit::singleline(&mut clip_end).desired_width(68.0));
            if ui
                .small_button("⏱ Now")
                .on_hover_text("Set clip end to current playback time")
                .clicked()
            {
                clip_end = youtube_client_lib::utils::format_time_mmss(cur_pos);
            }
            if ui
                .small_button("▶ Jump Start")
                .on_hover_text("Seek player to clip start timestamp")
                .clicked()
            {
                if let Some(a) =
                    jump_to_timestamp(&video.id, start_s as f64, player_state, audio_tx)
                {
                    action = Some(a);
                }
            }
            if ui.small_button("✂ Export MP4").clicked() {
                action = Some(PendingAction::DownloadClip {
                    video: video.clone(),
                    start: clip_start.clone(),
                    end: clip_end.clone(),
                    is_audio: false,
                });
            }
            if ui.small_button("✂ Export MP3").clicked() {
                action = Some(PendingAction::DownloadClip {
                    video: video.clone(),
                    start: clip_start.clone(),
                    end: clip_end.clone(),
                    is_audio: true,
                });
            }
        });
    });
    ui.data_mut(|d| d.insert_temp(clip_start_id, clip_start));
    ui.data_mut(|d| d.insert_temp(clip_end_id, clip_end));

    // Related Videos Strip (hidden in Distraction-Free Mode)
    if !distraction_free {
        let related = {
            let s_lock = lock_state(state);
            s_lock
                .related_videos
                .get(&video.id)
                .cloned()
                .unwrap_or_default()
        };
        if !related.is_empty() {
            ui.add_space(6.0);
            ui.collapsing(format!("🎬 Related Videos ({})", related.len()), |ui| {
                ui.horizontal_wrapped(|ui| {
                    for rv in &related {
                        if ui
                            .button(format!("▶ {} — {}", rv.title, rv.channel_title))
                            .clicked()
                        {
                            action = Some(PendingAction::LoadVideoDetails { video: rv.clone() });
                        }
                    }
                });
            });
        }
    }

    if !full_desc.is_empty() || !tags.is_empty() {
        ui.add_space(10.0);
        ui.collapsing("📝 Video Description & Tags", |ui| {
            egui::ScrollArea::vertical()
                .id_source("video_description_scroll")
                .max_height(140.0)
                .show(ui, |ui| {
                    if !full_desc.is_empty() {
                        ui.label(
                            egui::RichText::new(full_desc)
                                .size(12.5)
                                .color(egui::Color32::from_rgb(210, 215, 225)),
                        );
                    }
                    if !tags.is_empty() {
                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            for tag in tags.iter().take(15) {
                                ui.label(
                                    egui::RichText::new(format!("#{tag}"))
                                        .size(11.0)
                                        .color(egui::Color32::from_rgb(130, 180, 240)),
                                );
                            }
                        });
                    }
                });
        });
    }

    ui.add_space(12.0);
    ui.separator();
    ui.add_space(8.0);

    if distraction_free {
        ui.label(
            egui::RichText::new(
                "🧘 Distraction-Free Mode is enabled — comments and engagement metrics are hidden (toggle in Settings).",
            )
            .size(12.5)
            .color(egui::Color32::GRAY),
        );
        return;
    }

    ui.heading("💬 Comments");
    ui.add_space(5.0);

    // Comment submission form (Heuristic 5: Disable Post button when empty)
    let can_post = !comment_input.trim().is_empty();
    ui.horizontal(|ui| {
        ui.label("Write a comment:");
        let response = ui.add(
            egui::TextEdit::singleline(comment_input)
                .hint_text("Share your thoughts...")
                .desired_width(340.0),
        );
        let enter_pressed =
            response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && can_post;
        let btn_clicked = ui
            .add_enabled(can_post, egui::Button::new("💬 Post Comment"))
            .on_hover_text("Publish your comment on this YouTube video")
            .on_disabled_hover_text("Enter a comment before posting")
            .clicked();

        if btn_clicked || enter_pressed {
            let text = comment_input.trim().to_string();
            action = Some(PendingAction::PostComment {
                video_id: video.id.clone(),
                text,
            });
            comment_input.clear();
        }
    });
    ui.add_space(10.0);

    match comments {
        None => {
            ui.vertical_centered(|ui| {
                ui.add_space(30.0);
                ui.spinner();
                ui.label("Loading comments...");
            });
        }
        Some(Err(err_msg)) => {
            let mut banner_action = PendingAction::None;
            render_error_banner(
                ui,
                "Failed to load comments",
                err_msg,
                PendingAction::RetryVideoDetails {
                    video: video.clone(),
                },
                &mut banner_action,
            );
            if !matches!(banner_action, PendingAction::None) {
                action = Some(banner_action);
            }
        }
        Some(Ok(items)) => {
            if items.is_empty() {
                ui.label("No comments found on this video.");
            } else {
                ui.vertical(|ui| {
                        for comment in items.iter() {
                            ui.group(|ui| {
                                ui.horizontal(|ui| {
                                    ui.vertical(|ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                egui::RichText::new(&comment.author_name)
                                                    .strong()
                                                    .color(egui::Color32::from_rgb(200, 200, 210)),
                                            );
                                            if comment.like_count > 0 {
                                                ui.add_space(10.0);
                                                ui.label(
                                                    egui::RichText::new(format!(
                                                        "👍 {}",
                                                        format_metric(comment.like_count as u64)
                                                    ))
                                                    .size(11.0)
                                                    .color(egui::Color32::from_rgb(140, 140, 150)),
                                                );
                                            }
                                            if !comment.published_at.is_empty() {
                                                let c_date = if comment.published_at.len() >= 10 {
                                                    &comment.published_at[..10]
                                                } else {
                                                    &comment.published_at
                                                };
                                                ui.add_space(8.0);
                                                ui.label(
                                                    egui::RichText::new(c_date)
                                                        .size(11.0)
                                                        .color(egui::Color32::DARK_GRAY),
                                                );
                                            }
                                        });
                                        ui.add_space(4.0);
                                        ui.label(&comment.text_display);
                                        let timestamps =
                                            youtube_client_lib::extract_timestamps_from_text(
                                                &comment.text_display,
                                            );
                                        if !timestamps.is_empty() {
                                            ui.add_space(3.0);
                                            ui.horizontal_wrapped(|ui| {
                                                for (ts_secs, ts_label) in timestamps.iter().take(6)
                                                {
                                                    if ui
                                                        .small_button(format!("⏱ {ts_label}"))
                                                        .on_hover_text(format!(
                                                            "Jump to {ts_label}"
                                                        ))
                                                        .clicked()
                                                    {
                                                        if let Some(a) = jump_to_timestamp(
                                                            &video.id,
                                                            *ts_secs,
                                                            player_state,
                                                            audio_tx,
                                                        ) {
                                                            action = Some(a);
                                                        }
                                                    }
                                                }
                                            });
                                        }
                                        if !comment.replies.is_empty() || comment.reply_count > 0 {
                                            ui.add_space(4.0);
                                            let label = format!(
                                                "💬 {} {}",
                                                comment
                                                    .reply_count
                                                    .max(comment.replies.len() as u32),
                                                if comment.reply_count == 1 {
                                                    "reply"
                                                } else {
                                                    "replies"
                                                }
                                            );
                                            ui.collapsing(label, |ui| {
                                                if comment.replies.len()
                                                    < comment.reply_count as usize
                                                    && !comment.id.is_empty()
                                                    && ui
                                                        .small_button(format!(
                                                            "📥 Load All {} Replies",
                                                            comment.reply_count
                                                        ))
                                                        .clicked()
                                                {
                                                    action =
                                                        Some(PendingAction::LoadCommentReplies {
                                                            video_id: video.id.clone(),
                                                            parent_id: comment.id.clone(),
                                                        });
                                                }
                                                if comment.replies.is_empty() {
                                                    ui.label(
                                                        egui::RichText::new(
                                                            "Replies are available on YouTube.",
                                                        )
                                                        .size(11.0)
                                                        .color(egui::Color32::GRAY),
                                                    );
                                                } else {
                                                    for rep in &comment.replies {
                                                        ui.horizontal(|ui| {
                                                            ui.add_space(12.0);
                                                            ui.vertical(|ui| {
                                                                ui.horizontal(|ui| {
                                                                    ui.label(
                                                                        egui::RichText::new(
                                                                            &rep.author_name,
                                                                        )
                                                                        .strong()
                                                                        .size(11.5),
                                                                    );
                                                                    if rep.like_count > 0 {
                                                                        ui.label(
                                                                            egui::RichText::new(
                                                                                format!(
                                                                                    "👍 {}",
                                                                                    rep.like_count
                                                                                ),
                                                                            )
                                                                            .size(10.5)
                                                                            .color(
                                                                                egui::Color32::GRAY,
                                                                            ),
                                                                        );
                                                                    }
                                                                });
                                                                ui.label(
                                                                    egui::RichText::new(
                                                                        &rep.text_display,
                                                                    )
                                                                    .size(11.5),
                                                                );
                                                            });
                                                        });
                                                        ui.add_space(3.0);
                                                    }
                                                }
                                            });
                                        }
                                    });
                                    ui.add_space(5.0);
                                });
                            });
                        }

                        if loading_more_comments {
                            ui.add_space(10.0);
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label("Loading more comments...");
                            });
                        } else if let Some(next_token) = comments_next_page_token {
                            ui.add_space(10.0);
                            if ui.button("💬 Load More Comments").clicked() {
                                action = Some(PendingAction::LoadMoreComments {
                                    video_id: video.id.clone(),
                                    page_token: next_token.clone(),
                                });
                            }
                        }
                    });
            }
        }
    }
    });

    action
}

fn jump_to_timestamp(
    video_id: &str,
    secs: f64,
    player_state: &PlayerState,
    audio_tx: &Sender<PlayerCommand>,
) -> Option<PendingAction> {
    if player_state.active_backend == crate::types::ActiveBackend::ExternalMpv
        && player_state.current_video_id.as_deref() == Some(video_id)
    {
        Some(PendingAction::MpvSeekAbsolute { secs })
    } else if player_state.active_backend == crate::types::ActiveBackend::InternalAudio
        && player_state.current_video_id.as_deref() == Some(video_id)
        && player_state.is_audio_loaded()
    {
        let _ = audio_tx.send(PlayerCommand::Seek(std::time::Duration::from_secs_f64(
            secs,
        )));
        None
    } else {
        Some(PendingAction::StreamVideo {
            video_id: video_id.to_string(),
            start_secs: Some(secs as f32),
        })
    }
}
