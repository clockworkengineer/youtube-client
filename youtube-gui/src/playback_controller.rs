//! Unified Playback Controller Abstraction (Liskov Substitution & Dependency Inversion).
//!
//! Abstracts internal Rodio audio playback and external MPV IPC playback behind a single
//! [`PlaybackController`] contract so the UI dock, keyboard shortcuts, and views no longer
//! branch on `is_external_mpv` or maintain divergent state-synchronization rules.

use std::sync::{Arc, Mutex, mpsc::Sender};
use std::time::Duration;

use eframe::egui;

use crate::types::{AppState, PlayerCommand, lock_state};

/// Uniform transport control contract across Rodio and external MPV backends (LSP).
pub trait PlaybackController: Send + Sync {
    fn toggle_pause(&self, ctx: &egui::Context);
    fn stop(&self);
    fn seek_relative(&self, delta_secs: f64);
    fn seek_absolute(&self, pos_secs: f64);
    fn set_volume(&self, volume: f32);
    fn set_speed(&self, speed: f32);
}

/// Hybrid coordinator that dispatches transport commands to the currently active
/// backend (external MPV IPC or in-process Rodio worker) while keeping `PlayerState` in sync.
#[derive(Clone)]
pub struct HybridPlaybackController {
    state: Arc<Mutex<AppState>>,
    audio_tx: Sender<PlayerCommand>,
}

impl HybridPlaybackController {
    pub fn new(state: Arc<Mutex<AppState>>, audio_tx: Sender<PlayerCommand>) -> Self {
        Self { state, audio_tx }
    }

    fn active_mpv_pipe(&self) -> Option<String> {
        let s = lock_state(&self.state);
        if s.player_state.is_external_mpv {
            s.player_state.mpv_pipe_path.clone()
        } else {
            None
        }
    }
}

impl PlaybackController for HybridPlaybackController {
    fn toggle_pause(&self, ctx: &egui::Context) {
        let (is_mpv, pipe_opt, is_playing) = {
            let s = lock_state(&self.state);
            (
                s.player_state.is_external_mpv,
                s.player_state.mpv_pipe_path.clone(),
                s.player_state.playing,
            )
        };
        if is_mpv {
            if let Some(pipe) = pipe_opt {
                let state_clone = self.state.clone();
                let ctx_clone = ctx.clone();
                tokio::spawn(async move {
                    let ipc = youtube_client_lib::MpvIpcClient::new(pipe);
                    if ipc.toggle_pause().is_ok() {
                        if let Ok(Some(paused)) = ipc.get_pause() {
                            let mut s = lock_state(&state_clone);
                            s.player_state.playing = !paused;
                            ctx_clone.request_repaint();
                        }
                    }
                });
            }
        } else if is_playing {
            let _ = self.audio_tx.send(PlayerCommand::Pause);
        } else {
            let _ = self.audio_tx.send(PlayerCommand::Resume);
        }
    }

    fn stop(&self) {
        let pipe_opt = {
            let mut s = lock_state(&self.state);
            if s.player_state.is_external_mpv {
                s.player_state.is_external_mpv = false;
                s.player_state.playing = false;
                s.player_state.current_title.clear();
                s.player_state.current_video_id = None;
                s.player_state.position_secs = 0.0;
                s.player_state.duration_secs = 0.0;
                s.player_state.mpv_pipe_path.take()
            } else {
                None
            }
        };
        if let Some(pipe) = pipe_opt {
            tokio::spawn(async move {
                let ipc = youtube_client_lib::MpvIpcClient::new(pipe);
                let _ = ipc.quit();
            });
        } else {
            let _ = self.audio_tx.send(PlayerCommand::Stop);
        }
    }

    fn seek_relative(&self, delta_secs: f64) {
        if let Some(pipe) = self.active_mpv_pipe() {
            tokio::spawn(async move {
                let ipc = youtube_client_lib::MpvIpcClient::new(pipe);
                let _ = ipc.seek_relative(delta_secs);
            });
        } else {
            let target = {
                let s = lock_state(&self.state);
                let pos = (s.player_state.position_secs as f64 + delta_secs).max(0.0);
                if s.player_state.duration_secs > 0.0 {
                    pos.min(s.player_state.duration_secs as f64)
                } else {
                    pos
                }
            };
            let _ = self
                .audio_tx
                .send(PlayerCommand::Seek(Duration::from_secs_f64(target)));
        }
    }

    fn seek_absolute(&self, pos_secs: f64) {
        let clamped = pos_secs.max(0.0);
        if let Some(pipe) = self.active_mpv_pipe() {
            tokio::spawn(async move {
                let ipc = youtube_client_lib::MpvIpcClient::new(pipe);
                let _ = ipc.seek_absolute(clamped);
            });
        } else {
            let _ = self
                .audio_tx
                .send(PlayerCommand::Seek(Duration::from_secs_f64(clamped)));
        }
    }

    fn set_volume(&self, volume: f32) {
        let clamped = volume.clamp(0.0, 1.5);
        let pipe_opt = {
            let mut s = lock_state(&self.state);
            s.player_state.volume = clamped;
            if s.player_state.is_external_mpv {
                s.player_state.mpv_pipe_path.clone()
            } else {
                None
            }
        };
        if let Some(pipe) = pipe_opt {
            let vol_pct = (clamped as f64 * 100.0).clamp(0.0, 100.0);
            tokio::spawn(async move {
                let ipc = youtube_client_lib::MpvIpcClient::new(pipe);
                let _ = ipc.set_volume(vol_pct);
            });
        } else {
            let _ = self.audio_tx.send(PlayerCommand::SetVolume(clamped));
        }
    }

    fn set_speed(&self, speed: f32) {
        let clamped = speed.clamp(0.25, 3.0);
        let pipe_opt = {
            let mut s = lock_state(&self.state);
            s.player_state.playback_speed = clamped;
            if s.player_state.is_external_mpv {
                s.player_state.mpv_pipe_path.clone()
            } else {
                None
            }
        };
        if let Some(pipe) = pipe_opt {
            tokio::spawn(async move {
                let ipc = youtube_client_lib::MpvIpcClient::new(pipe);
                let _ = ipc.set_speed(clamped as f64);
            });
        } else {
            let _ = self.audio_tx.send(PlayerCommand::SetSpeed(clamped));
        }
    }
}
