//! Poll camera state without waiting for USB transfers in the window event loop.
use crate::{
    clock::Instant,
    locale::{tr, tr_format},
    Insta360App, VideoMode, VideoModeAuxData,
};
use egui::Context;
use std::time::Duration;

#[cfg(not(target_arch = "wasm32"))]
pub(super) use desktop::CameraReads;

#[cfg(not(target_arch = "wasm32"))]
mod desktop {
    use super::*;
    use crate::{GuiTransport, Insta360CameraController};
    use open_360_link_protocol::{UvcControlTransport, UvcRect};
    use std::sync::{mpsc, Arc, OnceLock, Weak};

    #[derive(Clone, Copy, PartialEq, Eq)]
    pub(super) enum Query {
        Position(Option<bool>),
        Targets,
    }

    #[derive(Clone)]
    pub(super) enum Reading {
        Position {
            mode: VideoMode,
            axes: Option<(i32, i32)>,
            zoom: Option<u16>,
        },
        Targets(Vec<UvcRect>),
    }

    impl Query {
        fn read(
            self,
            camera: &Insta360CameraController<GuiTransport>,
            canceled: impl Fn() -> bool,
        ) -> Option<Reading> {
            if canceled() {
                return None;
            }
            let Self::Position(portrait) = self else {
                return camera.get_track_objects().ok().map(Reading::Targets);
            };
            let (mode, _) = camera.get_video_mode().ok()?;
            // In particular, do not read PTZ after a gesture started tracking.
            let axes = if mode == VideoMode::Normal && !canceled() {
                camera.get_pantilt_absolute().ok()
            } else {
                None
            };
            let zoom = if axes.is_some() && portrait.is_some() && !canceled() {
                camera.get_zoom().ok().filter(|z| (100..=400).contains(z))
            } else {
                None
            };
            Some(Reading::Position { mode, axes, zoom })
        }
    }

    type Reply = OnceLock<Option<Reading>>;

    struct Job {
        query: Query,
        transport: Weak<dyn UvcControlTransport>,
        reply: Weak<Reply>,
        ctx: Context,
    }

    // One reader and at most one queued job. Dropping the reply invalidates
    // old results and stops the worker between transfers, even on reconnect.
    #[derive(Default)]
    pub(crate) struct CameraReads {
        jobs: Option<mpsc::SyncSender<Job>>,
        pending: Option<(Query, Arc<Reply>)>,
    }

    impl CameraReads {
        pub(crate) fn cancel(&mut self) {
            self.pending = None;
        }

        pub(super) fn poll(
            &mut self,
            ctx: &Context,
            now: Instant,
            camera: &Insta360CameraController<GuiTransport>,
            query: Query,
            last: &mut Option<Instant>,
        ) -> Option<Reading> {
            let period = match query {
                Query::Position(_) => Duration::from_millis(500),
                Query::Targets => Duration::from_millis(200),
            };
            if self
                .pending
                .as_ref()
                .is_some_and(|(previous, _)| *previous != query)
            {
                self.cancel();
            }
            if let Some(due) = last.map(|t| t + period).filter(|due| *due > now) {
                ctx.request_repaint_after(due - now);
                let (_, reply) = self.pending.as_ref()?;
                let result = reply.get()?.clone();
                self.cancel();
                return result;
            }
            // A missed deadline invalidates the sample. In particular, never
            // restore a gimbal based on readings from before a long sleep.
            self.cancel();
            *last = Some(now);
            ctx.request_repaint_after(period);
            let GuiTransport::Usb(usb) = camera.transport() else {
                return query.read(camera, || false);
            };
            let jobs = self.jobs.get_or_insert_with(|| {
                let (send, receive) = mpsc::sync_channel::<Job>(1);
                std::thread::spawn(move || {
                    for job in receive {
                        let Some(usb) = job.transport.upgrade() else {
                            continue;
                        };
                        let camera = Insta360CameraController::new(GuiTransport::Usb(usb));
                        let sample = job.query.read(&camera, || job.reply.strong_count() == 0);
                        if let Some(reply) = job.reply.upgrade() {
                            let _ = reply.set(sample);
                            drop(camera);
                            job.ctx.request_repaint();
                        }
                    }
                });
                send
            });
            let reply = Arc::new(OnceLock::new());
            let job = Job {
                query,
                transport: Arc::downgrade(usb),
                reply: Arc::downgrade(&reply),
                ctx: ctx.clone(),
            };
            if jobs.try_send(job).is_ok() {
                self.pending = Some((query, reply));
            }
            None
        }
    }
}

