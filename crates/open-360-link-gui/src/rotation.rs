//! The original Link can zero one or both axes as the sensor rotates.
//! Keep a manual shot only in memory and only for this camera and preview.
use crate::{video_engine::CaptureStatus, CameraModel, DeviceSelection, Insta360App};
use std::time::{Duration, Instant};

#[derive(Clone, Copy)]
pub(super) struct Shot {
    portrait: bool,
    pan: i32,
    tilt: i32,
    zoom: u16,
}

impl Shot {
    fn same_axes(self, other: Self) -> bool {
        // Same 0.2° positioning tolerance as a local preset recall.
        self.pan.abs_diff(other.pan) <= 720 && self.tilt.abs_diff(other.tilt) <= 720
    }

    fn same_position(self, other: Self) -> bool {
        self.same_axes(other) && self.zoom == other.zoom
    }

    // Only undo known firmware resets. A different nonzero position or a
    // custom zoom may have been set by another controller or a gesture.
    fn compatible_with_reset(self, saved: Self) -> bool {
        (self.pan.abs_diff(saved.pan) <= 720 || self.pan.unsigned_abs() <= 720)
            && (self.tilt.abs_diff(saved.tilt) <= 720 || self.tilt.unsigned_abs() <= 720)
            && (self.zoom == saved.zoom || self.zoom == 100)
    }
}

#[derive(Default, Clone, Copy)]
pub(super) enum RotationRestore {
    #[default]
    Idle,
    Sample(Shot),
    Stable(Shot),
    Away(Shot),
    Returning(Shot, Instant),
    Verifying(Shot, Instant),
}

impl Insta360App {
    // Observe every preview update. Short portrait excursions can occur
    // entirely between the half-second hardware polls.
    pub(super) fn observe_rotation(&mut self, now: Instant) -> Option<bool> {
        use RotationRestore::*;
        if !self.state.stream_initialized
            || self.controller.model() != CameraModel::Link
            || !matches!(self.selected_device, DeviceSelection::Usb(_))
            || !self.state.preview_open
            || !self.state.can_recall_position()
            || self.state.ptz_presets.readback_at().is_some()
            || self.state.forced_vertical_lock
            || matches!(
                self.video_engine.capture_status(),
                CaptureStatus::Idle | CaptureStatus::Failed(_)
            )
        {
            self.state.rotation = Idle;
            return None;
        }
        let portrait = self.video_engine.fresh_orientation(now)?;
        self.state.rotation = match self.state.rotation {
            Sample(saved) if portrait != saved.portrait => Idle,
            Stable(saved) | Returning(saved, _) | Verifying(saved, _)
                if portrait != saved.portrait =>
            {
                Away(saved)
            }
            Away(saved) if portrait == saved.portrait => {
                Returning(saved, now + Duration::from_millis(450))
            }
            phase => phase,
        };
        Some(portrait)
    }

