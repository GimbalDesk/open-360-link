use egui::{self, Align, Frame, Layout, Margin, Rect, RichText, Sense, StrokeKind, Ui, Vec2};
use open_360_link_protocol::{CameraModel, DiscoveredCamera, VideoMode};

use crate::right_panel::render_right_settings_panel;
use crate::state::{recording_microphone_supported, UiMode};
use crate::theme::InsTheme;
use crate::transport::DeviceSelection;
use crate::video_engine::{CaptureStatus, HevcAvailability, MicrophoneStatus, RecordingCodec};
use crate::workspace_controls::{icon_button, mode_button, paint_microphone, Icon};
use crate::{simulators_visible, Insta360App};
use std::time::Instant;

fn smooth_microphone_level(ui: &Ui, id: egui::Id, target: Option<f32>) -> f32 {
    let time = ui.input(|input| input.time);
    ui.ctx().data_mut(|data| {
        let Some(target) = target else {
            data.remove::<(f64, f32)>(id);
            return 0.;
        };
        let target = target.clamp(0., 1.);
        let (previous_time, previous) = data.get_temp(id).unwrap_or((time - 1. / 60., 0.));
        let elapsed = (time - previous_time).clamp(0., 0.12) as f32;
        let time_constant = if target > previous { 0.075 } else { 0.26 };
        let level = previous + (target - previous) * (1. - (-elapsed / time_constant).exp());
        data.insert_temp(id, (time, level));
        level
    })
}

fn camera_label(camera: &DiscoveredCamera, connected: &[DiscoveredCamera]) -> String {
    if connected
        .iter()
        .any(|other| other.unique_id != camera.unique_id && other.name == camera.name)
    {
        format!(
            "{} · USB {}.{}",
            camera.name, camera.bus_number, camera.device_address
        )
    } else {
        camera.name.clone()
    }
}

/// Framing choices shared by both window layouts.
pub(super) fn framing_modes(model: CameraModel) -> impl Iterator<Item = VideoMode> {
    let caps = open_360_link_protocol::DeviceCapabilities::for_pid(model.pid());
    [
        (VideoMode::Normal, true),
        (VideoMode::AutoTracking, caps.support_auto_track),
        (VideoMode::AutoFraming, caps.support_auto_framing),
        (VideoMode::WhiteBoard, true),
        (VideoMode::SmartWhiteBoard, model != CameraModel::Link),
        (VideoMode::OverheadShot, model == CameraModel::Link),
        (VideoMode::DeskView, true),
    ]
    .into_iter()
    .filter_map(|(mode, supported)| supported.then_some(mode))
}

impl Insta360App {
    pub(super) fn has_camera_controls(&self) -> bool {
        !self.startup.is_pending()
            && !matches!(
                self.state.ptz_presets.availability,
                crate::presets::PresetAvailability::Disconnected
            )
    }

    pub(super) fn select_camera(&mut self, ctx: &egui::Context, camera: DiscoveredCamera) {
        if !self.state.is_recording
            && self.startup.can_start()
            && !matches!(&self.selected_device, DeviceSelection::Usb(selected) if selected.unique_id == camera.unique_id)
        {
            self.discover_camera(ctx, Some(camera));
        }
    }

