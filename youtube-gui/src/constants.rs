//! Shared UI metadata registries (Open/Closed Principle & DRY — single source of truth).

/// Playback speed presets offered in the player dock.
pub const PLAYBACK_SPEEDS: &[f32] = &[0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0];

/// A documented keyboard shortcut shared by the `?` modal and the About & Help view.
#[derive(Clone, Copy, Debug)]
pub struct ShortcutEntry {
    pub keys: &'static str,
    pub description: &'static str,
}

/// Single source of truth for all keyboard shortcuts in `youtube-gui`.
pub const SHORTCUTS: &[ShortcutEntry] = &[
    ShortcutEntry {
        keys: "Ctrl + K",
        description: "Open Universal Command Palette",
    },
    ShortcutEntry {
        keys: "Ctrl + F  or  /",
        description: "Focus global search bar",
    },
    ShortcutEntry {
        keys: "Ctrl + B",
        description: "Toggle left navigation sidebar",
    },
    ShortcutEntry {
        keys: "?",
        description: "Toggle this Shortcuts Cheat-Sheet",
    },
    ShortcutEntry {
        keys: "Space  or  K",
        description: "Play / Pause active media",
    },
    ShortcutEntry {
        keys: "J  /  L",
        description: "Seek backward / forward 10 seconds",
    },
    ShortcutEntry {
        keys: "M",
        description: "Mute / Unmute audio",
    },
    ShortcutEntry {
        keys: "[  /  ]",
        description: "Decrease / Increase playback speed",
    },
    ShortcutEntry {
        keys: "F5  or  Ctrl + R",
        description: "Refresh current view",
    },
    ShortcutEntry {
        keys: "Esc  or  Alt + Left",
        description: "Navigate Back",
    },
    ShortcutEntry {
        keys: "Ctrl + S",
        description: "Save Settings (in Settings view)",
    },
    ShortcutEntry {
        keys: "Alt + 1 .. 8",
        description: "Switch tabs (Subs, New, Playlists, Library, History, Settings, About, Downloads)",
    },
];
