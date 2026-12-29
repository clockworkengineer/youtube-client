#![allow(dead_code)]
//! Reusable UI Design System primitives implementing Nielsen's Heuristics 4, 6 & 8.

use eframe::egui;

use crate::theme::palette;

/// Render a consistent page header with theme-aware primary heading, optional muted subtitle,
/// and inline action controls.
pub fn view_header(
    ui: &mut egui::Ui,
    icon: &str,
    title: &str,
    subtitle: Option<&str>,
    add_actions: impl FnOnce(&mut egui::Ui),
) {
    let pal = palette(ui);
    ui.horizontal_wrapped(|ui| {
        ui.heading(
            egui::RichText::new(format!("{icon} {title}"))
                .size(21.0)
                .strong()
                .color(pal.text_primary),
        );
        if let Some(sub) = subtitle {
            if !sub.is_empty() {
                ui.add_space(4.0);
                ui.label(egui::RichText::new(sub).size(13.0).color(pal.text_muted));
            }
        }
        ui.add_space(12.0);
        add_actions(ui);
    });
}

/// Render an inline validation error message beneath or beside a form field (Heuristic 5 & 9).
pub fn inline_field_error(ui: &mut egui::Ui, message: &str) {
    let pal = palette(ui);
    ui.label(
        egui::RichText::new(format!("⚠ {message}"))
            .small()
            .color(pal.danger),
    );
}