impl Insta360App {
    pub(super) fn poll_camera(&mut self, ctx: &Context, now: Instant) {
        #[cfg(not(target_arch = "wasm32"))]
        let portrait = self.observe_rotation(now);
        if self.state.ready_auto_track && self.state.video_mode == VideoMode::AutoTracking {
            self.poll_tracking(ctx, now);
            return;
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            use desktop::{Query, Reading};
            if !self.state.stream_initialized
                || self.state.last_ptz_cmd != (0, 0, 0, 0)
                || self.state.preview_drag.is_some()
                || self.state.joystick_dragging
                || self.state.nudge_stop_at.is_some()
                || self.state.pending_ptz_restore.is_some()
                || self.state.ptz_presets.readback_at().is_some()
            {
                self.state.camera_reads.cancel();
                return;
            }
            let Some(Reading::Position { mode, axes, zoom }) = self.state.camera_reads.poll(
                ctx,
                now,
                &self.controller,
                Query::Position(portrait),
                &mut self.state.last_hw_sync,
            ) else {
                return;
            };
            if mode != self.state.video_mode {
                self.state.video_mode = mode;
                if mode == VideoMode::Normal {
                    self.state.tracked_targets.clear();
                }
            }
            if mode != VideoMode::Normal {
                self.state.rotation = Default::default();
            }
            if let Some((pan, tilt)) = axes {
                self.state.pan_deg = (pan as f32 / 3600.).clamp(-130., 130.);
                self.state.tilt_deg = (tilt as f32 / 3600.).clamp(-90., 90.);
                if let (Some(portrait), Some(zoom)) = (portrait, zoom) {
                    self.sync_rotation(
                        self.state.last_hw_sync.unwrap_or(now),
                        portrait,
                        pan,
                        tilt,
                        zoom,
                    );
                }
            }
        }
    }

    fn poll_tracking(&mut self, ctx: &Context, now: Instant) {
        if let Some(at) = self.state.activate_tracking_at {
            if at > now {
                ctx.request_repaint_after(at - now);
                return;
            }
            self.state.activate_tracking_at = None;
            self.state.ready_auto_track = false;
            self.state.last_hw_sync = Some(now + Duration::from_millis(700));
            match self
                .controller
                .set_video_mode_raw(VideoMode::AutoTracking, &VideoModeAuxData::default())
            {
                Ok(()) => self
                    .state
                    .show_toast(tr("AI Tracking locked onto target"), false),
                Err(error) => self.tracking_failed(error),
            }
            return;
        }

        #[cfg(not(target_arch = "wasm32"))]
        let targets = match self.state.camera_reads.poll(
            ctx,
            now,
            &self.controller,
            desktop::Query::Targets,
            &mut self.state.last_track_poll,
        ) {
            Some(desktop::Reading::Targets(targets)) => targets,
            _ => return,
        };
        #[cfg(target_arch = "wasm32")]
        let targets = {
            let period = Duration::from_millis(200);
            if let Some(at) = self
                .state
                .last_track_poll
                .map(|last| last + period)
                .filter(|at| *at > now)
            {
                ctx.request_repaint_after(at - now);
                return;
            }
            self.state.last_track_poll = Some(now);
            ctx.request_repaint_after(period);
            let Ok(targets) = self.controller.get_track_objects() else {
                return;
            };
            targets
        };
        let [target] = targets.as_slice() else {
            self.state.tracked_targets = targets;
            return;
        };
        let center = |start: i16, len: i16| {
            ((f32::from(start) + 0.5 * f32::from(len)) / 10000.).clamp(0.05, 0.95)
        };
        self.state.tracked_targets.clear();
        if let Err(error) = self.controller.select_track_object_norm(
            center(target.x, target.width),
            center(target.y, target.height),
            0.,
            0.,
        ) {
            self.tracking_failed(error);
            return;
        }
        // The camera needs 30 ms between selecting a target and enabling
        // tracking. Keep processing input and allow cancellation meanwhile.
        let delay = Duration::from_millis(30);
        self.state.activate_tracking_at = Some(now.max(Instant::now()) + delay);
        ctx.request_repaint_after(delay);
    }

