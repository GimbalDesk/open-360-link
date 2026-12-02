mod compact;
mod framing;
mod presets;
mod right_panel;
mod state;
mod theme;
mod transport;
mod video_engine;
mod workspace;
mod workspace_controls;

mod app_icon;
mod preference_file;
mod settings;

use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, Color32, FontId, Margin, Pos2, Rect, RichText, Rounding, Stroke, Vec2};
use open_360_link_protocol::{
    list_connected_cameras, CameraModel, DeviceInfo, DiscoveredCamera, Insta360CameraController,
    MockCameraTransport, NusbTransport, PowerLineFrequency, VideoMode, VideoModeAuxData,
};

use crate::app_icon::AppIcon;
use crate::preference_file::LocalPreference;
use crate::state::{
    CameraAppState, ToolbarPopup, UiMode, VideoFormatPreset,
};
use crate::theme::InsTheme;
use crate::transport::{DeviceSelection, GuiTransport};
use crate::video_engine::VideoPreviewEngine;

fn simulators_visible() -> bool {
    std::env::var("INSTA360_SIMULATOR")
            .is_ok_and(|value| value == "1" || value.eq_ignore_ascii_case("true"))
}

/// Top-level application struct for Insta360 Link Controller.
pub struct Insta360App {
    state: CameraAppState,
    controller: Insta360CameraController<GuiTransport>,
    video_engine: VideoPreviewEngine,
    connected_cameras: Vec<DiscoveredCamera>,
    selected_device: DeviceSelection,
}

impl Insta360App {
    pub fn new(_cc: &eframe::CreationContext<'_>) -> Self {
        // Enumerate physical USB cameras and OS video capture devices on startup
        let connected_cameras = list_connected_cameras().unwrap_or_default();
        let video_engine = VideoPreviewEngine::new();

        // Connect to physical USB camera if detected, otherwise default to simulator
        let (controller, selected_device) = if let Some(first_cam) = connected_cameras.first() {
            match NusbTransport::open_by_info(first_cam.clone()) {
                Ok(usb) => (
                    Insta360CameraController::new(GuiTransport::Usb(usb)),
                    DeviceSelection::Usb(first_cam.clone()),
                ),
                Err(_) => (
                    Insta360CameraController::new(GuiTransport::Mock(MockCameraTransport::new(
                        CameraModel::Link2,
                    ))),
                    DeviceSelection::Simulate(CameraModel::Link2),
                ),
            }
        } else {
            (
                Insta360CameraController::new(GuiTransport::Mock(MockCameraTransport::new(
                    CameraModel::Link2,
                ))),
                DeviceSelection::Simulate(CameraModel::Link2),
            )
        };

        let state = CameraAppState::load();
        let mut app = Self {
            state,
            controller,
            video_engine,
            connected_cameras,
            selected_device,
        };
        app.sync_device_info();
        app.connect_presets();
        if matches!(app.selected_device, DeviceSelection::Usb(_)) {
            app.auto_select_insta360_video_feed();
        }
        app
    }

    fn auto_select_insta360_video_feed(&mut self) {
        let (w, h) = self.state.format_preset.dimensions();
        let fps = self.state.format_preset.fps();
        if !self.state.preview_open {
            return;
        }
        self.video_engine
            .set_capture_format(w as usize, h as usize, fps);

        let candidate = self
            .video_engine
            .capture_device_for(self.controller.camera_info(), &self.connected_cameras)
            .map(str::to_owned);
        if let Some(dev_name) = candidate {
            self.video_engine.start_physical_capture(&dev_name);
        }
    }

