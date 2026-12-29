//! # egui UI View & Video Card Renderers
//!
//! Provides egui view layout components, thumbnail texture caching, video cards,
//! error recovery banners, and contextual help badges.

pub mod about_view;
pub mod channel_view;
pub mod details_view;
pub mod downloads_view;
pub mod history_view;
pub mod library_view;
pub mod login_view;
pub mod new_videos_view;
pub mod playlist_videos_view;
pub mod playlists_view;
pub mod search_view;
pub mod settings_view;
pub mod subscriptions_view;
pub mod traits;

pub use about_view::*;
pub use channel_view::*;
pub use details_view::*;
pub use downloads_view::*;
pub use history_view::*;
pub use library_view::*;
pub use login_view::*;
pub use new_videos_view::*;
pub use playlist_videos_view::*;
pub use playlists_view::*;
pub use search_view::*;
pub use settings_view::*;
pub use subscriptions_view::*;
#[allow(unused_imports)]
pub use traits::*;

use eframe::egui;
use youtube_client_lib::Video;
use youtube_client_lib::utils::DownloadStatus;

use crate::actions::fetch_thumbnail;
use crate::types::{ActiveBackend, AppState, PendingAction, PlayerCommand, Thumbnail, lock_state};

/// Render a centered pagination footer with loading spinner or bold "Load More" button (DRY).
/// Returns `true` when the user clicks the button.
pub fn render_load_more_footer(
    ui: &mut egui::Ui,
    loading: bool,
    loading_label: &str,
    button_label: &str,
) -> bool {
    let mut clicked = false;
    ui.add_space(8.0);
    ui.vertical_centered(|ui| {
        if loading {
            ui.spinner();
            ui.label(loading_label);
        } else if ui
            .button(egui::RichText::new(button_label).strong())
            .clicked()
        {
            clicked = true;
        }
    });
    ui.add_space(10.0);
    clicked
}

/// Render a contextual `(?)` help badge that displays a plain-language tooltip on hover (Heuristic 10).
pub fn help_badge(ui: &mut egui::Ui, tooltip: &str) {
    ui.label(
        egui::RichText::new("ⓘ")
            .size(13.0)
            .color(egui::Color32::from_rgb(130, 175, 240)),
    )
    .on_hover_text(tooltip);
}

/// Diagnose a raw error string into a plain-language summary and actionable recovery advice (Heuristic 9).
pub fn diagnose_error(raw_error: &str) -> (&'static str, &'static str, bool) {
    let lower = raw_error.to_lowercase();
    if lower.contains("not a bot")
        || lower.contains("confirm you")
        || lower.contains("cookies-from-browser")
        || lower.contains("dpapi")
    {
        (
            "YouTube requested bot verification or browser cookie access failed.",
            "Open Settings → Accounts & Cookies and choose Firefox cookies or select an exported cookies.txt file.",
            false,
        )
    } else if lower.contains("quota") || lower.contains("403") {
        (
            "Daily YouTube API quota limit reached or access denied.",
            "Wait until midnight Pacific Time for your quota to reset, switch to Local Privacy Mode, or configure your own Google Cloud OAuth Client ID in Settings.",
            false,
        )
    } else if lower.contains("not signed in")
        || lower.contains("authorization expired")
        || lower.contains("authentication failed")
        || lower.contains("token")
        || lower.contains("401")
        || lower.contains("oauth")
    {
        (
            "Your Google sign-in session has expired or is missing permissions.",
            "Click 'Sign In Again' below to re-authorize your Google account in the browser.",
            true,
        )
    } else if lower.contains("n challenge")
        || lower.contains("older than 90 days")
        || lower.contains("only images are available")
        || lower.contains("requested format is not available")
        || lower.contains("sabr")
    {
        (
            "yt-dlp is outdated or YouTube changed its stream player format.",
            "Update yt-dlp from Settings → Backup & Tools (or run `yt-dlp -U`) and retry.",
            false,
        )
    } else if lower.contains("yt-dlp") || lower.contains("ffmpeg") {
        (
            "Required media helper tool (yt-dlp or ffmpeg) was not found.",
            "Click 'Install Portable yt-dlp' in Settings → Backup & Tools, or install via winget/brew and restart.",
            false,
        )
    } else if lower.contains("no space")
        || lower.contains("permission denied")
        || lower.contains("access is denied")
    {
        (
            "Could not write to the downloads or configuration folder.",
            "Check available disk space and folder write permissions in Settings → Downloads.",
            false,
        )
    } else if lower.contains("proxy")
        || lower.contains("mbedtls")
        || lower.contains("handshake")
        || lower.contains("ssl")
    {
        (
            "Secure connection to YouTube failed or proxy settings were rejected.",
            "Verify your internet connection and optional Proxy URL in Settings → Privacy & Filters, then retry.",
            false,
        )
    } else if lower.contains("dns")
        || lower.contains("timeout")
        || lower.contains("connect")
        || lower.contains("network")
    {
        (
            "Could not reach YouTube servers due to a network connection issue.",
            "Check your internet connection or firewall settings, then click Retry.",
            false,
        )
    } else {
        (
            "Something went wrong while communicating with YouTube.",
            "Try clicking Retry below, or open the diagnostic log for more details.",
            false,
        )
    }
}