    fn tracking_failed(&mut self, error: open_360_link_protocol::TransportError) {
        self.state.ready_auto_track = false;
        self.state.video_mode = VideoMode::Normal;
        self.state.show_toast(
            tr_format!(
                "Could not enable AI Tracking: {error}",
                "Не удалось включить слежение: {error}"
            ),
            true,
        );
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use crate::{
        state::CameraAppState, CameraModel, DeviceSelection, GuiTransport,
        Insta360CameraController, MockCameraTransport,
    };
    use open_360_link_protocol::{
        ct_selectors, xu1_selectors, DiscoveredCamera, TransportError, UvcControlTransport,
        UvcRequest,
    };
    use std::{
        sync::{mpsc, Arc, Mutex},
        thread,
    };

    struct UsbCamera {
        camera: MockCameraTransport,
        ui: thread::ThreadId,
        blocked: Mutex<Option<(mpsc::Sender<()>, mpsc::Receiver<()>)>>,
    }

    impl UvcControlTransport for UsbCamera {
        fn camera_info(&self) -> &DiscoveredCamera {
            self.camera.camera_info()
        }

        fn set_cur(&self, unit: u8, selector: u8, data: &[u8]) -> Result<(), TransportError> {
            assert_eq!(thread::current().id(), self.ui);
            self.camera.set_cur(unit, selector, data)
        }

        fn get_req(
            &self,
            req: UvcRequest,
            unit: u8,
            selector: u8,
            len: usize,
        ) -> Result<Vec<u8>, TransportError> {
            assert_ne!(thread::current().id(), self.ui, "USB read on UI thread");
            let ids = self.camera_info().unit_ids;
            if req == UvcRequest::GetCur
                && unit == ids.extension_unit_id
                && selector == xu1_selectors::TRACK_OBJECT_LIST_V1
            {
                // One target with (x, y, w, h) = (1000, 2000, 2000, 4000).
                return Ok(vec![232, 3, 208, 7, 208, 7, 160, 15, 1, 0]);
            }
            let value = self.camera.get_req(req, unit, selector, len)?;
            if unit == ids.input_terminal_id && selector == ct_selectors::PANTILT_ABSOLUTE {
                if let Some((started, release)) = self.blocked.lock().unwrap().take() {
                    started.send(()).unwrap();
                    release.recv_timeout(Duration::from_secs(3)).unwrap();
                }
            }
            Ok(value)
        }
    }

    fn camera() -> (
        Insta360App,
        MockCameraTransport,
        mpsc::Receiver<()>,
        mpsc::Sender<()>,
    ) {
        let (started, wait) = mpsc::channel();
        let (release, blocked) = mpsc::channel();
        let camera = MockCameraTransport::new(CameraModel::Link);
        let mut app = Insta360App::disconnected(CameraAppState::default());
        app.state.stream_initialized = true;
        app.selected_device = DeviceSelection::Usb(camera.camera_info().clone());
        app.controller = Insta360CameraController::new(GuiTransport::Usb(Arc::new(UsbCamera {
            camera: camera.clone(),
            ui: thread::current().id(),
            blocked: Mutex::new(Some((started, blocked))),
        })));
        (app, camera, wait, release)
    }

    fn wait_until(mut done: impl FnMut() -> bool) {
        let limit = Instant::now() + Duration::from_secs(3);
        while !done() {
            assert!(Instant::now() < limit, "camera reply timed out");
            thread::yield_now();
        }
    }

    #[test]
    fn slow_position_read_does_not_block_or_overwrite_a_manual_reset() {
        let (mut app, _, wait, release) = camera();
        let ctx = Context::default();
        let start = Instant::now();
        app.controller.set_pantilt_absolute(36000, 18000).unwrap();
        app.poll_camera(&ctx, start);
        wait.recv_timeout(Duration::from_secs(3)).unwrap();
        crate::framing::reset_view(&mut app.state, &app.controller);
        release.send(()).unwrap();
        // Wait until the old transfer has relinquished the real controller,
        // then process its reply before a periodic refresh could hide it.
        let GuiTransport::Usb(usb) = app.controller.transport() else {
            unreachable!()
        };
        wait_until(|| Arc::strong_count(usb) == 1);
        app.poll_camera(&ctx, start + Duration::from_millis(50));
        assert_eq!((app.state.pan_deg, app.state.tilt_deg), (0., 0.));
        app.controller.set_pantilt_absolute(7200, 0).unwrap();
        wait_until(|| {
            app.poll_camera(&ctx, start + Duration::from_millis(500));
            assert_ne!(app.state.pan_deg, 10.);
            app.state.pan_deg == 2.
        });
        assert_eq!(app.state.tilt_deg, 0.);
    }

    #[test]
    fn tracking_selection_waits_for_the_camera_without_blocking_a_cancel_or_switch() {
        for action in ["cancel", "switch", "finish"] {
            let (mut app, camera, _wait, _release) = camera();
            let ctx = Context::default();
            app.set_video_mode(VideoMode::AutoTracking);
            let start = Instant::now() + Duration::from_millis(250);
            wait_until(|| {
                app.poll_camera(&ctx, start);
                !camera.command_log().is_empty()
            });
            let selected = camera.command_log();
            assert_eq!(selected.len(), 1);
            assert_eq!(selected[0].2, xu1_selectors::TRACK_OBJECT_SELECT);
            assert_eq!(&selected[0].3[..4], &[208, 7, 160, 15]);
            app.poll_camera(&ctx, start + Duration::from_millis(29));
            assert_eq!(camera.command_log().len(), 1, "premature mode write");
            match action {
                "cancel" => app.set_video_mode(VideoMode::Normal),
                "switch" => app.switch_to_simulator(CameraModel::Link2),
                _ => {}
            }
            app.poll_camera(&ctx, start + Duration::from_millis(31));
            let commands = camera.command_log();
            if action == "switch" {
                assert_eq!(commands.len(), 1);
            } else {
                assert_eq!(commands.len(), 2);
                assert_eq!(commands[1].2, xu1_selectors::VIDEO_MODE);
                assert_eq!(commands[1].3[0], u8::from(action == "finish"));
            }
        }
    }
}
