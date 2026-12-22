#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod capture_status;
mod compact;
mod device_state;
mod format_picker;
mod formats;
mod framing;
#[cfg(not(target_arch = "wasm32"))]
mod rotation;
mod global_hotkeys;
mod image_adjustments;
mod image_profiles;
mod locale;
#[cfg(target_arch = "wasm32")]
mod browser;

mod clock {
    #[cfg(not(target_arch = "wasm32"))]
    pub use std::time::Instant;
    #[cfg(target_arch = "wasm32")]
    pub use web_time::Instant;
}
mod presets;
mod right_panel;
mod shortcut_actions;
mod shortcuts;
#[cfg(not(target_arch = "wasm32"))]
mod startup;
#[cfg(target_arch = "wasm32")]
use browser::startup;
mod state;
#[cfg(not(target_arch = "wasm32"))]
mod store_lock;
mod theme;
mod transport;
#[cfg(not(target_arch = "wasm32"))]
mod video_engine;
#[cfg(target_arch = "wasm32")]
use browser::video as video_engine;
mod wheel_zoom;
mod workspace;
mod workspace_controls;

#[cfg(not(target_arch = "wasm32"))]
mod app_icon;
mod preference_file;
mod settings;

use std::time::Duration;
use crate::clock::Instant;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Stroke, StrokeKind, Vec2,
};
use open_360_link_protocol::{
    CameraModel, DiscoveredCamera, Insta360CameraController,
    MockCameraTransport, VideoMode, VideoModeAuxData,
};

#[cfg(not(target_arch = "wasm32"))]
use crate::app_icon::AppIcon;
use crate::locale::{tr, tr_format};
#[cfg(not(target_arch = "wasm32"))]
use crate::preference_file::LocalPreference;
use crate::state::{CameraAppState, RightSidebarTab, ToolbarPopup, UiMode};
use crate::theme::InsTheme;
use crate::transport::{DeviceSelection, GuiTransport};
use crate::video_engine::VideoPreviewEngine;

#[cfg(target_arch = "wasm32")]
fn simulators_visible() -> bool {
    true
}

#[cfg(not(target_arch = "wasm32"))]
fn simulators_visible() -> bool {
    std::env::var("INSTA360_SIMULATOR")
            .is_ok_and(|value| value == "1" || value.eq_ignore_ascii_case("true"))
}

struct ActiveCameraCommands {
    moving: bool,
    editing_tracking_zones: bool,
}

impl ActiveCameraCommands {
    fn finish(self, outgoing: &Insta360CameraController<GuiTransport>) {
        if self.moving {
            let _ = outgoing.stop_pantilt_relative();
        }
        if self.editing_tracking_zones {
            let _ = outgoing.exit_track_forbidden_area_setting();
        }
    }
}

/// Top-level application struct for Insta360 Link Controller.
pub struct Insta360App {
    state: CameraAppState,
    controller: Insta360CameraController<GuiTransport>,
    video_engine: VideoPreviewEngine,
    connected_cameras: Vec<DiscoveredCamera>,
    selected_device: DeviceSelection,
    startup: startup::Discovery,
}

