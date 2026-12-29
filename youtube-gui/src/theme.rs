//! Centralized GUI visual theme registry, semantic palette, and egui `Visuals` builder (SRP & OCP).

use eframe::egui;

/// Semantic color tokens derived from the active `egui::Visuals` (dark vs. light mode).
#[allow(dead_code)]
#[derive(Clone, Copy, Debug)]
pub struct UiPalette {
    pub text_primary: egui::Color32,
    pub text_secondary: egui::Color32,
    pub text_muted: egui::Color32,
    pub accent: egui::Color32,
    pub success: egui::Color32,
    pub warning: egui::Color32,
    pub danger: egui::Color32,
    pub danger_soft: egui::Color32,
    pub banner_info_bg: egui::Color32,
    pub banner_info_fg: egui::Color32,
    pub banner_warn_bg: egui::Color32,
    pub banner_warn_fg: egui::Color32,
    pub banner_err_bg: egui::Color32,
    pub banner_err_fg: egui::Color32,
    pub banner_ok_bg: egui::Color32,
    pub banner_ok_fg: egui::Color32,
}

/// Compute the active semantic [`UiPalette`] from `ui.visuals()`.
pub fn palette(ui: &egui::Ui) -> UiPalette {
    palette_for_dark_mode(ui.visuals().dark_mode)
}

/// Compute a semantic [`UiPalette`] for dark or light mode.
pub fn palette_for_dark_mode(dark_mode: bool) -> UiPalette {
    if dark_mode {
        UiPalette {
            text_primary: egui::Color32::from_rgb(242, 244, 248),
            text_secondary: egui::Color32::from_rgb(195, 200, 210),
            text_muted: egui::Color32::from_rgb(142, 148, 162),
            accent: egui::Color32::from_rgb(115, 185, 255),
            success: egui::Color32::from_rgb(105, 225, 135),
            warning: egui::Color32::from_rgb(245, 190, 85),
            danger: egui::Color32::from_rgb(255, 110, 110),
            danger_soft: egui::Color32::from_rgb(255, 165, 165),
            banner_info_bg: egui::Color32::from_rgb(24, 44, 72),
            banner_info_fg: egui::Color32::from_rgb(185, 220, 255),
            banner_warn_bg: egui::Color32::from_rgb(72, 52, 18),
            banner_warn_fg: egui::Color32::from_rgb(255, 225, 155),
            banner_err_bg: egui::Color32::from_rgb(82, 26, 28),
            banner_err_fg: egui::Color32::from_rgb(255, 190, 190),
            banner_ok_bg: egui::Color32::from_rgb(22, 68, 40),
            banner_ok_fg: egui::Color32::from_rgb(185, 255, 205),
        }
    } else {
        UiPalette {
            text_primary: egui::Color32::from_rgb(24, 28, 36),
            text_secondary: egui::Color32::from_rgb(65, 72, 86),
            text_muted: egui::Color32::from_rgb(108, 115, 130),
            accent: egui::Color32::from_rgb(20, 98, 196),
            success: egui::Color32::from_rgb(22, 130, 58),
            warning: egui::Color32::from_rgb(168, 102, 0),
            danger: egui::Color32::from_rgb(192, 34, 34),
            danger_soft: egui::Color32::from_rgb(165, 52, 52),
            banner_info_bg: egui::Color32::from_rgb(224, 238, 255),
            banner_info_fg: egui::Color32::from_rgb(18, 66, 138),
            banner_warn_bg: egui::Color32::from_rgb(255, 243, 214),
            banner_warn_fg: egui::Color32::from_rgb(138, 82, 0),
            banner_err_bg: egui::Color32::from_rgb(254, 226, 226),
            banner_err_fg: egui::Color32::from_rgb(153, 27, 27),
            banner_ok_bg: egui::Color32::from_rgb(220, 247, 229),
            banner_ok_fg: egui::Color32::from_rgb(20, 104, 52),
        }
    }
}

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
