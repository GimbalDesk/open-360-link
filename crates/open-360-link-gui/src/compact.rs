//! Floating camera controls. Capture and recording continue on the capture worker.

use crate::clock::Instant;
use crate::locale::{tr, tr_format};
use std::time::Duration;

use egui::{
    vec2, Context, Key, Layout, Modifiers, Response, Role, Sense, Shape, Slider, Stroke, Ui,
    Vec2, WidgetInfo,
};
#[cfg(not(target_arch = "wasm32"))]
use egui::{Id, ViewportCommand, WindowLevel};
use open_360_link_protocol::{
    Gesture, PowerLineFrequency, TrackSpeed, TransportError, VideoMode,
};

use crate::{
    framing,
    state::{ToolbarPopup, UiMode},
    theme::InsTheme,
    Insta360App,
};

#[cfg(not(target_arch = "wasm32"))]
const COMPACT_SIZE: Vec2 = vec2(580.0, 100.0);
#[cfg(not(target_arch = "wasm32"))]
const COMPACT_MIN: Vec2 = vec2(320.0, 100.0);
#[cfg(not(target_arch = "wasm32"))]
const MAIN_MIN: Vec2 = vec2(760.0, 500.0);

#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Copy)]
struct WindowRestore {
    size: Vec2,
    maximized: bool,
    fullscreen: bool,
}

impl Insta360App {
    pub(crate) fn enter_compact_mode(&mut self, ctx: &Context) {
        // A shortcut can hide the pad before it sees the pointer release.
        if self.state.joystick_dragging {
            crate::right_panel::release_joystick(ctx, &mut self.state, &self.controller);
        }
        self.state.preview_drag = None;
        self.state.zoom_wheel.reset();
        self.state.show_deskview_pitch_pop = false;
        self.state.show_factory_reset_pop = false;
        self.state.ui_mode = UiMode::Toolbar;
        self.state.toolbar_popup = ToolbarPopup::None;
        self.enter_compact_window(ctx);
    }

    pub(super) fn leave_compact_mode(&mut self, ctx: &Context) {
        self.state.ui_mode = UiMode::MainWindow;
        self.state.toolbar_popup = ToolbarPopup::None;
        self.leave_compact_window(ctx);
    }

    #[cfg(target_arch = "wasm32")]
    fn enter_compact_window(&self, _: &Context) {
        crate::browser::set_compact(Some("toolbar"));
    }