impl Insta360App {
    #[cfg(not(target_arch = "wasm32"))]
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut app = Self::disconnected(CameraAppState::load());
        app_icon::init_window_chrome(cc);
        app.begin_discovery(&cc.egui_ctx);
        app
    }

    fn disconnected(state: CameraAppState) -> Self {
        let model = CameraModel::Link2;
        Self {
            state,
            controller: Insta360CameraController::new(GuiTransport::Mock(MockCameraTransport::new(model))),
            video_engine: VideoPreviewEngine::idle(),
            connected_cameras: Vec::new(),
            selected_device: DeviceSelection::Simulate(model),
            startup: Default::default(),
        }
    }

    fn begin_discovery(&mut self, ctx: &egui::Context) {
        let preferred = match &self.selected_device {
            DeviceSelection::Usb(camera) => Some(camera.clone()),
            DeviceSelection::Simulate(_) => None,
        };
        self.discover_camera(ctx, preferred);
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn prepare_format_picker(&mut self, ctx: &egui::Context, opening: bool) {
        if let DeviceSelection::Usb(camera) = &self.selected_device {
            self.video_engine.prepare_format_catalog(
                camera,
                &self.connected_cameras,
                (self.state.vertical_resolution_mode, self.state.low_resolution_mode),
                opening,
                ctx,
            );
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn prepare_format_picker(&mut self, _: &egui::Context, _: bool) {}

    fn commit_preview_format(&mut self, selected: formats::CaptureFormat) {
        self.state.format_preset = selected;
        if matches!(self.selected_device, DeviceSelection::Usb(_)) && !self.state.stream_initialized {
            // While the camera is paused or busy the live-settings save loop
            // hasn't started. Persist only this explicit edit on the last snapshot.
            let mut saved = self.state.last_saved_settings.clone()
                .unwrap_or_else(|| self.state.to_persisted());
            saved.format_preset = selected;
            #[cfg(target_os = "macos")]
            {
                saved.lock_video_format = self.state.lock_video_format;
            }
            saved.save();
            self.state.last_saved_settings = Some(saved);
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn auto_select_insta360_video_feed(&mut self) {
        let (w, h) = self.state.format_preset.dimensions();
        let fps = self.state.format_preset.fps();
        if !self.state.preview_open {
            return;
        }
        #[cfg(target_os = "macos")]
        self.video_engine.set_format_lock(self.state.lock_video_format);
        self.video_engine
            .set_capture_format(w as usize, h as usize, fps);

        let DeviceSelection::Usb(selected) = &self.selected_device else { return };
        let candidate = self
            .video_engine
            .capture_device_for(selected, &self.connected_cameras)
            .map(str::to_owned);
        if let Some(dev_name) = candidate {
            if self.video_engine.active_capture_device() != Some(&dev_name)
                || matches!(self.video_engine.capture_status(), video_engine::CaptureStatus::Failed(_) | video_engine::CaptureStatus::Idle)
            {
                self.video_engine.start_physical_capture(&dev_name);
            }
        } else {
            self.video_engine.stop_physical_capture();
        }
    }

    fn switch_to_simulator(&mut self, model: CameraModel) {
        self.startup.cancel();
        self.clear_camera_interaction().finish(&self.controller);
        self.controller = Insta360CameraController::new(GuiTransport::Mock(MockCameraTransport::new(model)));
        self.selected_device = DeviceSelection::Simulate(model);
        #[cfg(not(target_arch = "wasm32"))]
        self.video_engine.stop_physical_capture();
        self.sync_device_info();
        self.connect_presets();
        if simulators_visible() {
            self.state.show_toast(
                tr_format!(
                    "Switched to {} simulator",
                    "Выбран симулятор {}",
                    model.display_name()
                ),
                false,
            );
        }
    }

    fn clear_camera_interaction(&mut self) -> ActiveCameraCommands {
        #[cfg(not(target_arch = "wasm32"))]
        self.video_engine.invalidate_format_catalog();
        self.state.preparing_recording = false;
        let active = ActiveCameraCommands {
            moving: self.state.last_ptz_cmd != (0, 0, 0, 0) || self.state.nudge_stop_at.is_some(),
            editing_tracking_zones: self.state.show_pause_track_overlay,
        };
        self.state.stream_initialized = false;
        self.state.preview_drag = None;
        self.state.zoom_wheel.reset();
        self.state.pending_ptz_restore = None;
        self.state.nudge_stop_at = None;
        self.state.last_ptz_cmd = (0, 0, 0, 0);
        self.state.last_ptz_send_time = None;
        self.state.joystick_dragging = false;
        self.state.ready_auto_track = false;
        self.state.last_track_poll = None;
        self.state.tracked_targets.clear();
        self.state.cancel_framing_restore();
        self.state.show_factory_reset_pop = false;
        self.state.show_deskview_pitch_pop = false;
        self.state.show_pause_track_overlay = false;
        active
    }

    fn sync_device_info(&mut self) {
        let (info, apply) = device_state::read(&self.controller);
        self.state.device_info = info;
        apply(&mut self.state);
    }

    fn connect_presets(&mut self) {
        self.state.ptz_presets.connect(
            &self.controller,
            !self.controller.transport().is_mock() || simulators_visible(),
            &self.state.device_info.serial_number,
        );
    }

    fn sync_recalled_preset(&mut self, ctx: &egui::Context) {
        if !self.state.can_recall_position() {
            self.state.cancel_framing_restore();
            return;
        }
        let now = Instant::now();
        match self.state.ptz_presets.poll_recall(&self.controller, now) {
            Ok(Some((pan, tilt, zoom))) => {
                #[cfg(not(target_arch = "wasm32"))]
                {
                    self.state.rotation = Default::default();
                }
                self.state.pan_deg = (pan as f32 / 3600.0).clamp(-130.0, 130.0);
                self.state.tilt_deg = (tilt as f32 / 3600.0).clamp(-90.0, 90.0);
                self.state.zoom_x = (zoom as f32 / 100.0).clamp(1.0, 4.0);
            }
            Ok(None) => {}
            Err(message) => self.state.show_toast(message, true),
        }
        if let Some(at) = self.state.ptz_presets.readback_at() {
            ctx.request_repaint_after(at.saturating_duration_since(now));
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn preset_preview_available(&self) -> bool {
        if !self.state.preview_open {
            return false;
        }
        match &self.selected_device {
            DeviceSelection::Simulate(_) => false,
            DeviceSelection::Usb(camera) => self
                .video_engine
                .capture_device_for(camera, &self.connected_cameras)
                .is_some_and(|source| self.video_engine.latest_frame_from(source)),
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn preset_preview_available(&self) -> bool {
        self.state.preview_open
    }

    fn sync_camera_position(&mut self, now: Instant) {
        #[cfg(not(target_arch = "wasm32"))]
        let orientation = self.observe_rotation(now);

        if !self.state.stream_initialized
            || self.state.last_ptz_cmd != (0, 0, 0, 0)
            || self.state.pending_ptz_restore.is_some()
            || self.state.last_hw_sync.is_some_and(|last| {
                now.saturating_duration_since(last) < Duration::from_millis(500)
            })
        {
            return;
        }
        self.state.last_hw_sync = Some(now);
        // Never poll pan/tilt during tracking, including tracking started via a gesture.
        if self.state.ready_auto_track {
            return;
        }
        let Ok((mode, _)) = self.controller.get_video_mode() else {
            return;
        };
        if mode != self.state.video_mode {
            self.state.video_mode = mode;
            if mode == VideoMode::Normal {
                self.state.tracked_targets.clear();
            }
        }
        if mode != VideoMode::Normal {
            #[cfg(not(target_arch = "wasm32"))]
            {
                self.state.rotation = Default::default();
            }
            return;
        }
        if let Ok((pan, tilt)) = self.controller.get_pantilt_absolute() {
            self.state.pan_deg = (pan as f32 / 3600.).clamp(-130., 130.);
            self.state.tilt_deg = (tilt as f32 / 3600.).clamp(-90., 90.);
            #[cfg(not(target_arch = "wasm32"))]
            if let Some(portrait) = orientation {
                self.sync_rotation(now, portrait, pan, tilt);
            }
        }
    }

    fn set_video_mode(&mut self, target_mode: VideoMode) {
        self.state.cancel_framing_restore();
        let prev_mode = self.state.video_mode;
        let mode_to_set = if self.state.video_mode == target_mode {
            VideoMode::Normal
        } else {
            target_mode
        };

        if mode_to_set == VideoMode::AutoTracking {
            // `Webcam::CameraInsta::autoTrackClicked` (`0x10006c400`) ->
            // `onHandleVideoModeChangeEvent` (`0x10005a400`..`0x10005a4cc`) -> `readyAutoTrack` (`0x10006c8c8`):
            // 1. If the camera was in a non-Normal mode (`>= 2`: Whiteboard, Overhead, DeskView),
            //    first exit to `VideoMode::Normal` (`0`) so `GetTrackObjLists` (`XU1 0x14`) runs.
            // 2. Do NOT send `SetTrackObj(0.5, 0.5)` or `SetVideoMode(AutoTracking)` before
            //    `GetTrackObjLists` detects a person — doing so aborts firmware person detection!
            // 3. Start the 200ms `ready_auto_track` polling loop (`SetCheckTrack(true)`).
            if prev_mode != VideoMode::Normal && prev_mode != VideoMode::AutoTracking {
                if let Err(error) = self
                    .controller
                    .set_video_mode_raw(VideoMode::Normal, &VideoModeAuxData::default())
                {
                    self.state.show_toast(
                        tr_format!(
                            "Could not enable AI Tracking: {error}",
                            "Не удалось включить слежение: {error}"
                        ),
                        true,
                    );
                    return;
                }
            }
            self.state.video_mode = VideoMode::AutoTracking;
            self.state.ready_auto_track = true;
            self.state.last_track_poll = Some(Instant::now());
            self.state.show_toast(
                tr("AI Tracking ready — looking for person (or click on video to lock target)"),
                false,
            );
            return;
        }

        let mut aux = VideoModeAuxData::default();
        if mode_to_set == VideoMode::DeskView {
            aux.pitch = self.state.deskview_pitch;
        }
        if let Err(error) = self.controller.set_video_mode_raw(mode_to_set, &aux) {
            self.state.show_toast(
                tr_format!(
                    "Could not change framing mode: {error}",
                    "Не удалось изменить режим кадрирования: {error}"
                ),
                true,
            );
            return;
        }
        self.state.ready_auto_track = false;
        self.state.tracked_targets.clear();
        self.state.video_mode = mode_to_set;
        self.state.last_hw_sync = Some(Instant::now() + Duration::from_millis(700));
        if (prev_mode == VideoMode::DeskView || prev_mode == VideoMode::OverheadShot)
            && mode_to_set == VideoMode::Normal
        {
            self.state.set_manual_zoom(&self.controller, self.state.zoom_x);
            self.state.pending_ptz_restore = Some((
                Instant::now() + Duration::from_millis(800),
                (self.state.pan_deg * 3600.0_f32) as i32,
                (self.state.tilt_deg * 3600.0_f32) as i32,
            ));
        }
    }

    fn render_preview_area(&mut self, ui: &mut egui::Ui, theme: &InsTheme) {
        let available = ui.available_size();
        let texture = if self.state.preview_open {
            self.video_engine.render_frame(ui.ctx(), &self.state)
        } else {
            None
        };
        #[cfg(not(target_arch = "wasm32"))]
        let aspect = texture
            .as_ref()
            .map(|texture| {
                let [width, height] = texture.resolution();
                width as f32 / height.max(1) as f32
            })
            .unwrap_or(16.0 / 9.0);
        #[cfg(target_arch = "wasm32")]
        let aspect = {
            let format = self.state.format_preset;
            format.width as f32 / format.height as f32
        };
        let (stage, _) = ui.allocate_exact_size(available, egui::Sense::hover());
        let video_rect = workspace_controls::fit_frame(stage, aspect);
        let Some(texture) = texture else {
            self.empty_preview(ui, video_rect, theme);
            return;
        };
        let image = egui::Image::from_texture(&texture).corner_radius(8.);
        #[cfg(target_arch = "wasm32")]
        let image = image.uv(self.video_engine.uv());
        image.paint_at(ui, video_rect);

        // Mouse interaction response on video rect
        if !self.has_camera_controls() {
            return;
        }
        let video_response = ui.interact(
            video_rect,
            ui.scope_id().with("video_canvas"),
            egui::Sense::click_and_drag(),
        );

        if video_response.hovered() {
            let steps = ui.input(|input| self.state.zoom_wheel.steps(&input.events));
            if steps != 0 {
                let zoom = (self.state.zoom_x + 0.1 * steps as f32).clamp(1.0, 4.0);
                if zoom != self.state.zoom_x {
                    self.state.set_manual_zoom(&self.controller, zoom);
                }
            }
        } else {
            self.state.zoom_wheel.reset();
        }

        framing::handle_drag(&video_response, video_rect, &mut self.state, &self.controller);

        // AI Tracking bounding boxes (`personRect`, normalized 0..10000 in hardware `UvcRect`)
        if self.state.video_mode == VideoMode::AutoTracking
            || self.state.video_mode == VideoMode::AutoFraming
        {
            let mut newly_selected = None;
            for target in &self.state.tracked_targets {
                let norm_x = (target.x as f32 / 10000.0_f32).clamp(0.0_f32, 1.0_f32);
                let norm_y = (target.y as f32 / 10000.0_f32).clamp(0.0_f32, 1.0_f32);
                let norm_w = (target.width as f32 / 10000.0_f32).clamp(0.02_f32, 1.0_f32);
                let norm_h = (target.height as f32 / 10000.0_f32).clamp(0.02_f32, 1.0_f32);

                let box_rect = Rect::from_min_size(
                    Pos2::new(
                        video_rect.min.x + norm_x * video_rect.width(),
                        video_rect.min.y + norm_y * video_rect.height(),
                    ),
                    Vec2::new(norm_w * video_rect.width(), norm_h * video_rect.height()),
                );

                let is_selected = target.track_id == self.state.selected_target_id;
                let stroke_color = if is_selected {
                    theme.brand_green
                } else {
                    theme.text03
                };

                ui.painter().rect_stroke(
                    box_rect,
                    CornerRadius::same(4),
                    Stroke::new(2.0_f32, stroke_color),
                    StrokeKind::Middle,
                );

                if video_response.clicked() {
                    if let Some(pos) = video_response.interact_pointer_pos() {
                        if box_rect.contains(pos) {
                            newly_selected = Some(*target);
                        }
                    }
                }
            }

            if let Some(selected_target) = newly_selected {
                let _ = self.controller.select_track_object(&selected_target);
                self.state.selected_target_id = selected_target.track_id;
                self.state.ready_auto_track = false;
                self.state.tracked_targets.clear();
                let _ = self
                    .controller
                    .set_video_mode_raw(VideoMode::AutoTracking, &VideoModeAuxData::default());
                self.state
                    .show_toast(tr("AI Tracking locked onto selected target"), false);
            } else if video_response.clicked() && self.state.ready_auto_track {
                if let Some(pos) = video_response.interact_pointer_pos() {
                    let norm_x =
                        ((pos.x - video_rect.min.x) / video_rect.width()).clamp(0.05_f32, 0.95_f32);
                    let norm_y =
                        ((pos.y - video_rect.min.y) / video_rect.height()).clamp(0.05_f32, 0.95_f32);
                    let _ = self
                        .controller
                        .select_track_object_norm(norm_x, norm_y, 0.0_f32, 0.0_f32);
                    self.state.ready_auto_track = false;
                    self.state.tracked_targets.clear();
                    let _ = self
                        .controller
                        .set_video_mode_raw(VideoMode::AutoTracking, &VideoModeAuxData::default());
                    self.state
                        .show_toast(tr("AI Tracking locked onto selected target"), false);
                }
            }
        }

        // Smart Whiteboard 4-Corner Overlay (SmartWhiteBoardBox.qml)
        if self.state.video_mode == VideoMode::SmartWhiteBoard {
            let corner_screen: Vec<Pos2> = self
                .state
                .whiteboard_corners
                .iter()
                .map(|c| {
                    Pos2::new(
                        video_rect.min.x + c.x * video_rect.width(),
                        video_rect.min.y + c.y * video_rect.height(),
                    )
                })
                .collect();

            // Draw bounding polygon edges
            for i in 0..4 {
                let p1 = corner_screen[i];
                let p2 = corner_screen[(i + 1) % 4];
                ui.painter().line_segment([p1, p2], Stroke::new(2.0_f32, theme.brand_green));
            }

            // Draggable corner handles
            for (i, corner) in self.state.whiteboard_corners.iter_mut().enumerate() {
                let p = corner_screen[i];
                let handle_rect = Rect::from_center_size(p, Vec2::new(16.0_f32, 16.0_f32));
                let handle_resp = ui.interact(
                    handle_rect,
                    ui.scope_id().with(("wb_corner", i)),
                    egui::Sense::drag(),
                );

                if handle_resp.dragged() {
                    let d = handle_resp.drag_delta();
                    corner.x = (corner.x + d.x / video_rect.width()).clamp(0.0_f32, 1.0_f32);
                    corner.y = (corner.y + d.y / video_rect.height()).clamp(0.0_f32, 1.0_f32);
                }

                ui.painter().circle_filled(p, 6.0_f32, theme.brand_green);
                ui.painter().circle_stroke(p, 6.0_f32, Stroke::new(2.0_f32, Color32::WHITE));
            }

            // Floating bottom pill for whiteboard controls
            let pill_rect = Rect::from_center_size(
                Pos2::new(video_rect.center().x, video_rect.max.y - 32.0_f32),
                Vec2::new(320.0_f32, 38.0_f32),
            );
            ui.painter().rect_filled(
                pill_rect,
                CornerRadius::same(19),
                Color32::from_rgba_unmultiplied(20, 26, 36, 230),
            );
            ui.painter().rect_stroke(
                pill_rect,
                CornerRadius::same(19),
                Stroke::new(1.0_f32, theme.border01),
                StrokeKind::Middle,
            );

            ui.scope_builder(egui::UiBuilder::new().max_rect(pill_rect), |ui| {
                ui.horizontal_centered(|ui| {
                    if ui.button(tr("Rescan")).clicked() {
                        self.state.whiteboard_corners = [
                            Pos2::new(0.18_f32, 0.16_f32),
                            Pos2::new(0.82_f32, 0.16_f32),
                            Pos2::new(0.82_f32, 0.78_f32),
                            Pos2::new(0.18_f32, 0.78_f32),
                        ];
                        self.state
                            .show_toast(tr("Rescanning whiteboard corners..."), false);
                    }
                    if ui.button(tr("Manual Adjustment")).clicked() {
                        self.state.show_toast(
                            tr("Drag corner handles to adjust whiteboard bounds"),
                            false,
                        );
                    }
                    if ui
                        .button(RichText::new(tr("Exit")).color(theme.error))
                        .clicked()
                    {
                        self.set_video_mode(VideoMode::Normal);
                    }
                });
            });
        }

        // Pause-Track Area Overlay (TrackForbiddenAreaSetting.qml)
        if self.state.show_pause_track_overlay {
            // Render exclusion zones
            for (idx, area) in self.state.forbidden_areas.iter().enumerate() {
                if !area.enabled {
                    continue;
                }
                let norm_x_min = ((area.pan_min + 350) as f32 / 700.0_f32).clamp(0.0_f32, 1.0_f32);
                let norm_x_max = ((area.pan_max + 350) as f32 / 700.0_f32).clamp(0.0_f32, 1.0_f32);
                let norm_y_min = ((200 - area.tilt_max) as f32 / 400.0_f32).clamp(0.0_f32, 1.0_f32);
                let norm_y_max = ((200 - area.tilt_min) as f32 / 400.0_f32).clamp(0.0_f32, 1.0_f32);

                let z_rect = Rect::from_min_max(
                    Pos2::new(video_rect.min.x + norm_x_min * video_rect.width(), video_rect.min.y + norm_y_min * video_rect.height()),
                    Pos2::new(video_rect.min.x + norm_x_max * video_rect.width(), video_rect.min.y + norm_y_max * video_rect.height()),
                );

                ui.painter().rect_filled(
                    z_rect,
                    CornerRadius::same(4),
                    Color32::from_rgba_unmultiplied(239, 68, 68, 60),
                );
                ui.painter().rect_stroke(
                    z_rect,
                    CornerRadius::same(4),
                    Stroke::new(1.5_f32, Color32::from_rgb(239, 68, 68)),
                    StrokeKind::Middle,
                );
                ui.painter().text(
                    z_rect.center(),
                    Align2::CENTER_CENTER,
                    tr_format!("Zone {}", "Зона {}", idx + 1),
                    FontId::proportional(13.0_f32),
                    Color32::WHITE,
                );
            }

            // Floating header control bar
            let header_rect = Rect::from_center_size(
                Pos2::new(video_rect.center().x, video_rect.min.y + 32.0_f32),
                Vec2::new((video_rect.width() * 0.85_f32).min(540.0_f32), 44.0_f32),
            );
            ui.painter().rect_filled(
                header_rect,
                CornerRadius::same(8),
                Color32::from_rgba_unmultiplied(20, 26, 36, 235),
            );
            ui.painter().rect_stroke(
                header_rect,
                CornerRadius::same(8),
                Stroke::new(1.0_f32, theme.border01),
                StrokeKind::Middle,
            );

            ui.scope_builder(egui::UiBuilder::new().max_rect(header_rect), |ui| {
                ui.horizontal_centered(|ui| {
                    ui.label(
                        RichText::new(tr("Pause-Track Areas"))
                            .strong()
                            .color(theme.text01),
                    );
                    ui.separator();
                    for i in 0..4 {
                        let active = self.state.forbidden_areas[i].enabled;
                        let btn =
                            ui.selectable_label(active, tr_format!("Zone {}", "Зона {}", i + 1));
                        if btn.clicked() {
                            self.state.forbidden_areas[i].enabled = !active;
                        }
                    }
                    ui.separator();
                    if ui.button(tr("Clear all")).clicked() {
                        for a in &mut self.state.forbidden_areas {
                            a.enabled = false;
                        }
                    }
                    if ui
                        .button(RichText::new(tr("Done")).color(theme.brand_green).strong())
                        .clicked()
                    {
                        let _ = self
                            .controller
                            .set_track_forbidden_areas(&self.state.forbidden_areas);
                        let _ = self.controller.exit_track_forbidden_area_setting();
                        self.state.show_pause_track_overlay = false;
                    }
                });
            });
        }

    }

    fn render_modals(&mut self, ctx: &egui::Context, theme: &InsTheme) {
        if self.state.show_preferences {
            let connected = self.has_camera_controls() && matches!(self.selected_device, DeviceSelection::Usb(_));
            #[cfg(not(target_arch = "wasm32"))]
            if settings::take_encoder_retry(ctx) {
                self.video_engine.retry_failed_encoder(video_engine::RecordingCodec::Hevc);
            }
            let recording_options = || {
                #[cfg(not(target_arch = "wasm32"))]
                {
                    (
                        self.video_engine.encoder_availability(video_engine::RecordingCodec::Hevc, ctx),
                        self.video_engine.microphone_devices(ctx),
                    )
                }
            };
            if settings::show(ctx, &mut self.state, connected, theme, recording_options) {
                let message = match self.controller.switch_msc_readonly_class() {
                    Ok(()) => tr("Camera is restarting in USB log mode.").to_owned(),
                    Err(error) => tr_format!(
                        "Could not enter USB log mode: {error}",
                        "Не удалось включить режим USB-журналов: {error}"
                    ),
                };
                settings::set_notice(ctx, message);
            }
            return;
        }

        if self.state.show_factory_reset_pop {
            let modal = egui::Modal::new(egui::Id::unique("factory-reset"))
                .show(ctx, |ui| {
                    ui.heading(tr("Restore factory settings"));
                    ui.label(tr(
                        "Restore this camera's settings to their factory defaults?",
                    ));
                    ui.horizontal(|ui| {
                        if ui.button(tr("Cancel")).clicked() {
                            ui.close();
                        }
                        if ui
                            .button(RichText::new(tr("Restore settings")).color(theme.error))
                            .clicked()
                        {
                            ui.close();
                            match self.controller.restore_factory_settings(false) {
                                Ok(()) => {
                                    self.sync_device_info();
                                    self.connect_presets();
                                    self.state.show_toast(tr("Camera settings restored"), false);
                                }
                                Err(e) => self.state.show_toast(
                                    tr_format!(
                                        "Could not restore settings: {e}",
                                        "Не удалось восстановить настройки: {e}"
                                    ),
                                    true,
                                ),
                            }
                        }
                    });
                });
            self.state.show_factory_reset_pop = !modal.should_close();
        }

        if self.state.show_deskview_pitch_pop {
            let mut open = self.state.video_mode == VideoMode::DeskView;
            let mut done = false;
            egui::Window::new(tr("DeskView tilt"))
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .show(ctx, |ui| {
                    let mut degrees = f32::from(self.state.deskview_pitch) / 10.0;
                    if ui
                        .add(
                            egui::Slider::new(&mut degrees, -90.0..=0.0)
                                .text(tr("Pitch"))
                                .suffix("°"),
                        )
                        .changed()
                    {
                        let pitch = (degrees * 10.0).round() as i16;
                        let aux = VideoModeAuxData {
                            pitch,
                            ..Default::default()
                        };
                        match self
                            .controller
                            .set_video_mode_raw(VideoMode::DeskView, &aux)
                        {
                            Ok(()) => self.state.deskview_pitch = pitch,
                            Err(e) => self.state.show_toast(
                                tr_format!(
                                    "Could not adjust tilt: {e}",
                                    "Не удалось изменить наклон: {e}"
                                ),
                                true,
                            ),
                        }
                    }
                    done = ui.button(tr("Done")).clicked();
                });
            self.state.show_deskview_pitch_pop = open && !done;
        }
    }

    fn shortcuts_blocked(&self, ctx: &egui::Context) -> bool {
        let state = &self.state;
        let sidebar_visible = state.ui_mode == UiMode::MainWindow;
        state.show_preferences
            || state.show_factory_reset_pop
            || state.show_deskview_pitch_pop
            || state.show_pause_track_overlay
            || (sidebar_visible
                && state.preview_open
                && state.video_mode == VideoMode::SmartWhiteBoard)
            || state.toolbar_popup != ToolbarPopup::None
            || state.shortcut_capture.is_some()
            || (sidebar_visible
                && match state.right_tab {
                    RightSidebarTab::View => {
                        state.ptz_presets.rename.is_some()
                            || state.ptz_presets.confirm_delete.is_some()
                    }
                    RightSidebarTab::Effects => state.image_profiles.is_editing(),
                    RightSidebarTab::More => false,
                })
            || ctx.any_popup_open()
            || shortcuts::keyboard_editing(ctx)
    }

    fn dispatch_shortcuts(&mut self, ctx: &egui::Context, was_blocked: bool) {
        let blocked = was_blocked || self.shortcuts_blocked(ctx);
        for action in shortcuts::take_actions(ctx, &self.state.shortcut_bindings, blocked) {
            self.dispatch_shortcut(ctx, action);
        }
    }

    fn update_background_shortcuts(&mut self, ctx: &egui::Context) {
        let blocked = self.shortcuts_blocked(ctx);
        // A minimized or occluded window only runs App::logic. eframe updates raw
        // focus there, but leaves the last visible frame's keyboard events intact.
        let focused = ctx.input(|input| input.raw.focused);
        let bindings = &self.state.shortcut_bindings;
        let global = &mut self.state.global_hotkeys;
        global.update(ctx, bindings.background_enabled(), focused, blocked, bindings.iter());
        if !focused && !blocked {
            for action in global.take_actions() {
                self.dispatch_shortcut(ctx, action);
            }
        }
    }
}

impl eframe::App for Insta360App {
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.clear_camera_interaction().finish(&self.controller);
    }

    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        #[cfg(not(target_arch = "wasm32"))]
        self.poll_discovery(ctx);
        // Keep capture resolution and frame rate synced with selected format preset
        #[cfg(target_os = "macos")]
        self.video_engine.set_format_lock(self.state.lock_video_format);
        let (target_w, target_h) = self.state.format_preset.dimensions();
        let target_fps = self.state.format_preset.fps();
        self.video_engine
            .set_capture_format(target_w as usize, target_h as usize, target_fps);
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.video_engine.update_preview_microphone(
                self.state.recording_microphone,
                &self.state.microphone_source,
                ctx,
            );

            if let Some(result) = self.video_engine.poll_saved_screenshot() {
                match result {
                    Ok(path) => self.state.show_toast(format!("Saved {}", path.display()), false),
                    Err(message) => self.state.show_toast(message, true),
                }
            }
            self.poll_saved_recording();
            if self.state.is_recording && !self.video_engine.is_recording() {
                self.state.is_recording = false;
                self.state.recording_started = None;
            }
            self.poll_recording_preparation(ctx);
            if self.video_engine.is_saving_recording() || self.video_engine.is_saving_screenshot() {
                ctx.request_repaint_after(Duration::from_millis(100));
            }

            // Discovery wakes the UI itself. Only the capture worker needs frame polling.
            if self.state.preview_open && matches!(
                self.video_engine.capture_status(),
                video_engine::CaptureStatus::Starting | video_engine::CaptureStatus::Live { .. }
            ) {
                let repaint_ms = if self.video_engine.capture_fps() >= 50 {
                    16
                } else {
                    33
                };
                ctx.request_repaint_after(Duration::from_millis(repaint_ms));
            }

            // 1. One-time hardware initialization once the physical video stream is open and delivering frames
            if self.has_camera_controls() && self.video_engine.has_live_physical_frame() && !self.state.stream_initialized {
                self.state.stream_initialized = true;
                self.state.last_hw_sync = Some(Instant::now());
                self.state.last_saved_settings = Some(self.state.to_persisted());
            }

            // 1b. Persist app settings when modified
            if self.state.stream_initialized {
                let cur_persisted = self.state.to_persisted();
                if self.state.last_saved_settings.as_ref() != Some(&cur_persisted) {
                    cur_persisted.save();
                    self.state.last_saved_settings = Some(cur_persisted);
                }
            }
        }

        // 2. Auto-stop short PTZ directional nudges (`CameraInsta::addPanTilt` 100-120ms timer)
        if let Some(stop_at) = self.state.nudge_stop_at {
            let now = Instant::now();
            if now >= stop_at {
                if let Err(error) = self.controller.stop_pantilt_relative() {
                    self.state.show_toast(
                        tr_format!(
                            "Could not stop gimbal: {error}",
                            "Не удалось остановить подвес: {error}"
                        ),
                        true,
                    );
                }
                self.state.nudge_stop_at = None;
                self.state.last_ptz_cmd = (0, 0, 0, 0);
                if let Ok((pan_arc, tilt_arc)) = self.controller.get_pantilt_absolute() {
                    self.state.pan_deg = (pan_arc as f32 / 3600.0_f32).clamp(-130.0_f32, 130.0_f32);
                    self.state.tilt_deg = (tilt_arc as f32 / 3600.0_f32).clamp(-90.0_f32, 90.0_f32);
                }
            } else {
                ctx.request_repaint_after(stop_at - now);
            }
        }

        // 2b. Restore pre-DeskView / pre-Overhead PTZ angle once firmware finishes exiting mode
        if let Some((restore_at, pan_arc, tilt_arc)) = self.state.pending_ptz_restore {
            let now = Instant::now();
            if now >= restore_at {
                self.state.pending_ptz_restore = None;
                let _ = self.controller.set_pantilt_absolute(pan_arc, tilt_arc);
            } else {
                ctx.request_repaint_after(restore_at - now);
            }
        }

        // 3. Non-blocking AI Tracking target discovery (`onGetTrackObjectTimeOut` every 200ms)
        if self.state.ready_auto_track && self.state.video_mode == VideoMode::AutoTracking {
            #[cfg(target_arch = "wasm32")]
            ctx.request_repaint_after(Duration::from_millis(200));
            let should_poll = self
                .state
                .last_track_poll
                .map(|t| t.elapsed().as_millis() >= 200)
                .unwrap_or(true);
            if should_poll {
                self.state.last_track_poll = Some(Instant::now());
                if let Ok(rects) = self.controller.get_track_objects() {
                    if rects.len() == 1 {
                        // `gotRect` (`0x1000740e8`): single person detected -> immediately lock target,
                        // stop `checkTrack` (`SetCheckTrack(false)`), clear boxes, and enter `AutoTracking` (`1`)!
                        let r = &rects[0];
                        let cx = (((r.x as f32) + (r.width as f32) * 0.5_f32) / 10000.0_f32)
                            .clamp(0.05_f32, 0.95_f32);
                        let cy = (((r.y as f32) + (r.height as f32) * 0.5_f32) / 10000.0_f32)
                            .clamp(0.05_f32, 0.95_f32);
                        let _ = self.controller.select_track_object_norm(cx, cy, 0.0_f32, 0.0_f32);
                        #[cfg(not(target_arch = "wasm32"))]
                        std::thread::sleep(Duration::from_millis(30));
                        self.state.ready_auto_track = false;
                        self.state.tracked_targets.clear();
                        let _ = self.controller.set_video_mode_raw(
                            VideoMode::AutoTracking,
                            &VideoModeAuxData::default(),
                        );
                        self.state.last_hw_sync = Some(Instant::now() + Duration::from_millis(700));
                        self.state
                            .show_toast(tr("AI Tracking locked onto target"), false);
                    } else if rects.len() > 1 {
                        // `gotRect` (`0x100074164`): multiple people detected -> display target selection boxes!
                        self.state.tracked_targets = rects;
                    }
                }
            }
            if let Some(last_poll) = self
                .state
                .last_track_poll
                .filter(|_| self.state.ready_auto_track)
            {
                ctx.request_repaint_after(
                    (last_poll + Duration::from_millis(200))
                        .saturating_duration_since(Instant::now()),
                );
            }
        }

        if self.has_camera_controls() {
            self.state.ptz_presets.poll_confirmation(&self.controller, ctx);
            self.sync_recalled_preset(ctx);
        }

        self.sync_camera_position(Instant::now());
        self.update_background_shortcuts(ctx);
    }

    fn ui(&mut self, root_ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = root_ui.ctx();
        shortcuts::track_key_presses(ctx);
        let was_blocked = self.shortcuts_blocked(ctx);
        if !was_blocked && shortcuts::take_open_settings(ctx) {
            self.state.show_preferences = true;
        }
        let theme = self.state.appearance.palette(ctx);

        match self.state.ui_mode {
            UiMode::MainWindow => self.render_workspace(root_ui, &theme),
            UiMode::Toolbar => {
                // Compact Floating Toolbar Mode (Toolbar.qml)
                self.render_toolbar_mode(root_ui, &theme);
            }
        }

        if !self.state.show_preferences {
            self.render_notice(root_ui.ctx(), &theme);
        }
        self.render_modals(root_ui.ctx(), &theme);
        self.dispatch_shortcuts(root_ui.ctx(), was_blocked);
    }
}

#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> eframe::Result<()> {
    tracing_subscriber::fmt::init();
    let app_icon = AppIcon::load();

    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_app_id("open-360-link")
            .with_icon(app_icon.viewport_icon())
            .with_inner_size([1280., 800.])
            .with_min_inner_size([760., 500.])
            .with_title("Open 360 Link"),
        ..Default::default()
    };

    #[cfg(target_os = "windows")]
    let (native_options, attach_hotkeys) = global_hotkeys::with_windows_hook(native_options);

    eframe::run_native(
        "Open 360 Link",
        native_options,
        Box::new(move |cc| {
            theme::configure(&cc.egui_ctx);
            let mut app = Insta360App::new(cc);
            app.state.appearance = settings::Appearance::load();
            app.state.app_icon = app_icon;
            #[cfg(target_os = "windows")]
            attach_hotkeys(&mut app.state.global_hotkeys, &cc.egui_ctx);
            Ok(Box::new(app))
        }),
    )
}
