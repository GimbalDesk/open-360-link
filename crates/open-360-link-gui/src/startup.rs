use std::{
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc, Arc,
    },
    time::{Duration, Instant},
};

use egui::Context;
use open_360_link_protocol::{
    CameraModel, DeviceInfo, DiscoveredCamera, Insta360CameraController,
    MockCameraTransport, NusbTransport, PresetFlag, TransportError, UvcControlTransport,
    UvcRequest,
};

mod hotplug;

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
    Connection(hotplug::ConnectionId, Option<String>),
    Choose(Vec<DiscoveredCamera>),
    SelectionLost(Vec<DiscoveredCamera>),
    Devices(
        Vec<DiscoveredCamera>,
        DiscoveredCamera,
        Result<Vec<CaptureDevice>, String>,
    ),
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

    // A USB arrival can precede the firmware, control interface and UVC node.
    // Retry only on the discovery worker, within its existing cancellation deadline.
    fn probe<T>(
        &self,
        reconnect: bool,
        mut read: impl FnMut() -> T,
        ready: impl Fn(&T) -> bool,
    ) -> Result<T, String> {
        self.check()?;
        let mut result = read();
        for delay in [150, 350, 750].map(Duration::from_millis) {
            self.check()?;
            if !reconnect || ready(&result) || Instant::now() + delay >= self.deadline {
                break;
            }
            std::thread::sleep(delay);
            self.check()?;
            result = read();
        }
        self.check()?;
        Ok(result)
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
    selected: DiscoveredCamera,
    reusable: Option<GuiTransport>,
    reconnect: bool,
    video_devices: impl FnMut() -> Result<Vec<CaptureDevice>, String>,
) -> Result<Option<Session>, String> {
    let video = job.probe(reconnect, video_devices, |video| {
        video.as_ref().is_ok_and(|devices| {
            CaptureDevice::for_camera(devices, &selected, &cameras).is_some()
        })
    })?;
    job.send(Event::Devices(cameras, selected.clone(), video));
    let transport = match reusable {
        Some(transport) if transport.camera_info().unique_id == selected.unique_id => transport,
        _ => GuiTransport::Usb(Arc::new(
            NusbTransport::open_by_info(selected).map_err(|error| error.to_string())?,
        )),
    };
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
    usb: hotplug::Usb,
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
        self.usb.cancel();
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        self.canceled.store(true, Ordering::Release);
    }
}

impl Insta360App {
    fn discover_with(
        &mut self,
        ctx: &Context,
        preferred: Option<DiscoveredCamera>,
        find: impl FnOnce(
                &Reporter,
                Option<hotplug::Target>,
                Option<DiscoveredCamera>,
                Option<GuiTransport>,
            ) -> Result<Option<Session>, String>
            + Send
            + 'static,
    ) {
        let switching = preferred.as_ref().is_some_and(|target|
            !matches!(&self.selected_device, DeviceSelection::Usb(current) if current.unique_id == target.unique_id)
        );
        if switching && self.state.is_recording {
            self.state
                .show_toast("Stop recording to switch cameras.", false);
            return;
        }
        if !self.startup.can_start()
            || (!switching && self.startup.is_pending() && !self.startup.timed_out())
        {
            return;
        }

        // Hand the open interface to the worker before another probe can claim it. Pending
        // controls stay keyed to their original camera, and the UI has no live USB handle.
        let reuse = self.has_camera_controls()
            && preferred
                .as_ref()
                .is_some_and(|target| target.unique_id == self.controller.camera_info().unique_id)
            && !switching;
        let active = self.clear_camera_interaction();
        if reuse {
            self.state.ptz_presets.suspend();
        } else {
            self.state.ptz_presets.disconnect();
        }
        // Refresh and hotplug must agree on which camera may be opened.
        // Only an explicit selection can override a missing camera's identity.
        let target = if preferred.is_none() {
            self.startup.usb.waiting.clone()
        } else {
            None
        };
        let previous_serial = reuse.then(|| self.state.device_info.serial_number.clone());
        let placeholder = GuiTransport::Mock(MockCameraTransport::new(CameraModel::Link2));
        let outgoing = std::mem::replace(
            &mut self.controller,
            Insta360CameraController::new(placeholder),
        );
        if let Some(target) = preferred.as_ref().filter(|_| switching) {
            self.video_engine.stop_physical_capture();
            self.state.device_info = DeviceInfo::default();
            self.state.select_preview_camera(None);
            self.selected_device = DeviceSelection::Usb(target.clone());
        }
        if switching {
            self.startup.cancel();
        } else {
            self.startup.pending = None;
        }
        self.startup.spawn(ctx, DISCOVERY_TIMEOUT, move |job| {
            active.finish(&outgoing);
            let reusable = reuse.then(move || outgoing.into_transport());
            let mut session = find(job, target, preferred, reusable)?;
            if let (Some(session), Some(serial)) = (&mut session, previous_serial) {
                if session.info.serial_number.is_empty() {
                    session.info.serial_number = serial;
                }
            }
            Ok(session)
        });
    }

