//! Floating camera controls. Capture and recording continue on the capture worker.

use std::time::{Duration, Instant};

use egui::{
    vec2, Context, Id, Key, Layout, Modifiers, Response, Sense, Shape, Slider, Stroke, Ui, Vec2,
    ViewportCommand, WidgetInfo, WidgetType, WindowLevel,
};
use open_360_link_protocol::{
    CameraModel, Gesture, PowerLineFrequency, TrackSpeed, TransportError, VideoMode,
};

use crate::{
    presets::PresetAvailability,
    state::{ToolbarPopup, UiMode},
    theme::InsTheme,
    Insta360App,
};

const COMPACT_SIZE: Vec2 = vec2(580.0, 100.0);
const COMPACT_MIN: Vec2 = vec2(320.0, 100.0);
const MAIN_MIN: Vec2 = vec2(760.0, 500.0);

#[derive(Clone, Copy)]
struct WindowRestore {
    size: Vec2,
    maximized: bool,
    fullscreen: bool,
}

impl Insta360App {
    pub(crate) fn enter_compact_mode(&mut self, ctx: &Context) {
        let restore = ctx.input(|i| WindowRestore {
            size: i.viewport().inner_rect.unwrap_or(i.screen_rect()).size(),
            maximized: i.viewport().maximized.unwrap_or(false),
            fullscreen: i.viewport().fullscreen.unwrap_or(false),
        });
        ctx.data_mut(|d| d.insert_temp(Id::new("compact-restore"), restore));
        if restore.fullscreen {
            ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false));
        }
        if restore.maximized {
            ctx.send_viewport_cmd(ViewportCommand::Maximized(false));
        }
        self.state.show_deskview_pitch_pop = false;
        self.state.show_factory_reset_pop = false;
        self.state.ui_mode = UiMode::Toolbar;
        self.state.toolbar_popup = ToolbarPopup::None;
        ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(COMPACT_MIN));
        ctx.send_viewport_cmd(ViewportCommand::InnerSize(COMPACT_SIZE));
        ctx.send_viewport_cmd(ViewportCommand::WindowLevel(WindowLevel::AlwaysOnTop));
    }

    fn leave_compact_mode(&mut self, ctx: &Context) {
        self.state.ui_mode = UiMode::MainWindow;
        self.state.toolbar_popup = ToolbarPopup::None;
        let restore = ctx.data_mut(|d| {
            let id = Id::new("compact-restore");
            let prior = d.get_temp::<WindowRestore>(id);
            d.remove::<WindowRestore>(id);
            prior
        });
        ctx.send_viewport_cmd(ViewportCommand::WindowLevel(WindowLevel::Normal));
        ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(MAIN_MIN));
        if let Some(restore) = restore {
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(restore.size.max(MAIN_MIN)));
            if restore.maximized {
                ctx.send_viewport_cmd(ViewportCommand::Maximized(true));
            }
            if restore.fullscreen {
                ctx.send_viewport_cmd(ViewportCommand::Fullscreen(true));
            }
        }
    }

    pub(crate) fn render_toolbar_mode(&mut self, ctx: &Context, theme: &InsTheme) {
        if self.state.show_preferences {
            self.leave_compact_mode(ctx);
            return;
        }
        if let Some(deadline) = self.state.nudge_stop_at {
            ctx.request_repaint_after(deadline.saturating_duration_since(Instant::now()));
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            if self.state.toolbar_popup == ToolbarPopup::None {
                self.leave_compact_mode(ctx);
                return;
            }
            self.set_compact_panel(ctx, ToolbarPopup::None);
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(theme.bg02).inner_margin(10.0))
            .show(ctx, |ui| {
                ui.spacing_mut().interact_size.y = 25.0;
                ui.spacing_mut().item_spacing = vec2(6.0, 5.0);
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let connected = !matches!(
                            self.state.ptz_presets.availability,
                            PresetAvailability::Disconnected
                        );
                        ui.horizontal_wrapped(|ui| {
                            if ui
                                .button("Full window")
                                .on_hover_text("Return to the full controller (Esc)")
                                .clicked()
                            {
                                self.leave_compact_mode(ctx);
                                return;
                            }
                            if !connected {
                                ui.label("No camera connected");
                                return;
                            }
                            let mode_label =
                                format!("Mode · {}", mode_label(self.state.video_mode));
                            for (label, panel) in [
                                (mode_label.as_str(), ToolbarPopup::TrackMode),
                                ("Image", ToolbarPopup::PictureSetting),
                                ("Gestures", ToolbarPopup::GestureCtrl),
                                ("More", ToolbarPopup::MoreSetting),
                            ] {
                                let active = self.state.toolbar_popup == panel;
                                if ui.selectable_label(active, label).clicked() {
                                    self.set_compact_panel(
                                        ctx,
                                        if active { ToolbarPopup::None } else { panel },
                                    );
                                }
                            }
                        });
                        if !connected || self.state.ui_mode != UiMode::Toolbar {
                            return;
                        }

                        ui.separator();
                        let layout = if ui.available_width() < 450.0 {
                            Layout::top_down(egui::Align::Min)
                        } else {
                            Layout::left_to_right(egui::Align::Center)
                        };
                        ui.with_layout(layout, |ui| {
                            if self.controller.capabilities().has_physical_gimbal {
                                ui.horizontal(|ui| {
                                    ui.label("Gimbal");
                                    let manual = self.state.video_mode == VideoMode::Normal
                                        && !self.state.ready_auto_track
                                        && self.state.pending_ptz_restore.is_none();
                                    ui.add_enabled_ui(manual, |ui| self.compact_pad(ui))
                                        .response
                                        .on_disabled_hover_text(
                                            "Select Manual mode to move the gimbal",
                                        );
                                });
                            }
                            ui.horizontal(|ui| self.compact_zoom(ui));
                        });

                        if self.state.toolbar_popup != ToolbarPopup::None {
                            ui.separator();
                            match self.state.toolbar_popup {
                                ToolbarPopup::TrackMode => self.compact_modes(ui),
                                ToolbarPopup::GestureCtrl => self.compact_gestures(ui),
                                ToolbarPopup::PictureSetting => self.compact_image(ui),
                                ToolbarPopup::MoreSetting => self.compact_more(ui),
                                _ => {}
                            }
                        }
                        if let Some((message, since, error)) = &self.state.toast_message {
                            if since.elapsed() < Duration::from_secs(3) {
                                ui.colored_label(
                                    if *error { theme.error } else { theme.text02 },
                                    message,
                                );
                            }
                        }
                        let focus = ui.memory(|memory| memory.focused());
                        if let Some(response) = focus.and_then(|id| ctx.read_response(id)) {
                            if response.gained_focus() {
                                response.scroll_to_me(None);
                            }
                        }
                    });
            });
    }

    fn set_compact_panel(&mut self, ctx: &Context, panel: ToolbarPopup) {
        let was_closed = self.state.toolbar_popup == ToolbarPopup::None;
        self.state.toolbar_popup = panel;
        let is_closed = panel == ToolbarPopup::None;
        if was_closed == is_closed {
            return;
        }
        let current = ctx.input(|i| i.screen_rect().size());
        let id = Id::new("compact-collapsed-height");
        let height = if is_closed {
            ctx.data(|d| d.get_temp::<f32>(id))
                .unwrap_or(COMPACT_SIZE.y)
        } else {
            ctx.data_mut(|d| d.insert_temp(id, current.y));
            current.y.max(245.0)
        };
        ctx.send_viewport_cmd(ViewportCommand::InnerSize(vec2(current.x, height)));
    }

    fn compact_modes(&mut self, ui: &mut Ui) {
        let caps = self.controller.capabilities();
        let link = self.controller.model() == CameraModel::Link;
        ui.horizontal_wrapped(|ui| {
            for (mode, supported) in [
                (VideoMode::Normal, true),
                (VideoMode::AutoTracking, caps.support_auto_track),
                (VideoMode::AutoFraming, caps.support_auto_framing),
                (VideoMode::WhiteBoard, true),
                (VideoMode::SmartWhiteBoard, !link),
                (VideoMode::OverheadShot, link),
                (VideoMode::DeskView, true),
            ] {
                if supported
                    && ui
                        .selectable_label(self.state.video_mode == mode, mode_label(mode))
                        .clicked()
                {
                    if self.state.video_mode != mode {
                        self.set_video_mode(mode);
                    }
                    self.set_compact_panel(ui.ctx(), ToolbarPopup::None);
                }
            }
        });
    }

    fn compact_pad(&mut self, ui: &mut Ui) {
        for (x, y, label) in [
            (-1, 0, "Pan left"),
            (0, -1, "Tilt up"),
            (0, 0, "Center gimbal"),
            (0, 1, "Tilt down"),
            (1, 0, "Pan right"),
        ] {
            let button = direction_button(ui, x, y, label);
            if x == 0 && y == 0 {
                if button.clicked() {
                    self.state.ptz_presets.cancel_recall();
                    match self.controller.reset_gimbal() {
                        Ok(()) => {
                            self.state.pan_deg = 0.0;
                            self.state.tilt_deg = 0.0;
                        }
                        Err(e) => self
                            .state
                            .show_toast(format!("Could not center gimbal: {e}"), true),
                    }
                }
                continue;
            }
            let held = button.is_pointer_button_down_on();
            let now = Instant::now();
            let repeat = Duration::from_millis(80);
            if held {
                ui.ctx().request_repaint_after(repeat);
            }
            let due = self
                .state
                .last_ptz_send_time
                .is_none_or(|t| now.duration_since(t) >= repeat);
            let cmd = (if x == 0 { 0 } else { 4 }, x, if y == 0 { 0 } else { 4 }, y);
            // Pointer holds start immediately. A release mustn't start a second nudge.
            let click_without_hold = button.clicked()
                && (!button.clicked_by(egui::PointerButton::Primary)
                    || ui.input(|input| input.pointer.primary_pressed()));
            if (held && (due || cmd != self.state.last_ptz_cmd)) || click_without_hold {
                self.state.ptz_presets.cancel_recall();
                match self
                    .controller
                    .set_pantilt_relative_ext(cmd.0, cmd.1, cmd.2, cmd.3)
                {
                    Ok(()) => {
                        let stop_after = Duration::from_millis(120);
                        self.state.last_ptz_cmd = cmd;
                        self.state.last_ptz_send_time = Some(now);
                        self.state.nudge_stop_at = Some(now + stop_after);
                        ui.ctx().request_repaint_after(stop_after);
                    }
                    Err(e) => self
                        .state
                        .show_toast(format!("Could not move gimbal: {e}"), true),
                }
            }
        }
    }

    fn compact_zoom(&mut self, ui: &mut Ui) {
        ui.spacing_mut().slider_width = 64.0;
        let label = ui.label("Zoom");
        let original = self.state.zoom_x;
        let mut zoom = original;
        if zoom_step(ui, false, zoom > 1.0).clicked() {
            zoom = (zoom - 0.25).max(1.0);
        }
        ui.add(
            Slider::new(&mut zoom, 1.0..=4.0)
                .step_by(0.01)
                .show_value(false),
        )
        .labelled_by(label.id)
        .on_hover_text("Adjust zoom");
        if zoom_step(ui, true, zoom < 4.0).clicked() {
            zoom = (zoom + 0.25).min(4.0);
        }
        if zoom != original {
            self.state.ptz_presets.cancel_recall();
            match self.controller.set_zoom((zoom * 100.0).round() as u16) {
                Ok(()) => self.state.zoom_x = zoom,
                Err(e) => self
                    .state
                    .show_toast(format!("Could not change zoom: {e}"), true),
            }
        }
        ui.label(format!("{:.2}×", self.state.zoom_x));
    }

    fn compact_gestures(&mut self, ui: &mut Ui) {
        let ctrl = &self.controller;
        let state = &mut self.state;
        let result: Result<(), TransportError> = (|| {
            toggle(ui, "Gesture control", &mut state.enable_all_gestures, |v| {
                ctrl.set_all_gestures_enabled(v)
            })?;
            if state.enable_all_gestures {
                ui.horizontal_wrapped(|ui| -> Result<(), TransportError> {
                    for (gesture, label, value) in [
                        (
                            Gesture::Palm,
                            "Palm · Tracking",
                            &mut state.use_gesture_palm,
                        ),
                        (
                            Gesture::VShape,
                            "V sign · Whiteboard",
                            &mut state.use_gesture_v,
                        ),
                        (Gesture::LShape, "L sign · Zoom", &mut state.use_gesture_l),
                    ] {
                        toggle(ui, label, value, |v| ctrl.set_gesture_enabled(gesture, v))?;
                    }
                    Ok(())
                })
                .inner?;
            }
            Ok(())
        })();
        if let Err(e) = result {
            state.show_toast(format!("Could not update gestures: {e}"), true);
        }
    }

    fn compact_image(&mut self, ui: &mut Ui) {
        let ctrl = &self.controller;
        let state = &mut self.state;
        let result: Result<(), TransportError> = (|| {
            ui.horizontal_wrapped(|ui| {
                toggle(ui, "HDR", &mut state.hdr_enabled, |v| ctrl.set_hdr(v))?;
                if !state.hdr_enabled {
                    toggle(ui, "Auto exposure", &mut state.auto_exposure, |v| {
                        ctrl.set_auto_exposure(v)
                    })?;
                }
                toggle(ui, "Autofocus", &mut state.auto_focus, |v| {
                    ctrl.set_auto_focus(v)
                })?;
                toggle(
                    ui,
                    "Auto white balance",
                    &mut state.auto_white_balance,
                    |v| ctrl.set_auto_white_balance(v),
                )
            })
            .inner?;
            ui.spacing_mut().slider_width = 100.0;
            if state.auto_exposure && !state.hdr_enabled {
                let mut ev = state.ev_compensation;
                if ui
                    .add(
                        Slider::new(&mut ev, -3.0..=3.0)
                            .text("Exposure compensation")
                            .suffix(" EV")
                            .step_by(0.3),
                    )
                    .changed()
                {
                    ctrl.set_exposure_compensation(ev)?;
                    state.ev_compensation = ev;
                }
            }
            channel_slider(ui, "Brightness", &mut state.brightness, |v| {
                ctrl.set_brightness(v)
            })?;
            channel_slider(ui, "Contrast", &mut state.contrast, |v| {
                ctrl.set_contrast(v)
            })?;
            channel_slider(ui, "Saturation", &mut state.saturation, |v| {
                ctrl.set_saturation(v)
            })?;
            Ok(())
        })();
        if let Err(e) = result {
            state.show_toast(format!("Could not update image settings: {e}"), true);
        }
    }

    fn compact_more(&mut self, ui: &mut Ui) {
        let ctrl = &self.controller;
        let caps = ctrl.capabilities();
        let state = &mut self.state;
        let result: Result<(), TransportError> = (|| {
            ui.horizontal_wrapped(|ui| -> Result<(), TransportError> {
                toggle(ui, "Flip horizontally", &mut state.horizontal_mirror, |v| {
                    ctrl.set_horizontal_mirror(v)
                })?;
                if caps.support_mirror_vertically {
                    toggle(ui, "Flip vertically", &mut state.vertical_mirror, |v| {
                        ctrl.set_vertical_mirror(v)
                    })?;
                }
                if caps.support_ai_denoise {
                    toggle(ui, "Noise reduction", &mut state.audio_denoise, |v| {
                        ctrl.set_audio_noise_reduction(v)
                    })?;
                }
                Ok(())
            })
            .inner?;
            if caps.support_track_speed {
                ui.horizontal_wrapped(|ui| -> Result<(), TransportError> {
                    ui.label("Tracking speed");
                    for (v, label) in [
                        (TrackSpeed::Slow, "Slow"),
                        (TrackSpeed::Normal, "Normal"),
                        (TrackSpeed::Fast, "Fast"),
                    ] {
                        if ui.selectable_label(state.track_speed == v, label).clicked()
                            && state.track_speed != v
                        {
                            ctrl.set_track_speed(v)?;
                            state.track_speed = v;
                        }
                    }
                    Ok(())
                })
                .inner?;
            }
            ui.horizontal_wrapped(|ui| -> Result<(), TransportError> {
                ui.label("Anti-flicker");
                for (v, label) in [
                    (PowerLineFrequency::Auto, "Auto"),
                    (PowerLineFrequency::Hz50, "50 Hz"),
                    (PowerLineFrequency::Hz60, "60 Hz"),
                    (PowerLineFrequency::Disabled, "Off"),
                ] {
                    if ui
                        .selectable_label(state.anti_flicker == v, label)
                        .clicked()
                        && state.anti_flicker != v
                    {
                        ctrl.set_power_line_frequency(v)?;
                        state.anti_flicker = v;
                    }
                }
                Ok(())
            })
            .inner
        })();
        if let Err(e) = result {
            state.show_toast(format!("Could not update camera settings: {e}"), true);
        }
    }
}

