use std::{
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc, Arc,
    },
    time::{Duration, Instant},
};

use egui::Context;
use open_360_link_protocol::{
    list_connected_cameras, CameraModel, DeviceInfo, DiscoveredCamera, Insta360CameraController,
    NusbTransport, PresetFlag, TransportError, UvcControlTransport, UvcRequest,
};

use crate::{
    device_state,
    state::CameraAppState,
    transport::{DeviceSelection, GuiTransport},
    video_engine::{CaptureDevice, VideoPreviewEngine},
    Insta360App,
};

const DISCOVERY_TIMEOUT: Duration = Duration::from_secs(8);
const TIMEOUT_MESSAGE: &str =
    "Camera discovery timed out. Check the USB connection and refresh cameras.";

struct Session {
    controller: Insta360CameraController<GuiTransport>,
    info: DeviceInfo,
    apply: Box<dyn FnOnce(&mut CameraAppState) + Send>,
    preset_flags: Option<Result<PresetFlag, TransportError>>,
}

enum Event {
    SelectionLost(Vec<DiscoveredCamera>),
    Devices(Vec<DiscoveredCamera>, DiscoveredCamera, Vec<CaptureDevice>),
    Finished(Result<Option<Session>, String>),
}

struct Reporter {
    deadline: Instant,
    canceled: Arc<AtomicBool>,
    events: mpsc::Sender<Event>,
    ctx: Context,
}

impl Reporter {
    fn check(&self) -> Result<(), String> {
        if self.canceled.load(Ordering::Acquire) || Instant::now() >= self.deadline {
            return Err(TIMEOUT_MESSAGE.to_owned());
        }
        Ok(())
    }

    fn send(&self, event: Event) {
        if self.events.send(event).is_ok() {
            self.ctx.request_repaint();
        }
    }
}

// Stop between USB reads on timeout, a new selection, or window close.
struct InitialRead<'a> {
    device: &'a GuiTransport,
    job: &'a Reporter,
    received: AtomicBool,
}

impl UvcControlTransport for InitialRead<'_> {
    fn camera_info(&self) -> &DiscoveredCamera {
        self.device.camera_info()
    }
    fn usb_serial_number(&self) -> Option<&str> {
        self.device.usb_serial_number()
    }
    fn set_cur(&self, _: u8, _: u8, _: &[u8]) -> Result<(), TransportError> {
        Err(TransportError::Usb(
            "Initial discovery may only read controls".into(),
        ))
    }
    fn get_req(
        &self,
        req: UvcRequest,
        unit: u8,
        selector: u8,
        len: usize,
    ) -> Result<Vec<u8>, TransportError> {
        self.job.check().map_err(TransportError::Usb)?;
        if req == UvcRequest::SetCur {
            return Err(TransportError::Usb(
                "Initial discovery may only read controls".into(),
            ));
        }
        let data = self.device.get_req(req, unit, selector, len)?;
        if !data.is_empty() {
            self.received.store(true, Ordering::Relaxed);
        }
        Ok(data)
    }
}

fn discover(
    job: &Reporter,
    cameras: Vec<DiscoveredCamera>,
    preferred: Option<DiscoveredCamera>,
) -> Result<Option<Session>, String> {
    let Some(first) = cameras.first() else {
        return Ok(None);
    };
    let selected = match preferred {
        Some(camera) => match cameras.iter().find(|c| c.unique_id == camera.unique_id) {
            Some(found) => found.clone(),
            None => {
                job.send(Event::SelectionLost(cameras));
                return Err("The selected camera was disconnected.".into());
            }
        },
        None => first.clone(),
    };
    job.check()?;
    let video = VideoPreviewEngine::discover_capture_devices();
    job.check()?;
    job.send(Event::Devices(cameras, selected.clone(), video));
    let transport = GuiTransport::Usb(
        NusbTransport::open_by_info(selected).map_err(|error| error.to_string())?,
    );
    job.check()?;
    read_session(transport, job).map(Some)
}

fn read_session(transport: GuiTransport, job: &Reporter) -> Result<Session, String> {
    let probe = Insta360CameraController::new(InitialRead {
        device: &transport,
        job,
        received: AtomicBool::new(false),
    });
    let (info, apply) = device_state::read(&probe);
    let preset_flags = (probe.model() != CameraModel::Link
        && probe.capabilities().has_physical_gimbal)
        .then(|| probe.get_preset_flags());
    if !probe.transport().received.load(Ordering::Relaxed) {
        return Err("The camera did not respond to USB control requests.".into());
    }
    Ok(Session {
        controller: Insta360CameraController::new(transport),
        info,
        apply: Box::new(apply),
        preset_flags,
    })
}