/// Render a structured, plain-language error banner with recovery actions and collapsible technical details (Heuristic 9).
pub fn render_error_banner(
    ui: &mut egui::Ui,
    heading: &str,
    raw_error: &str,
    retry_action: PendingAction,
    action_out: &mut PendingAction,
) {
    let (summary, hint, needs_auth) = diagnose_error(raw_error);
    let pal = crate::theme::palette(ui);
    let lower = raw_error.to_lowercase();
    let is_cookie_err =
        lower.contains("not a bot") || lower.contains("confirm you") || lower.contains("cookies");
    egui::Frame::group(ui.style())
        .fill(pal.banner_err_bg)
        .stroke(egui::Stroke::new(1.0_f32, pal.danger))
        .rounding(egui::Rounding::same(6.0))
        .inner_margin(12.0)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("⚠").size(20.0).color(pal.danger));
                ui.vertical(|ui| {
                    ui.label(
                        egui::RichText::new(heading)
                            .size(15.0)
                            .strong()
                            .color(pal.banner_err_fg),
                    );
                    ui.add_space(2.0);
                    ui.label(egui::RichText::new(summary).color(pal.text_primary));
                    ui.label(
                        egui::RichText::new(format!("💡 Suggestion: {hint}"))
                            .size(12.0)
                            .color(pal.text_secondary),
                    );
                });
            });

            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                if !matches!(retry_action, PendingAction::None)
                    && ui
                        .button(egui::RichText::new("🔄 Retry").strong())
                        .on_hover_text("Try this operation again")
                        .clicked()
                {
                    *action_out = retry_action;
                }
                if needs_auth
                    && ui
                        .button(
                            egui::RichText::new("🔐 Sign In Again")
                                .strong()
                                .color(pal.accent),
                        )
                        .on_hover_text("Re-authenticate with your Google account")
                        .clicked()
                {
                    *action_out = PendingAction::SpawnDefaultLogin;
                }
                if is_cookie_err
                    && ui
                        .button(
                            egui::RichText::new("🍪 Configure Cookies")
                                .strong()
                                .color(pal.accent),
                        )
                        .on_hover_text("Open Settings → Accounts & Cookies")
                        .clicked()
                {
                    *action_out = PendingAction::GoToSettingsTab { tab: 4 };
                }
                if ui
                    .button("⚙ Open Settings")
                    .on_hover_text("Check configuration, credentials, or quota")
                    .clicked()
                {
                    *action_out = PendingAction::GoToSettings;
                }
                if ui
                    .button("📄 View Log")
                    .on_hover_text("Open diagnostic log file")
                    .clicked()
                {
                    *action_out = PendingAction::OpenLogFile;
                }
            });

            ui.add_space(4.0);
            ui.collapsing(
                egui::RichText::new("Technical Details")
                    .size(11.0)
                    .color(pal.text_muted),
                |ui| {
                    ui.label(
                        egui::RichText::new(raw_error)
                            .monospace()
                            .size(11.0)
                            .color(pal.text_secondary),
                    );
                },
            );
        });
}