    fn camera_header(&mut self, ui: &mut Ui, theme: &InsTheme) {
        ui.horizontal(|ui| {
            let (mark, _) = ui.allocate_exact_size(Vec2::splat(28.), Sense::hover());
            let icon = match &self.selected_device {
                DeviceSelection::Usb(camera) if camera.capabilities.has_physical_gimbal => {
                    Icon::Gimbal
                }
                _ => Icon::Camera,
            };
            icon.paint(ui.painter(), mark.shrink(2.), theme.text02);
            let name = match &self.selected_device {
                DeviceSelection::Usb(camera) => camera_label(camera, &self.connected_cameras),
                DeviceSelection::Simulate(m) if simulators_visible() => {
                    format!("{} · Demo", m.display_name())
                }
                _ => "Select camera".into(),
            };
            egui::ComboBox::from_id_salt("camera.source")
                .width(ui.available_width())
                .truncate()
                .selected_text(RichText::new(&name).strong().color(theme.text01))
                .show_ui(ui, |ui| {
                    for cam in self.connected_cameras.clone() {
                        let name = camera_label(&cam, &self.connected_cameras);
                        let selection = DeviceSelection::Usb(cam.clone());
                        let selected = self.selected_device == selection;
                        if ui
                            .add_enabled(
                                !self.state.is_recording && self.startup.can_start(),
                                egui::Button::selectable(selected, name),
                            )
                            .on_disabled_hover_text(if self.state.is_recording {
                                "Stop recording to switch cameras"
                            } else {
                                "Waiting for camera discovery"
                            })
                            .clicked()
                        {
                            self.select_camera(ui.ctx(), cam);
                        }
                    }
                    if simulators_visible() {
                        for model in [CameraModel::Link, CameraModel::Link2, CameraModel::Link2C] {
                            if ui
                                .add_enabled(
                                    !self.state.is_recording,
                                    egui::Button::new(format!(
                                        "{} simulator",
                                        model.display_name()
                                    )),
                                )
                                .clicked()
                            {
                                self.switch_to_simulator(model);
                                ui.close();
                            }
                        }
                    }
                    if ui.button("Refresh cameras").clicked() {
                        self.begin_discovery(ui.ctx());
                        ui.close();
                    }
                })
                .response
                .on_hover_text(format!("Select camera · {name}"));
        });
    }

