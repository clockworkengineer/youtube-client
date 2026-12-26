//! Bottom audio/MPV playback transport dock renderer (SRP + LSP).
//!
//! Delegates all transport operations to [`PlaybackController`] without branching on
//! internal Rodio vs. external MPV playback.

use eframe::egui;

use crate::constants::PLAYBACK_SPEEDS;
use crate::playback_controller::PlaybackController;
use crate::types::{ActiveBackend, PendingAction};

/// Narrow read-only snapshot needed to render the bottom playback dock (ISP).
pub struct PlayerDockParams<'a> {
    pub active_backend: ActiveBackend,
    pub mpv_audio_only: bool,
    pub title: &'a str,
    pub video_id: Option<&'a str>,
    pub playing: bool,
    pub buffering: bool,
    pub pos: f32,
    pub dur: f32,
    pub speed: f32,
    pub queue_len: usize,
    pub has_prev_queue: bool,
    pub repeat_mode: youtube_client_lib::RepeatMode,
    pub show_queue_drawer: bool,
    pub sleep_remaining_secs: Option<u64>,
    pub ab_loop: Option<(f32, f32)>,
    pub sponsor_segments: &'a [youtube_client_lib::SkipSegment],
    pub audio_loudnorm: bool,
    pub audio_silence_trim: bool,
    pub stream_max_height: Option<u32>,
    pub mpv_tracks: &'a [youtube_client_lib::MpvTrack],
}