    pub(super) fn poll_discovery(&mut self, ctx: &Context) {
        let Some(mut job) = self.startup.pending.take() else {
            return;
        };
        loop {
            match job.events.try_recv() {
                Ok(Event::Connection(id, key)) => {
                    if self.startup.usb.connected(id, key.clone()) {
                        self.state.select_preview_camera(key);
                    }
                }
                Ok(Event::Choose(cameras)) => {
                    self.connected_cameras = cameras;
                    self.state.ptz_presets.disconnect();
                    return;
                }
                Ok(Event::SelectionLost(cameras)) => {
                    self.usb_disconnected();
                    self.connected_cameras = cameras;
                    return;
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
                    self.state.ptz_presets.resume_with_flags(
                        &self.controller,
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
                    if matches!(self.selected_device, DeviceSelection::Usb(_)) {
                        self.usb_disconnected();
                    } else {
                        self.switch_to_simulator(CameraModel::Link2);
                        self.startup.usb.wait_for_first();
                    }
                    return;
                }
                Ok(Event::Finished(Err(error))) => {
                    self.state.ptz_presets.disconnect();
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
    use crate::{
        preference_file::LocalPreference,
        settings::Appearance,
        theme::InsTheme,
        video_engine::{MicrophoneStatus, RecordingCodec},
    };
    use egui::{
        output::OutputEvent, Event as InputEvent, FullOutput, Key, Modifiers, RawInput, Rect,
    };
    use open_360_link_protocol::MockCameraTransport;

    const TEST_LIMIT: Duration = Duration::from_secs(5);

    pub(super) fn wait_until(mut condition: impl FnMut() -> bool) {
        let until = Instant::now() + TEST_LIMIT;
        while !condition() {
            assert!(
                Instant::now() < until,
                "discovery worker did not report back"
            );
            std::thread::yield_now();
        }
    }

    pub(super) fn paint(app: &mut Insta360App, ctx: &Context, key: Option<Key>) -> FullOutput {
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
        let mut output = ctx.run_ui(input, |root_ui| {
            let ctx = root_ui.ctx();
            app.poll_discovery(ctx);
            let theme = InsTheme::new(false);
            app.render_workspace(root_ui, &theme);
            app.render_modals(root_ui.ctx(), &theme);
        });
        output.textures_delta.clear();
        output
    }

    pub(super) fn has_text(output: &FullOutput, text: &str) -> bool {
        output.shapes.iter().any(
            |entry| matches!(&entry.shape, egui::Shape::Text(shape) if shape.galley.text() == text),
        )
    }

    #[test]
    fn slow_discovery_paints_settings_and_keeps_user_choices_when_the_camera_arrives() {
        let ctx = Context::default();
        crate::theme::configure(&ctx);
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
                Ok(vec![]),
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
                    OutputEvent::FocusGained(info) if info.label.as_deref() == Some("App settings")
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
    fn preview_discovery_failure_keeps_camera_controls_and_explains_the_error() {
        let ctx = Context::default();
        crate::theme::configure(&ctx);
        let mut app = Insta360App::disconnected(CameraAppState::default());
        let camera = MockCameraTransport::new(CameraModel::Link);
        const ERROR: &str = "Install FFmpeg with DirectShow support.";
        app.startup.spawn(&ctx, TEST_LIMIT, move |job| {
            let info = camera.camera_info().clone();
            job.send(Event::Devices(vec![info.clone()], info, Err(ERROR.into())));
            read_session(GuiTransport::Mock(camera), job).map(Some)
        });
        wait_until(|| app.startup.workers.load(Ordering::Acquire) == 0);
        let frame = paint(&mut app, &ctx, None);
        assert!(app.has_camera_controls());
        assert!(has_text(&frame, "Preview unavailable"));
        assert!(has_text(&frame, ERROR));
    }

    #[test]
    fn timeout_can_retry_with_a_stuck_driver_and_a_late_result_cannot_replace_the_selection() {
        let ctx = Context::default();
        crate::theme::configure(&ctx);
        let mut app = Insta360App::disconnected(CameraAppState::default());
        let (finish_first, first_gate) = mpsc::channel();
        let camera = MockCameraTransport::new(CameraModel::Link);
        let late_camera = camera.clone();
        app.startup.spawn(&ctx, Duration::ZERO, move |job| {
            first_gate.recv_timeout(TEST_LIMIT).unwrap();
            let info = late_camera.camera_info().clone();
            job.send(Event::Devices(vec![info.clone()], info, Ok(vec![])));
            read_session(GuiTransport::Mock(late_camera), job).map(Some)
        });
        let directory = tempfile::tempdir().unwrap();
        let requests = crate::updates::tests::enabled(&mut app, directory.path());
        app.poll_updates(&ctx);
        assert!(matches!(
            requests.try_recv(),
            Err(mpsc::TryRecvError::Empty)
        ));
        app.poll_discovery(&ctx);
        assert!(app.startup.timed_out());
        app.poll_updates(&ctx);
        crate::updates::tests::deliver(&requests);
        app.poll_updates(&ctx);
        assert!(has_text(&paint(&mut app, &ctx, None), "Update available"));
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
        app.switch_to_simulator(CameraModel::Link2C);
        finish_first.send(()).unwrap();
        finish_second.send(()).unwrap();
        wait_until(|| app.startup.workers.load(Ordering::Acquire) == 0);
        app.poll_discovery(&ctx);
        assert_eq!(
            app.selected_device,
            DeviceSelection::Simulate(CameraModel::Link2C)
        );
        assert_eq!(app.controller.model(), CameraModel::Link2C);
        assert!(camera.command_log().is_empty());
    }

    pub(super) fn connected_fixture() -> (Insta360App, MockCameraTransport, Vec<CaptureDevice>) {
        let camera = MockCameraTransport::new(CameraModel::Link2C);
        let info = camera.camera_info().clone();
        let mut app = Insta360App::disconnected(CameraAppState::default());
        let (video, devices) = VideoPreviewEngine::live_fixture(&info);
        app.video_engine = video;
        app.selected_device = DeviceSelection::Usb(info.clone());
        app.connected_cameras = vec![info];
        app.controller = Insta360CameraController::new(GuiTransport::Mock(camera.clone()));
        app.state.ptz_presets.connect(&app.controller, true, "");
        app.state.stream_initialized = true;
        (app, camera, devices)
    }

    #[test]
    fn camera_restart_waits_for_recording_and_factory_reset_can_be_cancelled() {
        let ctx = Context::default();
        crate::theme::configure(&ctx);
        let (mut app, camera, _) = connected_fixture();
        app.state.show_preferences = true;
        app.state.preference_tab = crate::state::PreferenceTab::GetLog;
        app.state.is_recording = true;
        paint(&mut app, &ctx, None);
        assert!(has_text(
            &paint(&mut app, &ctx, None),
            "Stop recording before restarting the camera."
        ));
        app.state.is_recording = false;
        paint(&mut app, &ctx, Some(Key::Escape));
        app.state.show_factory_reset_pop = true;
        paint(&mut app, &ctx, None);
        assert!(has_text(&paint(&mut app, &ctx, None), "Restore settings"));
        paint(&mut app, &ctx, Some(Key::Escape));
        assert!(!app.state.show_factory_reset_pop);
        assert!(camera.command_log().is_empty());
    }

    #[test]
    fn connected_refresh_keeps_the_live_source_and_resuming_a_released_camera_is_explicit() {
        let ctx = Context::default();
        crate::theme::configure(&ctx);
        for preview_open in [true, false] {
            let (mut app, camera, devices) = connected_fixture();
            let info = camera.camera_info().clone();
            app.state.preview_open = preview_open;
            if !preview_open {
                app.video_engine.stop_physical_capture();
            }
            app.state.is_recording = preview_open;
            let (finish, gate) = mpsc::channel();
            app.discover_with(&ctx, Some(info.clone()), move |job, _, preferred, old| {
                let info = preferred.unwrap();
                job.send(Event::Devices(vec![info.clone()], info, Ok(devices)));
                gate.recv_timeout(TEST_LIMIT).unwrap();
                read_session(old.expect("refresh must reuse the open interface"), job).map(Some)
            });
            assert!(!app.has_camera_controls());
            let frame = paint(&mut app, &ctx, None);
            assert!(has_text(&frame, "Reading camera controls…"));
            if preview_open {
                let other = MockCameraTransport::new(CameraModel::Link)
                    .camera_info()
                    .clone();
                app.discover_with(&ctx, Some(other), |_, _, _, _| {
                    panic!("cannot switch while recording")
                });
                assert_eq!(app.selected_device, DeviceSelection::Usb(info));
            }
            finish.send(()).unwrap();
            wait_until(|| app.startup.workers.load(Ordering::Acquire) == 0);
            app.poll_discovery(&ctx);
            assert!(app.has_camera_controls());
            assert_eq!(app.video_engine.has_live_physical_frame(), preview_open);
            assert_eq!(
                app.video_engine.active_capture_device().is_some(),
                preview_open
            );
            assert_eq!(app.state.is_recording, preview_open);
            assert_eq!(app.state.preview_open, preview_open);
            assert!(camera.command_log().is_empty());
        }
    }

    #[test]
    #[ignore = "requires FFmpeg with libx264 and HEVC encoding support, plus ffprobe"]
    fn refreshing_during_recording_keeps_a_decodable_video() {
        let ctx = Context::default();
        for (saved_codec, expected_codec, expected_tag, denied) in [
            (None, "h264", "avc1", false),
            (Some(RecordingCodec::Hevc), "hevc", "hvc1", false),
            (Some(RecordingCodec::H264), "h264", "avc1", true),
        ] {
            let directory = tempfile::tempdir().unwrap();
            let pref_file = directory.path().join("recording-codec.json");
            if let Some(codec) = saved_codec {
                codec.save_to(&pref_file).unwrap();
            }
            let (mut app, camera, devices) = connected_fixture();
            let id = hotplug::ConnectionId::Fixture;
            app.startup.usb.connected(id, Some("original".into()));
            app.state.format_preset = crate::formats::CaptureFormat::new(1920, 1080, 60);
            #[cfg(target_os = "macos")]
            {
                app.state.lock_video_format = true;
            }
            app.video_engine.set_requested_fps_fixture(60);
            app.state.recording_codec = Some(RecordingCodec::load_from(&pref_file));
            app.state.recording_dir = directory.path().join("recordings");
            app.state.recording_microphone = true;
            app.video_engine
                .recording_fixture_frame([200, 60, 30], Duration::ZERO);
            assert_eq!(app.video_engine.microphone_status(), MicrophoneStatus::Off);
            let requests = crate::updates::tests::enabled(&mut app, directory.path());
            app.poll_updates(&ctx);
            if denied {
                // This copy has an approved update already waiting before capture.
                #[cfg(target_os = "macos")]
                crate::updates::tests::enable_install(&mut app, directory.path());
                crate::updates::tests::deliver(&requests);
                app.poll_updates(&ctx);
                app.toggle_recording(&ctx);
            } else {
                app.toggle_recording(&ctx);
                crate::updates::tests::deliver(&requests);
            }
            let check_footer = |app: &mut Insta360App, expected| {
                app.poll_updates(&ctx);
                let mut out = ctx.run_ui(RawInput::default(), |ui| {
                    app.app_settings_footer(ui, &InsTheme::new(false));
                });
                out.textures_delta.clear();
                assert_eq!(
                    has_text(&out, "Update available"),
                    expected,
                    "recording busy = {}, saving MP4 = {}",
                    app.state.recording_busy(),
                    app.video_engine.is_saving_recording()
                );
            };
            check_footer(&mut app, false);
            assert!(app.state.preparing_recording);
            assert!(!app.state.is_recording);
            app.video_engine
                .recording_fixture_microphone(denied.then_some("Microphone permission denied."));
            wait_for_recording_setup(&mut app, &ctx);
            assert!(app.state.is_recording, "{:?}", app.state.toast_message);
            check_footer(&mut app, false);
            assert!(match app.video_engine.microphone_status() {
                MicrophoneStatus::Unavailable(reason) =>
                    denied && reason.contains("permission denied"),
                MicrophoneStatus::Active(level) => !denied && level > 0.0,
                _ => false,
            });

            let info = camera.camera_info().clone();
            app.discover_with(&ctx, Some(info), move |job, _, preferred, old| {
                // A failed firmware read on the still-open USB connection.
                job.send(Event::Connection(id, None));
                let selected = preferred.unwrap();
                job.send(Event::Devices(vec![selected.clone()], selected, Ok(devices)));
                read_session(old.unwrap(), job).map(Some)
            });
            wait_until(|| app.startup.workers.load(Ordering::Acquire) == 0);
            app.poll_discovery(&ctx);
            assert!(app.video_engine.is_recording());
            assert_eq!(app.state.format_preset.fps(), 60);
            #[cfg(target_os = "macos")]
            assert!(app.state.lock_video_format);
            // A capture stall must keep the original duration and audio timeline.
            app.video_engine
                .recording_fixture_frame([30, 60, 200], Duration::from_millis(200));
            app.state.ui_mode = crate::state::UiMode::Toolbar;
            let mut toolbar = |events| {
                let input = RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(580., 100.))),
                    events,
                    ..Default::default()
                };
                let mut output = ctx.run_ui(input, |ui| {
                    app.render_toolbar_mode(ui, &InsTheme::new(false))
                });
                output.textures_delta.clear();
                output
            };
            let stop = toolbar(vec![]).shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == "Stop recording" =>
                    Some(t.visual_bounding_rect().center()),
                _ => None,
            }).expect("compact stop button");
            for pressed in [true, false] {
                toolbar(vec![
                    InputEvent::PointerMoved(stop),
                    InputEvent::PointerButton {
                        pos: stop,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ]).drop_without_applying_deltas();
            }
            assert!(!app.video_engine.is_recording());
            assert!(!app.state.recording_busy());
            assert!(app.video_engine.is_saving_recording());
            check_footer(&mut app, false);
            #[cfg(target_os = "macos")]
            if denied {
                crate::updates::tests::assert_no_install_during_save(&mut app);
            }
            wait_until(|| {
                app.poll_saved_recording();
                !app.video_engine.is_saving_recording()
            });
            check_footer(&mut app, true);
            let (toast, _, warning) = app.state.toast_message.as_ref().unwrap();
            assert!(toast.starts_with("Saved "), "{toast}");
            assert_eq!(*warning, denied, "{toast}");
            assert_eq!(toast.contains("Microphone permission denied"), denied);

            let mut recordings = app.state.recording_dir.read_dir().unwrap();
            let path = recordings.next().unwrap().unwrap().path();
            assert!(recordings.next().is_none());
            let probe = std::process::Command::new("ffprobe")
                .args([
                    "-v",
                    "error",
                    "-count_frames",
                    "-show_entries",
                    "stream=codec_name,codec_tag_string,nb_read_frames:stream_tags=encoder",
                    "-of",
                    "default=noprint_wrappers=1",
                ])
                .arg(&path)
                .output()
                .unwrap();
            assert!(
                probe.status.success(),
                "{}",
                String::from_utf8_lossy(&probe.stderr)
            );
            let metadata = String::from_utf8(probe.stdout).unwrap();
            eprintln!("{metadata}");
            assert!(metadata
                .lines()
                .any(|line| line == format!("codec_name={expected_codec}")));
            assert!(metadata
                .lines()
                .any(|line| line == format!("codec_tag_string={expected_tag}")));
            let video_frames = metadata
                .lines()
                .find_map(|line| line.strip_prefix("nb_read_frames="))
                .unwrap()
                .parse::<u32>()
                .unwrap();
            assert!(video_frames >= 7, "{metadata}");
            // Hold red through the capture gap, then switch to blue on the final write.
            let video = std::process::Command::new("ffmpeg")
                .args(["-v", "error", "-i"])
                .arg(&path)
                .args(["-frames:v", "7", "-pix_fmt", "rgb24", "-f", "rawvideo", "-"])
                .output()
                .unwrap();
            assert!(
                video.status.success(),
                "{}",
                String::from_utf8_lossy(&video.stderr)
            );
            let frames = video.stdout.chunks_exact(128 * 128 * 3);
            assert_eq!(frames.len(), 7);
            for (index, frame) in frames.enumerate() {
                let expected = if index < 6 { [200, 60, 30] } else { [30, 60, 200] };
                assert!(
                    frame[..3].iter().zip(expected).all(|(&v, e)| v.abs_diff(e) < 15),
                    "frame {index} starts with {:?}",
                    &frame[..3]
                );
            }
            assert_eq!(
                metadata.lines().any(|line| line == "codec_name=aac"),
                !denied
            );
            if !denied {
                let sound = std::process::Command::new("ffmpeg")
                    .args(["-v", "error", "-i"])
                    .arg(&path)
                    .args(["-map", "0:a:0", "-f", "s16le", "-"])
                    .output()
                    .unwrap();
                assert!(
                    sound.status.success(),
                    "{}",
                    String::from_utf8_lossy(&sound.stderr)
                );
                assert!(sound.stdout.chunks_exact(2).any(|bytes| {
                    i16::from_le_bytes(bytes.try_into().unwrap()).unsigned_abs() > 5_000
                }));
            }
        }
    }

    fn wait_for_recording_setup(app: &mut Insta360App, ctx: &Context) {
        let deadline = Instant::now() + Duration::from_secs(12);
        while app.state.preparing_recording {
            assert!(Instant::now() < deadline, "recording setup did not finish");
            app.poll_recording_preparation(ctx);
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn missing_ffmpeg_offers_copy_and_retry_without_interrupting_preview() {
        let ctx = Context::default();
        crate::theme::configure(&ctx);
        let (mut app, _, _) = connected_fixture();
        let directory = tempfile::tempdir().unwrap();
        app.state.recording_dir = directory.path().to_owned();
        app.state.recording_microphone = false;
        app.state.recording_codec = Some(RecordingCodec::H264);
        app.video_engine.recording_fixture_frame([100; 3], Duration::ZERO);
        app.video_engine.set_recording_ffmpeg(|| {
            std::process::Command::new("/nonexistent/open-360-link-test/ffmpeg")
        });
        app.toggle_recording(&ctx);
        wait_for_recording_setup(&mut app, &ctx);
        let click = |app: &mut Insta360App, label: &str| {
            paint(app, &ctx, None);
            let output = paint(app, &ctx, None);
            assert!(has_text(&output, "brew install ffmpeg"));
            let pos = output.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == label => {
                    let bounds = t.visual_bounding_rect();
                    assert!(s.clip_rect.expand(1.).contains_rect(bounds));
                    Some(bounds.center())
                }
                _ => None,
            }).unwrap_or_else(|| panic!("missing button {label}"));
            let mut commands = Vec::new();
            for pressed in [true, false] {
                let input = RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1100., 700.))),
                    events: vec![
                        InputEvent::PointerMoved(pos),
                        InputEvent::PointerButton {
                            pos, pressed, button: egui::PointerButton::Primary, modifiers: Modifiers::NONE,
                        },
                    ],
                    ..Default::default()
                };
                let mut out = ctx.run_ui(input, |ui| app.render_modals(ui.ctx(), &InsTheme::new(false)));
                out.textures_delta.clear();
                commands.extend(out.platform_output.commands);
            }
            commands
        };
        let commands = click(&mut app, "Copy install command");
        assert!(commands.iter().any(|c| matches!(c, egui::OutputCommand::CopyText(s) if s == "brew install ffmpeg")));
        assert!(!app.state.preparing_recording);
        click(&mut app, "Retry recording");
        assert!(app.state.preparing_recording);
        wait_for_recording_setup(&mut app, &ctx);
        assert!(has_text(&paint(&mut app, &ctx, None), "brew install ffmpeg"));
        paint(&mut app, &ctx, Some(Key::Escape));
        assert!(!has_text(&paint(&mut app, &ctx, None), "brew install ffmpeg"));
        assert!(!app.state.is_recording);
        assert!(app.video_engine.has_live_physical_frame());
        assert_eq!(directory.path().read_dir().unwrap().count(), 0);
    }

    #[test]
    fn unavailable_recording_encoders_report_failure_without_disturbing_the_live_preview() {
        let ctx = Context::default();
        let directory = tempfile::tempdir().unwrap();
        let (mut app, _, _) = connected_fixture();
        app.state.recording_dir = directory.path().to_owned();
        app.video_engine.recording_fixture_frame([100; 3], Duration::ZERO);
        // The test runner accepts no FFmpeg options, so every encode fails on every platform.
        app.video_engine.set_recording_ffmpeg(|| {
            std::process::Command::new(std::env::current_exe().unwrap())
        });

        for (codec, explanation) in [
            (RecordingCodec::H264, "libx264 support"),
            (RecordingCodec::Hevc, "choose H.264"),
        ] {
            app.state.recording_codec = Some(codec);
            for _ in 0..2 {
                app.toggle_recording(&ctx);
                assert!(app.state.preparing_recording, "Retry a completed failed probe");
                wait_for_recording_setup(&mut app, &ctx);
                assert!(!app.state.is_recording);
                assert!(
                    matches!(&app.state.toast_message, Some((text, _, true)) if text.contains("could not encode") && text.contains(explanation))
                );
                assert!(app.video_engine.has_live_physical_frame());
                assert_eq!(directory.path().read_dir().unwrap().count(), 0);
            }
        }
    }

    #[test]
    fn starting_another_recording_rechecks_a_denied_microphone() {
        let ctx = Context::default();
        let (mut app, _, _) = connected_fixture();
        app.state.recording_microphone = true;
        let directory = tempfile::tempdir().unwrap();
        app.state.recording_dir = directory.path().to_owned();
        app.video_engine.set_recording_ffmpeg(|| {
            std::process::Command::new(std::env::current_exe().unwrap())
        });
        app.video_engine.set_h264_probe_fixture();
        app.video_engine.set_microphone_permission_failure_fixture();
        assert!(matches!(app.video_engine.microphone_status(), MicrophoneStatus::Unavailable(_)));

        app.toggle_recording(&ctx);

        assert!(app.state.preparing_recording);
        assert!(!app.state.is_recording);
        assert!(matches!(app.video_engine.microphone_status(), MicrophoneStatus::Starting));
    }

    #[test]
    fn recorder_exit_releases_the_microphone_and_reports_the_error() {
        let ctx = Context::default();
        let directory = tempfile::tempdir().unwrap();
        let (mut app, _, _) = connected_fixture();
        app.state.recording_dir = directory.path().to_owned();
        app.state.recording_codec = Some(RecordingCodec::H264);
        app.state.recording_microphone = false;
        app.video_engine
            .set_recording_ffmpeg(|| std::process::Command::new(std::env::current_exe().unwrap()));
        app.video_engine.set_h264_probe_fixture();
        app.video_engine.recording_fixture_microphone(None);
        app.toggle_recording(&ctx);
        assert!(app.video_engine.is_recording());

        wait_until(|| {
            app.poll_saved_recording();
            !app.video_engine.is_recording() && !app.video_engine.is_saving_recording()
        });
        assert_eq!(app.video_engine.microphone_status(), MicrophoneStatus::Off);
        assert!(
            matches!(&app.state.toast_message, Some((text, _, true)) if text.contains("could not finish the recording"))
        );
        assert!(app.video_engine.has_live_physical_frame());
        assert_eq!(directory.path().read_dir().unwrap().count(), 0);
    }

    #[test]
    fn switching_to_a_busy_camera_stops_old_motion_and_offers_retry() {
        let ctx = Context::default();
        crate::theme::configure(&ctx);
        let (mut app, old, _) = connected_fixture();
        let target = MockCameraTransport::new(CameraModel::Link2);
        let selected = target.camera_info().clone();
        app.state.pending_ptz_restore = Some((Instant::now(), 3300, 900));
        app.state.nudge_stop_at = Some(Instant::now());
        app.state.ready_auto_track = true;
        app.state.show_factory_reset_pop = true;
        let (finish, gate) = mpsc::channel();
        app.discover_with(
            &ctx,
            Some(selected.clone()),
            move |job, _, preferred, reusable| {
                assert!(reusable.is_none());
                assert_eq!(preferred.as_ref(), Some(target.camera_info()));
                gate.recv_timeout(TEST_LIMIT).unwrap();
                let info = preferred.unwrap();
                job.send(Event::Devices(vec![info.clone()], info, Ok(vec![])));
                Err("Interface busy".into())
            },
        );
        assert!(!app.has_camera_controls());
        assert_eq!(app.selected_device, DeviceSelection::Usb(selected.clone()));
        assert!(app.video_engine.active_capture_device().is_none());
        assert!(app.state.nudge_stop_at.is_none());
        assert!(app.state.pending_ptz_restore.is_none());
        assert!(!app.state.ready_auto_track);
        assert!(!app.state.show_factory_reset_pop);
        finish.send(()).unwrap();
        wait_until(|| app.startup.workers.load(Ordering::Acquire) == 0);
        app.poll_discovery(&ctx);
        assert_eq!(app.selected_device, DeviceSelection::Usb(selected));
        assert!(!app.has_camera_controls());
        assert!(has_text(&paint(&mut app, &ctx, None), "Retry controls"));
        let commands = old.command_log();
        assert_eq!(commands.len(), 1);
        assert_eq!(
            commands[0].3,
            open_360_link_protocol::encode_pantilt_relative_ext(0, 0, 0, 0)
        );
    }
}