    fn switch_camera(&mut self, selection: DeviceSelection) {
        match selection.clone() {
            DeviceSelection::Usb(cam) => match NusbTransport::open_by_info(cam.clone()) {
                Ok(transport) => {
                    self.cancel_camera_motion();
                    self.controller =
                        Insta360CameraController::new(GuiTransport::Usb(transport));
                    self.selected_device = selection;
                    self.state.stream_initialized = false;
                    self.video_engine.stop_physical_capture();
                    self.sync_device_info();
                    self.connect_presets();
                    self.auto_select_insta360_video_feed();
                    self.state
                        .show_toast(format!("Connected to USB device: {}", cam.name), false);
                }
                Err(e) => {
                    self.state
                        .show_toast(format!("Failed to open camera: {}", e), true);
                }
            },
            DeviceSelection::Simulate(model) => {
                let mock = MockCameraTransport::new(model);
                self.cancel_camera_motion();
                self.controller = Insta360CameraController::new(GuiTransport::Mock(mock));
                self.selected_device = selection;
                self.video_engine.stop_physical_capture();
                self.sync_device_info();
                self.connect_presets();
                self.state
                    .show_toast(format!("Switched to Simulator ({})", model.display_name()), false);
            }
        }
    }

    fn cancel_camera_motion(&mut self) {
        self.state.preview_drag = None;
        if self.state.last_ptz_cmd != (0, 0, 0, 0) || self.state.nudge_stop_at.is_some() {
            let _ = self.controller.stop_pantilt_relative();
        }
        self.state.pending_ptz_restore = None;
        self.state.nudge_stop_at = None;
        self.state.last_ptz_cmd = (0, 0, 0, 0);
        self.state.last_ptz_send_time = None;
        self.state.joystick_dragging = false;
        self.state.ready_auto_track = false;
        self.state.last_track_poll = None;
        self.state.tracked_targets.clear();
    }