#[derive(Default)]
pub(super) struct Discovery {
    pending: Option<Pending>,
    workers: Arc<AtomicUsize>,
}

struct Pending {
    events: mpsc::Receiver<Event>,
    deadline: Instant,
    canceled: Arc<AtomicBool>,
    timed_out: bool,
}

struct Running(Arc<AtomicUsize>);

impl Drop for Running {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Release);
    }
}

impl Discovery {
    pub(super) fn start(&mut self, ctx: &Context, preferred: Option<DiscoveredCamera>) {
        self.spawn(ctx, DISCOVERY_TIMEOUT, move |job| {
            let cameras = list_connected_cameras().map_err(|error| error.to_string())?;
            discover(job, cameras, preferred)
        });
    }

    fn spawn(
        &mut self,
        ctx: &Context,
        timeout: Duration,
        find: impl FnOnce(&Reporter) -> Result<Option<Session>, String> + Send + 'static,
    ) {
        if (self.pending.is_some() && !self.timed_out()) || !self.can_start() {
            return;
        }
        let (sender, events) = mpsc::channel();
        let canceled = Arc::new(AtomicBool::new(false));
        let deadline = Instant::now() + timeout;
        let reporter = Reporter {
            canceled: canceled.clone(),
            deadline,
            events: sender,
            ctx: ctx.clone(),
        };
        self.workers.fetch_add(1, Ordering::AcqRel);
        let running = Running(self.workers.clone());
        std::thread::spawn(move || {
            let _running = running;
            let result = find(&reporter);
            reporter.send(Event::Finished(result));
        });
        self.pending = Some(Pending {
            events,
            deadline,
            canceled,
            timed_out: false,
        });
    }

    pub(super) fn is_pending(&self) -> bool {
        self.pending.is_some()
    }

    pub(super) fn timed_out(&self) -> bool {
        self.pending.as_ref().is_some_and(|p| p.timed_out)
    }

    pub(super) fn can_start(&self) -> bool {
        self.workers.load(Ordering::Acquire) < 2
    }

    pub(super) fn cancel(&mut self) {
        self.pending = None;
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        self.canceled.store(true, Ordering::Release);
    }
}