fn mode_label(mode: VideoMode) -> &'static str {
    if mode == VideoMode::Normal {
        "Manual"
    } else {
        mode.name()
    }
}

fn channel_slider<T: egui::emath::Numeric + From<u8>>(
    ui: &mut Ui,
    label: &str,
    value: &mut T,
    apply: impl FnOnce(T) -> Result<(), TransportError>,
) -> Result<(), TransportError> {
    let mut next = *value;
    if ui
        .add(Slider::new(&mut next, T::from(0)..=T::from(100)).text(label))
        .changed()
    {
        apply(next)?;
        *value = next;
    }
    Ok(())
}

fn toggle(
    ui: &mut Ui,
    label: &str,
    value: &mut bool,
    apply: impl FnOnce(bool) -> Result<(), TransportError>,
) -> Result<(), TransportError> {
    let mut next = *value;
    if ui.checkbox(&mut next, label).changed() {
        apply(next)?;
        *value = next;
    }
    Ok(())
}

fn symbol_button(
    ui: &mut Ui,
    label: &str,
    paint: impl FnOnce(&egui::Painter, egui::Pos2, Stroke),
) -> Response {
    let sense = if ui.is_enabled() {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(25.0), sense);
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), label));
    let visuals = ui.style().interact(&response);
    ui.painter()
        .rect(rect, 5.0, visuals.weak_bg_fill, visuals.bg_stroke);
    paint(
        ui.painter(),
        rect.center(),
        Stroke::new(1.7_f32, visuals.fg_stroke.color),
    );
    response.on_hover_text(label)
}