/// Render a single video card inside a playlist with an optional "Remove from Playlist" action.
#[allow(clippy::too_many_arguments)]
pub fn draw_video_card_in_playlist(
    state: &std::sync::Arc<std::sync::Mutex<AppState>>,
    http_client: &reqwest::Client,
    audio_tx: &std::sync::mpsc::Sender<PlayerCommand>,
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    video: &Video,
    action: &mut PendingAction,
    can_dismiss: bool,
    playlist_context: Option<(&str, &str)>,
) {
    let _ = audio_tx;
    let card_id = video.playlist_item_id.as_deref().unwrap_or(&video.id);
    ui.push_id(card_id, |ui| {
        let texture =
            get_or_fetch_thumbnail(state, http_client, ctx, &video.id, &video.thumbnail_url);
        let (
            download_status,
            is_audio_active_this,
            is_buffering_this,
            is_video_active_this,
            playback_progress,
            is_watched,
            dearrow_clean_title,
        ) = {
            let s_lock = lock_state(state);
            let is_this_video = s_lock.player_state.matches_video(&video.id, &video.title);
            let is_audio_backend = s_lock.player_state.active_backend
                == ActiveBackend::InternalAudio
                || (s_lock.player_state.active_backend == ActiveBackend::ExternalMpv
                    && s_lock.player_state.mpv_audio_only);
            let is_buffering_this =
                is_this_video && is_audio_backend && s_lock.player_state.buffering;
            let is_audio_active_this =
                is_this_video && !s_lock.player_state.buffering && s_lock.player_state.is_audio_loaded();
            let is_video_active_this = is_this_video && s_lock.player_state.is_video_active();
            (
                s_lock
                    .downloads
                    .get(&video.id)
                    .cloned()
                    .unwrap_or(DownloadStatus::NotStarted),
                is_audio_active_this,
                is_buffering_this,
                is_video_active_this,
                s_lock.playback_positions.get(&video.id).cloned(),
                s_lock.watched_video_ids.contains(&video.id),
                s_lock.dearrow_titles.get(&video.id).cloned(),
            )
        };
        let mut card_clicked = false;
        let mut channel_clicked = false;

        let _response = ui.group(|ui| {
            ui.horizontal(|ui| {
                let reserved_right = if playlist_context.is_some() {
                    440.0
                } else {
                    350.0
                };
                let max_title_width = (ui.available_width() - reserved_right - 125.0).max(140.0);
                let mut open_hit_rect = egui::Rect::NOTHING;
                let left_response = ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        let thumb_rect = if let Some(tex) = &texture {
                            ui.add(
                                egui::Image::from_texture(tex)
                                    .max_width(100.0)
                                    .max_height(100.0),
                            )
                            .rect
                        } else {
                            let (rect, _response) = ui
                                .allocate_exact_size(egui::vec2(100.0, 75.0), egui::Sense::hover());
                            ui.painter().rect_filled(
                                rect,
                                4.0,
                                egui::Color32::from_rgb(50, 53, 60),
                            );
                            ui.painter().text(
                                rect.center(),
                                egui::Align2::CENTER_CENTER,
                                "🎬",
                                egui::FontId::proportional(40.0),
                                egui::Color32::LIGHT_GRAY,
                            );
                            rect
                        };
                        open_hit_rect = thumb_rect;

                        // Overlay LIVE / UPCOMING / SHORT / Duration pill on bottom-right of thumbnail
                        let badge_opt: Option<(String, egui::Color32)> = match video.live_status {
                            Some(youtube_client_lib::LiveBroadcastStatus::Live) => {
                                Some(("🔴 LIVE".to_string(), egui::Color32::from_rgb(215, 35, 35)))
                            }
                            Some(youtube_client_lib::LiveBroadcastStatus::Upcoming) => Some((
                                "⏳ UPCOMING".to_string(),
                                egui::Color32::from_rgb(180, 110, 20),
                            )),
                            _ => {
                                if let Some(dur_str) = video.formatted_duration() {
                                    let bg = if video.is_short() {
                                        egui::Color32::from_rgb(140, 45, 165)
                                    } else {
                                        egui::Color32::from_rgba_unmultiplied(15, 16, 20, 220)
                                    };
                                    let label = if video.is_short() {
                                        format!("⚡ {dur_str}")
                                    } else {
                                        dur_str
                                    };
                                    Some((label, bg))
                                } else if video.is_short() {
                                    Some((
                                        "⚡ SHORT".to_string(),
                                        egui::Color32::from_rgb(140, 45, 165),
                                    ))
                                } else {
                                    None
                                }
                            }
                        };
                        if let Some((badge_text, badge_bg)) = badge_opt {
                            let galley = ui.painter().layout_no_wrap(
                                badge_text,
                                egui::FontId::proportional(10.5),
                                egui::Color32::WHITE,
                            );
                            let pad = egui::vec2(5.0, 2.0);
                            let pill_size = galley.size() + pad * 2.0;
                            let pill_min = egui::pos2(
                                (thumb_rect.right() - pill_size.x - 3.0).max(thumb_rect.left()),
                                (thumb_rect.bottom() - pill_size.y - 3.0).max(thumb_rect.top()),
                            );
                            let pill_rect = egui::Rect::from_min_size(pill_min, pill_size);
                            ui.painter().rect_filled(pill_rect, 3.0, badge_bg);
                            ui.painter()
                                .galley(pill_rect.min + pad, galley, egui::Color32::WHITE);
                        }

                        if let Some(ref prog) = playback_progress {
                            if prog.duration_secs > 0.0 && prog.position_secs > 2.0 {
                                let pct = (prog.position_secs / prog.duration_secs).clamp(0.0, 1.0);
                                ui.add(
                                    egui::ProgressBar::new(pct)
                                        .desired_width(100.0)
                                        .desired_height(4.0)
                                        .fill(egui::Color32::from_rgb(255, 60, 60)),
                                );
                            }
                        }
                    });

                    ui.add_space(15.0);

                    ui.vertical(|ui| {
                        ui.set_max_width(max_title_width);
                        let shown_title = dearrow_clean_title.as_deref().unwrap_or(&video.title);
                        let title_resp = ui.label(
                            egui::RichText::new(shown_title)
                                .size(15.0)
                                .strong()
                                .color(egui::Color32::WHITE),
                        );
                        open_hit_rect = open_hit_rect.union(title_resp.rect);
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            if !video.channel_title.is_empty() {
                                if video.channel_id.is_some() {
                                    let ch_resp = ui
                                        .add(
                                            egui::Button::new(
                                                egui::RichText::new(format!(
                                                    "👤 {}",
                                                    video.channel_title
                                                ))
                                                .size(12.0)
                                                .color(egui::Color32::from_rgb(155, 195, 245)),
                                            )
                                            .frame(false),
                                        )
                                        .on_hover_text(format!(
                                            "Open channel '{}'",
                                            video.channel_title
                                        ));
                                    if ch_resp.hovered() {
                                        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                                    }
                                    if ch_resp.clicked() {
                                        channel_clicked = true;
                                    }
                                } else {
                                    ui.label(
                                        egui::RichText::new(format!("👤 {}", video.channel_title))
                                            .size(12.0)
                                            .color(egui::Color32::from_rgb(175, 190, 215)),
                                    );
                                }
                                ui.add_space(10.0);
                            }
                            if let Some(views) = video.view_count {
                                ui.label(
                                    egui::RichText::new(format!(
                                        "👁 {} views",
                                        youtube_client_lib::utils::format_metric_compact(views)
                                    ))
                                    .size(11.5)
                                    .color(egui::Color32::from_rgb(155, 160, 172)),
                                );
                                ui.add_space(10.0);
                            }
                            let date = if video.published_at.len() >= 10 {
                                &video.published_at[..10]
                            } else {
                                &video.published_at
                            };
                            if !date.is_empty() {
                                ui.label(
                                    egui::RichText::new(format!("📅 {date}"))
                                        .size(11.0)
                                        .color(egui::Color32::from_rgb(140, 140, 150)),
                                );
                            }
                        });
                        if let Some(ref prog) = playback_progress {
                            if prog.position_secs > 5.0 {
                                let m = (prog.position_secs as u32) / 60;
                                let s = (prog.position_secs as u32) % 60;
                                ui.add_space(2.0);
                                ui.label(
                                    egui::RichText::new(format!("⏱ Watched to {m:02}:{s:02}"))
                                        .size(11.0)
                                        .color(egui::Color32::from_rgb(255, 120, 120)),
                                );
                            }
                        }
                    });
                });

                let interact_rect = if open_hit_rect.is_positive() {
                    open_hit_rect
                } else {
                    left_response.response.rect
                };
                let left_interact = ui
                    .interact(
                        interact_rect,
                        left_response.response.id.with("click"),
                        egui::Sense::click(),
                    )
                    .on_hover_text(format!(
                        "Click to view details, description & comments (Video ID: {})",
                        video.id
                    ));
                if left_interact.clicked() {
                    card_clicked = true;
                }
                if left_interact.hovered() {
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                }

                // Universal Right-Click Context Menu scoped to thumbnail/title (never overlaps right-side buttons!)
                left_interact.context_menu(|ui| {
                    ui.label(
                        egui::RichText::new(youtube_client_lib::utils::truncate(&video.title, 46))
                            .strong()
                            .small(),
                    );
                    ui.separator();
                    if ui.button("▶ Stream Video (MPV)").clicked() {
                        *action = PendingAction::StreamVideo {
                            video_id: video.id.clone(),
                            start_secs: playback_progress.as_ref().map(|p| p.position_secs),
                        };
                        ui.close_menu();
                    }
                    if ui.button("🪟 Open in Floating PiP").clicked() {
                        *action = PendingAction::StreamVideoPip {
                            video_id: video.id.clone(),
                            start_secs: playback_progress.as_ref().map(|p| p.position_secs),
                        };
                        ui.close_menu();
                    }
                    if ui.button("🎧 Listen Instant Audio").clicked() {
                        *action = PendingAction::StreamAudioDirect {
                            video_id: video.id.clone(),
                            title: video.title.clone(),
                            start_secs: playback_progress.as_ref().map(|p| p.position_secs),
                        };
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button("⏭ Play Next in Queue").clicked() {
                        *action = PendingAction::EnqueueVideo {
                            item: youtube_client_lib::QueueItem::from_video(video, false),
                            play_next: true,
                        };
                        ui.close_menu();
                    }
                    if ui.button("➕ Add to Up Next Queue").clicked() {
                        *action = PendingAction::EnqueueVideo {
                            item: youtube_client_lib::QueueItem::from_video(video, false),
                            play_next: false,
                        };
                        ui.close_menu();
                    }
                    if ui.button("🕒 Save / Remove Watch Later").clicked() {
                        *action = PendingAction::ToggleWatchLater {
                            video: video.clone(),
                        };
                        ui.close_menu();
                    }
                    if ui
                        .button(if is_watched {
                            "○ Mark as Unwatched"
                        } else {
                            "✔ Mark as Watched"
                        })
                        .clicked()
                    {
                        *action = PendingAction::ToggleWatched {
                            video_id: video.id.clone(),
                        };
                        ui.close_menu();
                    }
                    if let Some(ref cid) = video.channel_id {
                        if ui
                            .button(format!("👤 Open Channel ({})", video.channel_title))
                            .clicked()
                        {
                            *action = PendingAction::LoadChannel {
                                id: cid.clone(),
                                title: video.channel_title.clone(),
                                description: String::new(),
                            };
                            ui.close_menu();
                        }
                    }
                    ui.separator();
                    if ui.button("📋 Copy YouTube Link").clicked() {
                        ui.output_mut(|o| {
                            o.copied_text = format!("https://www.youtube.com/watch?v={}", video.id);
                        });
                        ui.close_menu();
                    }
                    if !video.channel_title.trim().is_empty()
                        && ui
                            .button(
                                egui::RichText::new(format!("🚫 Block '{}'", video.channel_title))
                                    .color(egui::Color32::from_rgb(255, 120, 120)),
                            )
                            .clicked()
                    {
                        *action = PendingAction::BlockChannel {
                            channel_title: video.channel_title.clone(),
                        };
                        ui.close_menu();
                    }
                });

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some((pl_id, pl_title)) = playlist_context {
                        if let Some(ref item_id) = video.playlist_item_id {
                            let remove_resp = ui
                                .button(
                                    egui::RichText::new("🗑 Remove")
                                        .color(egui::Color32::from_rgb(255, 130, 130)),
                                )
                                .on_hover_text(format!("Remove this video from '{pl_title}'"));
                            #[cfg(test)]
                            ui.ctx().data_mut(|d| {
                                d.insert_temp(
                                    egui::Id::new(("vid_remove_rect", item_id.as_str())),
                                    remove_resp.rect,
                                );
                                d.insert_temp(
                                    egui::Id::new(("vid_left_rect", item_id.as_str())),
                                    left_response.response.rect,
                                );
                            });
                            if remove_resp.clicked() {
                                *action = PendingAction::RemoveFromPlaylist {
                                    playlist_id: pl_id.to_string(),
                                    playlist_title: pl_title.to_string(),
                                    playlist_item_id: item_id.clone(),
                                    video_id: video.id.clone(),
                                };
                            }
                        }
                    }

                    if can_dismiss
                        && ui
                            .button("✖ Dismiss")
                            .on_hover_text("Hide from New Videos feed (can be undone)")
                            .clicked()
                    {
                        *action = PendingAction::DismissNewVideo {
                            video_id: video.id.clone(),
                        };
                    }
                    if can_dismiss
                        && !video.channel_title.trim().is_empty()
                        && ui
                            .small_button("🚫")
                            .on_hover_text(format!(
                                "Block '{}' from appearing in feeds",
                                video.channel_title
                            ))
                            .clicked()
                    {
                        *action = PendingAction::BlockChannel {
                            channel_title: video.channel_title.clone(),
                        };
                    }
                    if ui
                        .small_button(if is_watched { "✔" } else { "○" })
                        .on_hover_text(if is_watched {
                            "Watched — click to mark as unwatched"
                        } else {
                            "Mark as watched"
                        })
                        .clicked()
                    {
                        *action = PendingAction::ToggleWatched {
                            video_id: video.id.clone(),
                        };
                    }
                    if ui
                        .small_button("🕒")
                        .on_hover_text("Save to Watch Later")
                        .clicked()
                    {
                        *action = PendingAction::ToggleWatchLater {
                            video: video.clone(),
                        };
                    }
                    if ui
                        .button("➕ Queue")
                        .on_hover_text("Add video to Up Next playback queue")
                        .clicked()
                    {
                        *action = PendingAction::EnqueueVideo {
                            item: youtube_client_lib::QueueItem::from_video(video, false),
                            play_next: false,
                        };
                    }
                    match &download_status {
                        DownloadStatus::NotStarted => {
                            if ui
                                .button("📥 Download")
                                .on_hover_text("Download MP4 video to your local Library")
                                .clicked()
                            {
                                *action = PendingAction::SpawnDownload {
                                    video: video.clone(),
                                    is_audio: false,
                                    resolution: None,
                                    audio_bitrate: None,
                                };
                            }
                            if is_buffering_this {
                                if ui
                                    .button(
                                        egui::RichText::new("⏹ Cancel Audio")
                                            .color(egui::Color32::from_rgb(255, 160, 100)),
                                    )
                                    .on_hover_text("Cancel audio stream buffering")
                                    .clicked()
                                {
                                    *action = PendingAction::MpvQuit;
                                }
                                ui.spinner();
                            } else if is_audio_active_this {
                                if ui
                                    .button(
                                        egui::RichText::new("⏹ Stop Audio")
                                            .color(egui::Color32::from_rgb(255, 100, 100))
                                            .strong(),
                                    )
                                    .on_hover_text("Stop in-app audio playback")
                                    .clicked()
                                {
                                    *action = PendingAction::MpvQuit;
                                }
                            } else if ui
                                .button("🎧 Listen")
                                .on_hover_text("Stream audio directly in-app")
                                .clicked()
                            {
                                *action = PendingAction::StreamAudioDirect {
                                    video_id: video.id.clone(),
                                    title: video.title.clone(),
                                    start_secs: playback_progress.as_ref().map(|p| p.position_secs),
                                };
                            }
                            if is_video_active_this
                                && ui
                                    .button(
                                        egui::RichText::new("⏹ Stop Video")
                                            .color(egui::Color32::from_rgb(255, 100, 100))
                                            .strong(),
                                    )
                                    .on_hover_text("Stop video playback and close media player")
                                    .clicked()
                            {
                                *action = PendingAction::MpvQuit;
                            }
                        }
                        DownloadStatus::Downloading { progress } => {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                if let Some(fraction) = parse_progress_percentage(progress) {
                                    ui.add(
                                        egui::ProgressBar::new(fraction)
                                            .text(progress)
                                            .desired_width(150.0),
                                    );
                                } else {
                                    ui.label(progress);
                                }
                                if ui
                                    .small_button("✖")
                                    .on_hover_text("Cancel this download")
                                    .clicked()
                                {
                                    *action = PendingAction::CancelDownload {
                                        video_id: video.id.clone(),
                                    };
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

                            if is_mp3 {
                                if is_audio_active_this {
                                    if ui
                                        .button(
                                            egui::RichText::new("⏹ Stop Audio")
                                                .color(egui::Color32::from_rgb(255, 100, 100))
                                                .strong(),
                                        )
                                        .on_hover_text("Stop in-app audio playback")
                                        .clicked()
                                    {
                                        *action = PendingAction::MpvQuit;
                                    }
                                } else {
                                    let resume_sec =
                                        playback_progress.as_ref().map(|p| p.position_secs);
                                    if let Some(sec) = resume_sec.filter(|&s| s > 5.0) {
                                        let m = (sec as u32) / 60;
                                        let s = (sec as u32) % 60;
                                        if ui.button(format!("▶ Resume ({m:02}:{s:02})")).clicked()
                                        {
                                            if let Some(path) = path_opt {
                                                *action = PendingAction::PlayLocal {
                                                    path: path.clone(),
                                                    title: video.title.clone(),
                                                    video_id: Some(video.id.clone()),
                                                    start_secs: Some(sec),
                                                };
                                            }
                                        }
                                        if ui.button("↺ Start").clicked() {
                                            if let Some(path) = path_opt {
                                                *action = PendingAction::PlayLocal {
                                                    path: path.clone(),
                                                    title: video.title.clone(),
                                                    video_id: Some(video.id.clone()),
                                                    start_secs: None,
                                                };
                                            }
                                        }
                                    } else if ui.button("▶ Play Local").clicked() {
                                        if let Some(path) = path_opt {
                                            *action = PendingAction::PlayLocal {
                                                path: path.clone(),
                                                title: video.title.clone(),
                                                video_id: Some(video.id.clone()),
                                                start_secs: None,
                                            };
                                        }
                                    }
                                }
                                if is_video_active_this
                                    && ui
                                        .button(
                                            egui::RichText::new("⏹ Stop Video")
                                                .color(egui::Color32::from_rgb(255, 100, 100))
                                                .strong(),
                                        )
                                        .on_hover_text("Stop video playback and close media player")
                                        .clicked()
                                {
                                    *action = PendingAction::MpvQuit;
                                }
                            } else if is_video_active_this {
                                if ui
                                    .button(
                                        egui::RichText::new("⏹ Stop Video")
                                            .color(egui::Color32::from_rgb(255, 100, 100))
                                            .strong(),
                                    )
                                    .on_hover_text("Stop video playback and close media player")
                                    .clicked()
                                {
                                    *action = PendingAction::MpvQuit;
                                }
                            } else {
                                let resume_sec =
                                    playback_progress.as_ref().map(|p| p.position_secs);
                                if let Some(sec) = resume_sec.filter(|&s| s > 5.0) {
                                    let m = (sec as u32) / 60;
                                    let s = (sec as u32) % 60;
                                    if ui
                                        .button(format!("▶ Resume Video ({m:02}:{s:02})"))
                                        .clicked()
                                    {
                                        if let Some(path) = path_opt {
                                            *action = PendingAction::PlayLocal {
                                                path: path.clone(),
                                                title: video.title.clone(),
                                                video_id: Some(video.id.clone()),
                                                start_secs: Some(sec),
                                            };
                                        }
                                    }
                                    if ui.button("↺ Start").clicked() {
                                        if let Some(path) = path_opt {
                                            *action = PendingAction::PlayLocal {
                                                path: path.clone(),
                                                title: video.title.clone(),
                                                video_id: Some(video.id.clone()),
                                                start_secs: None,
                                            };
                                        }
                                    }
                                } else if ui.button("▶ Play Local Video").clicked() {
                                    if let Some(path) = path_opt {
                                        *action = PendingAction::PlayLocal {
                                            path: path.clone(),
                                            title: video.title.clone(),
                                            video_id: Some(video.id.clone()),
                                            start_secs: None,
                                        };
                                    }
                                }
                            }
                        }
                        DownloadStatus::Failed(err) => {
                            let is_missing_ytdlp = err.contains("yt-dlp");
                            if ui
                                .button("🔄 Retry")
                                .on_hover_text("Retry downloading this video")
                                .clicked()
                            {
                                *action = PendingAction::SpawnDownload {
                                    video: video.clone(),
                                    is_audio: false,
                                    resolution: None,
                                    audio_bitrate: None,
                                };
                            }
                            let fail_text = if is_missing_ytdlp {
                                "⚠ yt-dlp missing"
                            } else {
                                "⚠ Download failed"
                            };
                            ui.label(
                                egui::RichText::new(fail_text).color(egui::Color32::LIGHT_RED),
                            )
                            .on_hover_text(format!(
                                "{err}\n\nTip: Ensure yt-dlp and ffmpeg are installed and up to date."
                            ));
                        }
                    }
                });
            });
        });

        if channel_clicked && matches!(action, PendingAction::None) {
            if let Some(ref cid) = video.channel_id {
                *action = PendingAction::LoadChannel {
                    id: cid.clone(),
                    title: video.channel_title.clone(),
                    description: String::new(),
                };
            }
        } else if card_clicked && matches!(action, PendingAction::None) {
            *action = PendingAction::LoadVideoDetails {
                video: video.clone(),
            };
        }
    });
}

