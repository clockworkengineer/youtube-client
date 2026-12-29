//! Dependency Inversion container for external infrastructure ports in `youtube-gui` (DIP).
//!
//! Injects [`ConfigStore`], [`ExternalOpener`], and [`PlayerRegistry`] into `AppState` so
//! GUI handlers and async tasks depend on high-level abstractions rather than global I/O.

use std::sync::Arc;

use youtube_client_lib::{
    ConfigStore, ExternalOpener, FsConfigStore, PlayerRegistry, SystemOpener,
};

/// Infrastructure service container owned by `AppState` (DIP).
#[derive(Clone)]
pub struct GuiServices {
    pub config_store: Arc<dyn ConfigStore>,
    pub opener: Arc<dyn ExternalOpener>,
    #[allow(dead_code)]
    pub players: Arc<PlayerRegistry>,
}

impl GuiServices {
    /// Construct production services backed by filesystem config, OS launcher, and system players.
    pub fn production() -> Self {
        Self {
            config_store: Arc::new(FsConfigStore),
            opener: Arc::new(SystemOpener),
            players: Arc::new(PlayerRegistry::with_defaults()),
        }
    }

    /// Construct isolated, side-effect-free services for deterministic unit tests.
    #[cfg(test)]
    pub fn in_memory() -> Self {
        Self {
            config_store: Arc::new(youtube_client_lib::MemoryConfigStore::default()),
            opener: Arc::new(NoopOpener),
            players: Arc::new(PlayerRegistry::new()),
        }
    }
}

impl Default for GuiServices {
    fn default() -> Self {
        Self::production()
    }
}

#[cfg(test)]
#[derive(Debug, Default)]
pub struct NoopOpener;

#[cfg(test)]
impl ExternalOpener for NoopOpener {
    fn open(&self, _target: &str) -> std::result::Result<(), String> {
        Ok(())
    }
}