fn direction_button(ui: &mut Ui, x: i8, y: i8, label: &str) -> Response {
    symbol_button(ui, label, |painter, center, stroke| {
        let dir = vec2(f32::from(x), f32::from(y));
        if dir == Vec2::ZERO {
            painter.circle_stroke(center, 4.7, stroke);
            painter.circle_filled(center, 1.5, stroke.color);
        } else {
            let tip = center + dir * 2.8;
            let base = center - dir * 2.0;
            let side = vec2(-dir.y, dir.x) * 4.5;
            painter.add(Shape::line(vec![base - side, tip, base + side], stroke));
        }
    })
}

fn zoom_step(ui: &mut Ui, increase: bool, enabled: bool) -> Response {
    ui.add_enabled_ui(enabled, |ui| {
        symbol_button(
            ui,
            if increase { "Zoom in" } else { "Zoom out" },
            |painter, center, stroke| {
                let dx = vec2(4.5, 0.0);
                painter.line_segment([center - dx, center + dx], stroke);
                if increase {
                    let dy = vec2(0.0, 4.5);
                    painter.line_segment([center - dy, center + dy], stroke);
                }
            },
        )
    })
    .inner
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        state::CameraAppState,
        transport::{DeviceSelection, GuiTransport},
        video_engine::VideoPreviewEngine,
    };
    use egui::{output::OutputEvent, Event, FullOutput, Pos2, RawInput, Rect, ViewportId};
    use open_360_link_protocol::{Insta360CameraController, MockCameraTransport};

    fn frame(app: &mut Insta360App, ctx: &Context, size: Vec2, key: Option<Key>) -> FullOutput {
        let events = key
            .into_iter()
            .map(|key| Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            })
            .collect();
        ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                events,
                ..Default::default()
            },
            |ctx| app.render_toolbar_mode(ctx, &InsTheme::new(false)),
        )
    }

    fn activate(app: &mut Insta360App, ctx: &Context, size: Vec2, label: &str) {
        for _ in 0..40 {
            let output = frame(app, ctx, size, Some(Key::Tab));
            if output.platform_output.events.iter().any(|e| {
                matches!(e,
                OutputEvent::FocusGained(info) if info.label.as_deref() == Some(label))
            }) {
                frame(app, ctx, size, Some(Key::Enter));
                return;
            }
        }
        panic!("Could not focus {label}");
    }

    #[test]
    fn keyboard_controls_reach_the_camera_and_restore_the_window() {
        for size in [COMPACT_SIZE, vec2(320.0, 145.0)] {
            let model = CameraModel::Link2;
            let mut app = Insta360App {
                state: CameraAppState::default(),
                controller: Insta360CameraController::new(GuiTransport::Mock(
                    MockCameraTransport::new(model),
                )),
                video_engine: VideoPreviewEngine::idle(),
                selected_device: DeviceSelection::Simulate(model),
                connected_cameras: vec![],
                self_test_enabled: false,
                self_test_start: None,
                self_test_step: 0,
            };
            app.state.ptz_presets.availability = PresetAvailability::Ready;
            let ctx = Context::default();
            let original_size = vec2(991.0, 611.0);
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, original_size)),
                    ..Default::default()
                },
                |ctx| app.enter_compact_mode(ctx),
            );
            frame(&mut app, &ctx, size, None);
            activate(&mut app, &ctx, size, "Zoom in");
            assert_eq!(app.controller.get_zoom().unwrap(), 125);
            activate(&mut app, &ctx, size, "Pan left");
            assert_eq!(app.state.last_ptz_cmd, (4, -1, 0, 0));
            assert!(app.state.nudge_stop_at.is_some());
            activate(&mut app, &ctx, size, "Mode · Manual");
            assert_eq!(app.state.toolbar_popup, ToolbarPopup::TrackMode);
            activate(&mut app, &ctx, vec2(size.x, 245.0), "DeskView");
            assert_eq!(
                app.controller.get_video_mode().unwrap().0,
                VideoMode::DeskView
            );
            activate(&mut app, &ctx, size, "Image");
            frame(&mut app, &ctx, size, Some(Key::Escape));
            assert_eq!(app.state.ui_mode, UiMode::Toolbar);
            assert_eq!(app.state.toolbar_popup, ToolbarPopup::None);
            let output = frame(&mut app, &ctx, size, Some(Key::Escape));
            assert_eq!(app.state.ui_mode, UiMode::MainWindow);
            assert!(output.viewport_output[&ViewportId::ROOT]
                .commands
                .contains(&ViewportCommand::InnerSize(original_size)));
        }
    }
}
