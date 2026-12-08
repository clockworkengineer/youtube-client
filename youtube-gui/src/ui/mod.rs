//! Modular GUI shell components extracted from `main.rs` (Single Responsibility Principle).

pub mod command_palette;
pub mod player_dock;
pub mod queue_drawer;

pub use command_palette::render_command_palette;
pub use player_dock::{PlayerDockParams, render_player_dock};
pub use queue_drawer::render_queue_drawer;
