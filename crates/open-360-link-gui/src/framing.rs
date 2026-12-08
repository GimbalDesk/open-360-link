//! Drag a point in the live image to another position in the same image.

use crate::clock::Instant;
use crate::locale::tr_format;
use std::time::Duration;

use egui::{CursorIcon, PointerButton, Pos2, Rect, Response};
use open_360_link_protocol::{
    ct_selectors, CameraModel, Insta360CameraController, TransportError, UvcControlTransport,
    UvcRequest, VideoMode,
};

use crate::state::CameraAppState;

const ARCSECONDS_PER_RADIAN: f64 = 3600.0 * 180.0 / std::f64::consts::PI;

pub(crate) fn nudge_gimbal<T: UvcControlTransport>(
    ctx: &egui::Context,
    state: &mut CameraAppState,
    camera: &Insta360CameraController<T>,
    x: i8,
    y: i8,
) {
    let cmd = (if x == 0 { 0 } else { 4 }, x, if y == 0 { 0 } else { 4 }, y);
    let now = Instant::now();
    if cmd == state.last_ptz_cmd
        && state
            .last_ptz_send_time
            .is_some_and(|last| now - last < Duration::from_millis(80))
    {
        return;
    }
    state.ptz_presets.cancel_recall();
    let stop_at = now + Duration::from_millis(120);
    // A timed-out write may still have reached the camera.
    state.nudge_stop_at = Some(stop_at);
    state.last_ptz_send_time = Some(now);
    match camera.set_pantilt_relative_ext(cmd.0, cmd.1, cmd.2, cmd.3) {
        Ok(()) => state.last_ptz_cmd = cmd,
        Err(error) => state.show_toast(
            tr_format!(
                "Could not move gimbal: {error}",
                "Не удалось переместить подвес: {error}"
            ),
            true,
        ),
    }
    ctx.request_repaint_after(stop_at.saturating_duration_since(Instant::now()));
}

pub(crate) fn reset_view<T: UvcControlTransport>(
    state: &mut CameraAppState,
    camera: &Insta360CameraController<T>,
) {
    if camera.capabilities().has_physical_gimbal {
        state.ptz_presets.cancel_recall();
        match camera.reset_gimbal() {
            Ok(()) => {
                state.pan_deg = 0.0;
                state.tilt_deg = 0.0;
                state.zoom_x = 1.0;
            }
            Err(error) => state.show_toast(
                tr_format!(
                    "Could not reset view: {error}",
                    "Не удалось сбросить кадр: {error}"
                ),
                true,
            ),
        }
    } else {
        state.host_ptz_x = 0.5;
        state.host_ptz_y = 0.5;
        state.set_manual_zoom(camera, 1.0);
    }
}

#[derive(Clone, Copy)]
struct Axis {
    min: i32,
    max: i32,
    step: i32,
}

impl Axis {
    fn snap(self, radians: f64) -> i32 {
        let units = (radians * ARCSECONDS_PER_RADIAN - self.min as f64) / self.step as f64;
        (self.min as f64 + units.round() * self.step as f64).clamp(self.min as f64, self.max as f64)
            as i32
    }
}

fn travel<T: UvcControlTransport>(
    camera: &Insta360CameraController<T>,
) -> Result<[Axis; 2], TransportError> {
    let read = |request| {
        let bytes = camera.transport().get_req(
            request,
            camera.camera_info().unit_ids.input_terminal_id,
            ct_selectors::PANTILT_ABSOLUTE,
            8,
        )?;
        let [a, b, c, d, e, f, g, h] = bytes[..] else {
            return Err(TransportError::Usb("Incomplete pan/tilt range".into()));
        };
        Ok([
            i32::from_le_bytes([a, b, c, d]),
            i32::from_le_bytes([e, f, g, h]),
        ])
    };
    let min = read(UvcRequest::GetMin)?;
    let max = read(UvcRequest::GetMax)?;
    let step = read(UvcRequest::GetRes)?;
    if (0..2).any(|axis| min[axis] >= max[axis] || step[axis] <= 0) {
        return Err(TransportError::Usb("Invalid pan/tilt range".into()));
    }
    Ok(std::array::from_fn(|i| Axis {
        min: min[i],
        max: max[i],
        step: step[i],
    }))
}

#[derive(Clone, Copy)]
struct Lens {
    half_fov_tan: f64,
    mirror_x: bool,
    mirror_y: bool,
}

impl Lens {
    fn new(model: CameraModel, zoom: u16, mirror_x: bool, mirror_y: bool) -> Self {
        // Insta360's Link series specifications give the horizontal FoV at 1×.
        let horizontal_degrees: f64 = match model {
            CameraModel::Puc3Gimbal(_) => 71.4,
            _ => 67.3,
        };
        Self {
            half_fov_tan: (horizontal_degrees.to_radians() / 2.0).tan()
                / (f64::from(zoom) / 100.0).max(1.0),
            mirror_x,
            mirror_y,
        }
    }