    fn sync_device_info(&mut self) {
        self.state.device_info = self
            .controller
            .get_device_info()
            .unwrap_or_else(|_| DeviceInfo {
                device_name: self.controller.camera_info().name.clone(),
                firmware_version: String::new(),
                serial_number: String::new(),
            });
        if let Ok(ptz) = self.controller.get_ptz_version_and_angles() {
            self.state.pan_deg = (ptz.pan as f32 / 10.0_f32).clamp(-130.0_f32, 130.0_f32);
            self.state.tilt_deg = (ptz.tilt as f32 / 10.0_f32).clamp(-90.0_f32, 90.0_f32);
            self.state.zoom_x = (ptz.zoom as f32 / 100.0_f32).clamp(1.0_f32, 4.0_f32);
            self.state.ptz_info = ptz;
        }
        if let Ok(status) = self.controller.get_device_status() {
            self.state.device_status = status;
        }
        if let Ok((mode, _)) = self.controller.get_video_mode() {
            self.state.video_mode = mode;
        }
        if let Ok(b) = self.controller.get_brightness() {
            self.state.brightness = b.clamp(0, 100);
        }
        if let Ok(c) = self.controller.get_contrast() {
            self.state.contrast = c.clamp(0, 100);
        }
        if let Ok(s) = self.controller.get_saturation() {
            self.state.saturation = s.clamp(0, 100);
        }
        if let Ok(sh) = self.controller.get_sharpness() {
            self.state.sharpness = sh.clamp(0, 100);
        }
        if let Ok(wb_auto) = self.controller.get_auto_white_balance() {
            self.state.auto_white_balance = wb_auto;
        }
        if let Ok(wb) = self.controller.get_white_balance_temperature() {
            self.state.wb_kelvin = wb.clamp(2000, 10000);
        }
        if let Ok(ext) = self.controller.get_extend_function_status() {
            for (func, en) in ext {
                match func {
                    open_360_link_protocol::ExtendFunction::AiZoom => {
                        self.state.ai_zoom_enabled = en
                    }
                    open_360_link_protocol::ExtendFunction::AllGestures => {
                        self.state.enable_all_gestures = en
                    }
                    open_360_link_protocol::ExtendFunction::AutoTracking => {
                        self.state.enable_auto_tracking = en
                    }
                    open_360_link_protocol::ExtendFunction::SingleTapTracking => {
                        self.state.enable_single_tap_tracking = en
                    }
                    open_360_link_protocol::ExtendFunction::Hdr => self.state.hdr_enabled = en,
                    open_360_link_protocol::ExtendFunction::HorizontalMirror => {
                        self.state.horizontal_mirror = en
                    }
                    open_360_link_protocol::ExtendFunction::VerticalMirror => {
                        self.state.vertical_mirror = en
                    }
                    open_360_link_protocol::ExtendFunction::VerticalMode => {
                        self.state.vertical_resolution_mode = en
                    }
                    open_360_link_protocol::ExtendFunction::ForcedVertical => {
                        self.state.forced_vertical_lock = en
                    }
                    open_360_link_protocol::ExtendFunction::LowResolution => {
                        self.state.low_resolution_mode = en
                    }
                    open_360_link_protocol::ExtendFunction::SmartAdjustment => {
                        self.state.smart_adjustment = en
                    }
                    open_360_link_protocol::ExtendFunction::StartupParams => {
                        self.state.startup_params_enabled = en
                    }
                    open_360_link_protocol::ExtendFunction::UltimatePrivacyMode => {
                        self.state.ultimate_privacy = en
                    }
                    _ => {}
                }
            }
        }
        if let Ok(style) = self.controller.get_composition_style() {
            self.state.composition_style = style;
        }
        if let Ok(speed) = self.controller.get_track_speed() {
            self.state.track_speed = speed;
        }
        if let Ok(gestures) = self.controller.get_gesture_status() {
            for (g, en) in gestures {
                match g {
                    open_360_link_protocol::Gesture::Ok => self.state.use_gesture_ok = en,
                    open_360_link_protocol::Gesture::Palm => self.state.use_gesture_palm = en,
                    open_360_link_protocol::Gesture::LShape => self.state.use_gesture_l = en,
                    open_360_link_protocol::Gesture::VShape => self.state.use_gesture_v = en,
                    open_360_link_protocol::Gesture::Rock => self.state.use_gesture_rock = en,
                }
            }
        }
        if let Ok(ae) = self.controller.get_auto_exposure() {
            self.state.auto_exposure = ae;
        }
        if let Ok(ev) = self.controller.get_exposure_compensation() {
            self.state.ev_compensation = ev.clamp(-3.0_f32, 3.0_f32);
        }
        if let Ok(iso) = self.controller.get_iso() {
            if let Some(idx) = crate::state::ISO_LIST.iter().position(|&v| v == iso) {
                self.state.iso_index = idx;
            }
        }
        if let Ok(shutter) = self.controller.get_shutter_speed() {
            if let Some(idx) = crate::state::SHUTTER_DENOM_LIST
                .iter()
                .position(|&v| v == shutter)
            {
                self.state.shutter_index = idx;
            }
        }
        if let Ok(af) = self.controller.get_auto_focus() {
            self.state.auto_focus = af;
        }
        if let Ok(focus) = self.controller.get_focus() {
            self.state.manual_focus = focus.min(100);
        }
        if let Ok(pl) = self.controller.get_power_line_frequency() {
            self.state.anti_flicker = pl;
        }
        if let Ok(roll) = self.controller.get_roll() {
            self.state.roll_deg = (roll as f32 / 10.0_f32).clamp(-1.0_f32, 1.0_f32);
        }
        if let Ok(denoise) = self.controller.get_audio_noise_reduction() {
            self.state.audio_denoise = denoise;
        }
    }

    fn connect_presets(&mut self) {
        self.state.ptz_presets.connect(
            &self.controller,
            !self.controller.transport().is_mock() || simulators_visible(),
            &self.state.device_info.serial_number,
        );
    }

