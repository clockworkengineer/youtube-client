//! Docked Theater Viewport Helper for MPV Split-View Playback (SRP).
//!
//! Computes screen-space MPV `--geometry=WxH+X+Y` coordinates matching an in-window
//! 16:9 Theater Stage inside `egui`, and syncs live MPV window placement on Windows
//! when the parent window moves or resizes.

use eframe::egui;

/// Compute an MPV `--geometry=WxH+X+Y` string in physical/screen pixels from an `egui::Rect`
/// inside the main application viewport.
pub fn compute_theater_mpv_geometry(ctx: &egui::Context, stage_rect: egui::Rect) -> Option<String> {
    let inner_screen_pos = ctx.input(|i| i.viewport().inner_rect.map(|r| r.min))?;
    let ppp = ctx.pixels_per_point().max(1.0);
    let x = ((inner_screen_pos.x + stage_rect.min.x) * ppp).round() as i32;
    let y = ((inner_screen_pos.y + stage_rect.min.y) * ppp).round() as i32;
    let w = (stage_rect.width() * ppp).round().max(320.0) as i32;
    let h = (stage_rect.height() * ppp).round().max(180.0) as i32;
    if x < -10_000 || y < -10_000 {
        return None;
    }
    Some(format!("{w}x{h}+{x}+{y}"))
}

/// Render the 16:9 Docked Theater Video Stage canvas and return its `egui::Rect` plus any user action.
pub fn render_docked_theater_stage(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    video_id: &str,
    video_title: &str,
    is_playing_this_video: bool,
    start_secs: Option<f32>,
) -> (egui::Rect, Option<crate::types::PendingAction>) {
    let mut emitted = None;
    let avail_w = ui.available_width().clamp(320.0, 960.0);
    let stage_h = (avail_w * 9.0 / 16.0).clamp(180.0, 520.0);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(avail_w, stage_h), egui::Sense::hover());

    ui.painter()
        .rect_filled(rect, 6.0, egui::Color32::from_rgb(12, 13, 16));
    ui.painter().rect_stroke(
        rect,
        6.0,
        egui::Stroke::new(1.5_f32, egui::Color32::from_rgb(65, 120, 210)),
    );

    let label = if is_playing_this_video {
        format!(
            "🎬 Docked Theater Stage Active — {video_title}\n(MPV viewport pinned to this stage • Click 'Pop-Out PiP' below to float)"
        )
    } else {
        format!("🎬 Docked Theater Stage Ready — {video_title}")
    };
    ui.painter().text(
        egui::pos2(rect.center().x, rect.center().y - 18.0),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional(13.5),
        egui::Color32::from_rgb(190, 200, 220),
    );

    if !is_playing_this_video {
        let btn_rect = egui::Rect::from_center_size(
            egui::pos2(rect.center().x, rect.center().y + 22.0),
            egui::vec2(190.0, 32.0),
        );
        let resp = ui.put(
            btn_rect,
            egui::Button::new(
                egui::RichText::new("▶ Launch in Theater Stage")
                    .strong()
                    .color(egui::Color32::from_rgb(130, 235, 150)),
            ),
        );
        if resp.clicked() {
            emitted = Some(crate::types::PendingAction::StreamVideoDocked {
                video_id: video_id.to_string(),
                start_secs,
                geometry: compute_theater_mpv_geometry(ctx, rect),
            });
        }
    }

    (rect, emitted)
}
