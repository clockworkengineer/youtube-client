//! Dedicated Pro Downloads Manager View (`Alt+8`) (SRP).

use eframe::egui;
use std::sync::{Arc, Mutex};
use youtube_client_lib::utils::DownloadStatus;

use crate::types::{AppState, PendingAction, lock_state};
use crate::views::parse_progress_percentage;

pub fn render_downloads_view(
    state: &Arc<Mutex<AppState>>,
    ui: &mut egui::Ui,
) -> Option<PendingAction> {
    let mut action = None;

    let (downloads, download_metadata, downloads_dir, resumable_jobs, auto_sync_rules) = {
        let s = lock_state(state);
        (
            s.downloads.clone(),
            s.download_metadata.clone(),
            s.downloads_dir.clone(),
            s.pro.persistent_downloads.resumable_entries(),
            s.pro.auto_sync_store.rules.clone(),
        )
    };

    let batch_input_id = ui.make_persistent_id("downloads_batch_urls_input");
    let batch_audio_id = ui.make_persistent_id("downloads_batch_is_audio");
    let mut batch_input = ui
        .data_mut(|d| d.get_temp::<String>(batch_input_id))
        .unwrap_or_default();
    let mut batch_audio = ui
        .data_mut(|d| d.get_temp::<bool>(batch_audio_id))
        .unwrap_or(false);

    let mut active = Vec::new();
    let mut failed = Vec::new();
    let mut finished = Vec::new();
    for (vid, st) in downloads {
        match st {
            DownloadStatus::Downloading { progress } => active.push((vid, progress)),
            DownloadStatus::Failed(err) => failed.push((vid, err)),
            DownloadStatus::Finished(path) => finished.push((vid, path)),
            DownloadStatus::NotStarted => {}
        }
    }
    active.sort_by(|a, b| a.0.cmp(&b.0));
    failed.sort_by(|a, b| a.0.cmp(&b.0));
    finished.sort_by(|a, b| a.0.cmp(&b.0));

    ui.horizontal_wrapped(|ui| {
        ui.heading(
            egui::RichText::new("⬇ Downloads Manager")
                .size(22.0)
                .strong()
                .color(egui::Color32::WHITE),
        );
        ui.add_space(8.0);
        ui.label(
            egui::RichText::new(format!(
                "({} active • {} failed • {} completed)",
                active.len(),
                failed.len(),
                finished.len()
            ))
            .size(13.0)
            .color(egui::Color32::GRAY),
        );
        ui.add_space(16.0);
        if ui
            .button("📂 Open Downloads Folder")
            .on_hover_text(format!("Open {}", downloads_dir.display()))
            .clicked()
        {
            action = Some(PendingAction::OpenFolder {
                path: downloads_dir.clone(),
            });
        }
        if ui
            .button("📁 Go to Offline Library")
            .on_hover_text("Browse all downloaded audio & video files")
            .clicked()
        {
            action = Some(PendingAction::GoToLibrary);
        }
        if !failed.is_empty()
            && ui
                .button(format!("🔄 Retry All Failed ({})", failed.len()))
                .clicked()
        {
            action = Some(PendingAction::RetryAllFailedDownloads);
        }
        if !failed.is_empty() && ui.button("🧹 Clear Failed").clicked() {
            action = Some(PendingAction::ClearFailedDownloads);
        }
        if !finished.is_empty() && ui.button("🧹 Clear Completed").clicked() {
            action = Some(PendingAction::ClearCompletedDownloads);
        }
        if !resumable_jobs.is_empty()
            && ui
                .button(
                    egui::RichText::new(format!("▶ Resume Interrupted ({})", resumable_jobs.len()))
                        .strong()
                        .color(egui::Color32::from_rgb(130, 235, 160)),
                )
                .on_hover_text(
                    "Resume paused or crash-interrupted downloads from download_queue.json",
                )
                .clicked()
        {
            action = Some(PendingAction::ResumeAllPausedDownloads);
        }
    });

    ui.add_space(8.0);
    // Pro Batch URL Paste Downloader
    ui.group(|ui| {
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("📋 Batch URL Paste Downloader")
                    .strong()
                    .size(14.0),
            );
            ui.selectable_value(&mut batch_audio, false, "🎬 MP4 Video");
            ui.selectable_value(&mut batch_audio, true, "🎵 MP3 Audio");
            let detected = youtube_client_lib::extract_batch_video_ids(&batch_input).len();
            let can_go = detected > 0;
            if ui
                .add_enabled(
                    can_go,
                    egui::Button::new(format!(
                        "⬇ Download {detected} URL{}",
                        if detected == 1 { "" } else { "s" }
                    )),
                )
                .clicked()
            {
                action = Some(PendingAction::BatchDownloadUrls {
                    raw_input: batch_input.clone(),
                    is_audio: batch_audio,
                });
                batch_input.clear();
            }
        });
        ui.add_space(4.0);
        ui.add(
            egui::TextEdit::multiline(&mut batch_input)
                .hint_text("Paste one or more YouTube URLs or Video IDs (one per line or space-separated)...")
                .desired_rows(2)
                .desired_width(ui.available_width()),
        );
    });
    ui.data_mut(|d| {
        d.insert_temp(batch_input_id, batch_input);
        d.insert_temp(batch_audio_id, batch_audio);
    });

    ui.add_space(8.0);
    // Smart Subscription Auto-Download Rules ("Smart Mode" / DVR)
    ui.collapsing(
        format!(
            "🤖 Smart Subscription Auto-Download Rules ({} configured)",
            auto_sync_rules.len()
        ),
        |ui| {
            if auto_sync_rules.is_empty() {
                ui.label(
                    egui::RichText::new(
                        "Open any Channel page and click '🤖 Auto-Sync' to automatically download new episodes (skipping Shorts & enforcing retention).",
                    )
                    .small()
                    .color(egui::Color32::GRAY),
                );
            } else {
                if ui.button("▶ Run All Enabled Rules Now").clicked() {
                    action = Some(PendingAction::RunDueAutoSyncRules);
                }
                ui.add_space(4.0);
                for r in &auto_sync_rules {
                    ui.horizontal(|ui| {
                        let status = if r.enabled { "🟢 ON" } else { "⚪ OFF" };
                        if ui.small_button(status).clicked() {
                            action = Some(PendingAction::ToggleAutoSyncRule {
                                rule_id: r.id.clone(),
                            });
                        }
                        ui.label(
                            egui::RichText::new(format!(
                                "{} ({}, every {}m, keep latest {})",
                                r.channel_title,
                                if r.is_audio { "MP3" } else { "MP4" },
                                r.interval_mins,
                                r.keep_latest_n.unwrap_or(10)
                            ))
                            .strong(),
                        );
                        if ui.small_button("🗑").clicked() {
                            action = Some(PendingAction::RemoveAutoSyncRule {
                                rule_id: r.id.clone(),
                            });
                        }
                    });
                }
            }
        },
    );

    if !resumable_jobs.is_empty() {
        ui.add_space(6.0);
        ui.group(|ui| {
            ui.label(
                egui::RichText::new(format!(
                    "⏸ Paused / Resumable Queue ({})",
                    resumable_jobs.len()
                ))
                .strong()
                .color(egui::Color32::from_rgb(255, 210, 120)),
            );
            for job in &resumable_jobs {
                ui.horizontal(|ui| {
                    ui.label(format!(
                        "{} {}",
                        if job.is_audio { "🎵" } else { "🎬" },
                        job.title
                    ));
                    if let Some(ref cf) = job.custom_format {
                        ui.label(
                            egui::RichText::new(format!("[fmt: {cf}]"))
                                .small()
                                .color(egui::Color32::GRAY),
                        );
                    }
                    if ui.small_button("▶ Resume").clicked() {
                        action = Some(PendingAction::ResumePausedDownload {
                            video_id: job.video_id.clone(),
                        });
                    }
                });
            }
        });
    }

    ui.add_space(8.0);
    ui.separator();
    ui.add_space(8.0);

    if active.is_empty() && failed.is_empty() && finished.is_empty() && resumable_jobs.is_empty() {
        ui.vertical_centered(|ui| {
            ui.add_space(60.0);
            ui.label(
                egui::RichText::new("No downloads in this session yet.")
                    .size(15.0)
                    .color(egui::Color32::GRAY),
            );
            ui.label(
                egui::RichText::new(
                    "Click '📥 Download' on any video card or playlist to start downloading.",
                )
                .small()
                .color(egui::Color32::GRAY),
            );
        });
        return action;
    }

    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if !active.is_empty() {
                ui.label(
                    egui::RichText::new(format!("⏳ Active & Queued ({})", active.len()))
                        .strong()
                        .size(15.0)
                        .color(egui::Color32::from_rgb(130, 200, 255)),
                );
                ui.add_space(4.0);
                for (vid, prog) in &active {
                    let display_title = download_metadata
                        .get(vid)
                        .map(|(t, is_a)| format!("{} {t}", if *is_a { "🎵" } else { "🎬" }))
                        .unwrap_or_else(|| vid.clone());
                    ui.group(|ui| {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(egui::RichText::new(&display_title).strong())
                                .on_hover_text(format!("Video ID: {vid}"));
                            if let Some(pct) = parse_progress_percentage(prog) {
                                ui.add(
                                    egui::ProgressBar::new(pct)
                                        .text(prog)
                                        .desired_width(300.0)
                                        .animate(true),
                                );
                            } else {
                                ui.label(prog);
                            }
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui
                                        .button(
                                            egui::RichText::new("✖ Cancel")
                                                .color(egui::Color32::from_rgb(255, 110, 110)),
                                        )
                                        .clicked()
                                    {
                                        action = Some(PendingAction::CancelDownload {
                                            video_id: vid.clone(),
                                        });
                                    }
                                },
                            );
                        });
                    });
                    ui.add_space(4.0);
                }
                ui.add_space(10.0);
            }

            if !failed.is_empty() {
                ui.label(
                    egui::RichText::new(format!("❌ Failed ({})", failed.len()))
                        .strong()
                        .size(15.0)
                        .color(egui::Color32::from_rgb(255, 120, 120)),
                );
                ui.add_space(4.0);
                for (vid, err) in &failed {
                    let display_title = download_metadata
                        .get(vid)
                        .map(|(t, _)| t.clone())
                        .unwrap_or_else(|| vid.clone());
                    ui.group(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(&display_title).strong())
                                .on_hover_text(format!("Video ID: {vid}"));
                            ui.label(
                                egui::RichText::new(youtube_client_lib::utils::truncate(err, 100))
                                    .small()
                                    .color(egui::Color32::from_rgb(255, 160, 160)),
                            )
                            .on_hover_text(err);
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui.small_button("🔄 Retry").clicked() {
                                        action = Some(PendingAction::RetryFailedDownload {
                                            video_id: vid.clone(),
                                        });
                                    }
                                },
                            );
                        });
                    });
                    ui.add_space(4.0);
                }
                ui.add_space(10.0);
            }

            if !finished.is_empty() {
                ui.label(
                    egui::RichText::new(format!("✅ Completed ({})", finished.len()))
                        .strong()
                        .size(15.0)
                        .color(egui::Color32::from_rgb(120, 235, 140)),
                );
                ui.add_space(4.0);
                for (vid, path) in &finished {
                    ui.group(|ui| {
                        ui.horizontal(|ui| {
                            let name = path
                                .file_name()
                                .map(|n| n.to_string_lossy().to_string())
                                .unwrap_or_else(|| vid.clone());
                            ui.label(egui::RichText::new(&name).strong());
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui.small_button("📂 Folder").clicked() {
                                        action =
                                            Some(PendingAction::OpenFolder { path: path.clone() });
                                    }
                                    if ui.small_button("▶ Play").clicked() {
                                        action = Some(PendingAction::PlayLocal {
                                            path: path.clone(),
                                            title: name.clone(),
                                            video_id: Some(vid.clone()),
                                            start_secs: None,
                                        });
                                    }
                                },
                            );
                        });
                    });
                    ui.add_space(3.0);
                }
            }
        });

    action
}
