//! Offer installation instructions only when the executable could not be found.
//! The user runs the command. Neither copying nor dismissing starts a recording.
use crate::{state::UiMode, video_engine::RecordingError, Insta360App};
use egui::{Context, Id, Modal, Ui};
use std::time::{Duration, Instant};

pub(super) fn install_instructions(ui: &mut Ui) {
    let (hint, command) = if cfg!(target_os = "macos") {
        (
            "In Terminal, run this Homebrew command.",
            "brew install ffmpeg",
        )
    } else if cfg!(target_os = "windows") {
        (
            "In PowerShell, run this command and restart the app.",
            "winget install --id Gyan.FFmpeg --exact",
        )
    } else {
        (
            "On Ubuntu or Debian, run this in a terminal.",
            "sudo apt install ffmpeg",
        )
    };
    ui.vertical(|ui| {
        ui.label(hint);
        ui.code(command);
        ui.horizontal(|ui| {
            let response = ui.button("Copy install command");
            if response.clicked() {
                ui.ctx().copy_text(command.into());
                ui.data_mut(|d| d.insert_temp(response.id, Instant::now()));
                ui.ctx().request_repaint_after(Duration::from_secs(2));
            }
            if ui
                .data(|d| d.get_temp::<Instant>(response.id))
                .is_some_and(|time| time.elapsed() < Duration::from_secs(2))
            {
                ui.small("Copied");
            }
        });
    });
}

impl Insta360App {
    pub(super) fn recording_setup_error(&mut self, ctx: &Context, error: RecordingError) {
        self.video_engine.cancel_recording_microphone();
        if matches!(error, RecordingError::MissingFfmpeg) {
            if self.state.ui_mode == UiMode::Toolbar {
                self.leave_compact_mode(ctx);
            }
            self.state.show_recording_setup = true;
        } else {
            self.state.show_toast(error.message(), true);
        }
    }

    pub(super) fn recording_setup(&mut self, ctx: &Context) {
        let mut retry = false;
        let modal = Modal::new(Id::unique("recording-setup")).show(ctx, |ui| {
            ui.set_width(360.);
            ui.heading("Install FFmpeg to record video");
            ui.label(
                "The recording didn’t start. You can keep using the preview and camera controls.",
            );
            ui.add_space(6.);
            install_instructions(ui);
            ui.add_space(8.);
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button("Cancel").clicked() {
                    ui.close();
                }
                let live = self.state.preview_open && self.video_engine.has_live_physical_frame();
                retry = ui
                    .add_enabled(live, egui::Button::new("Retry recording"))
                    .on_disabled_hover_text("Start a live preview to record video.")
                    .clicked();
            });
        });
        if retry || modal.should_close() {
            self.state.show_recording_setup = false;
        }
        if retry {
            self.toggle_recording(ctx);
        }
    }
}
