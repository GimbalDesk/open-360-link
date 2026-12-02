use egui::{self, Align, Frame, Layout, Margin, Rect, RichText, Sense, Ui, Vec2};
use open_360_link_protocol::{list_connected_cameras, CameraModel, VideoMode};

use crate::right_panel::render_right_settings_panel;
use crate::state::VideoFormatPreset;
use crate::theme::InsTheme;
use crate::transport::DeviceSelection;
use crate::video_engine::CaptureStatus;
use crate::workspace_controls::{icon_button, mode_button, Icon};
use crate::{simulators_visible, Insta360App};
use std::time::Instant;

impl Insta360App {
    fn has_camera_controls(&self) -> bool {
        matches!(self.selected_device, DeviceSelection::Usb(_)) || simulators_visible()
    }

    fn refresh_cameras(&mut self) {
        match list_connected_cameras() {
            Err(error) => {
                self.state
                    .show_toast(format!("Could not find cameras: {error}"), true);
                return;
            }
            Ok(cameras) => self.connected_cameras = cameras,
        }
        self.video_engine.refresh_capture_devices();
        match &self.selected_device {
            DeviceSelection::Usb(current) if self.connected_cameras.contains(current) => {
                self.state.ptz_presets.retry(&self.controller);
                self.auto_select_insta360_video_feed();
            }
            _ => {
                if let Some(first) = self.connected_cameras.first().cloned() {
                    self.switch_camera(DeviceSelection::Usb(first));
                } else {
                    self.switch_camera(DeviceSelection::Simulate(CameraModel::Link2));
                }
            }
        }
    }

    fn camera_header(&mut self, ui: &mut Ui, theme: &InsTheme) {
        ui.horizontal(|ui| {
            let (mark, _) = ui.allocate_exact_size(Vec2::splat(38.), Sense::hover());
            ui.painter().rect_filled(mark, 10., theme.brand_light);
            Icon::Camera.paint(ui.painter(), mark.shrink(7.), theme.brand_text);
            let name = match &self.selected_device {
                DeviceSelection::Usb(d) => d.model.display_name().to_owned(),
                DeviceSelection::Simulate(m) if simulators_visible() => {
                    format!("{} · Demo", m.display_name())
                }
                _ => "Select camera".into(),
            };
            ui.vertical(|ui| {
                ui.label(RichText::new("Camera").small().color(theme.text03));
                egui::ComboBox::from_id_salt("camera.source")
                    .width(145.)
                    .selected_text(RichText::new(name).strong().color(theme.text01))
                    .show_ui(ui, |ui| {
                        for cam in self.connected_cameras.clone() {
                            let name = if self
                                .connected_cameras
                                .iter()
                                .filter(|d| d.name == cam.name)
                                .count()
                                > 1
                            {
                                format!("{} · USB {}", cam.name, cam.device_address)
                            } else {
                                cam.name.clone()
                            };
                            let selection = DeviceSelection::Usb(cam);
                            if ui
                                .selectable_label(self.selected_device == selection, name)
                                .clicked()
                                && self.selected_device != selection
                            {
                                self.switch_camera(selection);
                            }
                        }
                        if simulators_visible() {
                            for model in
                                [CameraModel::Link, CameraModel::Link2, CameraModel::Link2C]
                            {
                                if ui
                                    .button(format!("{} simulator", model.display_name()))
                                    .clicked()
                                {
                                    self.switch_camera(DeviceSelection::Simulate(model));
                                    ui.close_menu();
                                }
                            }
                        }
                        if ui.button("Refresh cameras").clicked() {
                            self.refresh_cameras();
                            ui.close_menu();
                        }
                    });
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if icon_button(ui, Icon::Settings, "Settings").clicked() {
                    self.state.show_preferences = true;
                }
            });
        });
    }

