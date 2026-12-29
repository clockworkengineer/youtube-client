//! Unified Confirmation Modal for destructive or irreversible actions (Heuristics 3 & 5).

use eframe::egui;

use crate::theme::palette;
use crate::types::PendingAction;

/// Pending destructive/confirmation dialog payload.
#[derive(Clone, Debug, PartialEq)]
pub struct ConfirmModalRequest {
    pub title: String,
    pub message: String,
    pub confirm_label: String,
    pub is_danger: bool,
    pub action: PendingAction,
}

/// Render the centered confirmation modal when `pending` is `Some`.
/// Returns `Some(action)` when the user confirms, and clears `pending` on confirm or cancel (`Esc`).
pub fn render_confirm_dialog(
    ctx: &egui::Context,
    pending: &mut Option<ConfirmModalRequest>,
) -> Option<PendingAction> {
    let req = pending.clone()?;
    let mut confirmed_action = None;
    let mut close_dialog = false;

    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        close_dialog = true;
    }

    egui::Window::new(format!("⚠ {}", req.title))
        .id(egui::Id::new("global_confirm_dialog"))
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .default_width(380.0)
        .show(ctx, |ui| {
            let pal = palette(ui);
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(&req.message)
                    .size(13.5)
                    .color(pal.text_primary),
            );
            ui.add_space(14.0);
            ui.separator();
            ui.add_space(8.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let btn_text =
                    egui::RichText::new(&req.confirm_label)
                        .strong()
                        .color(if req.is_danger {
                            pal.danger
                        } else {
                            pal.accent
                        });
                if ui.button(btn_text).clicked() {
                    confirmed_action = Some(req.action.clone());
                    close_dialog = true;
                }
                ui.add_space(6.0);
                if ui
                    .button("Cancel")
                    .on_hover_text("Cancel without making changes (Esc)")
                    .clicked()
                {
                    close_dialog = true;
                }
            });
        });

    if close_dialog {
        *pending = None;
    }
    confirmed_action
}
