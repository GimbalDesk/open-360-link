//! Drag a point in the live image to another position in the same image.

use std::time::{Duration, Instant};

use egui::{CursorIcon, PointerButton, Pos2, Rect, Response};
use open_360_link_protocol::{
    ct_selectors, CameraModel, Insta360CameraController, TransportError, UvcControlTransport,
    UvcRequest, VideoMode,
};

use crate::state::CameraAppState;

const ARCSECONDS_PER_RADIAN: f64 = 3600.0 * 180.0 / std::f64::consts::PI;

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
                Err(e) => state.show_toast(format!("Couldn't read the camera position: {e}"), true),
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
                    state.show_toast(format!("Couldn't move the camera: {e}"), true);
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
    use egui::{pos2, vec2};
    use open_360_link_protocol::MockCameraTransport;

    fn rect(scale: f32) -> Rect {
        Rect::from_min_size(pos2(32., 81.), vec2(1280., 720.) * scale)
    }

    fn limits(step: i32) -> [Axis; 2] {
        [
            Axis {
                min: -130 * 3600,
                max: 130 * 3600,
                step,
            },
            Axis {
                min: -90 * 3600,
                max: 90 * 3600,
                step,
            },
        ]
    }

    #[test]
    fn reprojects_an_off_center_subject_at_the_pointer() {
        let rect = rect(1.);
        let start = (53 * 3600, -31 * 3600);
        let press = rect.min + vec2(340., 470.);
        let pointer = rect.min + vec2(950., 390.);
        let lens = Lens::new(CameraModel::Link, 180, false, false);
        let drag = PreviewDrag::new(lens, rect, press, start, limits(1));
        let target = drag.target(rect, pointer);
        assert!(target.0 < start.0);
        assert_eq!(drag.target(rect, press), start);

        // Project the starting subject through a second, independent forward camera model.
        let (p0, t0) = (
            start.0 as f64 / ARCSECONDS_PER_RADIAN,
            start.1 as f64 / ARCSECONDS_PER_RADIAN,
        );
        let [x, y] = lens.ray(rect, press);
        let z0 = t0.cos() - y * t0.sin();
        let world_x = x * p0.cos() + z0 * p0.sin();
        let world_y = y * t0.cos() + t0.sin();
        let world_z = -x * p0.sin() + z0 * p0.cos();
        let (p, t) = (
            target.0 as f64 / ARCSECONDS_PER_RADIAN,
            target.1 as f64 / ARCSECONDS_PER_RADIAN,
        );
        let horizontal_z = world_x * p.sin() + world_z * p.cos();
        let z = horizontal_z * t.cos() + world_y * t.sin();
        let x = (world_x * p.cos() - world_z * p.sin()) / z;
        let y = (world_y * t.cos() - horizontal_z * t.sin()) / z;
        let focal = f64::from(rect.width()) / (2.0 * lens.half_fov_tan);
        let projected = rect.center() + vec2((x * focal) as f32, (-y * focal) as f32);
        assert!(projected.distance(pointer) < 0.02);
    }

    #[test]
    fn zoom_mirror_resize_and_travel_bounds_apply_to_the_displayed_image() {
        let target = |size, zoom, flip: bool| {
            let frame = rect(size);
            let lens = Lens::new(CameraModel::Link, zoom, flip, flip);
            PreviewDrag::new(lens, frame, frame.center(), (0, 0), limits(1))
                .target(frame, frame.center() + frame.size() * 0.25)
        };
        let normal = target(1., 100, false);
        assert!(normal.0 < 0 && normal.1 > 0);
        assert_eq!(normal, target(0.5, 100, false));
        assert_eq!((-normal.0, -normal.1), target(1., 100, true));
        let zoomed = target(1., 400, false);
        assert!(zoomed.0.abs() < normal.0.abs() / 3 && zoomed.1 < normal.1 / 3);

        let frame = rect(1.);
        let lens = Lens::new(CameraModel::Link, 100, false, false);
        let edge = limits(3600)[0].min;
        let drag = PreviewDrag::new(lens, frame, frame.center(), (edge + 3600, 0), limits(3600));
        assert_eq!(drag.target(frame, frame.right_center()), (edge, 0));
        assert_eq!(drag.target(frame, frame.center()), (edge + 3600, 0));
    }

    #[test]
    fn primary_drag_flushes_release_and_tracking_ignores_the_same_gesture() {
        use egui::{CentralPanel, Context, Event, Modifiers, RawInput, Sense};
        let ctx = Context::default();
        let camera = Insta360CameraController::new(MockCameraTransport::new(CameraModel::Link));
        let mut state = CameraAppState::default();
        let rect = rect(1.);
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let start = rect.center();
        let end = start + vec2(160., 35.);
        let frame = |state: &mut CameraAppState, events| {
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(rect.expand(32.)),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        let response =
                            ui.interact(rect, ui.id().with("image"), Sense::click_and_drag());
                        handle_drag(&response, rect, state, &camera);
                    });
                },
            );
        };
        let gesture = |state: &mut CameraAppState| {
            frame(state, vec![Event::PointerMoved(start)]);
            frame(state, vec![button(start, true)]);
            frame(state, vec![Event::PointerMoved(start + vec2(32., 0.))]);
            frame(state, vec![Event::PointerMoved(end), button(end, false)]);
        };
        gesture(&mut state);
        assert!(state.preview_drag.is_none());
        let target = camera.get_pantilt_absolute().unwrap();
        let drag = PreviewDrag::new(
            Lens::new(CameraModel::Link, 100, false, false),
            rect,
            start,
            (0, 0),
            travel(&camera).unwrap(),
        );
        assert_eq!(target, drag.target(rect, end));
        assert!(target.0 < 0 && target.1 > 0);
        let writes = camera.transport().command_log().len();
        state.video_mode = VideoMode::AutoTracking;
        gesture(&mut state);
        assert_eq!(camera.transport().command_log().len(), writes);
    }

    #[test]
    fn slow_and_fast_events_finish_at_the_same_absolute_position() {
        let drive = |millis: u64| {
            let camera = Insta360CameraController::new(MockCameraTransport::new(CameraModel::Link));
            let frame = rect(1.);
            let mut drag = PreviewDrag::new(
                Lens::new(CameraModel::Link, 100, false, false),
                frame,
                frame.center(),
                (0, 0),
                travel(&camera).unwrap(),
            );
            let start = Instant::now();
            let at = |i| frame.center() + vec2(i as f32 * 15., 0.);
            for i in 1..=8 {
                drag.update(
                    &camera,
                    frame,
                    at(i),
                    start + Duration::from_millis(millis * i),
                    false,
                )
                .unwrap();
            }
            let end = start + Duration::from_millis(8 * millis + 1);
            drag.update(&camera, frame, at(9), end, true).unwrap();
            let writes = camera.transport().command_log().len();
            drag.update(&camera, frame, at(9), end, true).unwrap();
            assert_eq!(camera.transport().command_log().len(), writes);
            camera.get_pantilt_absolute().unwrap()
        };
        let target = drive(5);
        assert!(target.0 < 0);
        assert_eq!(target, drive(80));
    }
}
