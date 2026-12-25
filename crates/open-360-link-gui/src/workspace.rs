use crate::locale::{tr, tr_format};
use egui::{self, Align, Frame, Layout, Margin, Rect, RichText, Sense, StrokeKind, Ui, Vec2};
use open_360_link_protocol::{CameraModel, DiscoveredCamera, VideoMode};

use crate::right_panel::render_right_settings_panel;
#[cfg(not(target_arch = "wasm32"))]
use crate::state::UiMode;
use crate::theme::InsTheme;
use crate::transport::DeviceSelection;
use crate::video_engine::CaptureStatus;
#[cfg(not(target_arch = "wasm32"))]
use crate::video_engine::{RecordingAvailability, MicrophoneStatus, RecordingCodec};
use crate::workspace_controls::{icon_button, mode_button, Icon};
#[cfg(not(target_arch = "wasm32"))]
use crate::workspace_controls::paint_microphone;
use crate::{simulators_visible, Insta360App};
#[cfg(not(target_arch = "wasm32"))]
use crate::clock::Instant;

#[cfg(not(target_arch = "wasm32"))]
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
        if !self.state.recording_busy()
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
                    tr_format!("{} · Demo", "{} · Демо", m.display_name())
                }
                _ => tr("Select camera").into(),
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
                                !self.state.recording_busy() && self.startup.can_start(),
                                egui::Button::selectable(selected, name),
                            )
                            .on_disabled_hover_text(if self.state.recording_busy() {
                                tr("Stop recording to switch cameras")
                            } else {
                                tr("Waiting for camera discovery")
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
                                    !self.state.recording_busy(),
                                    egui::Button::new(tr_format!(
                                        "{} simulator",
                                        "Симулятор {}",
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
                    #[cfg(not(target_arch = "wasm32"))]
                    if ui
                        .add_enabled(
                            !self.state.preparing_recording
                                && self.startup.can_start()
                                && (!self.startup.is_pending() || self.startup.timed_out()),
                            egui::Button::new(tr("Refresh cameras")),
                        )
                        .clicked()
                    {
                        self.begin_discovery(ui.ctx());
                        ui.close();
                    }
                })
                .response
                .on_hover_text(tr_format!(
                    "Select camera · {name}",
                    "Выбрать камеру · {name}"
                ));
        });
    }

    pub(super) fn app_settings_footer(&mut self, ui: &mut Ui, theme: &InsTheme) {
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
                let (id, rect) = ui.allocate_space(Vec2::new(ui.available_width(), 34.0));
                #[cfg(not(target_arch = "wasm32"))]
                let mut rect = rect;
                #[cfg(not(target_arch = "wasm32"))]
                if let Some(updates) = &self.state.updates {
                    if updates.footer(ui, theme, &mut rect, id.with("update")) {
                        self.state.preference_tab = crate::state::PreferenceTab::About;
                        self.state.show_preferences = true;
                    }
                }
                let response = ui.interact(rect, id, Sense::click());
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::Role::Button,
                        ui.is_enabled(),
                        tr("App settings"),
                    )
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
                    tr("App settings"),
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
                    && !self.startup.is_pending()
                    && !self.connected_cameras.is_empty()
                    && !matches!(self.selected_device, DeviceSelection::Usb(_))
                {
                    ui.label(tr("The selected camera was disconnected."));
                    return;
                }
                if !self.has_camera_controls()
                    && matches!(self.selected_device, DeviceSelection::Usb(_))
                {
                    ui.label(
                        RichText::new(tr("Camera controls"))
                            .strong()
                            .color(theme.text01),
                    );
                    if self.startup.is_pending() && !self.startup.timed_out() {
                        ui.label(tr("Reading camera controls…"));
                    } else {
                        ui.label(tr("Camera controls are unavailable."));
                        if ui
                            .add_enabled(
                                self.startup.can_start(),
                                egui::Button::new(tr("Retry controls")),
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
                        #[cfg(not(target_arch = "wasm32"))]
                        _ if self.video_engine.is_saving_recording() => {
                            (tr("Saving recording…"), theme.text02)
                        }
                        _ if !self.state.preview_open
                            && (cfg!(target_arch = "wasm32") || matches!(self.selected_device, DeviceSelection::Usb(_))) =>
                        {
                            (tr("Preview paused"), theme.text02)
                        }
                        CaptureStatus::Live { .. } if self.state.is_recording => {
                            (tr("Recording"), theme.error)
                        }
                        CaptureStatus::Live { .. } if self.state.preparing_recording => {
                            (tr("Preparing recording…"), theme.text02)
                        }
                        #[cfg(target_arch = "wasm32")]
                        CaptureStatus::Live { .. } => (tr("Demo preview"), theme.brand_text),
                        #[cfg(not(target_arch = "wasm32"))]
                        CaptureStatus::Live { .. } => (tr("Live preview"), theme.brand_text),
                        CaptureStatus::Starting => (tr("Connecting"), theme.text02),
                        CaptureStatus::Failed(_) => (tr("Preview unavailable"), theme.text02),
                        CaptureStatus::Idle
                            if self.startup.is_pending() && !self.startup.timed_out() =>
                        {
                            (tr("Connecting"), theme.text02)
                        }
                        CaptureStatus::Idle
                            if matches!(self.selected_device, DeviceSelection::Usb(_)) =>
                        {
                            (tr("Preview unavailable"), theme.text02)
                        }
                        CaptureStatus::Idle if !self.connected_cameras.is_empty() => {
                            (tr("Select camera"), theme.text02)
                        }
                        CaptureStatus::Idle => (tr("Offline"), theme.text03),
                    };
                    let (dot, _) = ui.allocate_exact_size(Vec2::splat(8.), Sense::hover());
                    ui.painter().circle_filled(dot.center(), 3.5, color);
                    ui.label(RichText::new(label).strong().color(color));
                    if self.state.is_recording {
                        ui.label(self.state.recording_timer());
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if icon_button(ui, Icon::Compact, tr("Compact controls")).clicked() {
                            self.enter_compact_mode(ui.ctx());
                        }
                        #[cfg(not(target_arch = "wasm32"))]
                        self.render_microphone_status(ui, theme);
                        if matches!(status, CaptureStatus::Live { .. })
                            && self.has_camera_controls()
                            && self.controller.capabilities().support_ptz_drag
                            && self.state.video_mode == VideoMode::Normal
                            && ui.available_width() > 220.
                        {
                            ui.label(
                                RichText::new(tr("Drag to pan · Scroll to zoom"))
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

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn render_microphone_status(&mut self, ui: &mut Ui, theme: &InsTheme) {
        let enabled = self.state.recording_microphone;
        let recording = self.state.is_recording;
        let clickable = !recording && !self.state.preparing_recording;
        let status = if enabled || recording {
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
        let (anchor, offset) = match self.state.ui_mode {
            crate::state::UiMode::MainWindow => (egui::Align2::CENTER_TOP, [0., 8.]),
            crate::state::UiMode::Toolbar => (egui::Align2::CENTER_BOTTOM, [0., -4.]),
        };
        egui::Area::new(egui::Id::unique("workspace.notice"))
            .anchor(anchor, offset)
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
            #[cfg(not(target_arch = "wasm32"))]
            self.auto_select_insta360_video_feed();
        } else {
            self.state.preparing_recording = false;
            self.state.cancel_camera_reads();
            #[cfg(not(target_arch = "wasm32"))]
            {
                self.state.rotation = Default::default();
                self.video_engine.stop_physical_capture();
            }
        }
    }

    pub(crate) fn empty_preview(&mut self, ui: &mut Ui, rect: Rect, theme: &InsTheme) {
        ui.painter().rect_filled(rect, 12., theme.bg03);
        let status = self.video_engine.capture_status();
        let connected = cfg!(target_arch = "wasm32") || matches!(self.selected_device, DeviceSelection::Usb(_));
        let show_framing_hint = connected
            && self.has_camera_controls()
            && (!self.state.preview_open
                || matches!(status, CaptureStatus::Failed(_) | CaptureStatus::Idle));
        let (heading, detail, action) = if !self.state.preview_open && cfg!(target_arch = "wasm32")
        {
            (
                tr("Preview paused"),
                String::new(),
                Some(tr("Resume preview")),
            )
        } else if !self.state.preview_open && connected {
            (
                tr("Preview paused"),
                tr("Open the Link in your meeting or streaming app.").to_owned(),
                Some(tr("Resume preview")),
            )
        } else if self.startup.is_pending()
            && !matches!(self.selected_device, DeviceSelection::Usb(_))
        {
            if self.startup.timed_out() {
                if self.startup.can_start() {
                    (
                        tr("Camera unavailable"),
                        tr("Check the USB connection, then retry.").to_owned(),
                        Some(tr("Refresh cameras")),
                    )
                } else {
                    (
                        tr("Waiting for camera driver"),
                        tr("Reconnect the camera to retry discovery.").to_owned(),
                        None,
                    )
                }
            } else {
                (
                    tr("Finding your camera"),
                    tr("Checking connected Link cameras and capture devices.").to_owned(),
                    None,
                )
            }
        } else {
            match status {
                CaptureStatus::Starting | CaptureStatus::Live { .. } => (
                    tr("Opening preview"),
                    tr("Waiting for the first camera frame.").into(),
                    None,
                ),
                CaptureStatus::Failed(message) => {
                    let failure = message.to_lowercase();
                    let detail = if failure.contains("busy") || failure.contains("in use") {
                        tr("Another app may be using the Link. To restore this preview, pause video there and retry.").into()
                    } else {
                        message
                    };
                    (tr("Preview unavailable"), detail, Some(tr("Retry preview")))
                }
                CaptureStatus::Idle if matches!(self.selected_device, DeviceSelection::Usb(_)) => (
                    tr("Preview unavailable"),
                    self.video_engine
                        .capture_discovery_error()
                        .unwrap_or(tr("Check camera access and refresh the connected camera."))
                        .to_owned(),
                    Some(tr("Refresh camera")),
                ),
                CaptureStatus::Idle if !self.connected_cameras.is_empty() => (
                    tr("Choose a connected camera"),
                    tr("Select a camera from the list on the right.").into(),
                    None,
                ),
                CaptureStatus::Idle => (
                    tr("Connect your Insta360 Link"),
                    tr("Connect the camera by USB to see its preview and controls.").into(),
                    Some(tr("Refresh cameras")),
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
                        RichText::new(tr("Framing controls still adjust your shot in other apps."))
                            .color(theme.text02),
                    );
                }
                if let Some(action) = action {
                    if ui.button(action).clicked() {
                        if !self.state.preview_open && connected {
                            self.toggle_preview(ui.ctx());
                        } else {
                            self.begin_discovery(ui.ctx());
                        }
                    }
                } else if !connected && !self.startup.is_pending() {
                    if let [camera] = self.connected_cameras.as_slice() {
                        let label = tr_format!("Use {}", "Выбрать {}", camera.name);
                        if ui.button(label).clicked() {
                            self.select_camera(ui.ctx(), camera.clone());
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
        #[cfg(not(target_arch = "wasm32"))]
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
                    egui::pos2(bar.left() + 216., bar.bottom()),
                ))
                .layout(Layout::left_to_right(Align::Center)),
        );
        left.add_enabled_ui(
            (connected || matches!(self.selected_device, DeviceSelection::Usb(_)))
                && !self.state.recording_busy(),
            |ui| {
                let (icon, label) = if self.state.preview_open {
                    (Icon::Pause, tr("Pause preview and release camera"))
                } else {
                    (Icon::Play, tr("Resume preview"))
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
        #[cfg(target_arch = "wasm32")]
        right.add_enabled_ui(false, |ui| {
            let hint = tr("Capture is available in the desktop app.");
            icon_button(ui, Icon::Record, tr("Record video")).on_disabled_hover_text(hint);
            icon_button(ui, Icon::Shutter, tr("Save a screenshot")).on_disabled_hover_text(hint);
        });
        #[cfg(not(target_arch = "wasm32"))]
        self.capture_buttons(&mut right, live);
        let model = self.controller.model();
        let mut buttons = Vec::new();
        let mut menu = Vec::new();
        for mode in framing_modes(model) {
            let button = match mode {
                VideoMode::Normal => Some((Icon::Camera, tr("Manual"))),
                VideoMode::AutoTracking => Some((Icon::Framing, tr("Tracking"))),
                VideoMode::AutoFraming if !self.controller.capabilities().support_auto_track => {
                    Some((Icon::Framing, tr("Auto frame")))
                }
                VideoMode::WhiteBoard => Some((Icon::Board, tr("Whiteboard"))),
                VideoMode::OverheadShot => Some((Icon::Overhead, tr("Overhead"))),
                VideoMode::DeskView => Some((Icon::Desk, tr("Desk view"))),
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
        // Reserve the actual controls, including the optional macOS format lock.
        let center_x = (bar.center().x - width / 2.)
            .max(left.min_rect().right() + ui.spacing().item_spacing.x);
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

    #[cfg(not(target_arch = "wasm32"))]
    fn capture_buttons(&mut self, right: &mut Ui, live: bool) {
        let saving_recording = self.video_engine.is_saving_recording();
        right.add_enabled_ui((live || self.state.recording_busy()) && !saving_recording, |ui| {
            let (icon, label) = if self.state.is_recording {
                (Icon::Stop, "Stop recording")
            } else if self.state.preparing_recording {
                (Icon::Stop, "Cancel recording setup")
            } else {
                (Icon::Record, "Record video")
            };
            let response = icon_button(ui, icon, tr(label));
            if saving_recording {
                response.on_disabled_hover_text("Wait for the current recording to finish saving.");
            } else if !live && !self.state.recording_busy() {
                response.on_disabled_hover_text(tr("Start a live preview to record video."));
            } else if response.clicked() {
                self.toggle_recording(ui.ctx());
            }
        });
        let saving_screenshot = self.video_engine.is_saving_screenshot();
        right.add_enabled_ui(live && !saving_screenshot, |ui| {
            if icon_button(ui, Icon::Shutter, tr("Save a screenshot"))
                .on_disabled_hover_text(if saving_screenshot {
                    tr("Saving screenshot…")
                } else {
                    tr("Start a live preview to take a screenshot.")
                })
                .clicked()
            {
                if let Err(message) = self.video_engine.save_screenshot(ui.ctx(), &self.state) {
                    self.state.show_toast(message, true);
                }
            }
        });
    }

    fn mode_picker(&mut self, ui: &mut Ui, wide: bool, modes: &[VideoMode]) {
        let current = self.state.video_mode;
        let label = if current == VideoMode::Normal {
            tr("Manual")
        } else {
            tr(current.name())
        };
        egui::ComboBox::from_id_salt("framing.mode")
            .width(if wide { 60. } else { 115. })
            .height((ui.ctx().content_rect().height() - 70.).clamp(170., 380.))
            .selected_text(if wide && !modes.contains(&current) {
                tr("More")
            } else {
                label
            })
            .show_ui(ui, |ui| {
                for &mode in modes {
                    let name = if mode == VideoMode::Normal {
                        tr("Manual")
                    } else {
                        tr(mode.name())
                    };
                    if ui.selectable_label(mode == current, name).clicked() && current != mode {
                        self.set_video_mode(mode);
                    }
                }
                if self.controller.model() == CameraModel::Link2 {
                    ui.separator();
                    let mut group = self.state.default_track_mode != 0;
                    if ui.checkbox(&mut group, tr("Track a group")).changed() {
                        let value = u8::from(group);
                        if self.controller.set_default_track_mode(value).is_ok() {
                            self.state.default_track_mode = value;
                        }
                    }
                }
                if current == VideoMode::DeskView && ui.button(tr("Adjust desk angle")).clicked() {
                    self.state.show_deskview_pitch_pop = true;
                    ui.close();
                }
            })
            .response
            .on_hover_text(tr("Camera framing mode"));
    }

    #[cfg(not(target_arch = "wasm32"))]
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
            self.video_engine.retry_failed_encoder(self.state.recording_codec());
            self.state.preparing_recording = true;
            self.poll_recording_preparation(ctx);
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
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
        match self.video_engine.encoder_availability(codec, ctx) {
            RecordingAvailability::Checking => return,
            RecordingAvailability::Unavailable(reason) => {
                self.state.preparing_recording = false;
                self.video_engine.cancel_recording_microphone();
                self.state.show_toast(reason, true);
                return;
            }
            RecordingAvailability::Available => {}
        }
        if self.state.recording_microphone && !self.video_engine.prepare_recording_microphone(ctx) {
            return;
        }
        self.state.preparing_recording = false;
        self.begin_recording(codec);
    }

    #[cfg(not(target_arch = "wasm32"))]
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

    #[cfg(not(target_arch = "wasm32"))]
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

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn closing_after_clicking_the_shutter_finishes_the_photo() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let directory = tempfile::tempdir().unwrap();
        let mut app = Insta360App::disconnected(CameraAppState {
            screenshot_dir: directory.path().to_owned(),
            ..Default::default()
        });
        app.video_engine = crate::VideoPreviewEngine::live_fixture(app.controller.camera_info()).0;
        let mut draw = |events| {
            let input = egui::RawInput {
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                ui.horizontal(|ui| app.capture_buttons(ui, true));
            });
            output.textures_delta.clear();
            output
        };
        let tree = draw(Vec::new()).platform_output.accesskit_update.unwrap();
        let bounds = tree
            .nodes
            .iter()
            .find(|(_, node)| node.label() == Some("Save a screenshot"))
            .expect("shutter button")
            .1
            .bounds()
            .unwrap();
        let pos = egui::pos2(
            (bounds.x0 + bounds.x1) as f32 / 2.,
            (bounds.y0 + bounds.y1) as f32 / 2.,
        );
        for pressed in [true, false] {
            draw(vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
        }
        assert!(app.state.toast_message.is_none(), "premature save notification");
        drop(app);
        let mut files = directory.path().read_dir().unwrap();
        let path = files.next().expect("saved screenshot").unwrap().path();
        let photo = image::open(path).unwrap().to_rgb8();
        assert_eq!(photo.get_pixel(0, 0).0, [100; 3]);
        assert!(files.next().is_none());
    }

    #[test]
    fn compact_workspace_fits_localized_sidebar_tabs_and_actions() {
        let find = |output: &egui::FullOutput, label: &str| {
            output
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) if text.galley.text() == label => {
                        Some((
                            shape.clip_rect,
                            text.visual_bounding_rect(),
                            text.galley.rows.len(),
                            text.galley.elided,
                        ))
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing {label}"))
        };
        let screen = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(840., 505.));
        let ctx = egui::Context::default();
        crate::theme::configure(&ctx);
        let temp = tempfile::tempdir().unwrap();
        let mut state = CameraAppState::default();
        state.image_profiles =
            crate::image_profiles::ImageProfiles::new(temp.path().join("profiles.json"));
        state.right_tab = crate::state::RightSidebarTab::Effects;
        let mut app = Insta360App::disconnected(state);
        app.state.ptz_presets.connect(&app.controller, true, "");
        let theme = InsTheme::new(false);
        let mut frame = |events| {
            let input = egui::RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| app.render_workspace(ui, &theme));
            output.textures_delta.clear();
            output
        };
        let click = |frame: &mut dyn FnMut(Vec<egui::Event>) -> egui::FullOutput, label| {
            let (_, rect, _, _) = find(&frame(Vec::new()), label);
            let pos = rect.center();
            for pressed in [true, false] {
                frame(vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ]);
            }
        };
        for name in ["Window light", "Afternoon light"] {
            click(&mut frame, "Save profile");
            click(&mut frame, "Profile name");
            frame(vec![egui::Event::Text(name.into())]);
            click(&mut frame, "Save");
        }

        for language in ["en", "ru"] {
            crate::locale::set_language(language);
            click(&mut frame, tr("Image"));
            let output = frame(Vec::new());
            let preview = output
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Rect(background)
                        if background.fill == theme.bg01 && background.rect.height() == screen.height() =>
                    {
                        Some(background.rect)
                    }
                    _ => None,
                })
                .expect("painted preview panel");
            assert_eq!(preview.right(), screen.right() - 268.0, "{language}: sidebar width changed");
            for label in [
                "Image",
                "Image profiles",
                "Image adjustments",
                "Auto exposure",
                "More",
                "Window light",
                "Afternoon light",
            ] {
                let (clip, text, rows, elided) = find(&output, tr(label));
                assert!(
                    clip.expand(0.5).contains_rect(text),
                    "{language}: {label} {text:?} clipped by {clip:?}"
                );
                assert!(
                    text.left() >= preview.right() + 16.0 && text.right() <= screen.right() - 16.0,
                    "{language}: {label} exceeds the sidebar: {text:?}"
                );
                if label == "Image" {
                    assert_eq!(rows, 1, "{language}: image tab wraps");
                    assert!(!elided, "{language}: image tab is truncated");
                }
            }
            let toggles: Vec<_> = output
                .shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    egui::Shape::Rect(toggle)
                        if toggle.rect.size() == egui::vec2(34., 18.)
                            && shape.clip_rect.y_range().contains(toggle.rect.top())
                            && shape.clip_rect.y_range().contains(toggle.rect.bottom()) =>
                    {
                        Some((shape.clip_rect, toggle.rect))
                    }
                    _ => None,
                })
                .collect();
            assert!(toggles.len() >= 3, "{language}: missing image toggles");
            for (clip, toggle) in toggles {
                assert!(
                    clip.expand(0.5).contains_rect(toggle),
                    "{language}: toggle {toggle:?} clipped by {clip:?}"
                );
            }
            for (heading, action) in [
                ("Image profiles", "Save profile"),
                ("Image adjustments", "All auto"),
            ] {
                let (_, heading_rect, _, _) = find(&output, tr(heading));
                let (_, action_rect, _, _) = find(&output, tr(action));
                assert!(
                    heading_rect.right() + 8. <= action_rect.left(),
                    "{language}: {heading} overlaps {action}"
                );
            }

            click(&mut frame, tr("Framing"));
            let framing = frame(Vec::new());
            let reset_view = if language == "ru" { "Сброс" } else { "Reset view" };
            for label in [
                tr("Framing"),
                tr("Presets"),
                tr("Add preset"),
                tr("Pan, tilt & zoom"),
                reset_view,
            ] {
                let (clip, text, rows, elided) = find(&framing, label);
                assert_eq!(rows, 1, "{language}: {label} wraps");
                assert!(!elided, "{language}: {label} is truncated");
                assert!(clip.expand(0.5).contains_rect(text), "{language}: {label} clips");
            }

            let scroll_event = |delta| egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, delta),
                source: egui::MouseWheelSource::Unknown,
                phase: egui::TouchPhase::Move,
                modifiers: egui::Modifiers::NONE,
            };
            frame(vec![
                egui::Event::PointerMoved(egui::pos2(800.0, 360.0)),
                scroll_event(-250.0),
            ]);
            let scrolled = frame(Vec::new());
            for label in [tr("Slow"), tr("Normal"), tr("Quick")] {
                let (clip, text, rows, elided) = find(&scrolled, label);
                assert_eq!(rows, 1, "{language}: {label} wraps");
                assert!(!elided, "{language}: {label} is truncated");
                assert!(clip.expand(0.5).contains_rect(text), "{language}: {label} clips");
            }
            frame(vec![scroll_event(250.0)]);
        }
        crate::locale::set_language("en");
    }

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
            let expected = if enabled {
                "Microphone enabled for recording"
            } else {
                "Microphone off"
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
            assert_eq!(crossed, !enabled);
        }
    }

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
