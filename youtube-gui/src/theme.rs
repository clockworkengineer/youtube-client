//! Centralized GUI visual theme registry and egui `Visuals` builder (SRP & OCP).

use eframe::egui;

/// Metadata for a registered GUI theme preset.
pub struct ThemeSpec {
    pub id: &'static str,
    pub label: &'static str,
}

/// Single source of truth for all supported GUI theme presets.
pub const THEME_PRESETS: &[ThemeSpec] = &[
    ThemeSpec {
        id: "dark",
        label: "Dark (Default)",
    },
    ThemeSpec {
        id: "light",
        label: "Light",
    },
    ThemeSpec {
        id: "oled",
        label: "OLED Pure Black",
    },
    ThemeSpec {
        id: "catppuccin",
        label: "Catppuccin Mocha",
    },
];

/// Apply the named visual theme preset to `ctx`.
pub fn apply_theme(ctx: &egui::Context, theme: &str) {
    let mut visuals = match theme {
        "light" => egui::Visuals::light(),
        "oled" => {
            let mut v = egui::Visuals::dark();
            v.panel_fill = egui::Color32::BLACK;
            v.window_fill = egui::Color32::from_rgb(8, 8, 10);
            v.widgets.noninteractive.bg_fill = egui::Color32::from_rgb(10, 10, 12);
            v.widgets.inactive.bg_fill = egui::Color32::from_rgb(20, 20, 24);
            v.widgets.hovered.bg_fill = egui::Color32::from_rgb(32, 34, 40);
            v
        }
        "catppuccin" => {
            let mut v = egui::Visuals::dark();
            v.panel_fill = egui::Color32::from_rgb(30, 30, 46); // Mocha Base
            v.window_fill = egui::Color32::from_rgb(24, 24, 37); // Mocha Mantle
            v.widgets.noninteractive.bg_fill = egui::Color32::from_rgb(30, 30, 46);
            v.widgets.inactive.bg_fill = egui::Color32::from_rgb(49, 50, 68); // Surface0
            v.widgets.hovered.bg_fill = egui::Color32::from_rgb(69, 71, 90); // Surface1
            v.selection.bg_fill = egui::Color32::from_rgb(137, 180, 250); // Blue
            v
        }
        _ => {
            let mut v = egui::Visuals::dark();
            v.widgets.noninteractive.bg_fill = egui::Color32::from_rgb(26, 27, 30);
            v.widgets.inactive.bg_fill = egui::Color32::from_rgb(33, 37, 43);
            v.widgets.hovered.bg_fill = egui::Color32::from_rgb(41, 46, 54);
            v
        }
    };
    visuals.window_rounding = egui::Rounding::same(8.0);
    ctx.set_visuals(visuals);
}
