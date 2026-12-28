//! Unified Playback Controller Abstraction (Liskov Substitution & Dependency Inversion).
//!
//! Abstracts internal Rodio audio playback and external MPV IPC playback behind a single
//! [`PlaybackController`] contract so the UI dock, keyboard shortcuts, and views no longer
//! branch on `is_external_mpv` or maintain divergent state-synchronization rules.

use std::sync::{Arc, Mutex, mpsc::Sender};
use std::time::Duration;

use eframe::egui;

use crate::types::{ActiveBackend, AppState, PlayerCommand, lock_state};

/// Terminate an external player session reliably: first request graceful MPV IPC `quit`
/// (if an IPC pipe exists), then verify child process exit and force-kill if still alive.
pub fn terminate_external_session(
    pipe_opt: Option<String>,
    child_opt: Option<Arc<Mutex<std::process::Child>>>,
    blocking: bool,
) {
    if pipe_opt.is_none() && child_opt.is_none() {
        return;
    }
    let shutdown = move || {
        if let Some(pipe) = pipe_opt {
            let ipc = youtube_client_lib::MpvIpcClient::new(pipe);
            let _ = ipc.quit();
        }
        if let Some(child_arc) = child_opt {
            let checks = if blocking { 5 } else { 8 };
            for _ in 0..checks {
                let exited = child_arc
                    .lock()
                    .ok()
                    .and_then(|mut c| c.try_wait().ok().flatten())
                    .is_some();
                if exited {
                    return;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            if let Ok(mut c) = child_arc.lock() {
                if c.try_wait().ok().flatten().is_none() {
                    let _ = c.kill();
                    let _ = c.wait();
                }
            }
        }
    };
    if blocking {
        shutdown();
    } else {
        std::thread::spawn(shutdown);
    }
}

/// Wait briefly for a previously stopped MPV child process to finish exiting (force-killing
/// if still alive) so a rapid Stop -> Play cycle never overlaps two MPV instances.
pub fn wait_for_child_exit(child_opt: Option<Arc<Mutex<std::process::Child>>>) {
    let Some(child_arc) = child_opt else {
        return;
    };
    for _ in 0..12 {
        let exited = child_arc
            .lock()
            .ok()
            .and_then(|mut c| c.try_wait().ok().flatten())
            .is_some();
        if exited {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    if let Ok(mut c) = child_arc.lock() {
        if c.try_wait().ok().flatten().is_none() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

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
        if s.player_state.active_backend == ActiveBackend::ExternalMpv {
            s.player_state.mpv_pipe_path.clone()
        } else {
            None
        }
    }

    /// Synchronously stop any running external player or internal audio when the GUI application exits.
    pub fn stop_on_exit(&self) {
        let (pipe_opt, child_opt) = {
            let mut s = lock_state(&self.state);
            s.player_state.playback_generation = s.player_state.playback_generation.wrapping_add(1);
            if let Some(token) = s.audio_cancel_token.take() {
                token.cancel();
            }
            if let Some(vid) = s.player_state.current_video_id.take() {
                let pos = s.player_state.position_secs;
                let dur = s.player_state.duration_secs;
                let title = Some(s.player_state.current_title.clone());
                s.record_playback_progress(vid, pos, dur, title, None, None);
                let _ = youtube_client_lib::utils::save_playback_positions_to_file(
                    &s.playback_positions_path,
                    &s.playback_positions,
                );
            }
            s.player_state.active_backend = ActiveBackend::None;
            s.player_state.is_external_mpv = false;
            s.player_state.mpv_audio_only = false;
            s.pro.mpv_is_docked = false;
            s.pro.stage_host.destroy_child();
            s.player_state.playing = false;
            s.player_state.buffering = false;
            let pipe = s.player_state.mpv_pipe_path.take();
            let child = s.player_state.external_child.take();
            if child.is_some() {
                s.player_state.terminating_child = child.clone();
            }
            (pipe, child)
        };
        let _ = self.audio_tx.send(PlayerCommand::Stop);
        terminate_external_session(pipe_opt, child_opt, true);
    }
}

impl PlaybackController for HybridPlaybackController {
    fn toggle_pause(&self, ctx: &egui::Context) {
        let (backend, pipe_opt, is_playing) = {
            let s = lock_state(&self.state);
            (
                s.player_state.active_backend,
                s.player_state.mpv_pipe_path.clone(),
                s.player_state.playing,
            )
        };
        match backend {
            ActiveBackend::ExternalMpv => {
                if let Some(pipe) = pipe_opt {
                    let state_clone = self.state.clone();
                    let ctx_clone = ctx.clone();
                    tokio::spawn(async move {
                        let ipc = youtube_client_lib::MpvIpcClient::new(pipe);
                        if ipc.toggle_pause().is_ok() {
                            if let Ok(Some(paused)) = ipc.get_pause() {
                                let mut s = lock_state(&state_clone);
                                if s.player_state.active_backend == ActiveBackend::ExternalMpv {
                                    s.player_state.playing = !paused;
                                    ctx_clone.request_repaint();
                                }
                            }
                        }
                    });
                }
            }
            ActiveBackend::InternalAudio => {
                if is_playing {
                    let _ = self.audio_tx.send(PlayerCommand::Pause);
                } else {
                    let _ = self.audio_tx.send(PlayerCommand::Resume);
                }
            }
            ActiveBackend::ExternalPlayer | ActiveBackend::None => {}
        }
    }

    fn stop(&self) {
        let (pipe_opt, child_opt) = {
            let mut s = lock_state(&self.state);
            s.player_state.playback_generation = s.player_state.playback_generation.wrapping_add(1);
            s.player_state.mpv_stream_failures = 0;
            s.player_state.pending_mpv_seek = None;
            if let Some(token) = s.audio_cancel_token.take() {
                token.cancel();
            }
            if let Some(vid) = s.player_state.current_video_id.take() {
                let pos = s.player_state.position_secs;
                let dur = s.player_state.duration_secs;
                let title = Some(s.player_state.current_title.clone());
                s.record_playback_progress(vid, pos, dur, title, None, None);
                s.save_playback_positions();
            }
            s.player_state.active_backend = ActiveBackend::None;
            s.player_state.is_external_mpv = false;
            s.player_state.mpv_audio_only = false;
            s.pro.mpv_is_docked = false;
            s.pro.stage_host.destroy_child();
            s.player_state.playing = false;
            s.player_state.buffering = false;
            s.player_state.current_title.clear();
            s.player_state.position_secs = 0.0;
            s.player_state.duration_secs = 0.0;
            s.player_state.ab_loop = None;
            let pipe = s.player_state.mpv_pipe_path.take();
            let child = s.player_state.external_child.take();
            if child.is_some() {
                s.player_state.terminating_child = child.clone();
            }
            (pipe, child)
        };
        let _ = self.audio_tx.send(PlayerCommand::Stop);
        terminate_external_session(pipe_opt, child_opt, false);
    }

    fn seek_relative(&self, delta_secs: f64) {
        if let Some(pipe) = self.active_mpv_pipe() {
            tokio::spawn(async move {
                let ipc = youtube_client_lib::MpvIpcClient::new(pipe);
                let _ = ipc.seek_relative(delta_secs);
            });
        } else {
            let target_opt = {
                let s = lock_state(&self.state);
                if s.player_state.active_backend == ActiveBackend::InternalAudio {
                    let pos = (s.player_state.position_secs as f64 + delta_secs).max(0.0);
                    Some(if s.player_state.duration_secs > 0.0 {
                        pos.min(s.player_state.duration_secs as f64)
                    } else {
                        pos
                    })
                } else {
                    None
                }
            };
            if let Some(target) = target_opt {
                let _ = self
                    .audio_tx
                    .send(PlayerCommand::Seek(Duration::from_secs_f64(target)));
            }
        }
    }

    fn seek_absolute(&self, pos_secs: f64) {
        let clamped = pos_secs.max(0.0);
        if let Some(pipe) = self.active_mpv_pipe() {
            tokio::spawn(async move {
                let ipc = youtube_client_lib::MpvIpcClient::new(pipe);
                let _ = ipc.seek_absolute(clamped);
            });
        } else if lock_state(&self.state).player_state.active_backend
            == ActiveBackend::InternalAudio
        {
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
            if s.player_state.active_backend == ActiveBackend::ExternalMpv {
                s.player_state.mpv_pipe_path.clone()
            } else {
                None
            }
        };
        let _ = self.audio_tx.send(PlayerCommand::SetVolume(clamped));
        if let Some(pipe) = pipe_opt {
            let vol_pct = (clamped as f64 * 100.0).clamp(0.0, 100.0);
            tokio::spawn(async move {
                let ipc = youtube_client_lib::MpvIpcClient::new(pipe);
                let _ = ipc.set_volume(vol_pct);
            });
        }
    }

    fn set_speed(&self, speed: f32) {
        let clamped = speed.clamp(0.25, 3.0);
        let pipe_opt = {
            let mut s = lock_state(&self.state);
            s.player_state.playback_speed = clamped;
            if s.player_state.active_backend == ActiveBackend::ExternalMpv {
                s.player_state.mpv_pipe_path.clone()
            } else {
                None
            }
        };
        let _ = self.audio_tx.send(PlayerCommand::SetSpeed(clamped));
        if let Some(pipe) = pipe_opt {
            tokio::spawn(async move {
                let ipc = youtube_client_lib::MpvIpcClient::new(pipe);
                let _ = ipc.set_speed(clamped as f64);
            });
        }
    }
}