    fn sync_recalled_preset(&mut self, ctx: &egui::Context) {
        if self.state.video_mode != VideoMode::Normal
            || self.state.ready_auto_track
            || self.state.last_ptz_cmd != (0, 0, 0, 0)
            || self.state.pending_ptz_restore.is_some()
        {
            self.state.ptz_presets.cancel_recall();
            return;
        }
        let now = Instant::now();
        match self.state.ptz_presets.poll_recall(&self.controller, now) {
            Ok(Some((pan, tilt, zoom))) => {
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

    fn preset_preview_available(&self) -> bool {
        if !self.state.preview_open {
            return false;
        }
        match &self.selected_device {
            DeviceSelection::Simulate(_) => self.video_engine.latest_frame_from(None),
            DeviceSelection::Usb(camera) => self
                .video_engine
                .capture_device_for(camera, &self.connected_cameras)
                .is_some_and(|source| self.video_engine.latest_frame_from(Some(source))),
        }
    }

    fn set_video_mode(&mut self, target_mode: VideoMode) {
        self.state.ptz_presets.cancel_recall();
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
                let _ = self
                    .controller
                    .set_video_mode_raw(VideoMode::Normal, &VideoModeAuxData::default());
            }
            self.state.video_mode = VideoMode::AutoTracking;
            self.state.ready_auto_track = true;
            self.state.last_track_poll = Some(Instant::now());
            self.state.show_toast(
                "AI Tracking ready — looking for person (or click on video to lock target)",
                false,
            );
            return;
        }

        self.state.ready_auto_track = false;
        if mode_to_set == VideoMode::Normal {
            self.state.tracked_targets.clear();
        }
        self.state.video_mode = mode_to_set;

        let mut aux = VideoModeAuxData::default();
        if mode_to_set == VideoMode::DeskView {
            aux.pitch = self.state.deskview_pitch;
        }
        let _ = self.controller.set_video_mode_raw(mode_to_set, &aux);
        self.state.last_hw_sync = Some(Instant::now() + Duration::from_millis(700));
        if (prev_mode == VideoMode::DeskView || prev_mode == VideoMode::OverheadShot)
            && mode_to_set == VideoMode::Normal
        {
            self.state.apply_manual_zoom(&self.controller);
            self.state.pending_ptz_restore = Some((
                Instant::now() + Duration::from_millis(800),
                (self.state.pan_deg * 3600.0_f32) as i32,
                (self.state.tilt_deg * 3600.0_f32) as i32,
            ));
        }
    }

    fn render_preview_area(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, theme: &InsTheme) {
        let available = ui.available_size();
        let texture = if self.state.preview_open {
            self.video_engine.render_frame(ctx, &self.state)
        } else {
            None
        };
        let aspect = texture.as_ref().map(|texture| {
            let [width, height] = texture.size();
            width as f32 / height.max(1) as f32
        }).unwrap_or(16.0 / 9.0);
        let (stage, _) = ui.allocate_exact_size(available, egui::Sense::hover());
        let video_rect = workspace_controls::fit_frame(stage, aspect);
        let Some(texture) = texture else {
            self.empty_preview(ui, video_rect, theme);
            return;
        };
        egui::Image::from_texture(&texture).rounding(8.).paint_at(ui, video_rect);

        // Mouse interaction response on video rect
        let video_response = ui.interact(video_rect, ui.id().with("video_canvas"), egui::Sense::click_and_drag());

        // Interactive mouse wheel zoom (WheelHandler)
        if video_response.hovered() {
            let scroll_delta = ui.input(|i| i.raw_scroll_delta.y);
            if scroll_delta.abs() > 0.1_f32 {
                let zoom_change = if scroll_delta > 0.0_f32 { 0.1_f32 } else { -0.1_f32 };
                self.state.zoom_x = (self.state.zoom_x + zoom_change).clamp(1.0_f32, 4.0_f32);
                self.state.apply_manual_zoom(&self.controller);
            }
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
                    Rounding::same(4.0_f32),
                    Stroke::new(2.0_f32, stroke_color),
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
                self.state.show_toast("AI Tracking locked onto selected target", false);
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
                    self.state.show_toast("AI Tracking locked onto selected target", false);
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
                    ui.id().with(("wb_corner", i)),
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
            ui.painter().rect_filled(pill_rect, Rounding::same(19.0_f32), Color32::from_rgba_unmultiplied(20, 26, 36, 230));
            ui.painter().rect_stroke(pill_rect, Rounding::same(19.0_f32), Stroke::new(1.0_f32, theme.border01));

            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(pill_rect), |ui| {
                ui.horizontal_centered(|ui| {
                    if ui.button("Rescan").clicked() {
                        self.state.whiteboard_corners = [
                            Pos2::new(0.18_f32, 0.16_f32),
                            Pos2::new(0.82_f32, 0.16_f32),
                            Pos2::new(0.82_f32, 0.78_f32),
                            Pos2::new(0.18_f32, 0.78_f32),
                        ];
                        self.state.show_toast("Rescanning whiteboard corners...", false);
                    }
                    if ui.button("Manual Adjustment").clicked() {
                        self.state.show_toast("Drag corner handles to adjust whiteboard bounds", false);
                    }
                    if ui.button(RichText::new("Exit").color(theme.error)).clicked() {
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

                ui.painter().rect_filled(z_rect, Rounding::same(4.0_f32), Color32::from_rgba_unmultiplied(239, 68, 68, 60));
                ui.painter().rect_stroke(z_rect, Rounding::same(4.0_f32), Stroke::new(1.5_f32, Color32::from_rgb(239, 68, 68)));
                ui.painter().text(
                    z_rect.center(),
                    Align2::CENTER_CENTER,
                    format!("Zone {}", idx + 1),
                    FontId::proportional(13.0_f32),
                    Color32::WHITE,
                );
            }

            // Floating header control bar
            let header_rect = Rect::from_center_size(
                Pos2::new(video_rect.center().x, video_rect.min.y + 32.0_f32),
                Vec2::new((video_rect.width() * 0.85_f32).min(540.0_f32), 44.0_f32),
            );
            ui.painter().rect_filled(header_rect, Rounding::same(8.0_f32), Color32::from_rgba_unmultiplied(20, 26, 36, 235));
            ui.painter().rect_stroke(header_rect, Rounding::same(8.0_f32), Stroke::new(1.0_f32, theme.border01));

            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(header_rect), |ui| {
                ui.horizontal_centered(|ui| {
                    ui.label(RichText::new("Pause-Track Areas").strong().color(theme.text01));
                    ui.separator();
                    for i in 0..4 {
                        let active = self.state.forbidden_areas[i].enabled;
                        let btn = ui.selectable_label(active, format!("Zone {}", i + 1));
                        if btn.clicked() {
                            self.state.forbidden_areas[i].enabled = !active;
                        }
                    }
                    ui.separator();
                    if ui.button("Clear all").clicked() {
                        for a in &mut self.state.forbidden_areas {
                            a.enabled = false;
                        }
                    }
                    if ui.button(RichText::new("Done").color(theme.brand_green).strong()).clicked() {
                        let _ = self.controller.set_track_forbidden_areas(&self.state.forbidden_areas);
                        let _ = self.controller.exit_track_forbidden_area_setting();
                        self.state.show_pause_track_overlay = false;
                    }
                });
            });
        }

        // Toast Banner
        if let Some((msg, ts, is_err)) = &self.state.toast_message {
            if ts.elapsed().as_secs_f32() < 3.5_f32 {
                let toast_w = (msg.len() as f32 * 7.5_f32 + 48.0_f32).max(180.0_f32);
                let toast_rect = Rect::from_center_size(
                    Pos2::new(video_rect.center().x, video_rect.min.y + 26.0_f32),
                    Vec2::new(toast_w, 32.0_f32),
                );

                let badge_color = if *is_err { theme.error } else { theme.brand_green };
                ui.painter().rect_filled(
                    toast_rect,
                    Rounding::same(16.0_f32),
                    Color32::from_rgba_unmultiplied(18, 24, 34, 235),
                );
                ui.painter().rect_stroke(
                    toast_rect,
                    Rounding::same(16.0_f32),
                    Stroke::new(1.0_f32, badge_color),
                );

                ui.painter().text(
                    Pos2::new(toast_rect.min.x + 14.0_f32, toast_rect.center().y),
                    Align2::LEFT_CENTER,
                    if *is_err { "⚠" } else { "✓" },
                    FontId::proportional(14.0_f32),
                    badge_color,
                );
                ui.painter().text(
                    Pos2::new(toast_rect.min.x + 32.0_f32, toast_rect.center().y),
                    Align2::LEFT_CENTER,
                    msg,
                    FontId::proportional(12.5_f32),
                    theme.text01,
                );
            }
        }
    }

    fn render_modals(&mut self, ctx: &egui::Context, theme: &InsTheme) {
        if self.state.show_preferences {
            let connected = matches!(self.selected_device, DeviceSelection::Usb(_));
            if settings::show(ctx, &mut self.state, connected, theme) {
                let message = match self.controller.switch_msc_readonly_class() {
                    Ok(()) => "Camera is restarting in USB log mode.".to_owned(),
                    Err(error) => format!("Could not enter USB log mode: {error}"),
                };
                settings::set_notice(ctx, message);
            }
            return;
        }

        if self.state.show_factory_reset_pop {
            let mut open = true;
            let mut close = false;
            egui::Window::new("Restore factory settings")
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.label("Restore this camera's settings to their factory defaults?");
                    ui.horizontal(|ui| {
                        if ui.button("Cancel").clicked() {
                            close = true;
                        }
                        if ui
                            .button(RichText::new("Restore settings").color(theme.error))
                            .clicked()
                        {
                            close = true;
                            match self.controller.restore_factory_settings(false) {
                                Ok(()) => {
                                    self.sync_device_info();
                                    self.connect_presets();
                                    self.state.show_toast("Camera settings restored", false);
                                }
                                Err(e) => self
                                    .state
                                    .show_toast(format!("Could not restore settings: {e}"), true),
                            }
                        }
                    });
                });
            self.state.show_factory_reset_pop = open && !close;
        }

        if self.state.show_deskview_pitch_pop {
            let mut open = self.state.video_mode == VideoMode::DeskView;
            let mut done = false;
            egui::Window::new("DeskView tilt")
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .show(ctx, |ui| {
                    let mut degrees = f32::from(self.state.deskview_pitch) / 10.0;
                    if ui
                        .add(
                            egui::Slider::new(&mut degrees, -90.0..=0.0)
                                .text("Pitch")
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
                            Err(e) => self
                                .state
                                .show_toast(format!("Could not adjust tilt: {e}"), true),
                        }
                    }
                    done = ui.button("Done").clicked();
                });
            self.state.show_deskview_pitch_pop = open && !done;
        }
    }
}

