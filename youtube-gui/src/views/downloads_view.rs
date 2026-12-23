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

    let (downloads, downloads_dir) = {
        let s = lock_state(state);
        (s.downloads.clone(), s.downloads_dir.clone())
    };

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
    });

    ui.add_space(8.0);
    ui.separator();
    ui.add_space(8.0);

    if active.is_empty() && failed.is_empty() && finished.is_empty() {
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
                    ui.group(|ui| {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(egui::RichText::new(vid).monospace().strong());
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
                    ui.group(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(vid).monospace().strong());
                            ui.label(
                                egui::RichText::new(youtube_client_lib::utils::truncate(err, 120))
                                    .small()
                                    .color(egui::Color32::from_rgb(255, 160, 160)),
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