    /// Camera-space ray (x, y, 1), with positive y pointing up. Portrait video
    /// uses the long sensor dimension vertically after the gimbal rolls.
    fn ray(self, rect: Rect, pointer: Pos2) -> [f64; 2] {
        let offset = rect.clamp(pointer) - rect.center();
        let scale = self.half_fov_tan * 2.0 / f64::from(rect.size().max_elem());
        let x = f64::from(offset.x) * scale;
        let y = -f64::from(offset.y) * scale;
        [
            if self.mirror_x { -x } else { x },
            if self.mirror_y { -y } else { y },
        ]
    }
}

pub struct PreviewDrag {
    lens: Lens,
    start_pan: f64,
    world_azimuth: f64,
    world_up: f64,
    beyond_pole: bool,
    travel: [Axis; 2],
    last_target: (i32, i32),
    last_send: Option<Instant>,
}

impl PreviewDrag {
    fn new(lens: Lens, rect: Rect, press: Pos2, pose: (i32, i32), travel: [Axis; 2]) -> Self {
        let [x, y] = lens.ray(rect, press);
        let pan = f64::from(pose.0) / ARCSECONDS_PER_RADIAN;
        let tilt = f64::from(pose.1) / ARCSECONDS_PER_RADIAN;
        let (sin, cos) = tilt.sin_cos();
        let forward = cos - y * sin;
        Self {
            lens,
            start_pan: pan,
            world_azimuth: pan + x.atan2(forward),
            world_up: (y * cos + sin) / x.hypot(y.hypot(1.0)),
            beyond_pole: forward < 0.0,
            travel,
            last_target: pose,
            last_send: None,
        }
    }

    fn target(&self, rect: Rect, pointer: Pos2) -> (i32, i32) {
        let [x, y] = self.lens.ray(rect, pointer);
        let yz = y.hypot(1.0);
        // Keep the grabbed world ray fixed. Solve its elevation for pitch,
        // then align its horizontal bearing with the gimbal's yaw.
        let elevation = (self.world_up * x.hypot(yz) / yz).clamp(-1.0, 1.0).asin();
        let elevation = if self.beyond_pole {
            std::f64::consts::PI.copysign(elevation) - elevation
        } else {
            elevation
        };
        let tilt = self.travel[1].snap(elevation - y.atan());
        let (sin, cos) = (f64::from(tilt) / ARCSECONDS_PER_RADIAN).sin_cos();
        let bearing = x.atan2(cos - y * sin);
        let delta = self.world_azimuth - bearing - self.start_pan;
        let pan = if self.world_up.abs() > 1.0 - 1e-10 {
            self.start_pan // A point directly above/below the camera has no azimuth.
        } else {
            self.start_pan + delta.sin().atan2(delta.cos())
        };
        (self.travel[0].snap(pan), tilt)
    }

    fn update<T: UvcControlTransport>(
        &mut self,
        camera: &Insta360CameraController<T>,
        rect: Rect,
        pointer: Pos2,
        now: Instant,
        released: bool,
    ) -> Result<(), TransportError> {
        let target = self.target(rect, pointer);
        if target != self.last_target
            && (released
                || self
                    .last_send
                    .is_none_or(|t| now.duration_since(t) >= Duration::from_millis(40)))
        {
            camera.set_pantilt_absolute(target.0, target.1)?;
            self.last_send = Some(now);
            self.last_target = target;
        }
        Ok(())
    }
}