/// Render the bottom playback transport dock using an injected [`PlaybackController`].
pub fn render_player_dock(
    ctx: &egui::Context,
    params: &PlayerDockParams<'_>,
    volume: &mut f32,
    muted: &mut bool,
    controller: &dyn PlaybackController,
) -> Option<PendingAction> {
    let mut action = None;

    let is_mpv = params.active_backend == ActiveBackend::ExternalMpv;
    let is_ext_non_ipc = params.active_backend == ActiveBackend::ExternalPlayer;
    let can_transport = !params.buffering
        && !params.title.is_empty()
        && matches!(
            params.active_backend,
            ActiveBackend::InternalAudio | ActiveBackend::ExternalMpv
        );

    egui::TopBottomPanel::bottom("audio_player").show(ctx, |ui| {
        ui.horizontal_wrapped(|ui| {
            match params.active_backend {
                ActiveBackend::InternalAudio if params.buffering => {
                    ui.spinner();
                    ui.label(egui::RichText::new("⏳ Buffering Audio:").strong());
                }
                ActiveBackend::InternalAudio => {
                    ui.label(egui::RichText::new("🎵 Audio:").strong());
                }
                ActiveBackend::ExternalMpv if params.mpv_audio_only => {
                    if params.dur <= 0.0 && params.pos <= 0.0 {
                        ui.spinner();
                    }
                    ui.label(
                        egui::RichText::new("🎵 Instant Audio:")
                            .strong()
                            .color(egui::Color32::from_rgb(120, 235, 165)),
                    );
                }
                ActiveBackend::ExternalMpv => {
                    if params.dur <= 0.0 && params.pos <= 0.0 {
                        ui.spinner();
                    }
                    ui.label(
                        egui::RichText::new("🎬 MPV Video:")
                            .strong()
                            .color(egui::Color32::from_rgb(130, 200, 255)),
                    );
                }
                ActiveBackend::ExternalPlayer => {
                    ui.label(
                        egui::RichText::new("🎬 External Video:")
                            .strong()
                            .color(egui::Color32::from_rgb(130, 200, 255)),
                    );
                }
                ActiveBackend::None => {
                    ui.label(egui::RichText::new("📋 Queue Ready:").strong());
                }
            }
            if !params.title.is_empty() {
                ui.label(params.title);
            }

            ui.add_space(10.0);

            if ui
                .add_enabled(params.has_prev_queue, egui::Button::new("⏮"))
                .on_hover_text("Previous item in queue history")
                .clicked()
            {
                action = Some(PendingAction::PlayPrevInQueue);
            }

            if ui
                .add_enabled(can_transport, egui::Button::new("⏪ 10s"))
                .on_hover_text("Rewind 10 seconds")
                .clicked()
            {
                controller.seek_relative(-10.0);
            }

            if params.title.is_empty() && params.queue_len > 0 {
                if ui
                    .button(
                        egui::RichText::new("▶ Play Queue")
                            .strong()
                            .color(egui::Color32::from_rgb(120, 235, 140)),
                    )
                    .on_hover_text("Start playing the next item in the queue")
                    .clicked()
                {
                    action = Some(PendingAction::PlayNextInQueue);
                }
            } else if params.playing && !is_ext_non_ipc {
                if ui
                    .add_enabled(can_transport, egui::Button::new("⏸ Pause"))
                    .on_hover_text("Pause playback (Space)")
                    .clicked()
                {
                    controller.toggle_pause(ctx);
                }
            } else if ui
                .add_enabled(can_transport, egui::Button::new("▶ Resume"))
                .on_hover_text("Resume playback (Space)")
                .clicked()
            {
                controller.toggle_pause(ctx);
            }

            if ui
                .add_enabled(can_transport, egui::Button::new("⏩ 10s"))
                .on_hover_text("Fast-forward 10 seconds")
                .clicked()
            {
                controller.seek_relative(10.0);
            }

            if ui
                .add_enabled(
                    params.queue_len > 0
                        || params.repeat_mode != youtube_client_lib::RepeatMode::Off,
                    egui::Button::new("⏭"),
                )
                .on_hover_text("Play next item in queue")
                .clicked()
            {
                action = Some(PendingAction::PlayNextInQueue);
            }

            if !params.title.is_empty() {
                let (stop_label, stop_hover) = match params.active_backend {
                    ActiveBackend::InternalAudio if params.buffering => {
                        ("⏹ Cancel Audio", "Cancel audio buffering")
                    }
                    ActiveBackend::InternalAudio => ("⏹ Stop Audio", "Stop in-app audio playback"),
                    ActiveBackend::ExternalMpv if params.mpv_audio_only => {
                        ("⏹ Stop Audio", "Stop instant audio stream")
                    }
                    ActiveBackend::ExternalMpv | ActiveBackend::ExternalPlayer => {
                        ("⏹ Stop Video", "Stop video playback and close media player")
                    }
                    ActiveBackend::None => ("⏹ Stop", "Stop playback"),
                };
                if ui
                    .button(
                        egui::RichText::new(stop_label)
                            .color(egui::Color32::from_rgb(255, 110, 110))
                            .strong(),
                    )
                    .on_hover_text(stop_hover)
                    .clicked()
                {
                    controller.stop();
                }
            } else if params.queue_len > 0
                && ui
                    .button("✖ Dismiss Queue")
                    .on_hover_text("Clear queued items and hide dock")
                    .clicked()
            {
                action = Some(PendingAction::ClearQueue);
            }

            ui.add_space(8.0);

            if !is_ext_non_ipc {
                egui::ComboBox::from_id_source("playback_speed_cb")
                    .selected_text(format!("{:.2}x", params.speed))
                    .width(64.0)
                    .show_ui(ui, |ui| {
                        for &spd in PLAYBACK_SPEEDS {
                            if ui
                                .selectable_label(
                                    (params.speed - spd).abs() < 0.01,
                                    format!("{spd:.2}x"),
                                )
                                .clicked()
                            {
                                controller.set_speed(spd);
                            }
                        }
                    });
            }

            if ui
                .button(params.repeat_mode.label())
                .on_hover_text("Cycle queue repeat mode (Off / All / One)")
                .clicked()
            {
                action = Some(PendingAction::CycleRepeatMode);
            }

            if !params.title.is_empty() && !is_ext_non_ipc {
                let ab_label = match params.ab_loop {
                    None => "🔁 A–B".to_string(),
                    Some((a, b)) if b <= a => format!(
                        "🔁 A:{} → Set B",
                        youtube_client_lib::utils::format_time_mmss(a)
                    ),
                    Some((a, b)) => format!(
                        "🔁 {}–{}",
                        youtube_client_lib::utils::format_time_mmss(a),
                        youtube_client_lib::utils::format_time_mmss(b)
                    ),
                };
                if ui
                    .selectable_label(params.ab_loop.is_some(), ab_label)
                    .on_hover_text(
                        "Click to set A, click again to set B, click again to clear loop",
                    )
                    .clicked()
                {
                    action = Some(PendingAction::ToggleAbLoop);
                }
            }

            // Real-time Audio DSP Menu (Loudness Normalization + Smart Silence Trimming)
            let dsp_active = params.audio_loudnorm || params.audio_silence_trim;
            let dsp_label = if dsp_active {
                "🎚 DSP ●"
            } else {
                "🎚 DSP"
            };
            ui.menu_button(dsp_label, |ui| {
                ui.label(
                    egui::RichText::new("Real-Time Audio DSP (MPV)")
                        .strong()
                        .small(),
                );
                let mut ln = params.audio_loudnorm;
                if ui
                    .checkbox(&mut ln, "🔊 Loudness Normalize (dynaudnorm)")
                    .on_hover_text("Automatically level quiet speech & loud music")
                    .clicked()
                {
                    action = Some(PendingAction::ToggleAudioLoudnorm);
                }
                let mut st = params.audio_silence_trim;
                if ui
                    .checkbox(&mut st, "✂ Smart Silence Trim (Smart Speed)")
                    .on_hover_text("Automatically skip dead air & pauses in podcasts/lectures")
                    .clicked()
                {
                    action = Some(PendingAction::ToggleAudioSilenceTrim);
                }
            });

            // MPV Track, Dub Language, Subtitle & Quality Cap Selector
            if is_mpv {
                let cap_label = match params.stream_max_height {
                    Some(h) => format!("⚙ {h}p"),
                    None => "⚙ Tracks".to_string(),
                };
                ui.menu_button(cap_label, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("Stream Quality & Tracks")
                                .strong()
                                .small(),
                        );
                        if ui.small_button("🔄 Detect Tracks").clicked() {
                            action = Some(PendingAction::RefreshMpvTracks);
                        }
                    });
                    ui.separator();
                    ui.label(
                        egui::RichText::new("Max Stream Resolution:")
                            .small()
                            .color(egui::Color32::GRAY),
                    );
                    for (label, h_opt) in [
                        ("Auto (Best Available)", None),
                        ("2160p (4K UHD)", Some(2160)),
                        ("1440p (QHD)", Some(1440)),
                        ("1080p (Full HD)", Some(1080)),
                        ("720p (HD)", Some(720)),
                        ("480p (Data Saver)", Some(480)),
                    ] {
                        if ui
                            .selectable_label(params.stream_max_height == h_opt, label)
                            .clicked()
                        {
                            action = Some(PendingAction::SetStreamMaxHeight { max_height: h_opt });
                            ui.close_menu();
                        }
                    }

                    let audio_tracks: Vec<&youtube_client_lib::MpvTrack> = params
                        .mpv_tracks
                        .iter()
                        .filter(|t| t.track_type == "audio")
                        .collect();
                    if !audio_tracks.is_empty() {
                        ui.separator();
                        ui.label(
                            egui::RichText::new("Audio / Dub Track:")
                                .small()
                                .color(egui::Color32::GRAY),
                        );
                        for tr in audio_tracks {
                            if ui
                                .selectable_label(tr.selected, tr.display_label())
                                .clicked()
                            {
                                action =
                                    Some(PendingAction::SelectMpvAudioTrack { track_id: tr.id });
                                ui.close_menu();
                            }
                        }
                    }

                    let sub_tracks: Vec<&youtube_client_lib::MpvTrack> = params
                        .mpv_tracks
                        .iter()
                        .filter(|t| t.track_type == "sub")
                        .collect();
                    ui.separator();
                    ui.label(
                        egui::RichText::new("Closed Captions / Subtitles:")
                            .small()
                            .color(egui::Color32::GRAY),
                    );
                    let any_sub = sub_tracks.iter().any(|t| t.selected);
                    if ui.selectable_label(!any_sub, "Off").clicked() {
                        action = Some(PendingAction::SelectMpvSubtitleTrack { track_id: None });
                        ui.close_menu();
                    }
                    for tr in sub_tracks {
                        if ui
                            .selectable_label(tr.selected, tr.display_label())
                            .clicked()
                        {
                            action = Some(PendingAction::SelectMpvSubtitleTrack {
                                track_id: Some(tr.id),
                            });
                            ui.close_menu();
                        }
                    }
                });
            }

            if ui
                .selectable_label(
                    params.show_queue_drawer,
                    format!("📋 Queue ({})", params.queue_len),
                )
                .on_hover_text("Toggle Up Next queue panel")
                .clicked()
            {
                action = Some(PendingAction::ToggleQueueDrawer);
            }

            let sleep_label = match params.sleep_remaining_secs {
                Some(rem) => format!("🌙 {}m", rem.div_ceil(60)),
                None => "🌙".to_string(),
            };
            ui.menu_button(sleep_label, |ui| {
                ui.label(egui::RichText::new("Sleep Timer").strong().small());
                if ui.button("Off").clicked() {
                    action = Some(PendingAction::SetSleepTimer { minutes: None });
                    ui.close_menu();
                }
                for mins in [15u64, 30, 45, 60] {
                    if ui.button(format!("{mins} minutes")).clicked() {
                        action = Some(PendingAction::SetSleepTimer {
                            minutes: Some(mins),
                        });
                        ui.close_menu();
                    }
                }
            });

            if !params.title.is_empty() {
                ui.add_space(10.0);

                let time_label = if params.dur > 0.0 {
                    format!(
                        "{} / {}",
                        youtube_client_lib::utils::format_time_mmss(params.pos),
                        youtube_client_lib::utils::format_time_mmss(params.dur)
                    )
                } else {
                    youtube_client_lib::utils::format_time_mmss(params.pos)
                };
                ui.label(egui::RichText::new(time_label).monospace());

                if params.dur > 0.0 {
                    let mut seek_pos = params.pos.clamp(0.0, params.dur);
                    let slider = ui
                        .add(egui::Slider::new(&mut seek_pos, 0.0..=params.dur).show_value(false));
                    // Paint color-coded SponsorBlock segment overlays onto the seekbar track
                    if !params.sponsor_segments.is_empty() {
                        let rect = slider.rect;
                        let y_center = rect.center().y;
                        let band_h = 4.0;
                        let painter = ui.painter();
                        for seg in params.sponsor_segments {
                            let f0 = ((seg.start_secs as f32) / params.dur).clamp(0.0, 1.0);
                            let f1 = ((seg.end_secs as f32) / params.dur).clamp(0.0, 1.0);
                            if f1 > f0 {
                                let x0 = egui::lerp(rect.left()..=rect.right(), f0);
                                let x1 = egui::lerp(rect.left()..=rect.right(), f1);
                                let seg_color = match seg.category {
                                    youtube_client_lib::SegmentCategory::Sponsor => {
                                        egui::Color32::from_rgb(0, 210, 90)
                                    }
                                    youtube_client_lib::SegmentCategory::Selfpromo => {
                                        egui::Color32::from_rgb(240, 200, 30)
                                    }
                                    youtube_client_lib::SegmentCategory::Interaction => {
                                        egui::Color32::from_rgb(200, 80, 230)
                                    }
                                    youtube_client_lib::SegmentCategory::MusicOfftopic => {
                                        egui::Color32::from_rgb(255, 145, 40)
                                    }
                                    _ => egui::Color32::from_rgb(60, 180, 255),
                                };
                                let seg_rect = egui::Rect::from_min_max(
                                    egui::pos2(x0, y_center - band_h * 0.5),
                                    egui::pos2(x1.max(x0 + 2.0), y_center + band_h * 0.5),
                                );
                                painter.rect_filled(seg_rect, 1.5, seg_color);
                            }
                        }
                    }
                    if slider.drag_released() || (slider.changed() && !slider.dragged()) {
                        controller.seek_absolute(seek_pos as f64);
                    }
                }

                if let Some(vid) = params.video_id {
                    let secs = params.pos.floor() as u64;
                    if ui
                        .small_button("🔗")
                        .on_hover_text(format!(
                            "Copy timestamped link: https://youtu.be/{vid}?t={secs}"
                        ))
                        .clicked()
                    {
                        ui.output_mut(|o| {
                            o.copied_text = format!("https://youtu.be/{vid}?t={secs}");
                        });
                    }
                }

                if !is_ext_non_ipc {
                    ui.add_space(10.0);
                    let max_vol = if is_mpv { 1.0 } else { 1.5 };
                    ui.label(if *volume > 1.02 { "🔊+" } else { "🔊" });
                    let mut vol = (*volume).clamp(0.0, max_vol);
                    if ui
                        .add(egui::Slider::new(&mut vol, 0.0..=max_vol).show_value(false))
                        .on_hover_text(format!(
                            "Volume: {:.0}% (up to 150% boost for audio)",
                            vol * 100.0
                        ))
                        .changed()
                    {
                        *volume = vol;
                        *muted = false;
                        controller.set_volume(vol);
                    }
                    let mute_text = if *muted { "🔇 Unmute" } else { "🔈 Mute" };
                    if ui.button(mute_text).clicked() {
                        *muted = !*muted;
                        let target_vol = if *muted { 0.0 } else { *volume };
                        controller.set_volume(target_vol);
                    }
                }
            }
        });
    });

    action
}