impl Insta360App {
    pub(super) fn poll_discovery(&mut self, ctx: &Context) {
        let Some(mut job) = self.startup.pending.take() else {
            return;
        };
        loop {
            match job.events.try_recv() {
                Ok(Event::SelectionLost(cameras)) => {
                    self.connected_cameras = cameras;
                    self.switch_camera(DeviceSelection::Simulate(CameraModel::Link2));
                }
                Ok(Event::Devices(cameras, selected, devices)) => {
                    self.selected_device = DeviceSelection::Usb(selected);
                    self.connected_cameras = cameras;
                    self.video_engine.set_capture_devices(devices);
                    self.auto_select_insta360_video_feed();
                }
                Ok(Event::Finished(Ok(Some(session)))) => {
                    self.controller = session.controller;
                    self.state.device_info = session.info;
                    (session.apply)(&mut self.state);
                    self.state.ptz_presets.connect_with_flags(
                        &self.controller,
                        true,
                        &self.state.device_info.serial_number,
                        || {
                            session
                                .preset_flags
                                .unwrap_or(Err(TransportError::DeviceNotFound))
                        },
                    );
                    return;
                }
                Ok(Event::Finished(Ok(None))) => {
                    self.connected_cameras.clear();
                    self.switch_camera(DeviceSelection::Simulate(CameraModel::Link2));
                    return;
                }
                Ok(Event::Finished(Err(error))) => {
                    self.state
                        .show_toast(format!("Could not connect camera: {error}"), true);
                    return;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.state
                        .show_toast("Camera discovery stopped. Refresh cameras to retry.", true);
                    return;
                }
                Err(mpsc::TryRecvError::Empty) => break,
            }
        }
        // A system call may outlive the deadline. Keep a working preview and allow one
        // replacement attempt while the old driver call drains.
        if !job.timed_out && Instant::now() >= job.deadline {
            job.canceled.store(true, Ordering::Release);
            job.timed_out = true;
            self.state.show_toast(TIMEOUT_MESSAGE, true);
        }
        if !job.timed_out {
            ctx.request_repaint_after(job.deadline.saturating_duration_since(Instant::now()));
        } else if !self.startup.can_start() {
            ctx.request_repaint_after(Duration::from_millis(500));
        }
        self.startup.pending = Some(job);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{settings::Appearance, theme::InsTheme};
    use egui::{
        output::OutputEvent, Event as InputEvent, FullOutput, Key, Modifiers, RawInput, Rect,
    };
    use open_360_link_protocol::MockCameraTransport;

    const TEST_LIMIT: Duration = Duration::from_secs(5);

    fn wait_until(mut condition: impl FnMut() -> bool) {
        let until = Instant::now() + TEST_LIMIT;
        while !condition() {
            assert!(
                Instant::now() < until,
                "discovery worker did not report back"
            );
            std::thread::yield_now();
        }
    }

    fn paint(app: &mut Insta360App, ctx: &Context, key: Option<Key>) -> FullOutput {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1100., 700.),
            )),
            events: key
                .into_iter()
                .map(|key| InputEvent::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                })
                .collect(),
            ..Default::default()
        };
        ctx.run(input, |ctx| {
            app.poll_discovery(ctx);
            let theme = InsTheme::new(false);
            app.render_workspace(ctx, &theme);
            app.render_modals(ctx, &theme);
        })
    }

    fn has_text(output: &FullOutput, text: &str) -> bool {
        output.shapes.iter().any(
            |entry| matches!(&entry.shape, egui::Shape::Text(shape) if shape.galley.text() == text),
        )
    }

    #[test]
    fn slow_discovery_paints_settings_and_keeps_user_choices_when_the_camera_arrives() {
        let ctx = Context::default();
        let mut app = Insta360App::disconnected(CameraAppState::default());
        let camera = MockCameraTransport::new(CameraModel::Link2C);
        let monitored = camera.clone();
        let (enumerate, after_enumeration) = mpsc::channel();
        let (probe, after_open) = mpsc::channel();
        app.startup.spawn(&ctx, TEST_LIMIT, move |job| {
            after_enumeration.recv_timeout(TEST_LIMIT).unwrap();
            job.send(Event::Devices(
                vec![camera.camera_info().clone()],
                camera.camera_info().clone(),
                vec![],
            ));
            after_open.recv_timeout(TEST_LIMIT).unwrap();
            read_session(GuiTransport::Mock(camera), job).map(Some)
        });
        assert!(has_text(
            &paint(&mut app, &ctx, None),
            "Finding your camera"
        ));
        for _ in 0..15 {
            let frame = paint(&mut app, &ctx, Some(Key::Tab));
            if frame.platform_output.events.iter().any(|event| {
                matches!(event,
                    OutputEvent::FocusGained(info) if info.label.as_deref() == Some("Settings")
                )
            }) {
                paint(&mut app, &ctx, Some(Key::Enter));
                break;
            }
        }
        assert!(app.state.show_preferences);
        assert!(has_text(&paint(&mut app, &ctx, None), "Appearance"));
        paint(&mut app, &ctx, Some(Key::Escape));
        assert!(!app.state.show_preferences);

        enumerate.send(()).unwrap();
        wait_until(|| {
            app.poll_discovery(&ctx);
            matches!(app.selected_device, DeviceSelection::Usb(_))
        });
        assert!(!app.has_camera_controls());
        assert!(has_text(
            &paint(&mut app, &ctx, None),
            "Reading camera controls…"
        ));
        app.state.preview_open = false;
        app.state.appearance = Appearance::Light;
        app.state.show_preferences = true;
        probe.send(()).unwrap();
        wait_until(|| app.startup.workers.load(Ordering::Acquire) == 0);
        // UI may process a valid queued result after a slow render or a minimized window.
        app.startup.pending.as_mut().unwrap().deadline = Instant::now();
        app.poll_discovery(&ctx);
        assert!(app.has_camera_controls());
        assert_eq!(app.controller.model(), CameraModel::Link2C);
        assert!(!app.state.device_info.serial_number.is_empty());
        assert!(app.state.show_preferences);
        assert_eq!(app.state.appearance, Appearance::Light);
        assert!(!app.state.preview_open);
        assert!(app.video_engine.active_capture_device().is_none());
        let requests = monitored.command_log();
        assert!(requests.iter().all(|(req, ..)| *req != UvcRequest::SetCur));
    }

    #[test]
    fn timeout_can_retry_with_a_stuck_driver_and_a_late_result_cannot_replace_the_selection() {
        let ctx = Context::default();
        let mut app = Insta360App::disconnected(CameraAppState::default());
        let (finish_first, first_gate) = mpsc::channel();
        app.startup.spawn(&ctx, Duration::ZERO, move |job| {
            first_gate.recv_timeout(TEST_LIMIT).unwrap();
            assert!(job.check().is_err());
            let transport = GuiTransport::Mock(MockCameraTransport::new(CameraModel::Link));
            let probe = InitialRead {
                device: &transport,
                job,
                received: AtomicBool::new(false),
            };
            assert!(probe.get_req(UvcRequest::GetCur, 0, 0, 1).is_err());
            assert!(probe.set_cur(0, 0, &[0]).is_err());
            assert!(transport.command_log().unwrap().is_empty());
            assert!(read_session(transport, job).is_err());
            Ok(None)
        });
        app.poll_discovery(&ctx);
        assert!(app.startup.timed_out());
        assert!(has_text(&paint(&mut app, &ctx, None), "Camera unavailable"));
        let (finish_second, second_gate) = mpsc::channel();
        app.startup.spawn(&ctx, Duration::ZERO, move |_| {
            second_gate.recv_timeout(TEST_LIMIT).unwrap();
            Ok(None)
        });
        app.poll_discovery(&ctx);
        assert!(!app.startup.can_start());
        app.startup
            .spawn(&ctx, TEST_LIMIT, |_| panic!("unexpected third driver call"));
        assert!(has_text(
            &paint(&mut app, &ctx, None),
            "Waiting for camera driver"
        ));
        app.switch_camera(DeviceSelection::Simulate(CameraModel::Link2C));
        finish_first.send(()).unwrap();
        finish_second.send(()).unwrap();
        wait_until(|| app.startup.workers.load(Ordering::Acquire) == 0);
        app.poll_discovery(&ctx);
        assert_eq!(
            app.selected_device,
            DeviceSelection::Simulate(CameraModel::Link2C)
        );
        assert_eq!(app.controller.model(), CameraModel::Link2C);
    }

    #[test]
    fn refresh_lists_the_replacement_camera_without_binding_it_to_the_old_selection() {
        let ctx = Context::default();
        let mut app = Insta360App::disconnected(CameraAppState::default());
        let old = MockCameraTransport::new(CameraModel::Link)
            .camera_info()
            .clone();
        let new = MockCameraTransport::new(CameraModel::Link2C)
            .camera_info()
            .clone();
        app.connected_cameras = vec![old.clone()];
        app.selected_device = DeviceSelection::Usb(old.clone());
        let inventory = vec![new.clone()];
        app.startup.spawn(&ctx, TEST_LIMIT, move |job| {
            discover(job, inventory, Some(old))
        });
        wait_until(|| app.startup.workers.load(Ordering::Acquire) == 0);
        app.poll_discovery(&ctx);
        assert_eq!(app.connected_cameras, vec![new]);
        assert!(matches!(app.selected_device, DeviceSelection::Simulate(_)));
        assert!(app.video_engine.active_capture_device().is_none());
    }

    #[test]
    fn control_open_failure_keeps_the_identified_camera_and_disables_its_controls() {
        let ctx = Context::default();
        let mut app = Insta360App::disconnected(CameraAppState::default());
        let info = MockCameraTransport::new(CameraModel::Link)
            .camera_info()
            .clone();
        let expected = info.clone();
        app.startup.spawn(&ctx, TEST_LIMIT, move |job| {
            job.send(Event::Devices(vec![info.clone()], info, vec![]));
            Err("USB interface busy".to_owned())
        });
        wait_until(|| app.startup.workers.load(Ordering::Acquire) == 0);
        app.poll_discovery(&ctx);
        assert_eq!(app.selected_device, DeviceSelection::Usb(expected));
        assert!(!app.has_camera_controls());
        assert!(has_text(&paint(&mut app, &ctx, None), "Retry controls"));
    }
}