pub fn handle_drag<T: UvcControlTransport>(
    response: &Response,
    rect: Rect,
    state: &mut CameraAppState,
    camera: &Insta360CameraController<T>,
) {
    if !camera.capabilities().support_ptz_drag
        || state.video_mode != VideoMode::Normal
        || state.ready_auto_track
        || state.pending_ptz_restore.is_some()
        || !rect.is_positive()
    {
        state.preview_drag = None;
        return;
    }
    let primary = PointerButton::Primary;
    let dragging = response.dragged_by(primary);
    let released = response.drag_stopped_by(primary);
    if response.hovered() || dragging {
        response.ctx.set_cursor_icon(if dragging {
            CursorIcon::Grabbing
        } else {
            CursorIcon::Grab
        });
    }
    if response.drag_started_by(primary) {
        state.ptz_presets.cancel_recall();
        state.preview_drag = None;
        if let Some(press) = response.ctx.input(|i| i.pointer.press_origin()) {
            let start = || {
                let pose = camera.get_pantilt_absolute()?;
                let lens = Lens::new(
                    camera.model(),
                    camera.get_zoom()?,
                    state.horizontal_mirror,
                    state.vertical_mirror,
                );
                Ok::<_, TransportError>(PreviewDrag::new(lens, rect, press, pose, travel(camera)?))
            };
            match start() {
                Ok(drag) => state.preview_drag = Some(drag),
                Err(e) => state.show_toast(
                    tr_format!(
                        "Couldn't read the camera position: {e}",
                        "Не удалось прочитать положение камеры: {e}"
                    ),
                    true,
                ),
            }
        }
    }
    if dragging || released {
        let pointer = response.ctx.input(|i| i.pointer.interact_pos());
        if let (Some(drag), Some(pointer)) = (state.preview_drag.as_mut(), pointer) {
            match drag.update(camera, rect, pointer, Instant::now(), released) {
                Ok(()) => {
                    state.pan_deg = drag.last_target.0 as f32 / 3600.0;
                    state.tilt_deg = drag.last_target.1 as f32 / 3600.0;
                }
                Err(e) => {
                    state.preview_drag = None;
                    state.show_toast(
                        tr_format!(
                            "Couldn't move the camera: {e}",
                            "Не удалось переместить камеру: {e}"
                        ),
                        true,
                    );
                }
            }
        }
    }
    if !dragging {
        state.preview_drag = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, vec2, CentralPanel, Context, Event, Modifiers, RawInput, Sense};
    use open_360_link_protocol::MockCameraTransport;

    #[test]
    fn dragging_the_preview_moves_the_camera_and_respects_tracking() {
        let camera = Insta360CameraController::new(MockCameraTransport::new(CameraModel::Link));
        let cases = [
            (
                "off-center at 1.8×",
                1.,
                180,
                false,
                (53, -31),
                (-300., 110.),
                (310., 30.),
                (29, -34),
            ),
            (
                "normal",
                1.,
                100,
                false,
                (0, 0),
                (0., 0.),
                (320., 180.),
                (-18, 11),
            ),
            (
                "resized",
                0.5,
                100,
                false,
                (0, 0),
                (0., 0.),
                (320., 180.),
                (-18, 11),
            ),
            (
                "mirrored",
                1.,
                100,
                true,
                (0, 0),
                (0., 0.),
                (320., 180.),
                (18, -11),
            ),
            (
                "zoomed",
                1.,
                400,
                false,
                (0, 0),
                (0., 0.),
                (320., 180.),
                (-5, 3),
            ),
            (
                "travel bound",
                1.,
                100,
                false,
                (-129, 0),
                (0., 0.),
                (625., 0.),
                (-130, 0),
            ),
        ];
        for (case, scale, zoom, mirrored, start, press, release, expected) in cases {
            let arcseconds = |(pan, tilt)| (pan * 3600, tilt * 3600);
            let (pan, tilt) = arcseconds(start);
            camera.set_pantilt_absolute(pan, tilt).unwrap();
            camera.set_zoom(zoom).unwrap();
            let ctx = Context::default();
            let mut state = CameraAppState {
                horizontal_mirror: mirrored,
                vertical_mirror: mirrored,
                ..Default::default()
            };
            let rect = Rect::from_min_size(pos2(32., 81.), vec2(1280., 720.) * scale);
            let position = |(x, y)| rect.center() + vec2(x, y) * scale;
            let (press, release) = (position(press), position(release));
            let button = |pos, pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            let gesture = |state: &mut CameraAppState| {
                for events in [
                    vec![Event::PointerMoved(press)],
                    vec![button(press, true)],
                    vec![Event::PointerMoved(press.lerp(release, 0.3))],
                    vec![Event::PointerMoved(release), button(release, false)],
                ] {
                    ctx.run_ui(
                        RawInput {
                            screen_rect: Some(rect.expand(32.)),
                            events,
                            ..Default::default()
                        },
                        |root_ui| {
                            CentralPanel::default().show(root_ui, |ui| {
                                let response = ui.interact(
                                    rect,
                                    ui.scope_id().with("preview"),
                                    Sense::click_and_drag(),
                                );
                                handle_drag(&response, rect, state, &camera);
                            });
                        },
                    )
                    .drop_without_applying_deltas();
                }
            };
            gesture(&mut state);
            assert_eq!(
                camera.get_pantilt_absolute().unwrap(),
                arcseconds(expected),
                "{case}"
            );

            state.video_mode = VideoMode::AutoTracking;
            camera.set_pantilt_absolute(pan, tilt).unwrap();
            gesture(&mut state);
            assert_eq!(
                camera.get_pantilt_absolute().unwrap(),
                (pan, tilt),
                "{case} while tracking"
            );
        }
    }
}