/// Render a single video card with optional dismiss button ("Dismiss").
#[allow(clippy::too_many_arguments)]
pub fn draw_video_card_with_dismiss(
    state: &std::sync::Arc<std::sync::Mutex<AppState>>,
    http_client: &reqwest::Client,
    audio_tx: &std::sync::mpsc::Sender<PlayerCommand>,
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    video: &Video,
    action: &mut PendingAction,
    can_dismiss: bool,
) {
    draw_video_card_in_playlist(
        state,
        http_client,
        audio_tx,
        ui,
        ctx,
        video,
        action,
        can_dismiss,
        None,
    );
}

pub fn draw_video_card(
    state: &std::sync::Arc<std::sync::Mutex<AppState>>,
    http_client: &reqwest::Client,
    audio_tx: &std::sync::mpsc::Sender<PlayerCommand>,
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    video: &Video,
    action: &mut PendingAction,
) {
    draw_video_card_with_dismiss(state, http_client, audio_tx, ui, ctx, video, action, false);
}

pub fn get_or_fetch_thumbnail(
    state: &std::sync::Arc<std::sync::Mutex<AppState>>,
    http_client: &reqwest::Client,
    ctx: &egui::Context,
    id: &str,
    url: &str,
) -> Option<egui::TextureHandle> {
    let mut start_fetch = false;
    let texture = {
        let mut s = lock_state(state);
        if !s.thumbnails.contains_key(id) {
            s.insert_thumbnail(
                id.to_string(),
                Thumbnail {
                    texture: None,
                    loading: false,
                },
            );
        }
        let thumbnail_entry = s.thumbnails.get_mut(id).unwrap();

        if thumbnail_entry.texture.is_none() && !thumbnail_entry.loading && !url.is_empty() {
            thumbnail_entry.loading = true;
            start_fetch = true;
        }
        thumbnail_entry.texture.clone()
    };

    if start_fetch {
        fetch_thumbnail(
            ctx.clone(),
            state.clone(),
            http_client.clone(),
            id.to_string(),
            url.to_string(),
        );
    }
    texture
}