    fn app_settings_footer(&mut self, ui: &mut Ui, theme: &InsTheme) {
        egui::Panel::bottom("workspace.preferences")
            .exact_size(38.0)
            .frame(Frame::NONE)
            .show_separator_line(false)
            .show(ui, |ui| {
                ui.painter().hline(
                    ui.max_rect().x_range(),
                    ui.cursor().top(),
                    egui::Stroke::new(1.0_f32, theme.border02),
                );
                ui.add_space(4.0);
                let (rect, response) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 34.0), Sense::click());
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), "App settings")
                });
                if response.hovered() || response.has_focus() {
                    ui.painter().rect_filled(rect, 6.0, theme.bg03);
                }
                if response.has_focus() {
                    ui.painter().rect_stroke(
                        rect,
                        6.0,
                        ui.visuals().selection.stroke,
                        StrokeKind::Middle,
                    );
                }
                let icon = Rect::from_center_size(
                    rect.left_center() + Vec2::new(15.0, 0.0),
                    Vec2::splat(18.0),
                );
                Icon::Settings.paint(ui.painter(), icon, theme.text02);
                ui.painter().text(
                    rect.left_center() + Vec2::new(32.0, 0.0),
                    egui::Align2::LEFT_CENTER,
                    "App settings",
                    egui::FontId::proportional(13.0),
                    theme.text02,
                );
                if response.clicked() {
                    self.state.show_preferences = true;
                }
            });
    }

    pub(crate) fn render_workspace(&mut self, root_ui: &mut Ui, theme: &InsTheme) {
        let sidebar = (root_ui.max_rect().width() * 0.245).clamp(268., 326.);
        egui::Panel::right("camera.controls")
            .exact_size(sidebar)
            .resizable(false)
            .show_separator_line(false)
            .frame(
                Frame::NONE
                    .fill(theme.bg02)
                    .inner_margin(Margin::symmetric(16, 18)),
            )
            .show(root_ui, |ui| {
                if self.state.show_preferences {
                    ui.disable();
                }
                self.app_settings_footer(ui, theme);
                self.camera_header(ui, theme);
                ui.add_space(8.);
                if !self.has_camera_controls()
                    && matches!(self.selected_device, DeviceSelection::Usb(_))
                {
                    ui.label(
                        RichText::new("Camera controls")
                            .strong()
                            .color(theme.text01),
                    );
                    if self.startup.is_pending() && !self.startup.timed_out() {
                        ui.label("Reading camera controls…");
                    } else {
                        ui.label("Camera controls are unavailable.");
                        if ui
                            .add_enabled(
                                self.startup.can_start(),
                                egui::Button::new("Retry controls"),
                            )
                            .clicked()
                        {
                            self.begin_discovery(ui.ctx());
                        }
                    }
                    return;
                }
                let has_preview = self.preset_preview_available();
                ui.add_enabled_ui(self.has_camera_controls(), |ui| {
                    render_right_settings_panel(
                        ui,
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
                Frame::NONE
                    .fill(theme.bg01)
                    .inner_margin(Margin::symmetric(20, 16)),
            )
            .show(root_ui, |ui| {
                if self.state.show_preferences {
                    ui.disable();
                }
                let status = self.video_engine.capture_status();
                let aspect = match status {
                    CaptureStatus::Live { width, height, .. } => {
                        width as f32 / height.max(1) as f32
                    }
                    CaptureStatus::Starting => {
                        let requested = self.state.format_preset;
                        requested.width as f32 / requested.height.max(1) as f32
                    }
                    _ => 16. / 9.,
                };
                let wide = ui.available_width() >= 780.;
                let footer_height = if wide { 66. } else { 46. };
                let headroom = (ui.available_height()
                    - 38.
                    - footer_height
                    - 5.
                    - 4. * ui.spacing().item_spacing.y)
                    .max(60.);
                let height = (ui.available_width() / aspect).min(headroom);
                ui.add_space(((headroom - height) / 2.).max(0.));
                ui.horizontal(|ui| {
                    ui.set_min_height(38.);
                    let (label, color) = match status {
                        _ if self.video_engine.is_saving_recording() => {
                            ("Saving recording…", theme.text02)
                        }
                        _ if !self.state.preview_open
                            && matches!(self.selected_device, DeviceSelection::Usb(_)) =>
                        {
                            ("Preview paused", theme.text02)
                        }
                        CaptureStatus::Live { .. } if self.state.is_recording => {
                            ("Recording", theme.error)
                        }
                        CaptureStatus::Live { .. } if self.state.preparing_recording => {
                            ("Preparing recording…", theme.text02)
                        }
                        CaptureStatus::Live { .. } => ("Live preview", theme.brand_text),
                        CaptureStatus::Starting => ("Connecting", theme.text02),
                        CaptureStatus::Failed(_) => ("Preview unavailable", theme.text02),
                        CaptureStatus::Idle
                            if self.startup.is_pending() && !self.startup.timed_out() =>
                        {
                            ("Connecting", theme.text02)
                        }
                        CaptureStatus::Idle
                            if matches!(self.selected_device, DeviceSelection::Usb(_)) =>
                        {
                            ("Preview unavailable", theme.text02)
                        }
                        CaptureStatus::Idle => ("Offline", theme.text03),
                    };
                    let (dot, _) = ui.allocate_exact_size(Vec2::splat(8.), Sense::hover());
                    ui.painter().circle_filled(dot.center(), 3.5, color);
                    ui.label(RichText::new(label).strong().color(color));
                    if self.state.is_recording {
                        let time = self
                            .state
                            .recording_started
                            .map_or(0, |t| t.elapsed().as_secs());
                        ui.label(format!("{:02}:{:02}", time / 60, time % 60));
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if icon_button(ui, Icon::Compact, "Compact controls").clicked() {
                            self.enter_compact_mode(ui.ctx());
                        }
                        self.render_microphone_status(ui, theme);
                        if matches!(status, CaptureStatus::Live { .. })
                            && self.has_camera_controls()
                            && self.controller.capabilities().support_ptz_drag
                            && self.state.video_mode == VideoMode::Normal
                            && ui.available_width() > 220.
                        {
                            ui.label(
                                RichText::new("Drag to pan · Scroll to zoom")
                                    .size(12.)
                                    .color(theme.text02),
                            );
                        }
                    });
                });
                ui.allocate_ui_with_layout(
                    Vec2::new(ui.available_width(), height),
                    Layout::top_down(Align::Min),
                    |ui| {
                        self.render_preview_area(ui, theme);
                    },
                );
                ui.add_space(5.);
                self.preview_footer(ui, theme, &status, wide);
            });
    }

    pub(super) fn render_microphone_status(&mut self, ui: &mut Ui, theme: &InsTheme) {
        let supported = recording_microphone_supported();
        let enabled = self.state.recording_microphone;
        let recording = self.state.is_recording;
        let clickable = supported && !recording && !self.state.preparing_recording;
        let status = if !supported {
            MicrophoneStatus::Unavailable("Recording audio is available on macOS.".into())
        } else if enabled || recording {
            self.video_engine.microphone_status()
        } else {
            MicrophoneStatus::Off
        };
        let (label, mut help, crossed, level) = match status {
            MicrophoneStatus::Off if enabled && !recording => (
                "Microphone enabled for recording",
                "Microphone enabled for recording.".into(),
                false,
                None,
            ),
            MicrophoneStatus::Off => ("Microphone off", "Microphone off.".into(), true, None),
            MicrophoneStatus::Starting => (
                "Microphone preparing",
                "Preparing the microphone.".into(),
                false,
                None,
            ),
            MicrophoneStatus::Ready(name) => (
                "Microphone ready",
                format!("Microphone ready for recording · {name}"),
                false,
                None,
            ),
            MicrophoneStatus::Active(level) => (
                "Microphone recording",
                "Recording microphone audio.".into(),
                false,
                Some(level),
            ),
            MicrophoneStatus::Unavailable(reason) => ("Microphone unavailable", reason, true, None),
        };

        let (size, icon_size) = match self.state.ui_mode {
            UiMode::MainWindow => (38., 22.),
            UiMode::Toolbar => (25., 19.),
        };
        let sense = if clickable {
            Sense::click()
        } else {
            Sense::hover()
        };
        let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), sense);
        let role = if clickable {
            egui::Role::Button
        } else {
            egui::Role::Image
        };
        response.widget_info(|| egui::WidgetInfo::labeled(role, ui.is_enabled(), label));
        let visuals = if clickable {
            ui.style().interact(&response)
        } else {
            &ui.visuals().widgets.inactive
        };
        let border = if response.has_focus() {
            ui.visuals().selection.stroke
        } else {
            visuals.bg_stroke
        };
        ui.painter()
            .rect(rect, 9., visuals.weak_bg_fill, border, StrokeKind::Middle);
        let level = smooth_microphone_level(ui, response.id.with("level"), level);
        paint_microphone(
            ui.painter(),
            Rect::from_center_size(rect.center(), Vec2::splat(icon_size)),
            if crossed {
                theme.error
            } else {
                theme.brand_text
            },
            level,
            crossed.then_some(visuals.weak_bg_fill),
        );
        if clickable {
            help.push_str(if enabled {
                " Click to turn it off."
            } else {
                " Click to turn it on."
            });
        }
        if response.on_hover_text(help).clicked() {
            if let Err(error) = self.state.set_recording_microphone(!enabled) {
                self.state
                    .show_toast(format!("Could not save microphone setting. {error}"), true);
            }
        }
    }

    pub(crate) fn render_notice(&self, ctx: &egui::Context, theme: &InsTheme) {
        let Some((message, since, error)) = &self.state.toast_message else {
            return;
        };
        let timeout = std::time::Duration::from_secs(4);
        if since.elapsed() >= timeout {
            return;
        }
        ctx.request_repaint_after(timeout.saturating_sub(since.elapsed()));
        egui::Area::new(egui::Id::unique("workspace.notice"))
            .anchor(egui::Align2::CENTER_TOP, [0., 8.])
            .interactable(false)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                Frame::NONE
                    .fill(theme.bg02)
                    .stroke(egui::Stroke::new(
                        1.0_f32,
                        if *error { theme.error } else { theme.border02 },
                    ))
                    .corner_radius(8.)
                    .inner_margin(Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.set_max_width(ctx.content_rect().width().min(480.) - 32.);
                        ui.label(RichText::new(message).color(theme.text01));
                    });
            });
    }

    fn toggle_preview(&mut self, ctx: &egui::Context) {
        self.state.preview_open = !self.state.preview_open;
        if self.state.preview_open {
            if !matches!(self.selected_device, DeviceSelection::Usb(_)) {
                if !simulators_visible() {
                    self.begin_discovery(ctx);
                }
                return;
            }
            self.auto_select_insta360_video_feed();
        } else {
            self.state.preparing_recording = false;
            self.video_engine.stop_physical_capture();
        }
    }

    pub(crate) fn empty_preview(&mut self, ui: &mut Ui, rect: Rect, theme: &InsTheme) {
        ui.painter().rect_filled(rect, 12., theme.bg03);
        let status = self.video_engine.capture_status();
        let connected = matches!(self.selected_device, DeviceSelection::Usb(_));
        let show_framing_hint = connected
            && self.has_camera_controls()
            && (!self.state.preview_open
                || matches!(status, CaptureStatus::Failed(_) | CaptureStatus::Idle));
        let (heading, detail, action) = if !self.state.preview_open && connected {
            (
                "Preview paused",
                "Open the Link in your meeting or streaming app.".to_owned(),
                Some("Resume preview"),
            )
        } else if self.startup.is_pending()
            && !matches!(self.selected_device, DeviceSelection::Usb(_))
        {
            if self.startup.timed_out() {
                if self.startup.can_start() {
                    (
                        "Camera unavailable",
                        "Check the USB connection, then retry.".to_owned(),
                        Some("Refresh cameras"),
                    )
                } else {
                    (
                        "Waiting for camera driver",
                        "Reconnect the camera to retry discovery.".to_owned(),
                        None,
                    )
                }
            } else {
                (
                    "Finding your camera",
                    "Checking connected Link cameras and capture devices.".to_owned(),
                    None,
                )
            }
        } else {
            match status {
                CaptureStatus::Starting | CaptureStatus::Live { .. } => (
                    "Opening preview",
                    "Waiting for the first camera frame.".into(),
                    None,
                ),
                CaptureStatus::Failed(message) => {
                    let failure = message.to_lowercase();
                    let detail = if failure.contains("busy") || failure.contains("in use") {
                        "Another app may be using the Link. To restore this preview, pause video there and retry.".into()
                    } else {
                        message
                    };
                    ("Preview unavailable", detail, Some("Retry preview"))
                }
                CaptureStatus::Idle if matches!(self.selected_device, DeviceSelection::Usb(_)) => (
                    "Preview unavailable",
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
                rect.height()
                    .min(if show_framing_hint { 186. } else { 154. }),
            ),
        );
        ui.scope_builder(egui::UiBuilder::new().max_rect(content), |ui| {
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
                if show_framing_hint {
                    ui.label(
                        RichText::new("Framing controls still adjust your shot in other apps.")
                            .color(theme.text02),
                    );
                }
                if let Some(action) = action {
                    if ui.button(action).clicked() {
                        if self.state.preview_open {
                            self.begin_discovery(ui.ctx());
                        } else {
                            self.toggle_preview(ui.ctx());
                        }
                    }
                }
            });
        });
    }

    fn preview_footer(
        &mut self,
        ui: &mut Ui,
        theme: &InsTheme,
        status: &CaptureStatus,
        wide: bool,
    ) {
        let connected = self.has_camera_controls();
        let live = matches!(status, CaptureStatus::Live { .. });
        let (bar, _) = ui.allocate_exact_size(
            Vec2::new(ui.available_width(), if wide { 66. } else { 46. }),
            Sense::hover(),
        );
        let mut left = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("preview.formats")
                .max_rect(Rect::from_min_max(
                    bar.min,
                    egui::pos2(bar.left() + 170., bar.bottom()),
                ))
                .layout(Layout::left_to_right(Align::Center)),
        );
        left.add_enabled_ui(
            (connected || matches!(self.selected_device, DeviceSelection::Usb(_)))
                && !self.state.is_recording,
            |ui| {
                let (icon, label) = if self.state.preview_open {
                    (Icon::Pause, "Pause preview and release camera")
                } else {
                    (Icon::Play, "Resume preview")
                };
                if icon_button(ui, icon, label).clicked() {
                    self.toggle_preview(ui.ctx());
                }
                self.format_picker(ui, status);
            },
        );
        let mut right = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("preview.capture")
                .max_rect(Rect::from_min_max(
                    egui::pos2(bar.right() - 95., bar.top()),
                    bar.max,
                ))
                .layout(Layout::right_to_left(Align::Center)),
        );
        let saving_recording = self.video_engine.is_saving_recording();
        right.add_enabled_ui((live || self.state.is_recording) && !saving_recording, |ui| {
            let (icon, label) = if self.state.is_recording {
                (Icon::Stop, "Stop recording")
            } else if self.state.preparing_recording {
                (Icon::Stop, "Cancel recording setup")
            } else {
                (Icon::Record, "Record video")
            };
            let response = icon_button(ui, icon, label);
            if saving_recording {
                response.on_disabled_hover_text("Wait for the current recording to finish saving.");
            } else if response.clicked() {
                self.toggle_recording(ui.ctx());
            }
        });
        right.add_enabled_ui(live, |ui| {
            if icon_button(ui, Icon::Shutter, "Save a screenshot").clicked() {
                match self
                    .video_engine
                    .save_screenshot(&self.state.screenshot_dir, &self.state)
                {
                    Ok(path) => self
                        .state
                        .show_toast(format!("Saved {}", path.display()), false),
                    Err(message) => self.state.show_toast(message, true),
                }
            }
        });
        let model = self.controller.model();
        let mut buttons = Vec::new();
        let mut menu = Vec::new();
        for mode in framing_modes(model) {
            let button = match mode {
                VideoMode::Normal => Some((Icon::Camera, "Manual")),
                VideoMode::AutoTracking => Some((Icon::Framing, "Tracking")),
                VideoMode::AutoFraming if !self.controller.capabilities().support_auto_track => {
                    Some((Icon::Framing, "Auto frame"))
                }
                VideoMode::WhiteBoard => Some((Icon::Board, "Whiteboard")),
                VideoMode::OverheadShot => Some((Icon::Overhead, "Overhead")),
                VideoMode::DeskView => Some((Icon::Desk, "Desk view")),
                _ => None,
            };
            if let Some((icon, label)) = button.filter(|_| wide) {
                buttons.push((mode, icon, label));
            } else {
                menu.push(mode);
            }
        }
        let show_menu = !menu.is_empty() || model == CameraModel::Link2
            || self.state.video_mode == VideoMode::DeskView;
        let width = if wide {
            buttons.len() as f32 * 76. + if show_menu { 70. } else { 0. }
        } else {
            124.
        };
        let center_x = (bar.center().x - width / 2.).max(bar.left() + 173.);
        let mid = Rect::from_min_size(
            egui::pos2(center_x, bar.top()),
            Vec2::new(width, bar.height()),
        );
        let mut center = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("preview.modes")
                .max_rect(mid)
                .layout(Layout::left_to_right(Align::Center)),
        );
        center.spacing_mut().item_spacing.x = 4.;
        center.add_enabled_ui(connected, |ui| {
            for (mode, icon, name) in buttons {
                let active = self.state.video_mode == mode;
                if mode_button(ui, icon, name, active, theme).clicked()
                    && (!active || mode != VideoMode::Normal)
                {
                    self.set_video_mode(mode);
                }
            }
            if show_menu {
                self.mode_picker(ui, wide, &menu);
            }
        });
    }

    fn mode_picker(&mut self, ui: &mut Ui, wide: bool, modes: &[VideoMode]) {
        let current = self.state.video_mode;
        let label = if current == VideoMode::Normal {
            "Manual"
        } else {
            current.name()
        };
        egui::ComboBox::from_id_salt("framing.mode")
            .width(if wide { 60. } else { 115. })
            .height((ui.ctx().content_rect().height() - 70.).clamp(170., 380.))
            .selected_text(
                if wide && !modes.contains(&current) {
                    "More"
                } else {
                    label
                },
            )
            .show_ui(ui, |ui| {
                for &mode in modes {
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
                    ui.close();
                }
            })
            .response
            .on_hover_text("Camera framing mode");
    }

    pub(super) fn toggle_recording(&mut self, ctx: &egui::Context) {
        if self.state.is_recording {
            match self.video_engine.save_recording(ctx) {
                Ok(()) => {
                    self.state.is_recording = false;
                    self.state.recording_started = None;
                }
                Err(message) => self.state.show_toast(message, true),
            }
        } else if self.video_engine.is_saving_recording() {
            return;
        } else if self.state.preparing_recording {
            self.state.preparing_recording = false;
            self.video_engine.cancel_recording_microphone();
        } else {
            if self.state.recording_microphone {
                self.video_engine.refresh_selected_microphone();
            }
            self.state.preparing_recording = true;
            self.poll_recording_preparation(ctx);
        }
    }

    pub(super) fn poll_recording_preparation(&mut self, ctx: &egui::Context) {
        if !self.state.preparing_recording
            || !self.state.preview_open
            || !self.video_engine.has_live_physical_frame()
        {
            self.state.preparing_recording = false;
            self.video_engine.cancel_recording_microphone();
            return;
        }
        let codec = self.state.recording_codec();
        if codec == RecordingCodec::Hevc {
            match self.video_engine.hevc_availability(ctx) {
                HevcAvailability::Checking => return,
                HevcAvailability::Unavailable(reason) => {
                    self.state.preparing_recording = false;
                    self.video_engine.cancel_recording_microphone();
                    self.state
                        .show_toast(format!("{reason} Choose H.264 in App settings."), true);
                    return;
                }
                HevcAvailability::Available => {}
            }
        }
        if self.state.recording_microphone
            && recording_microphone_supported()
            && !self.video_engine.prepare_recording_microphone(ctx)
        {
            return;
        }
        self.state.preparing_recording = false;
        self.begin_recording(codec);
    }

    pub(super) fn poll_saved_recording(&mut self) {
        let Some(result) = self.video_engine.poll_saved_recording() else {
            return;
        };
        match result {
            Ok(saved) => {
                let message = format!("Saved {}", saved.path.display());
                if let Some(warning) = saved.audio_warning {
                    self.state.show_toast(format!("{message}\n{warning}"), true);
                } else {
                    self.state.show_toast(message, false);
                }
            }
            Err(message) => self.state.show_toast(message, true),
        }
    }

    fn begin_recording(&mut self, codec: RecordingCodec) {
        match self
            .video_engine
            .start_recording(&self.state.recording_dir, codec)
        {
            Ok(_) => {
                self.state.is_recording = true;
                self.state.recording_started = Some(Instant::now());
                if let MicrophoneStatus::Unavailable(reason) = self.video_engine.microphone_status()
                {
                    self.state.show_toast(
                        format!("Recording without microphone audio. {reason}"),
                        true,
                    );
                }
            }
            Err(message) => {
                self.video_engine.cancel_recording_microphone();
                self.state.show_toast(message, true);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::CameraAppState;
    use open_360_link_protocol::{Insta360CameraController, MockCameraTransport};

    #[test]
    fn microphone_icon_keeps_its_size_and_reports_enabled_state() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        crate::theme::configure(&ctx);
        let mut app = Insta360App::disconnected(CameraAppState::default());
        let theme = InsTheme::new(false);
        let mut previous_bounds = None;
        for enabled in [true, false] {
            app.state.recording_microphone = enabled;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(760., 500.),
                )),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| app.render_workspace(ui, &theme));
            output.textures_delta.clear();
            let expected = match (recording_microphone_supported(), enabled) {
                (true, true) => "Microphone enabled for recording",
                (true, false) => "Microphone off",
                (false, _) => "Microphone unavailable",
            };
            let tree = output.platform_output.accesskit_update.unwrap();
            let mic = tree
                .nodes
                .iter()
                .find(|(_, node)| node.label() == Some(expected));
            let bounds = mic.unwrap().1.bounds().unwrap();
            assert_eq!(bounds.x1 - bounds.x0, 38.);
            if let Some(previous) = previous_bounds {
                assert_eq!(previous, bounds);
            }
            previous_bounds = Some(bounds);
            assert!(!output.shapes.iter().any(|entry| {
                matches!(&entry.shape, egui::Shape::Text(text) if text.galley.text() == expected)
            }));
            let crossed = output.shapes.iter().any(|entry| {
                matches!(&entry.shape, egui::Shape::LineSegment { points, stroke }
                    if stroke.color == theme.error
                        && points[1].x - points[0].x > 14.
                        && points[1].y - points[0].y > 14.)
            });
            assert_eq!(crossed, !enabled || !recording_microphone_supported());
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn microphone_level_rises_gradually_inside_the_icon() {
        let ctx = egui::Context::default();
        crate::theme::configure(&ctx);
        let mut app = Insta360App::disconnected(CameraAppState::default());
        app.state.is_recording = true;
        app.video_engine.recording_fixture_microphone(None);
        let theme = InsTheme::new(false);
        let mut height = 0.;
        for time in [1.0, 1.05, 1.10] {
            let input = egui::RawInput {
                time: Some(time),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| app.render_microphone_status(ui, &theme));
            output.textures_delta.clear();
            let (body, fill) = output
                .shapes
                .iter()
                .find_map(|entry| match &entry.shape {
                    egui::Shape::Rect(rect) if rect.fill == theme.brand_text => {
                        Some((rect.rect, rect.rect.intersect(entry.clip_rect)))
                    }
                    _ => None,
                })
                .unwrap();
            assert_eq!(fill.bottom(), body.bottom());
            assert!(fill.height() > height && fill.height() < body.height() / 2.);
            height = fill.height();
        }
    }

    #[test]
    fn original_link_has_no_empty_more_menu_and_keeps_desk_angle_accessible() {
        let ctx = egui::Context::default();
        crate::theme::configure(&ctx);
        let mut app = Insta360App::disconnected(CameraAppState::default());
        let mut footer_has_more = |model, mode| {
            app.controller = Insta360CameraController::new(crate::transport::GuiTransport::Mock(
                MockCameraTransport::new(model),
            ));
            app.state.ptz_presets.availability = crate::presets::PresetAvailability::Ready;
            app.state.video_mode = mode;
            let mut output = ctx.run_ui(egui::RawInput::default(), |root_ui| {
                egui::CentralPanel::default().show(root_ui, |ui| {
                    app.preview_footer(ui, &InsTheme::new(false), &CaptureStatus::Idle, true);
                });
            });
            output.textures_delta.clear();
            output.shapes.iter().any(|entry| {
                matches!(&entry.shape, egui::Shape::Text(text) if text.galley.text() == "More")
            })
        };
        assert!(!framing_modes(CameraModel::Link).any(|mode| mode == VideoMode::SmartWhiteBoard));
        assert!(!footer_has_more(CameraModel::Link, VideoMode::Normal));
        assert!(footer_has_more(CameraModel::Link, VideoMode::DeskView));
        for model in [CameraModel::Link2, CameraModel::Link2C] {
            assert!(framing_modes(model).any(|mode| mode == VideoMode::SmartWhiteBoard));
            assert!(footer_has_more(model, VideoMode::Normal));
        }
    }
}