    pub(super) fn sync_rotation(
        &mut self,
        now: Instant,
        portrait: bool,
        pan: i32,
        tilt: i32,
        zoom: u16,
    ) {
        use RotationRestore::*;
        self.state.zoom_x = f32::from(zoom) / 100.;
        let current = Shot {
            portrait,
            pan,
            tilt,
            zoom,
        };
        self.state.rotation = match self.state.rotation {
            Sample(saved) | Stable(saved) if current.same_position(saved) => Stable(current),
            Away(saved) if current.compatible_with_reset(saved) => Away(saved),
            Returning(saved, after) if now < after => Returning(saved, after),
            Returning(saved, _) if current.same_position(saved) => Stable(saved),
            Returning(saved, _) if current.compatible_with_reset(saved) => {
                // Consume the request once. Never fight a user or keep
                // writing during a subsequent camera or tracking change.
                let restore = || {
                    if !current.same_axes(saved) {
                        self.controller
                            .set_pantilt_absolute(saved.pan, saved.tilt)?;
                    }
                    if zoom != saved.zoom {
                        self.controller.set_zoom(saved.zoom)?;
                    }
                    Ok::<_, open_360_link_protocol::TransportError>(())
                };
                match restore() {
                    Ok(()) => Verifying(saved, now + Duration::from_millis(650)),
                    Err(error) => {
                        tracing::warn!(%error, "Could not restore framing after rotation");
                        Idle
                    }
                }
            }
            Verifying(saved, after) if now < after => Verifying(saved, after),
            Verifying(saved, _) => {
                if current.same_position(saved) {
                    tracing::info!("Restored manual framing after rotation");
                    Stable(current)
                } else {
                    tracing::warn!("Could not confirm framing after rotation");
                    Sample(current)
                }
            }
            _ => Sample(current),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        state::CameraAppState, GuiTransport, Insta360CameraController, MockCameraTransport,
        VideoMode, VideoModeAuxData,
    };
    use open_360_link_protocol::UvcControlTransport;

    fn rotating_link(start: Instant) -> (Insta360App, MockCameraTransport) {
        let camera = MockCameraTransport::new(CameraModel::Link);
        let mut app = Insta360App::disconnected(CameraAppState::default());
        app.selected_device = DeviceSelection::Usb(camera.camera_info().clone());
        app.controller = Insta360CameraController::new(GuiTransport::Mock(camera.clone()));
        app.state.stream_initialized = true;
        app.controller.set_pantilt_absolute(-39600, 57600).unwrap();
        app.controller.set_zoom(110).unwrap();
        for ms in [0, 500] {
            frame(&mut app, start, ms, false);
        }
        // Firmware zeroes tilt during the gap, while the UI still shows
        // the last landscape frame. Several hardware polls see that zero.
        app.controller.set_pantilt_absolute(-39600, 0).unwrap();
        for ms in [1000, 1500] {
            app.poll_camera(&egui::Context::default(), start + Duration::from_millis(ms));
        }
        frame(&mut app, start, 2000, true);
        (app, camera)
    }

    fn frame(app: &mut Insta360App, start: Instant, ms: u64, portrait: bool) {
        let now = start + Duration::from_millis(ms);
        let (w, h) = if portrait { (8, 16) } else { (16, 8) };
        app.video_engine.publish_fixture_frame_at(w, h, 30, now);
        app.poll_camera(&egui::Context::default(), now);
    }

    #[test]
    fn manual_link_restores_only_reset_controls_after_a_round_trip() {
        let start = Instant::now();
        let (mut app, camera) = rotating_link(start);
        assert_eq!(app.controller.get_pantilt_absolute().unwrap(), (-39600, 0));
        app.controller.set_pantilt_absolute(0, 0).unwrap();
        app.controller.set_zoom(100).unwrap();
        let before = camera.command_log().len();
        frame(&mut app, start, 5000, false);
        assert_eq!(camera.command_log().len(), before, "wait for the gimbal");
        for ms in [5500, 6000, 6500, 7000] {
            frame(&mut app, start, ms, false);
        }
        assert_eq!(
            app.controller.get_pantilt_absolute().unwrap(),
            (-39600, 57600)
        );
        assert_eq!(app.controller.get_zoom().unwrap(), 110);
        assert_eq!(camera.command_log().len(), before + 2, "one restore only");

        // A second rotation only reset tilt. Do not write zoom again.
        app.controller.set_pantilt_absolute(-39600, 0).unwrap();
        let before = camera.command_log().len();
        frame(&mut app, start, 7100, true);
        frame(&mut app, start, 7400, false);
        frame(&mut app, start, 8000, false);
        assert_eq!(
            app.controller.get_pantilt_absolute().unwrap(),
            (-39600, 57600)
        );
        assert_eq!(camera.command_log().len(), before + 1);
    }

    #[test]
    fn manual_input_tracking_pause_and_external_reframing_cancel_the_old_shot() {
        let start = Instant::now();
        for action in ["zoom", "reset", "tracking", "pause", "external"] {
            let (mut app, camera) = rotating_link(start);
            frame(&mut app, start, 5000, false);
            match action {
                "zoom" => app.state.set_manual_zoom(&app.controller, 1.0),
                "reset" => crate::framing::reset_view(&mut app.state, &app.controller),
                "tracking" => app
                    .controller
                    .set_video_mode_raw(VideoMode::AutoTracking, &VideoModeAuxData::default())
                    .unwrap(),
                "pause" => {
                    app.state.preview_open = false;
                    app.poll_camera(
                        &egui::Context::default(),
                        start + Duration::from_millis(5050),
                    );
                    app.state.preview_open = true;
                }
                _ => app.controller.set_pantilt_absolute(7200, 14400).unwrap(),
            }
            let before = camera.command_log().len();
            for ms in [5500, 6000, 6500, 7000] {
                frame(&mut app, start, ms, false);
            }
            assert_eq!(camera.command_log().len(), before, "overrode {action}");
        }
    }
}