/// Parse download progress percentage string (e.g. `"[download]  45.2% of 12.34MiB at 2.50MiB/s"`).
pub fn parse_progress_percentage(progress: &str) -> Option<f32> {
    if let Some(percent_idx) = progress.find('%') {
        let before = &progress[..percent_idx];
        let num_str = before.split_whitespace().last()?;
        if let Ok(val) = num_str.parse::<f32>() {
            return Some((val / 100.0).clamp(0.0, 1.0));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_diagnose_error_categories() {
        let (summary, _, needs_auth) = diagnose_error("Error 403: quotaExceeded");
        assert!(summary.contains("quota"));
        assert!(!needs_auth);

        let (summary, _, needs_auth) =
            diagnose_error("Authorization expired or missing permissions");
        assert!(summary.contains("sign-in"));
        assert!(needs_auth);

        let (summary, _, _) = diagnose_error("yt-dlp executable not found");
        assert!(summary.contains("yt-dlp"));
    }

    #[test]
    fn test_parse_progress_percentage() {
        assert_eq!(
            parse_progress_percentage("[download]  45.0% of 12.34MiB at 2.50MiB/s"),
            Some(0.45)
        );
        assert_eq!(parse_progress_percentage("Starting..."), None);
    }

    #[test]
    fn test_remove_video_from_playlist_button_renders_and_clicks() {
        use std::sync::{Arc, mpsc};

        let state =
            AppState::new_test(std::env::temp_dir().join("yt_gui_playlist_item_remove_test"));
        let http = youtube_client_lib::utils::default_http_client();
        let (audio_tx, _audio_rx) = mpsc::channel();
        let videos = Some(Ok(Arc::new(vec![Video {
            id: "vid_abc12345".into(),
            title: "Max Richter - On The Nature Of Daylight (Full Version)".into(),
            description: String::new(),
            published_at: "2026-01-15T00:00:00Z".into(),
            thumbnail_url: String::new(),
            channel_title: "MaxRichterVEVO".into(),
            playlist_item_id: Some("UExfMTIzNDU2Nzg".into()),
            ..Default::default()
        }])));

        let ctx = egui::Context::default();
        let screen = Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1050.0, 600.0),
        ));

        // Initial layout frame
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: screen,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let _ = render_playlist_videos_view(
                        &state,
                        &http,
                        &audio_tx,
                        ui,
                        ctx,
                        "PL_classical",
                        "Classical",
                        &videos,
                    );
                });
            },
        );

        let remove_rect = ctx
            .data_mut(|d| {
                d.get_temp::<egui::Rect>(egui::Id::new(("vid_remove_rect", "UExfMTIzNDU2Nzg")))
            })
            .expect("Remove button should render when playlist_item_id is Some");
        let left_rect = ctx
            .data_mut(|d| {
                d.get_temp::<egui::Rect>(egui::Id::new(("vid_left_rect", "UExfMTIzNDU2Nzg")))
            })
            .expect("Left card rect should be recorded");
        assert!(
            !left_rect.intersects(remove_rect),
            "Left clickable area ({left_rect:?}) must not overlap Remove button ({remove_rect:?})"
        );

        let pos = remove_rect.center();
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: screen,
                events: vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let _ = render_playlist_videos_view(
                        &state,
                        &http,
                        &audio_tx,
                        ui,
                        ctx,
                        "PL_classical",
                        "Classical",
                        &videos,
                    );
                });
            },
        );

        let mut emitted = None;
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: screen,
                events: vec![egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    emitted = render_playlist_videos_view(
                        &state,
                        &http,
                        &audio_tx,
                        ui,
                        ctx,
                        "PL_classical",
                        "Classical",
                        &videos,
                    );
                });
            },
        );

        assert_eq!(
            emitted,
            Some(PendingAction::RemoveFromPlaylist {
                playlist_id: "PL_classical".into(),
                playlist_title: "Classical".into(),
                playlist_item_id: "UExfMTIzNDU2Nzg".into(),
                video_id: "vid_abc12345".into(),
            })
        );
    }

    #[test]
    fn test_ui_palette_light_vs_dark_contrast_and_settings_validation() {
        let light = crate::theme::palette_for_dark_mode(false);
        let dark = crate::theme::palette_for_dark_mode(true);
        assert_ne!(light.text_primary, egui::Color32::WHITE);
        assert!(light.text_primary.r() < 80);
        assert!(dark.text_primary.r() > 200);

        let mut form = SettingsFormState::default();
        assert!(!form.is_dirty());
        form.proxy_url = "invalid-proxy".to_string();
        assert!(form.is_dirty());
        assert!(form.validate().iter().any(|(k, _)| *k == "proxy_url"));

        form.download_rate_limit = "fast".to_string();
        assert!(
            form.validate()
                .iter()
                .any(|(k, _)| *k == "download_rate_limit")
        );

        form.discard_changes();
        assert!(!form.is_dirty());
        assert!(form.validate().is_empty());
    }

    #[test]
    fn test_expanded_diagnose_error_categories() {
        let (bot_summary, bot_hint, _) =
            diagnose_error("ERROR: Sign in to confirm you're not a bot");
        assert!(bot_summary.to_lowercase().contains("bot"));
        assert!(bot_hint.contains("Accounts & Cookies"));

        let (disk_summary, _, _) = diagnose_error("os error 28: No space left on device");
        assert!(disk_summary.to_lowercase().contains("write"));

        let (tls_summary, _, _) = diagnose_error("mbedtls_ssl_handshake returned -0x7280");
        assert!(tls_summary.to_lowercase().contains("connection"));
    }
}