    pub(crate) fn render_workspace(&mut self, ctx: &egui::Context, theme: &InsTheme) {
        let sidebar = (ctx.screen_rect().width() * 0.245).clamp(268., 326.);
        egui::SidePanel::right("camera.controls")
            .exact_width(sidebar)
            .resizable(false)
            .show_separator_line(false)
            .frame(
                Frame::none()
                    .fill(theme.bg02)
                    .inner_margin(Margin::symmetric(16., 18.)),
            )
            .show(ctx, |ui| {
                if self.state.show_preferences {
                    ui.disable();
                }
                self.camera_header(ui, theme);
                ui.add_space(12.);
                ui.separator();
                ui.add_space(8.);
                let has_preview = self.preset_preview_available();
                ui.add_enabled_ui(self.has_camera_controls(), |ui| {
                    render_right_settings_panel(
                        ui,
                        ctx,
                        &mut self.state,
                        &mut self.controller,
                        &self.video_engine,
                        has_preview,
                        theme,
                    );
                });
            });
        egui::CentralPanel::default()
            .frame(
                Frame::none()
                    .fill(theme.bg01)
                    .inner_margin(Margin::symmetric(20., 16.)),
            )
            .show(ctx, |ui| {
                if self.state.show_preferences {
                    ui.disable();
                }
                let status = self.video_engine.capture_status();
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Camera preview")
                            .strong()
                            .size(21.)
                            .color(theme.text01),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if icon_button(ui, Icon::Compact, "Compact controls").clicked() {
                            self.enter_compact_mode(ctx);
                        }
                        let (label, color) = match status {
                            _ if !self.state.preview_open => ("Paused", theme.text03),
                            CaptureStatus::Live { .. } => ("Live", theme.brand_text),
                            CaptureStatus::Starting => ("Connecting", theme.text02),
                            CaptureStatus::Failed(_) => ("Unavailable", theme.text02),
                            CaptureStatus::Idle => ("Offline", theme.text03),
                        };
                        ui.label(RichText::new(label).color(color).size(13.));
                        let (dot, _) = ui.allocate_exact_size(Vec2::splat(7.), Sense::hover());
                        ui.painter().circle_filled(dot.center(), 3., color);
                    });
                });
                let height = (ui.available_height() - 101.).max(60.);
                ui.allocate_ui_with_layout(
                    Vec2::new(ui.available_width(), height),
                    Layout::top_down(Align::Min),
                    |ui| {
                        self.render_preview_area(ui, ctx, theme);
                    },
                );
                ui.add_space(5.);
                self.preview_footer(ui, theme, &status);
            });
    }

    fn toggle_preview(&mut self) {
        self.state.preview_open = !self.state.preview_open;
        if self.state.preview_open {
            self.video_engine.refresh_capture_devices();
            self.auto_select_insta360_video_feed();
        } else {
            self.video_engine.stop_physical_capture();
        }
    }

    pub(crate) fn empty_preview(&mut self, ui: &mut Ui, rect: Rect, theme: &InsTheme) {
        ui.painter().rect_filled(rect, 12., theme.bg03);
        let status = self.video_engine.capture_status();
        let (heading, detail, action) = if !self.state.preview_open {
            (
                "Preview paused",
                "The camera is available to other apps.".to_owned(),
                Some("Resume preview"),
            )
        } else {
            match status {
                CaptureStatus::Starting | CaptureStatus::Live { .. } => (
                    "Opening preview",
                    "Waiting for the first camera frame.".into(),
                    None,
                ),
                CaptureStatus::Failed(message) => {
                    ("Preview unavailable", message, Some("Retry preview"))
                }
                CaptureStatus::Idle if matches!(self.selected_device, DeviceSelection::Usb(_)) => (
                    "Camera feed unavailable",
                    "Check camera access and refresh the connected camera.".into(),
                    Some("Refresh camera"),
                ),
                CaptureStatus::Idle => (
                    "Connect your Insta360 Link",
                    "Connect the camera by USB to see its preview and controls.".into(),
                    Some("Refresh cameras"),
                ),
            }
        };
        let content = Rect::from_center_size(
            rect.center(),
            Vec2::new(
                (rect.width() - 24.).clamp(24., 390.),
                rect.height().min(154.),
            ),
        );
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(content), |ui| {
            ui.vertical_centered(|ui| {
                let (mark, _) = ui.allocate_exact_size(Vec2::splat(36.), Sense::hover());
                Icon::Offline.paint(ui.painter(), mark, theme.text03);
                ui.add_space(6.);
                ui.label(
                    RichText::new(heading)
                        .strong()
                        .size(18.)
                        .color(theme.text01),
                );
                ui.label(RichText::new(detail).color(theme.text02));
                if let Some(action) = action {
                    if ui.button(action).clicked() {
                        if self.state.preview_open {
                            self.refresh_cameras();
                        } else {
                            self.toggle_preview();
                        }
                    }
                }
            });
        });
    }

    fn preview_footer(&mut self, ui: &mut Ui, theme: &InsTheme, status: &CaptureStatus) {
        ui.horizontal(|ui| {
            if let CaptureStatus::Live { width, height, fps } = status {
                let requested = self.state.format_preset.dimensions();
                let mismatch = (*width, *height, *fps)
                    != (
                        requested.0 as usize,
                        requested.1 as usize,
                        self.state.format_preset.fps(),
                    );
                let text = if mismatch {
                    format!("Actual: {width} × {height} · {fps} fps")
                } else {
                    format!("{width} × {height} · {fps} fps")
                };
                ui.label(RichText::new(text).size(12.).color(theme.text02));
                if ui.available_width() > 262.
                    && self.controller.capabilities().support_ptz_drag
                    && self.state.video_mode == VideoMode::Normal
                {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new("Drag to pan · Scroll to zoom")
                                .size(12.)
                                .color(theme.text03),
                        );
                    });
                }
            } else {
                ui.allocate_space(Vec2::new(1., 16.));
            }
        });
        ui.add_space(7.);
        ui.separator();
        let wide = ui.available_width() >= 790.;
        ui.horizontal_centered(|ui| {
            ui.set_height(if wide { 56. } else { 38. });
            ui.spacing_mut().interact_size.y = 34.;
            let connected = self.has_camera_controls();
            let live = matches!(status, CaptureStatus::Live { .. });
            ui.add_enabled_ui(connected && !self.state.is_recording, |ui| {
                if icon_button(
                    ui,
                    if self.state.preview_open {
                        Icon::Pause
                    } else {
                        Icon::Play
                    },
                    if self.state.preview_open {
                        "Pause preview and release camera"
                    } else {
                        "Resume preview"
                    },
                )
                .clicked()
                {
                    self.toggle_preview();
                }
                egui::ComboBox::from_id_salt("preview.format")
                    .width(104.)
                    .selected_text(self.state.format_preset.label())
                    .show_ui(ui, |ui| {
                        for mode in VideoFormatPreset::ALL {
                            ui.selectable_value(&mut self.state.format_preset, mode, mode.label());
                        }
                    })
                    .response
                    .on_hover_text("Preview resolution and frame rate");
            });
            if wide {
                let cap = self.controller.capabilities();
                let tracking = if cap.support_auto_track {
                    VideoMode::AutoTracking
                } else {
                    VideoMode::AutoFraming
                };
                let gap = ((ui.available_width() - 530.) / 2.).clamp(0., 80.);
                ui.add_space(gap);
                ui.add_enabled_ui(connected, |ui| {
                    for (mode, icon, name) in [
                        (tracking, Icon::Framing, "Tracking"),
                        (VideoMode::WhiteBoard, Icon::Board, "Whiteboard"),
                        (VideoMode::OverheadShot, Icon::Overhead, "Overhead"),
                        (VideoMode::DeskView, Icon::Desk, "Desk view"),
                    ] {
                        if mode == VideoMode::OverheadShot
                            && self.controller.model() != CameraModel::Link
                        {
                            continue;
                        }
                        if mode_button(ui, icon, name, self.state.video_mode == mode, theme)
                            .clicked()
                        {
                            self.set_video_mode(mode);
                        }
                    }
                });
            }
            ui.add_enabled_ui(connected, |ui| {
                self.mode_picker(ui, wide);
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_enabled_ui(live || self.state.is_recording, |ui| {
                    if icon_button(
                        ui,
                        if self.state.is_recording {
                            Icon::Stop
                        } else {
                            Icon::Record
                        },
                        if self.state.is_recording {
                            "Stop recording"
                        } else {
                            "Record video"
                        },
                    )
                    .clicked()
                    {
                        self.toggle_recording();
                    }
                });
                ui.add_enabled_ui(live, |ui| {
                    if icon_button(ui, Icon::Shutter, "Save a screenshot").clicked() {
                        match self
                            .video_engine
                            .save_screenshot(&self.state.screenshot_dir, &self.state)
                        {
                            Ok(path) => self
                                .state
                                .show_toast(format!("Saved {}", path.display()), false),
                            Err(e) => self.state.show_toast(e, true),
                        }
                    }
                });
            });
        });
    }

    fn mode_picker(&mut self, ui: &mut Ui, wide: bool) {
        let current = self.state.video_mode;
        let label = if current == VideoMode::Normal {
            "Manual"
        } else {
            current.name()
        };
        egui::ComboBox::from_id_salt("framing.mode")
            .width(if wide { 55. } else { 113. })
            .selected_text(if wide { "Modes" } else { label })
            .show_ui(ui, |ui| {
                for mode in [
                    VideoMode::Normal,
                    VideoMode::AutoTracking,
                    VideoMode::AutoFraming,
                    VideoMode::WhiteBoard,
                    VideoMode::SmartWhiteBoard,
                    VideoMode::OverheadShot,
                    VideoMode::DeskView,
                ] {
                    let caps = self.controller.capabilities();
                    if (mode == VideoMode::AutoTracking && !caps.support_auto_track)
                        || (mode == VideoMode::AutoFraming && !caps.support_auto_framing)
                        || (mode == VideoMode::OverheadShot
                            && self.controller.model() != CameraModel::Link)
                    {
                        continue;
                    }
                    let name = if mode == VideoMode::Normal {
                        "Manual"
                    } else {
                        mode.name()
                    };
                    if ui.selectable_label(mode == current, name).clicked() && current != mode {
                        self.set_video_mode(mode);
                    }
                }
                if self.controller.model() == CameraModel::Link2 {
                    ui.separator();
                    let mut group = self.state.default_track_mode != 0;
                    if ui.checkbox(&mut group, "Track a group").changed() {
                        let value = u8::from(group);
                        if self.controller.set_default_track_mode(value).is_ok() {
                            self.state.default_track_mode = value;
                        }
                    }
                }
                if current == VideoMode::DeskView && ui.button("Adjust desk angle").clicked() {
                    self.state.show_deskview_pitch_pop = true;
                    ui.close_menu();
                }
            })
            .response
            .on_hover_text("Camera framing mode");
    }

    fn toggle_recording(&mut self) {
        if self.state.is_recording {
            let saved = self.video_engine.stop_recording();
            self.state.is_recording = false;
            self.state.recording_started = None;
            match saved {
                Ok(path) => self
                    .state
                    .show_toast(format!("Saved {}", path.display()), false),
                Err(message) => self.state.show_toast(message, true),
            }
        } else {
            match self.video_engine.start_recording(&self.state.recording_dir) {
                Ok(_) => {
                    self.state.is_recording = true;
                    self.state.recording_started = Some(Instant::now());
                }
                Err(message) => self.state.show_toast(message, true),
            }
        }
    }
}