    #[cfg(target_arch = "wasm32")]
    fn leave_compact_window(&self, _: &Context) {
        crate::browser::set_compact(None);
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn enter_compact_window(&self, ctx: &Context) {
        let restore = ctx.input(|i| WindowRestore {
            size: i.viewport().inner_rect.unwrap_or(i.content_rect()).size(),
            maximized: i.viewport().maximized.unwrap_or(false),
            fullscreen: i.viewport().fullscreen.unwrap_or(false),
        });
        ctx.data_mut(|d| d.insert_temp(Id::unique("compact-restore"), restore));
        if restore.fullscreen {
            ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false));
        }
        if restore.maximized {
            ctx.send_viewport_cmd(ViewportCommand::Maximized(false));
        }
        ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(COMPACT_MIN));
        ctx.send_viewport_cmd(ViewportCommand::InnerSize(COMPACT_SIZE));
        if crate::app_icon::supports_window_chrome(ctx) {
            ctx.send_viewport_cmd(ViewportCommand::WindowLevel(WindowLevel::AlwaysOnTop));
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn leave_compact_window(&self, ctx: &Context) {
        let restore = ctx.data_mut(|d| {
            let id = Id::unique("compact-restore");
            let prior = d.get_temp::<WindowRestore>(id);
            d.remove::<WindowRestore>(id);
            prior
        });
        if crate::app_icon::supports_window_chrome(ctx) {
            ctx.send_viewport_cmd(ViewportCommand::WindowLevel(WindowLevel::Normal));
        }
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

    pub(crate) fn render_toolbar_mode(&mut self, root_ui: &mut Ui, theme: &InsTheme) {
        let ctx = root_ui.ctx();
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
            .frame(egui::Frame::NONE.fill(theme.bg02).inner_margin(10.0))
            .show(root_ui, |ui| {
                ui.spacing_mut().interact_size.y = 25.0;
                ui.spacing_mut().item_spacing = vec2(6.0, 5.0);
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let connected = self.has_camera_controls();
                        ui.horizontal_wrapped(|ui| {
                            #[cfg(target_arch = "wasm32")]
                            let full_window_tip = tr("Return to the full controller (Esc)");
                            #[cfg(not(target_arch = "wasm32"))]
                            let full_window_tip = if crate::app_icon::supports_window_chrome(ui.ctx()) {
                                tr("Return to the full controller (Esc)")
                            } else {
                                tr("Return to the full controller (Esc). On Wayland, window stacking is managed by your desktop.")
                            };
                            if ui
                                .button(tr("Full window"))
                                .on_hover_text(full_window_tip)
                                .clicked()
                            {
                                self.leave_compact_mode(ui.ctx());
                                return;
                            }
                            #[cfg(not(target_arch = "wasm32"))]
                            {
                                self.render_microphone_status(ui, theme);
                                if self.state.recording_busy() {
                                    let action = if self.state.is_recording {
                                        ui.label(egui::RichText::new(self.state.recording_timer())
                                            .strong().color(theme.error));
                                        tr("Stop recording")
                                    } else {
                                        tr("Cancel recording setup")
                                    };
                                    if ui.button(action).clicked() {
                                        self.toggle_recording(ui.ctx());
                                    }
                                } else if self.video_engine.is_saving_recording() {
                                    ui.label(tr("Saving recording…"));
                                }
                            }
                            if !connected {
                                ui.label(tr("No camera connected"));
                                return;
                            }
                            let mode_label =
                                tr_format!("Mode · {}", "Режим · {}", mode_label(self.state.video_mode));
                            for (label, panel) in [
                                (mode_label.as_str(), ToolbarPopup::TrackMode),
                                (tr("Image"), ToolbarPopup::PictureSetting),
                                (tr("Gestures"), ToolbarPopup::GestureCtrl),
                                (tr("More"), ToolbarPopup::MoreSetting),
                            ] {
                                let active = self.state.toolbar_popup == panel;
                                if ui.selectable_label(active, label).clicked() {
                                    self.set_compact_panel(
                                        ui.ctx(),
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
                        let controls = |ui: &mut Ui| {
                            if self.controller.capabilities().has_physical_gimbal {
                                ui.horizontal(|ui| {
                                    ui.label(tr("Gimbal"));
                                    let manual = self.state.video_mode == VideoMode::Normal
                                        && !self.state.ready_auto_track
                                        && self.state.pending_ptz_restore.is_none();
                                    ui.add_enabled_ui(manual, |ui| self.compact_pad(ui))
                                        .response
                                        .on_disabled_hover_text(
                                            tr("Select Manual mode to move the gimbal"),
                                        );
                                });
                            }
                            ui.horizontal(|ui| self.compact_zoom(ui));
                        };
                        #[cfg(not(target_arch = "wasm32"))]
                        ui.with_layout(layout, controls);
                        #[cfg(target_arch = "wasm32")]
                        ui.allocate_ui_with_layout(
                            vec2(ui.available_width(), ui.spacing().interact_size.y),
                            layout,
                            controls,
                        );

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
                        let focus = ui.memory(|memory| memory.focused());
                        if let Some(response) = focus.and_then(|id| ui.ctx().read_response(id)) {
                            if response.gained_focus() {
                                response.scroll_to_me(None);
                            }
                        }
                    });
            });
    }

    fn set_compact_panel(&mut self, ctx: &Context, panel: ToolbarPopup) {
        let previous = std::mem::replace(&mut self.state.toolbar_popup, panel);
        self.resize_compact_panel(ctx, previous, panel);
    }

    #[cfg(target_arch = "wasm32")]
    fn resize_compact_panel(&self, _: &Context, previous: ToolbarPopup, panel: ToolbarPopup) {
        let was_closed = previous == ToolbarPopup::None;
        let is_closed = panel == ToolbarPopup::None;
        if was_closed != is_closed {
            crate::browser::set_compact(Some(if is_closed { "toolbar" } else { "panel" }));
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn resize_compact_panel(&self, ctx: &Context, previous: ToolbarPopup, panel: ToolbarPopup) {
        let was_closed = previous == ToolbarPopup::None;
        let is_closed = panel == ToolbarPopup::None;
        if was_closed == is_closed {
            return;
        }
        let current = ctx.input(|i| i.content_rect().size());
        let id = Id::unique("compact-collapsed-height");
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
        ui.horizontal_wrapped(|ui| {
            for mode in crate::workspace::framing_modes(self.controller.model()) {
                if ui.selectable_label(self.state.video_mode == mode, mode_label(mode)).clicked() {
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
            (-1, 0, tr("Pan left")),
            (0, -1, tr("Tilt up")),
            (0, 0, tr("Center gimbal")),
            (0, 1, tr("Tilt down")),
            (1, 0, tr("Pan right")),
        ] {
            let button = direction_button(ui, x, y, label);
            if x == 0 && y == 0 {
                if button.clicked() {
                    framing::reset_view(&mut self.state, &self.controller);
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
                framing::nudge_gimbal(ui.ctx(), &mut self.state, &self.controller, x, y);
            }
        }
    }

    fn compact_zoom(&mut self, ui: &mut Ui) {
        ui.spacing_mut().slider_width = 64.0;
        let label = ui.label(tr("Zoom"));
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
        .on_hover_text(tr("Adjust zoom"));
        if zoom_step(ui, true, zoom < 4.0).clicked() {
            zoom = (zoom + 0.25).min(4.0);
        }
        if zoom != original {
            self.state.set_manual_zoom(&self.controller, zoom);
        }
        ui.label(format!("{:.2}×", self.state.zoom_x));
    }

    fn compact_gestures(&mut self, ui: &mut Ui) {
        let ctrl = &self.controller;
        let state = &mut self.state;
        let result: Result<(), TransportError> = (|| {
            toggle(
                ui,
                tr("Gesture control"),
                &mut state.enable_all_gestures,
                |v| ctrl.set_all_gestures_enabled(v),
            )?;
            if state.enable_all_gestures {
                ui.horizontal_wrapped(|ui| -> Result<(), TransportError> {
                    for (gesture, label, value) in [
                        (
                            Gesture::Palm,
                            tr("Palm · Tracking"),
                            &mut state.use_gesture_palm,
                        ),
                        (
                            Gesture::VShape,
                            tr("V sign · Whiteboard"),
                            &mut state.use_gesture_v,
                        ),
                        (
                            Gesture::LShape,
                            tr("L sign · Zoom"),
                            &mut state.use_gesture_l,
                        ),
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
            state.show_toast(
                tr_format!(
                    "Could not update gestures: {e}",
                    "Не удалось обновить настройки жестов: {e}"
                ),
                true,
            );
        }
    }

    fn compact_image(&mut self, ui: &mut Ui) {
        let ctrl = &self.controller;
        let state = &mut self.state;
        let result: Result<(), TransportError> = (|| {
            ui.horizontal_wrapped(|ui| {
                toggle(ui, "HDR", &mut state.hdr_enabled, |v| ctrl.set_hdr(v))?;
                if !state.hdr_enabled {
                    toggle(ui, tr("Auto exposure"), &mut state.auto_exposure, |v| {
                        ctrl.set_auto_exposure(v)
                    })?;
                }
                toggle(ui, tr("Autofocus"), &mut state.auto_focus, |v| {
                    ctrl.set_auto_focus(v)
                })?;
                toggle(
                    ui,
                    tr("Auto white balance"),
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
                            .text(tr("Exposure compensation"))
                            .suffix(" EV")
                            .step_by(0.3),
                    )
                    .changed()
                {
                    ctrl.set_exposure_compensation(ev)?;
                    state.ev_compensation = ev;
                }
            }
            channel_slider(ui, tr("Brightness"), &mut state.brightness, |v| {
                ctrl.set_brightness(v)
            })?;
            channel_slider(ui, tr("Contrast"), &mut state.contrast, |v| {
                ctrl.set_contrast(v)
            })?;
            channel_slider(ui, tr("Saturation"), &mut state.saturation, |v| {
                ctrl.set_saturation(v)
            })?;
            Ok(())
        })();
        if let Err(e) = result {
            state.show_toast(
                tr_format!(
                    "Could not update image settings: {e}",
                    "Не удалось обновить настройки изображения: {e}"
                ),
                true,
            );
        }
    }

    fn compact_more(&mut self, ui: &mut Ui) {
        let ctrl = &self.controller;
        let caps = ctrl.capabilities();
        let state = &mut self.state;
        let result: Result<(), TransportError> = (|| {
            ui.horizontal_wrapped(|ui| -> Result<(), TransportError> {
                toggle(
                    ui,
                    tr("Flip horizontally"),
                    &mut state.horizontal_mirror,
                    |v| ctrl.set_horizontal_mirror(v),
                )?;
                if caps.support_mirror_vertically {
                    toggle(ui, tr("Flip vertically"), &mut state.vertical_mirror, |v| {
                        ctrl.set_vertical_mirror(v)
                    })?;
                }
                if caps.support_ai_denoise {
                    toggle(ui, tr("Noise reduction"), &mut state.audio_denoise, |v| {
                        ctrl.set_audio_noise_reduction(v)
                    })?;
                }
                Ok(())
            })
            .inner?;
            if caps.support_track_speed {
                ui.horizontal_wrapped(|ui| -> Result<(), TransportError> {
                    ui.label(tr("Tracking speed"));
                    for (v, label) in [
                        (TrackSpeed::Slow, tr("Slow")),
                        (TrackSpeed::Normal, tr("Normal")),
                        (TrackSpeed::Fast, tr("Fast")),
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
                ui.label(tr("Anti-flicker"));
                for (v, label) in [
                    (PowerLineFrequency::Auto, tr("Auto")),
                    (PowerLineFrequency::Hz50, tr("50 Hz")),
                    (PowerLineFrequency::Hz60, tr("60 Hz")),
                    (PowerLineFrequency::Disabled, tr("Off")),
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
            state.show_toast(
                tr_format!(
                    "Could not update camera settings: {e}",
                    "Не удалось обновить настройки камеры: {e}"
                ),
                true,
            );
        }
    }
}

fn mode_label(mode: VideoMode) -> &'static str {
    if mode == VideoMode::Normal {
        tr("Manual")
    } else {
        tr(mode.name())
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
    response.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), label));
    let visuals = ui.style().interact(&response);
    ui.painter().rect(
        rect,
        5.0,
        visuals.weak_bg_fill,
        visuals.bg_stroke,
        egui::StrokeKind::Middle,
    );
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
            if increase {
                tr("Zoom in")
            } else {
                tr("Zoom out")
            },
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
        presets::PresetAvailability,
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
        let mut output = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                events,
                ..Default::default()
            },
            |ui| app.render_toolbar_mode(ui, &InsTheme::new(false)),
        );
        output.textures_delta.clear();
        output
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

    #[cfg(target_os = "linux")]
    #[test]
    fn wayland_toolbar_changes_layout_without_requesting_window_stacking() {
        let ctx = Context::default();
        crate::app_icon::use_wayland_window_fixture(&ctx);
        let mut app = Insta360App::disconnected(CameraAppState::default());

        let compact = ctx.run_pass(RawInput::default(), |ctx| app.enter_compact_mode(ctx));
        assert_eq!(app.state.ui_mode, UiMode::Toolbar);
        let commands = &compact.viewport_output[&ViewportId::ROOT].commands;
        assert!(commands.contains(&ViewportCommand::InnerSize(COMPACT_SIZE)));
        assert!(!commands
            .iter()
            .any(|command| matches!(command, ViewportCommand::WindowLevel(_))));
        compact.drop_without_applying_deltas();

        let full = ctx.run_pass(RawInput::default(), |ctx| app.leave_compact_mode(ctx));
        assert_eq!(app.state.ui_mode, UiMode::MainWindow);
        assert!(!full.viewport_output[&ViewportId::ROOT]
            .commands
            .iter()
            .any(|command| matches!(command, ViewportCommand::WindowLevel(_))));
        full.drop_without_applying_deltas();
    }

    #[test]
    fn preview_wakes_once_for_the_latest_frame_and_idle_toolbar_skips_video() {
        use eframe::App;
        use std::sync::mpsc;

        let ctx = Context::default();
        crate::theme::configure(&ctx);
        let mut app = Insta360App::disconnected(CameraAppState::default());
        app.state.recording_microphone = false;
        app.video_engine = VideoPreviewEngine::live_fixture(app.controller.camera_info()).0;
        let (wake, requests) = mpsc::channel();
        ctx.set_repaint_observer(move |request| {
            if request.delay < Duration::from_millis(1) {
                wake.send(()).unwrap();
            }
        });
        let draw = |app: &mut Insta360App| {
            let mut frame = eframe::Frame::_new_kittest();
            let output = ctx.run_ui(RawInput::default(), |ui| {
                app.logic(ui.ctx(), &mut frame);
                app.ui(ui, &mut frame);
            });
            let delay = output.viewport_output[&ViewportId::ROOT].repaint_delay;
            let uploads: Vec<_> = output
                .textures_delta
                .set
                .iter()
                .filter(|(id, _)| **id != egui::TextureId::default())
                .flat_map(|(_, changes)| changes.iter().map(|delta| delta.image.resolution()))
                .collect();
            output.drop_without_applying_deltas();
            // Count only wakes from the camera between passes.
            requests.try_iter().for_each(drop);
            (delay, uploads)
        };
        for _ in 0..5 {
            draw(&mut app);
        }
        app.video_engine.publish_fixture_frame(16, 8, 30);
        app.video_engine.publish_fixture_frame(32, 16, 60);
        assert_eq!(requests.try_iter().count(), 1);
        let (delay, uploads) = draw(&mut app);
        assert_eq!(uploads, [[32, 16]]);
        assert!(
            delay >= Duration::from_millis(100),
            "redundant redraw: {delay:?}"
        );

        app.enter_compact_mode(&ctx);
        for _ in 0..5 {
            draw(&mut app);
        }
        let (delay, _) = draw(&mut app);
        assert!((Duration::from_millis(200)..=Duration::from_millis(500)).contains(&delay));
        for _ in 0..60 {
            app.video_engine.publish_fixture_frame(32, 16, 60);
        }
        assert_eq!(requests.try_iter().count(), 0);
        app.video_engine.publish_fixture_frame(16, 32, 30);
        assert_eq!(requests.try_iter().count(), 1, "missed rotation");
        app.state.nudge_stop_at = Some(Instant::now() + Duration::from_millis(120));
        let (delay, uploads) = draw(&mut app);
        assert!(uploads.is_empty());
        assert!(delay <= Duration::from_millis(120), "delayed gimbal stop");
        app.state.nudge_stop_at = None;
        app.leave_compact_mode(&ctx);
        assert_eq!(draw(&mut app).1, [[16, 32]]);
        app.video_engine.publish_fixture_frame(16, 32, 30);
        assert_eq!(requests.try_iter().count(), 1);
    }

    #[test]
    fn compact_recording_controls_remain_reachable_without_usb_controls() {
        let ctx = Context::default();
        crate::theme::configure(&ctx);
        let mut app = Insta360App::disconnected(CameraAppState::default());
        app.state.ui_mode = UiMode::Toolbar;
        app.state.preparing_recording = true;
        frame(&mut app, &ctx, COMPACT_MIN, None);
        activate(&mut app, &ctx, COMPACT_MIN, "Cancel recording setup");
        assert!(!app.state.preparing_recording);

        app.state.is_recording = true;
        for size in [COMPACT_SIZE, COMPACT_MIN] {
            let output = frame(&mut app, &ctx, size, None);
            for label in ["00:00", "Stop recording"] {
                assert!(output.shapes.iter().any(|entry| {
                    matches!(&entry.shape, egui::Shape::Text(text)
                        if text.galley.text() == label
                            && entry.clip_rect.contains_rect(text.visual_bounding_rect()))
                }), "missing or clipped {label} at {size:?}");
            }
        }
    }

    #[test]
    fn keyboard_controls_reach_the_camera_and_restore_the_window() {
        for size in [COMPACT_SIZE, vec2(320.0, 145.0)] {
            let model = open_360_link_protocol::CameraModel::Link2;
            let mut app = Insta360App {
                state: CameraAppState::default(),
                controller: Insta360CameraController::new(GuiTransport::Mock(
                    MockCameraTransport::new(model),
                )),
                video_engine: VideoPreviewEngine::idle(),
                selected_device: DeviceSelection::Simulate(model),
                connected_cameras: vec![],
                startup: Default::default(),
            };
            app.state.ptz_presets.availability = PresetAvailability::Ready;
            let ctx = Context::default();
            crate::theme::configure(&ctx);
            let original_size = vec2(991.0, 611.0);
            ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, original_size)),
                    ..Default::default()
                },
                |ui| app.enter_compact_mode(ui.ctx()),
            )
            .drop_without_applying_deltas();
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