impl eframe::App for Insta360App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Keep capture resolution and frame rate synced with selected format preset
        let (target_w, target_h) = self.state.format_preset.dimensions();
        let target_fps = self.state.format_preset.fps();
        if self.video_engine.capture_dimensions() != (target_w as usize, target_h as usize)
            || self.video_engine.capture_fps() != target_fps
        {
            self.video_engine
                .set_capture_format(target_w as usize, target_h as usize, target_fps);
        }

        // Continuous repaint loop matching active capture framerate (16ms for 60fps, 33ms for 30fps)
        if self.state.preview_open {
            let repaint_ms = if self.video_engine.capture_fps() >= 50 {
                16
            } else {
                33
            };
            ctx.request_repaint_after(Duration::from_millis(repaint_ms));
        }

        // 1. One-time hardware initialization once the physical video stream is open and delivering frames
        if self.video_engine.has_live_physical_frame() && !self.state.stream_initialized {
            self.state.stream_initialized = true;
            self.sync_device_info();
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

        // 2. Auto-stop short PTZ directional nudges (`CameraInsta::addPanTilt` 100-120ms timer)
        if let Some(stop_at) = self.state.nudge_stop_at {
            if Instant::now() >= stop_at {
                let _ = self.controller.stop_pantilt_relative();
                self.state.nudge_stop_at = None;
                self.state.last_ptz_cmd = (0, 0, 0, 0);
                if let Ok((pan_arc, tilt_arc)) = self.controller.get_pantilt_absolute() {
                    self.state.pan_deg = (pan_arc as f32 / 3600.0_f32).clamp(-130.0_f32, 130.0_f32);
                    self.state.tilt_deg = (tilt_arc as f32 / 3600.0_f32).clamp(-90.0_f32, 90.0_f32);
                }
            }
        }

        // 2b. Restore pre-DeskView / pre-Overhead PTZ angle once firmware finishes exiting mode
        if let Some((restore_at, pan_arc, tilt_arc)) = self.state.pending_ptz_restore {
            if Instant::now() >= restore_at {
                self.state.pending_ptz_restore = None;
                let _ = self.controller.set_pantilt_absolute(pan_arc, tilt_arc);
            }
        }

        // 3. Non-blocking AI Tracking target discovery (`onGetTrackObjectTimeOut` every 200ms)
        if self.state.ready_auto_track && self.state.video_mode == VideoMode::AutoTracking {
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
                        std::thread::sleep(Duration::from_millis(30));
                        self.state.ready_auto_track = false;
                        self.state.tracked_targets.clear();
                        let _ = self.controller.set_video_mode_raw(
                            VideoMode::AutoTracking,
                            &VideoModeAuxData::default(),
                        );
                        self.state.last_hw_sync =
                            Some(Instant::now() + Duration::from_millis(700));
                        self.state.show_toast("AI Tracking locked onto target", false);
                    } else if rects.len() > 1 {
                        // `gotRect` (`0x100074164`): multiple people detected -> display target selection boxes!
                        self.state.tracked_targets = rects;
                    }
                }
            }
        }

        self.state.ptz_presets.poll_confirmation(&self.controller, ctx);
        self.sync_recalled_preset(ctx);

        // 4. Periodic hardware sync (`onGetVideoModeTimeOut` every 500ms)
        // IMPORTANT: Do NOT poll `GetTrackObjLists` (`XU1 0x14`) or `GetPanTiltAbsoluteValue` (`XU1 0x1a`)
        // while `AutoTracking` is locked and active (`19_40_33.log` lines 412-419)!
        if self.state.stream_initialized
            && self.state.last_ptz_cmd == (0, 0, 0, 0)
            && self.state.pending_ptz_restore.is_none()
        {
            let should_sync = self
                .state
                .last_hw_sync
                .map(|t| t.elapsed().as_millis() >= 500)
                .unwrap_or(true);
            if should_sync {
                self.state.last_hw_sync = Some(Instant::now());
                if !self.state.ready_auto_track {
                    if let Ok((hw_mode, _)) = self.controller.get_video_mode() {
                        if hw_mode != self.state.video_mode {
                            self.state.video_mode = hw_mode;
                            if hw_mode == VideoMode::Normal {
                                self.state.tracked_targets.clear();
                            }
                        }
                    }
                }
                if self.state.video_mode == VideoMode::Normal && !self.state.ready_auto_track {
                    if let Ok((pan_arc, tilt_arc)) = self.controller.get_pantilt_absolute() {
                        self.state.pan_deg =
                            (pan_arc as f32 / 3600.0_f32).clamp(-130.0_f32, 130.0_f32);
                        self.state.tilt_deg =
                            (tilt_arc as f32 / 3600.0_f32).clamp(-90.0_f32, 90.0_f32);
                    }
                }
            }
        }

        if ctx.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, egui::Key::Comma)) {
            self.state.show_preferences = true;
        }
        let theme = self.state.appearance.palette(ctx);

        match self.state.ui_mode {
            UiMode::MainWindow => self.render_workspace(ctx, &theme),
            UiMode::Toolbar => {
                // Compact Floating Toolbar Mode (Toolbar.qml)
                self.render_toolbar_mode(ctx, &theme);
            }
        }

        // Popups and modals
        self.render_modals(ctx, &theme);
    }
}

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

    eframe::run_native(
        "Open 360 Link",
        native_options,
        Box::new(move |cc| {
            theme::configure(&cc.egui_ctx);
            let mut app = Insta360App::new(cc);
            app.state.appearance = settings::Appearance::load();
            app.state.app_icon = app_icon;
            Ok(Box::new(app))
        }),
    )
}
