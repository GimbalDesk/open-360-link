use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use egui::{Color32, Context, Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, Vec2};
use open_360_link_protocol::{
    pu_selectors, xu1_selectors, CameraModel, DiscoveredCamera, MockCameraTransport, TransportError,
    UvcRequest,
};

use super::*;
use crate::{
    right_panel::render_right_settings_panel, state::CameraAppState, theme::apply_ins_theme,
    video_engine::VideoPreviewEngine,
};

struct TestDir(tempfile::TempDir);

impl TestDir {
    fn new() -> Self {
        Self(tempfile::tempdir().unwrap())
    }

    fn store(&self) -> PathBuf {
        self.0.path().join("presets.json")
    }
}

struct TestCamera {
    mock: MockCameraTransport,
    info: DiscoveredCamera,
    descriptor_serial: Option<String>,
    fail_status_in: Mutex<usize>,
    fail_set: AtomicBool,
    ignore_set: AtomicBool,
    fail_zoom_read: AtomicBool,
    brightness_default_reply: Mutex<Option<Vec<u8>>>,
}

impl TestCamera {
    fn new(mock: MockCameraTransport, usb_address: &str) -> Self {
        let mut info = mock.camera_info().clone();
        info.unique_id = usb_address.into();
        Self {
            mock,
            info,
            descriptor_serial: None,
            fail_status_in: Mutex::new(0),
            fail_set: AtomicBool::new(false),
            ignore_set: AtomicBool::new(false),
            fail_zoom_read: AtomicBool::new(false),
            brightness_default_reply: Mutex::new(None),
        }
    }
}

impl UvcControlTransport for TestCamera {
    fn usb_serial_number(&self) -> Option<&str> {
        self.descriptor_serial.as_deref()
    }

    fn camera_info(&self) -> &DiscoveredCamera {
        &self.info
    }

    fn set_cur(&self, unit: u8, selector: u8, data: &[u8]) -> Result<(), TransportError> {
        if self.fail_set.swap(false, Ordering::Relaxed) {
            return Err(TransportError::Usb("injected command error".into()));
        }
        if self.ignore_set.swap(false, Ordering::Relaxed) {
            return Ok(());
        }
        self.mock.set_cur(unit, selector, data)
    }

    fn get_req(
        &self,
        req: UvcRequest,
        unit: u8,
        selector: u8,
        len: usize,
    ) -> Result<Vec<u8>, TransportError> {
        if req == UvcRequest::GetDef
            && unit == self.info.unit_ids.processing_unit_id
            && selector == pu_selectors::BRIGHTNESS
        {
            if let Some(reply) = self.brightness_default_reply.lock().unwrap().as_ref() {
                return Ok(reply.clone());
            }
        }
        if unit == self.info.unit_ids.input_terminal_id
            && selector == open_360_link_protocol::ct_selectors::ZOOM_ABSOLUTE
            && self.fail_zoom_read.swap(false, Ordering::Relaxed)
        {
            // A successful but truncated USB transfer must not turn into a saved 1x zoom.
            return Ok(vec![]);
        }
        if unit == self.info.unit_ids.extension_unit_id
            && selector == xu1_selectors::PRESET_POSITION_FLAGS
        {
            let mut countdown = self.fail_status_in.lock().unwrap();
            if *countdown > 0 {
                *countdown -= 1;
                if *countdown == 0 {
                    return Err(TransportError::Usb("injected status error".into()));
                }
            }
        }
        self.mock.get_req(req, unit, selector, len)
    }
}

#[test]
fn existing_slots_are_preserved_and_local_metadata_is_per_serial_after_restart() {
    let dir = TestDir::new();
    let camera = MockCameraTransport::new(CameraModel::Link2);
    let ctrl = Insta360CameraController::new(TestCamera::new(camera.clone(), "usb-address-1"));
    let other = Insta360CameraController::new(TestCamera::new(
        MockCameraTransport::new(CameraModel::Link2),
        "usb-address-2",
    ));
    let mut presets = PtzPresets::new(dir.store());
    presets.connect(&ctrl, true, "serial-one");
    assert_eq!(presets.slot_count(), 6);
    assert!(presets.occupied(0));
    assert!(presets.occupied(1));
    assert_eq!(presets.name(1), "Preset 2");
    assert!(presets.apply(&ctrl, 1, PresetAction::Save(None)).is_err());
    assert!(presets.apply(&ctrl, 6, PresetAction::Save(None)).is_err());

    let image = ColorImage::filled(THUMBNAIL_SIZE, Color32::BLUE);
    presets
        .apply(&ctrl, 5, PresetAction::Save(Some(image)))
        .unwrap();
    presets
        .apply(&ctrl, 5, PresetAction::Rename("Whiteboard".into()))
        .unwrap();
    presets.connect(&other, true, "serial-two");
    assert!(!presets.occupied(5));
    assert_eq!(presets.name(5), "Preset 6");
    presets.apply(&other, 5, PresetAction::Save(None)).unwrap();
    presets
        .apply(&other, 5, PresetAction::Rename("Other camera".into()))
        .unwrap();

    drop(presets);
    let mut restarted = PtzPresets::new(dir.store());
    let ctrl = Insta360CameraController::new(TestCamera::new(camera.clone(), "new-usb-address"));
    restarted.connect(&ctrl, true, "serial-one");
    assert!(restarted.occupied(5));
    assert_eq!(restarted.name(5), "Whiteboard");
    assert!(restarted.thumbnail(5, &Context::default()).is_some());

    restarted.apply(&ctrl, 5, PresetAction::Delete).unwrap();
    let mut restarted = PtzPresets::new(dir.store());
    restarted.connect(&ctrl, true, "serial-one");
    assert!(!restarted.occupied(5));
    assert!(restarted.metadata(5).is_none());
    assert_eq!(ctrl.get_preset_flags().unwrap().slot_mask, 0b11);
    restarted.connect(&other, true, "serial-two");
    assert_eq!(restarted.name(5), "Other camera");
    restarted.connect(&ctrl, true, "");
    assert!(!restarted.can_rename());
    assert_eq!(restarted.name(5), "Preset 6");
}

#[test]
fn hardware_errors_and_unconfirmed_changes_preserve_metadata_and_allow_retry() {
    let dir = TestDir::new();
    let ctrl = Insta360CameraController::new(TestCamera::new(
        MockCameraTransport::new(CameraModel::Link2),
        "usb",
    ));
    let mut presets = PtzPresets::new(dir.store());
    let io = ctrl.transport();
    *io.fail_status_in.lock().unwrap() = 1;
    presets.connect(&ctrl, true, "serial");
    assert!(presets.camera_error.is_some());
    assert_eq!(presets.slot_count(), 0);
    presets.retry(&ctrl);
    assert!(presets.camera_error.is_none());

    io.fail_set.store(true, Ordering::Relaxed);
    assert!(presets.apply(&ctrl, 2, PresetAction::Save(None)).is_err());
    presets.retry(&ctrl);
    assert!(!presets.occupied(2));

    *io.fail_status_in.lock().unwrap() = 2;
    let thumbnail = ColorImage::filled(THUMBNAIL_SIZE, Color32::GREEN);
    assert!(presets
        .apply(&ctrl, 2, PresetAction::Save(Some(thumbnail)))
        .is_err());
    assert!(presets.metadata(2).is_none());
    presets.retry(&ctrl);
    assert!(presets.occupied(2));
    assert!(presets.metadata(2).unwrap().thumbnail_rgb.is_some());
    presets
        .apply(&ctrl, 2, PresetAction::Rename("Keep me".into()))
        .unwrap();

    io.ignore_set.store(true, Ordering::Relaxed);
    assert!(presets.apply(&ctrl, 2, PresetAction::Delete).is_err());
    presets.retry(&ctrl);
    assert!(presets.occupied(2));
    assert_eq!(presets.name(2), "Keep me");
    presets
        .awaiting_confirmation
        .get_mut(&presets.connection_key)
        .unwrap()
        .deadline = Instant::now();
    presets.retry(&ctrl);
    assert!(presets
        .camera_error
        .as_deref()
        .unwrap()
        .contains("Timed out"));
    io.fail_set.store(true, Ordering::Relaxed);
    assert!(presets.apply(&ctrl, 2, PresetAction::Recall).is_err());
    assert!(presets.readback_at().is_none());
    presets.retry(&ctrl);
    presets.apply(&ctrl, 2, PresetAction::Recall).unwrap();
    assert!(presets.readback_at().is_some());
}

#[test]
fn refreshing_an_open_usb_interface_keeps_the_pending_save_until_its_serial_is_available() {
    let dir = TestDir::new();
    let ctrl = Insta360CameraController::new(TestCamera::new(MockCameraTransport::new(CameraModel::Link2), "usb-without-serial"));
    let mut presets = PtzPresets::new(dir.store());
    presets.connect(&ctrl, true, "");
    *ctrl.transport().fail_status_in.lock().unwrap() = 2;
    let thumbnail = ColorImage::filled(THUMBNAIL_SIZE, Color32::BLUE);
    assert!(presets.apply(&ctrl, 2, PresetAction::Save(Some(thumbnail))).is_err());
    presets.suspend();
    assert!(matches!(presets.availability, PresetAvailability::Disconnected));
    let flags = ctrl.get_preset_flags();
    presets.resume_with_flags(&ctrl, "newly-read-serial", || flags);
    assert!(presets.occupied(2));
    assert!(presets.metadata(2).unwrap().thumbnail_rgb.is_some());
}

#[test]
fn storage_read_and_write_failures_recover_without_overwriting_camera_slots() {
    let dir = TestDir::new();
    let ctrl = Insta360CameraController::new(MockCameraTransport::new(CameraModel::Link2));
    let mut presets = PtzPresets::new(dir.store());
    fs::write(dir.store(), "invalid JSON").unwrap();
    presets.connect(&ctrl, true, "");
    assert!(presets.storage_error.is_some());
    assert!(presets.apply(&ctrl, 1, PresetAction::Delete).is_err());
    assert!(presets.occupied(1));
    assert_eq!(fs::read_to_string(dir.store()).unwrap(), "invalid JSON");
    fs::remove_file(dir.store()).unwrap();
    presets.retry(&ctrl);
    assert!(presets.storage_error.is_none());

    let lock = fs::File::create(dir.store().with_extension("lock")).unwrap();
    lock.try_lock().unwrap();
    assert!(presets
        .apply(&ctrl, 1, PresetAction::Rename("Desk".into()))
        .unwrap_err()
        .contains("Could not save"));
    assert!(presets.storage_error.is_some());
    assert_eq!(presets.name(1), "Desk");
    drop(lock);
    presets.retry(&ctrl);
    assert!(presets.storage_error.is_none());
    assert!(!ctrl
        .transport()
        .command_log()
        .iter()
        .any(|entry| entry.0 == UvcRequest::SetCur));
    let mut restarted = PtzPresets::new(dir.store());
    restarted.connect(&ctrl, true, "");
    assert_eq!(restarted.name(1), "Desk");
}

#[test]
fn confirmed_empty_slots_discard_old_metadata_before_external_reuse() {
    let dir = TestDir::new();
    let ctrl = Insta360CameraController::new(MockCameraTransport::new(CameraModel::Link2));
    let mut presets = PtzPresets::new(dir.store());
    presets.connect(&ctrl, true, "");
    ctrl.set_zoom(180).unwrap();
    presets
        .apply(
            &ctrl,
            2,
            PresetAction::Save(Some(ColorImage::filled(THUMBNAIL_SIZE, Color32::BLUE))),
        )
        .unwrap();
    presets
        .apply(&ctrl, 2, PresetAction::Rename("Desk".into()))
        .unwrap();
    assert_eq!(presets.saved_zoom(2), Some(180));
    ctrl.delete_preset_position(2).unwrap();
    presets.retry(&ctrl);
    ctrl.add_preset_position(2).unwrap();
    let mut restarted = PtzPresets::new(dir.store());
    restarted.connect(&ctrl, true, "");
    assert!(restarted.occupied(2));
    assert!(restarted.metadata(2).is_none());
}

#[test]
fn concurrent_instances_merge_only_changed_slots_after_a_lock_retry() {
    let dir = TestDir::new();
    let ctrl = Insta360CameraController::new(MockCameraTransport::new(CameraModel::Link2));
    let mut first = PtzPresets::new(dir.store());
    let mut second = PtzPresets::new(dir.store());
    first.connect(&ctrl, true, "");
    second.connect(&ctrl, true, "");
    let lock = fs::File::create(dir.store().with_extension("lock")).unwrap();
    lock.try_lock().unwrap();
    assert!(first
        .apply(&ctrl, 0, PresetAction::Rename("Desk".into()))
        .is_err());
    drop(lock);
    second
        .apply(&ctrl, 1, PresetAction::Rename("Door".into()))
        .unwrap();
    first.retry(&ctrl);
    let mut restarted = PtzPresets::new(dir.store());
    restarted.connect(&ctrl, true, "");
    assert_eq!(restarted.name(0), "Desk");
    assert_eq!(restarted.name(1), "Door");
}

#[test]
fn retrying_cleanup_keeps_new_details_for_a_reused_slot() {
    let dir = TestDir::new();
    let ctrl = Insta360CameraController::new(MockCameraTransport::new(CameraModel::Link2));
    let mut first = PtzPresets::new(dir.store());
    let mut second = PtzPresets::new(dir.store());
    first.connect(&ctrl, true, "");
    first
        .apply(&ctrl, 0, PresetAction::Rename("Old position".into()))
        .unwrap();
    let lock = fs::File::create(dir.store().with_extension("lock")).unwrap();
    lock.try_lock().unwrap();
    ctrl.delete_preset_position(0).unwrap();
    first.retry(&ctrl);
    assert!(first.storage_error.is_some());
    drop(lock);
    ctrl.add_preset_position(0).unwrap();
    second.connect(&ctrl, true, "");
    second
        .apply(&ctrl, 0, PresetAction::Rename("New position".into()))
        .unwrap();
    first.retry(&ctrl);
    assert_eq!(first.name(0), "New position");
}

#[test]
fn camera_switch_and_stale_status_reads_preserve_pending_changes_for_their_camera() {
    let dir = TestDir::new();
    let ctrl = Insta360CameraController::new(TestCamera::new(
        MockCameraTransport::new(CameraModel::Link2),
        "usb-A",
    ));
    let other = Insta360CameraController::new(TestCamera::new(
        MockCameraTransport::new(CameraModel::Link2),
        "usb-B",
    ));
    let mut presets = PtzPresets::new(dir.store());
    presets.connect(&ctrl, true, "serial-A");
    ctrl.set_zoom(190).unwrap();
    ctrl.transport().ignore_set.store(true, Ordering::Relaxed);
    let thumb = Some(ColorImage::filled(THUMBNAIL_SIZE, Color32::RED));
    assert!(presets.apply(&ctrl, 2, PresetAction::Save(thumb)).is_err());
    presets.retry(&ctrl);
    assert!(presets.camera_error.as_ref().unwrap().contains("Waiting"));
    presets.connect(&other, true, "serial-B");
    assert!(presets.camera_error.is_none());
    presets.apply(&other, 2, PresetAction::Save(None)).unwrap();
    ctrl.add_preset_position(2).unwrap();
    ctrl.set_zoom(250).unwrap();
    presets.connect(&ctrl, true, "serial-A");
    assert_eq!(presets.saved_zoom(2), Some(190));
    assert!(presets.metadata(2).unwrap().thumbnail_rgb.is_some());
    let mut restarted = PtzPresets::new(dir.store());
    restarted.connect(&ctrl, true, "serial-A");
    assert_eq!(restarted.saved_zoom(2), Some(190));
    restarted.connect(&other, true, "serial-B");
    assert!(restarted.metadata(2).unwrap().thumbnail_rgb.is_none());
}

struct ViewTest<T: UvcControlTransport = MockCameraTransport> {
    ctx: Context,
    state: CameraAppState,
    controller: Insta360CameraController<T>,
    video: VideoPreviewEngine,
    width: f32,
    height: f32,
    focused: Option<String>,
}

#[test]
fn original_link_restarts_and_recalls_local_signed_position_and_zoom() {
    let dir = TestDir::new();
    let mut view = ViewTest::new(dir.store(), CameraModel::Link, true);
    let mut second = PtzPresets::new(dir.store());
    second.connect(&view.controller, true, "");
    assert!(view
        .frame(Vec::new())
        .iter()
        .any(|(label, _)| label == "Saved locally for this camera."));
    view.click("...", 0);
    assert_eq!(
        view.frame(Vec::new())
            .iter()
            .filter(|(label, _)| label.starts_with("Save to slot "))
            .count(),
        10
    );
    view.controller
        .set_pantilt_absolute(-64_800, 28_800)
        .unwrap();
    view.controller.set_zoom(235).unwrap();
    view.click("Save to slot 10", 0);
    view.click("...", 1);
    view.click("Rename", 0);
    view.frame(Vec::new());
    view.frame(vec![Event::Text("Whiteboard".into())]);
    view.key(Key::Enter);

    let ctrl = &view.controller;
    ctrl.set_pantilt_absolute(0, 0).unwrap();
    ctrl.set_zoom(100).unwrap();
    // A competing save passed its empty-slot check before the first window wrote.
    assert!(second
        .apply_local(ctrl, 9, PresetAction::Save(None))
        .unwrap_err()
        .contains("changed in another window"));
    second
        .apply(
            ctrl,
            1,
            PresetAction::Save(Some(ColorImage::filled(THUMBNAIL_SIZE, Color32::BLUE))),
        )
        .unwrap();
    second
        .apply(ctrl, 1, PresetAction::Rename("Desk".into()))
        .unwrap();
    assert!(second.apply(ctrl, 10, PresetAction::Save(None)).is_err());

    let mut restarted = PtzPresets::new(dir.store());
    restarted.connect(ctrl, true, "");
    assert_eq!(restarted.occupied_slots().collect::<Vec<_>>(), [1, 9]);
    assert_eq!(restarted.name(9), "Whiteboard");
    assert_eq!(restarted.saved_zoom(9), Some(235));
    assert!(restarted.thumbnail(1, &view.ctx).is_some());
    for slot in (0..9).filter(|&slot| slot != 1) {
        restarted
            .apply(ctrl, slot, PresetAction::Save(None))
            .unwrap();
    }
    view.state.ptz_presets = restarted;
    view.width = 248.0;
    view.height = 360.0;
    assert!(view
        .frame(Vec::new())
        .iter()
        .any(|(label, _)| label == "10 of 10 saved"));
    view.click("Whiteboard", 0);

    let ctrl = &view.controller;
    let restarted = &mut view.state.ptz_presets;
    let due = restarted.readback_at().unwrap();
    assert_eq!(
        restarted.poll_recall(ctrl, due).unwrap(),
        Some((-64_800, 28_800, 235))
    );
    restarted.apply(ctrl, 1, PresetAction::Recall).unwrap();
    let due = restarted.readback_at().unwrap();
    assert_eq!(restarted.poll_recall(ctrl, due).unwrap(), Some((0, 0, 100)));
    restarted.apply(ctrl, 9, PresetAction::Delete).unwrap();
    restarted.retry(ctrl);
    assert!(!restarted.occupied(9));
    assert_eq!(restarted.name(1), "Desk");
    assert!(ctrl
        .transport()
        .command_log()
        .iter()
        .all(|(_, unit, selector, _)| {
            *unit != ctrl.camera_info().unit_ids.extension_unit_id
                || !matches!(
                    *selector,
                    xu1_selectors::SYSTEM_AND_PRESET_CMD | xu1_selectors::PRESET_POSITION_FLAGS
                )
        }));
    let unidentified = Insta360CameraController::new(TestCamera::new(
        MockCameraTransport::new(CameraModel::Link),
        "usb-without-serial",
    ));
    restarted.connect(&unidentified, true, "");
    assert!(restarted
        .apply(&unidentified, 1, PresetAction::Save(None))
        .unwrap_err()
        .contains("serial"));
    let mut device = unidentified.into_transport();
    device.descriptor_serial = Some("original-camera-serial".into());
    let identified = Insta360CameraController::new(device);
    restarted.connect(&identified, true, "");
    assert!(restarted.can_rename());
    assert_eq!(restarted.slot_count(), 10);
}

#[test]
fn legacy_six_slot_file_keeps_positions_and_hardware_metadata_when_extended() {
    let dir = TestDir::new();
    let ctrl = Insta360CameraController::new(TestCamera::new(
        MockCameraTransport::new(CameraModel::Link),
        "mock-legacy-link",
    ));
    let thumbnail_rgb = [0, 0, 255].repeat(THUMBNAIL_SIZE[0] * THUMBNAIL_SIZE[1]);
    let legacy = serde_json::json!({
        "local:mock-legacy-link": [
            null, null, null, null, null,
            {
                "name": "Whiteboard",
                "thumbnail_rgb": thumbnail_rgb,
                "zoom": 180,
                "axes": [-36_000, 18_000],
            },
        ],
        "mock-link2": [
            { "name": "Desk", "thumbnail_rgb": null, "zoom": null, "axes": null },
            null, null, null, null, null,
        ],
    });
    fs::write(dir.store(), serde_json::to_vec(&legacy).unwrap()).unwrap();
    let mut presets = PtzPresets::new(dir.store());
    presets.connect(&ctrl, true, "");
    assert_eq!(presets.occupied_slots().collect::<Vec<_>>(), [5]);
    assert_eq!(presets.name(5), "Whiteboard");
    assert!(presets.thumbnail(5, &Context::default()).is_some());

    presets.apply(&ctrl, 9, PresetAction::Save(None)).unwrap();
    let expanded: serde_json::Value =
        serde_json::from_slice(&fs::read(dir.store()).unwrap()).unwrap();
    assert_eq!(expanded["mock-link2"], legacy["mock-link2"]);
    assert_eq!(
        &expanded["local:mock-legacy-link"].as_array().unwrap()[..6],
        legacy["local:mock-legacy-link"].as_array().unwrap()
    );

    let mut reopened = PtzPresets::new(dir.store());
    reopened.connect(&ctrl, true, "");
    assert_eq!(reopened.occupied_slots().collect::<Vec<_>>(), [5, 9]);
    reopened.apply(&ctrl, 5, PresetAction::Recall).unwrap();
    let due = reopened.readback_at().unwrap();
    assert_eq!(
        reopened.poll_recall(&ctrl, due).unwrap(),
        Some((-36_000, 18_000, 180))
    );
}

impl ViewTest {
    fn new(path: PathBuf, model: CameraModel, connected: bool) -> Self {
        Self::with_camera(path, MockCameraTransport::new(model), connected)
    }
}

impl<T: UvcControlTransport> ViewTest<T> {
    fn with_camera(path: PathBuf, transport: T, connected: bool) -> Self {
        let controller = Insta360CameraController::new(transport);
        let ctx = Context::default();
        crate::theme::configure(&ctx);
        ctx.set_theme(egui::Theme::Dark);
        let mut state = CameraAppState {
            image_profiles: crate::image_profiles::ImageProfiles::new(
                path.with_file_name("image-profiles.json"),
            ),
            ptz_presets: PtzPresets::new(path),
            ..CameraAppState::default()
        };
        state.ptz_presets.connect(&controller, connected, "");
        let video = VideoPreviewEngine::idle();
        Self {
            ctx,
            state,
            controller,
            video,
            width: 300.0,
            height: 760.0,
            focused: None,
        }
    }

    fn draw(&mut self, events: Vec<Event>) -> egui::FullOutput {
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(self.width, self.height));
        let mut output = self.ctx.run_ui(
            RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            },
            |root_ui| {
                let ctx = root_ui.ctx();
                let theme = apply_ins_theme(ctx, false);
                egui::CentralPanel::default().show(root_ui, |ui| {
                    render_right_settings_panel(
                        ui,
                        &mut self.state,
                        &mut self.controller,
                        &self.video,
                        true,
                        &theme,
                    );
                });
            },
        );
        output.textures_delta.clear();
        for event in &output.platform_output.events {
            if let egui::output::OutputEvent::FocusGained(info) = event {
                self.focused = info.label.clone();
            }
        }
        output
    }

    fn frame(&mut self, events: Vec<Event>) -> Vec<(String, Pos2)> {
        let output = self.draw(events);
        fn labels(shape: egui::Shape, output: &mut Vec<(String, Pos2)>) {
            match shape {
                egui::Shape::Text(text) => output.push((
                    text.galley.text().to_owned(),
                    text.visual_bounding_rect().center(),
                )),
                egui::Shape::Vec(shapes) => {
                    shapes.into_iter().for_each(|shape| labels(shape, output))
                }
                _ => {}
            }
        }
        let mut output_labels = Vec::new();
        for clipped in output.shapes {
            labels(clipped.shape, &mut output_labels);
        }
        output_labels
    }

    fn key(&mut self, key: Key) {
        self.frame(
            [true, false]
                .map(|pressed| Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                })
                .into(),
        );
    }

    fn tab_to(&mut self, label: &str) {
        self.frame(Vec::new());
        for _ in 0..40 {
            self.key(Key::Tab);
            if self.focused.as_deref() == Some(label) {
                return;
            }
        }
        panic!("Keyboard focus did not reach {label:?}");
    }

    fn label_center(&mut self, label: &str, occurrence: usize) -> Pos2 {
        self.frame(Vec::new());
        let positions = self.frame(Vec::new());
        positions
            .iter()
            .filter(|(text, _)| text == label)
            .nth(occurrence)
            .unwrap_or_else(|| panic!("missing {label:?} #{occurrence} among {positions:?}"))
            .1
    }

    fn click(&mut self, label: &str, occurrence: usize) {
        let point = self.label_center(label, occurrence);
        self.click_at(point);
    }

    fn click_at(&mut self, point: Pos2) {
        self.frame(vec![
            Event::PointerMoved(point),
            Event::PointerButton {
                pos: point,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
        ]);
        self.frame(vec![Event::PointerButton {
            pos: point,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        }]);
    }
}

#[test]
fn original_link_requires_a_complete_position_before_writing() {
    let dir = TestDir::new();
    let ctrl = Insta360CameraController::new(TestCamera::new(
        MockCameraTransport::new(CameraModel::Link),
        "mock-link",
    ));
    let mut presets = PtzPresets::new(dir.store());
    presets.connect(&ctrl, true, "");
    ctrl.transport()
        .fail_zoom_read
        .store(true, Ordering::Relaxed);
    assert!(presets
        .apply(&ctrl, 0, PresetAction::Save(None))
        .unwrap_err()
        .contains("zoom"));
    assert!(!presets.occupied(0));
    assert!(!dir.store().exists());
}

#[test]
fn view_panel_saves_names_recalls_and_deletes_a_simulated_gimbal_position() {
    let dir = TestDir::new();
    let mut view = ViewTest::new(dir.store(), CameraModel::Link2, true);
    let labels = view.frame(Vec::new());
    assert!(labels.iter().any(|(text, _)| text == "Presets"));
    assert_eq!(
        labels
            .iter()
            .filter(|(text, _)| text == "Add preset")
            .count(),
        1
    );
    view.controller
        .set_pantilt_absolute(108_000, -36_000)
        .unwrap();
    view.controller.set_zoom(235).unwrap();
    view.click("Add preset", 0);
    assert!(view.state.ptz_presets.occupied(2));
    assert!(view.state.ptz_presets.thumbnail(2, &view.ctx).is_none());
    view.click("...", 3);
    view.click("Rename", 0);
    view.frame(Vec::new());
    view.frame(vec![Event::Text("Desk".into())]);
    view.key(Key::Enter);
    assert_eq!(view.state.ptz_presets.name(2), "Desk");

    view.controller.set_pantilt_absolute(0, 0).unwrap();
    view.controller.set_zoom(100).unwrap();
    let before = view.controller.transport().command_log().len();
    let caption = view.label_center("Desk", 0);
    // The preview area above the caption is part of the recall target.
    view.click_at(caption - Vec2::new(0.0, 29.0));
    let log = view.controller.transport().command_log();
    let writes = log[before..]
        .iter()
        .filter(|entry| entry.0 == UvcRequest::SetCur)
        .count();
    assert_eq!(writes, 1, "one recall, with zoom handled by the camera");
    assert_eq!(
        view.controller.get_pantilt_absolute().unwrap(),
        (108_000, -36_000)
    );
    assert_eq!(view.controller.get_zoom().unwrap(), 235);

    view.click("...", 3);
    view.click("Delete", 0);
    view.key(Key::Escape);
    assert!(!view.frame(vec![]).iter().any(|(label, _)| label == "Delete preset"));
    view.click("...", 3);
    view.click("Delete", 0);
    view.click("Delete preset", 0);
    assert!(!view.state.ptz_presets.occupied(2));
    assert_eq!(view.controller.get_preset_flags().unwrap().slot_mask, 0b11);
}

#[test]
fn renaming_a_position_keeps_inspector_actions_inside_the_rail() {
    let dir = TestDir::new();
    let mut view = ViewTest::new(dir.store(), CameraModel::Link, true);
    // Matches the usable rail of the minimum-width window, including scroll space.
    view.width = 252.0;
    view.height = 630.0;
    view.click("Add preset", 0);
    view.click("Add preset", 0);
    view.click("...", 2);
    view.click("Rename", 0);
    assert_eq!(view.state.ptz_presets.rename.as_ref().unwrap().0, 1);

    for label in ["Cancel", "Reset view"] {
        let center = view.label_center(label, 0);
        let output = view.draw(Vec::new());
        let (button, clip) = output
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Rect(shape)
                    if shape.rect.contains(center) && shape.rect.height() <= 38.0 =>
                {
                    Some((shape.rect, s.clip_rect))
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("missing button surface for {label}"));
        assert!(
            clip.contains_rect(button),
            "{label}: {button:?} clipped by {clip:?}"
        );
        if label == "Reset view" {
            view.state.zoom_x = 2.0;
            view.click_at(button.right_center() - Vec2::new(3.0, 0.0));
            assert_eq!(view.state.zoom_x, 1.0);
        }
    }
    view.click("Quick", 0);
    assert_eq!(
        view.state.track_speed,
        open_360_link_protocol::TrackSpeed::Fast
    );
    let initial = view.state.enable_single_tap_tracking;
    let row = view.label_center("Tap camera to track", 0);
    view.click_at(Pos2::new(view.width - 26.0, row.y));
    assert_ne!(view.state.enable_single_tap_tracking, initial);
    view.click("Cancel", 0);
    assert!(view.state.ptz_presets.rename.is_none());
    assert_eq!(view.state.ptz_presets.name(1), "Preset 2");

    view.click("...", 2);
    view.click("Rename", 0);
    view.frame(Vec::new());
    view.frame(vec![Event::Text("  ".into())]);
    view.click("Save", 0);
    assert!(view.state.ptz_presets.rename.is_some());
    view.key(Key::Escape);
    assert!(view.state.ptz_presets.rename.is_none());

    view.click("...", 2);
    view.click("Rename", 0);
    view.frame(Vec::new());
    let long_name = "Wide position Ҟ ".repeat(4);
    view.frame(vec![Event::Paste(long_name.clone())]);
    view.click("Save", 0);
    assert_eq!(view.state.ptz_presets.name(1), long_name.trim());
}

#[test]
fn tracking_controls_keep_the_same_spacing_across_gimbal_models() {
    let dir = TestDir::new();
    for height in [485.0, 760.0] {
        let tracking_positions = |model, extra_control| {
            let mut view = ViewTest::new(dir.store(), model, true);
            view.height = height;
            let framing_y = view.label_center("Reset view", 0).y;
            let shared = ["Tracking speed", "Slow", "Normal", "Quick"].map(|label| {
                let center = view.label_center(label, 0);
                Pos2::new(center.x, center.y - framing_y)
            });
            let extra_control_y = view.label_center(extra_control, 0).y - framing_y;
            (shared, extra_control_y)
        };
        let (link, tap_y) = tracking_positions(CameraModel::Link, "Tap camera to track");
        let (link2, exclusion_y) =
            tracking_positions(CameraModel::Link2, "Tracking exclusion area");
        assert_eq!(
            link, link2,
            "shared tracking controls at panel height {height}",
        );
        assert!(
            (tap_y - exclusion_y).abs() <= 1.0,
            "model-specific control at panel height {height}: {tap_y} vs {exclusion_y}",
        );
    }
}

#[test]
fn failed_tracking_changes_keep_the_previous_selection_and_allow_retry() {
    let dir = TestDir::new();
    let camera = TestCamera::new(MockCameraTransport::new(CameraModel::Link), "mock-link");
    let mut view = ViewTest::with_camera(dir.store(), camera, true);
    let initial_speed = view.state.track_speed;
    view.controller
        .transport()
        .fail_set
        .store(true, Ordering::Relaxed);
    view.click("Quick", 0);
    assert_eq!(view.state.track_speed, initial_speed);
    view.click("Quick", 0);
    assert_eq!(
        view.state.track_speed,
        open_360_link_protocol::TrackSpeed::Fast
    );

    let initial_tap = view.state.enable_single_tap_tracking;
    view.controller
        .transport()
        .fail_set
        .store(true, Ordering::Relaxed);
    view.click("Tap camera to track", 0);
    assert_eq!(view.state.enable_single_tap_tracking, initial_tap);
    view.click("Tap camera to track", 0);
    assert_ne!(view.state.enable_single_tap_tracking, initial_tap);
}

fn joystick_center(view: &mut ViewTest<MockCameraTransport>) -> Pos2 {
    view.ctx.enable_accesskit();
    let layout = view.draw(Vec::new());
    let tree = layout.platform_output.accesskit_update.unwrap();
    let pad = tree
        .nodes
        .iter()
        .find_map(|(_, node)| {
            (node.label() == Some("Pan and tilt with arrow keys"))
                .then(|| node.bounds())
                .flatten()
        })
        .expect("joystick bounds");
    Pos2::new(
        ((pad.x0 + pad.x1) / 2.0) as f32,
        ((pad.y0 + pad.y1) / 2.0) as f32,
    )
}

#[test]
fn dragging_the_simulated_joystick_moves_the_preview_until_release() {
    let dir = TestDir::new();
    let mut view = ViewTest::new(dir.store(), CameraModel::Link2, true);
    let center = joystick_center(&mut view);
    let offset = center + Vec2::new(30.0, 20.0);
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    let preview_pose =
        |view: &ViewTest<MockCameraTransport>| (view.state.pan_deg, view.state.tilt_deg);

    let initial = preview_pose(&view);
    view.draw(vec![Event::PointerMoved(center), button(center, true)]);
    view.draw(vec![Event::PointerMoved(offset)]);
    let dragged = preview_pose(&view);
    assert!(
        dragged.0 > initial.0 && dragged.1 > initial.1,
        "the frame should move while the pointer is held: {initial:?} -> {dragged:?}",
    );

    // Advance the command's age without sleeping so the next held frame can repeat.
    view.state.last_ptz_send_time =
        view.state.last_ptz_send_time.map(|time| time - Duration::from_millis(80));
    view.draw(Vec::new());
    let held = preview_pose(&view);
    assert!(held.0 > dragged.0 && held.1 > dragged.1);

    view.draw(vec![button(offset, false)]);
    view.draw(Vec::new());
    assert_eq!(preview_pose(&view), held);
    assert_eq!(
        view.controller.get_pantilt_absolute().unwrap(),
        ((held.0 * 3600.0) as i32, (held.1 * 3600.0) as i32),
    );

    view.click("Reset view", 0);
    assert_eq!(preview_pose(&view), initial);
}

#[test]
fn switching_to_compact_controls_stops_a_held_joystick() {
    use crate::{shortcut_actions::ShortcutAction, state::UiMode, transport::GuiTransport, Insta360App};
    let dir = TestDir::new();
    let mut view = ViewTest::new(dir.store(), CameraModel::Link, true);
    let center = joystick_center(&mut view);
    view.draw(vec![
        Event::PointerMoved(center),
        Event::PointerButton {
            pos: center,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        },
    ]);
    view.draw(vec![Event::PointerMoved(center + Vec2::new(34., 0.))]);
    let camera = view.controller.into_transport();
    assert_eq!(camera.command_log().last().unwrap().3, [1, 6, 0, 1]);

    let mut app = Insta360App::disconnected(view.state);
    app.controller = Insta360CameraController::new(GuiTransport::Mock(camera.clone()));
    view.ctx
        .run_pass(RawInput::default(), |ctx| {
            app.dispatch_shortcut(ctx, ShortcutAction::SwitchUiMode);
        })
        .drop_without_applying_deltas();
    assert_eq!(app.state.ui_mode, UiMode::Toolbar);
    assert_eq!(camera.command_log().last().unwrap().3, [0, 1, 0, 1]);
    assert!(!app.state.joystick_dragging);
}

#[test]
fn quick_simulator_joystick_drag_moves_even_when_release_arrives_before_the_next_frame() {
    for (touch, throttled) in [(false, false), (false, true), (true, false)] {
        let dir = TestDir::new();
        let mut view = ViewTest::new(dir.store(), CameraModel::Link2, true);
        let center = joystick_center(&mut view);
        let offset = center + Vec2::new(30.0, 20.0);
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let mut events = vec![Event::PointerMoved(center), button(center, true)];
        if !touch {
            // Web mouse down runs egui immediately. Move waits for a redraw,
            // so a quick release can be processed together with the movement.
            view.draw(std::mem::take(&mut events));
        }
        if throttled {
            // Keep the repeat gate active through the short held frame.
            view.state.last_ptz_send_time = Some(Instant::now() + Duration::from_secs(3));
            view.draw(vec![Event::PointerMoved(offset)]);
        } else {
            events.push(Event::PointerMoved(offset));
        }
        events.push(button(offset, false));
        if touch {
            // A whole short touch gesture may be queued before egui redraws.
            events.push(Event::PointerGone);
        }
        view.draw(events);
        let settled = (view.state.pan_deg, view.state.tilt_deg);
        assert!(
            settled.0 > 0.0 && settled.1 > 0.0,
            "touch {touch}, throttled {throttled}: {settled:?}",
        );
        view.draw(Vec::new());
        assert_eq!((view.state.pan_deg, view.state.tilt_deg), settled);
        assert!(!view.state.joystick_dragging);
        assert_eq!(view.state.last_ptz_cmd, (0, 0, 0, 0));
    }
}

#[test]
fn narrow_sidebar_supports_keyboard_recall_pan_and_tab_switching() {
    let dir = TestDir::new();
    let mut view = ViewTest::new(dir.store(), CameraModel::Link2, true);
    // The main window reserves 16 points on each side inside its minimum-width rail.
    view.width = 248.0;
    view.controller
        .set_pantilt_absolute(-36_000, 18_000)
        .unwrap();
    view.state
        .ptz_presets
        .apply(
            &view.controller,
            2,
            PresetAction::Save(Some(ColorImage::filled(THUMBNAIL_SIZE, Color32::BLUE))),
        )
        .unwrap();
    view.controller.set_pantilt_absolute(0, 0).unwrap();
    view.tab_to("Preset 3");
    view.key(Key::Enter);
    assert_eq!(
        view.controller.get_pantilt_absolute().unwrap(),
        (-36_000, 18_000)
    );

    view.tab_to("Pan and tilt with arrow keys");
    view.frame(Vec::new());
    view.key(Key::ArrowRight);
    assert_eq!(view.state.last_ptz_cmd, (4, 1, 0, 0));
    assert!(view.state.nudge_stop_at.is_some());

    view.tab_to("Image");
    view.key(Key::Enter);
    let labels = view.frame(Vec::new());
    assert!(labels.iter().any(|(label, _)| label == "Image adjustments"));
    view.tab_to("Auto exposure");
    view.key(Key::Space);
    view.tab_to("Exposure curve editor");
    view.frame(Vec::new());
    let initial_points = view.state.spline_points.len();
    view.key(Key::Enter);
    assert_eq!(view.state.spline_points.len(), initial_points + 1);
    let initial_y = view.state.spline_points[1].1;
    view.key(Key::ArrowUp);
    assert!(view.state.spline_points[1].1 > initial_y);
    view.tab_to("Device");
    view.key(Key::Enter);
    let labels = view.frame(Vec::new());
    assert!(labels.iter().any(|(label, _)| label == "Gesture controls"));
}

#[test]
fn compact_framing_keeps_complete_thumbnails_and_zoom_controls_in_view() {
    fn image_size(view: &mut ViewTest, output: &egui::FullOutput, slot: usize) -> Vec2 {
        let id = view
            .state
            .ptz_presets
            .thumbnail(slot, &view.ctx)
            .unwrap()
            .id();
        let meshes = view
            .ctx
            .tessellate(output.shapes.clone(), output.pixels_per_point);
        let (clip, mesh) = meshes
            .iter()
            .find_map(|primitive| match &primitive.primitive {
                egui::epaint::Primitive::Mesh(mesh) if mesh.texture_id == id => {
                    Some((primitive.clip_rect, mesh))
                }
                _ => None,
            })
            .expect("preset thumbnail should be painted");
        let bounds = mesh.calc_bounds();
        assert!(
            clip.contains_rect(bounds),
            "thumbnail clipped: {bounds:?} in {clip:?}"
        );
        let mut uv = Rect::NOTHING;
        for vertex in &mesh.vertices {
            uv.extend_with(vertex.uv);
        }
        assert!(
            uv.min.x <= 0.01 && uv.min.y <= 0.01 && uv.max.x >= 0.99 && uv.max.y >= 0.99,
            "thumbnail must show the entire saved frame, sampled {uv:?}"
        );
        bounds.size()
    }

    let dir = TestDir::new();
    let mut view = ViewTest::new(dir.store(), CameraModel::Link, true);
    // Space left by the camera header and margins in the 760 x 500 workspace.
    view.width = 252.0;
    view.height = 360.0;
    for slot in 0..6 {
        let image = ColorImage::filled(THUMBNAIL_SIZE, Color32::GREEN);
        view.state
            .ptz_presets
            .apply(&view.controller, slot, PresetAction::Save(Some(image)))
            .unwrap();
        if slot == 1 {
            for _ in 0..3 {
                view.frame(Vec::new());
            }
            let output = view.draw(Vec::new());
            let text = |label: &str| {
                output
                    .shapes
                    .iter()
                    .find_map(|item| match &item.shape {
                        egui::Shape::Text(text) if text.galley.text() == label => {
                            Some(text.visual_bounding_rect())
                        }
                        _ => None,
                    })
                    .unwrap_or_else(|| panic!("missing header text {label}"))
            };
            view.click("Preset 1", 0);
            assert!(!view.state.ptz_presets.active(1));
            view.click("...", 2);
            view.click("Rename", 0);
            view.frame(Vec::new());
            view.frame(vec![Event::Text("Temporary name".into())]);
            assert_eq!(
                view.state.ptz_presets.rename.as_ref().unwrap().1,
                "Temporary name"
            );
            view.key(Key::Escape);
            assert!(view.state.ptz_presets.rename.is_none());
            assert_eq!(view.state.ptz_presets.name(1), "Preset 2");
            assert!(!view.state.ptz_presets.active(1));
            let title = text("Presets");
            let add_label = text("Add preset");
            let add_button = output
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Rect(button)
                        if button.rect.contains(add_label.center())
                            && button.rect.height() >= 30.0
                            && button.rect.height() <= 32.0 =>
                    {
                        Some(button.rect)
                    }
                    _ => None,
                })
                .expect("painted Add preset button");
            assert!(
                add_button.left() - title.right() >= 12.0,
                "title touches Add preset: {title:?} and {add_button:?}"
            );
            let size = image_size(&mut view, &output, 0);
            assert!(
                size.x >= 104.0 && size.y >= 58.0,
                "two-slot preview: {size:?}"
            );
        }
    }

    for (width, columns) in [(252.0, 3), (318.0, 4)] {
        view.width = width;
        for _ in 0..4 {
            view.frame(Vec::new());
        }
        let output = view.draw(Vec::new());
        let positions: Vec<_> = (0..6)
            .map(|slot| {
                let size = image_size(&mut view, &output, slot);
                assert!(
                    size.x >= 64.0 && size.y >= 36.0,
                    "six-slot preview: {size:?}"
                );
                view.label_center(&view.state.ptz_presets.name(slot), 0)
            })
            .collect();
        assert!(
            positions[columns - 1].y == positions[0].y && positions[columns].y > positions[0].y
        );
        let reset = view.label_center("Reset view", 0);
        let plus = view.label_center("+", 0);
        let minus = view.label_center("-", 0);
        assert!(reset.y < plus.y && plus.y < minus.y);
        assert!(
            minus.y + 20.0 <= view.height - 8.0,
            "zoom target clipped at {width}x{}: {minus:?}",
            view.height
        );
    }
}

#[test]
fn gesture_actions_require_the_master_switch() {
    let dir = TestDir::new();
    let mut view = ViewTest::new(dir.store(), CameraModel::Link2, true);
    view.click("Device", 0);
    view.state.enable_all_gestures = true;
    view.click("Gesture controls", 0);
    assert!(!view.state.enable_all_gestures);
    let initial = view.state.use_gesture_v;
    let count = view.controller.transport().command_log().len();
    view.click("Open whiteboard with V", 0);
    assert_eq!(view.state.use_gesture_v, initial);
    assert_eq!(view.controller.transport().command_log().len(), count);
    view.click("Gesture controls", 0);
    view.click("Open whiteboard with V", 0);
    assert_ne!(view.state.use_gesture_v, initial);
}

#[test]
fn view_panel_shows_disconnected_and_fixed_lens_states_without_preset_commands() {
    let dir = TestDir::new();
    for (model, connected, message) in [
        (
            CameraModel::Link2,
            false,
            "Connect a camera to adjust framing, image and device settings.",
        ),
        (
            CameraModel::Link2C,
            true,
            "This camera has no hardware gimbal.",
        ),
    ] {
        let mut view = ViewTest::new(dir.store(), model, connected);
        let labels = view.frame(Vec::new());
        assert!(labels.iter().any(|(text, _)| text == message));
        assert!(!labels.iter().any(|(text, _)| text == "Add preset"));
        assert!(view.controller.transport().command_log().is_empty());
    }
}

#[test]
fn recall_confirms_the_slot_before_restoring_zoom_and_respects_manual_zoom() {
    let dir = TestDir::new();
    let ctrl = Insta360CameraController::new(TestCamera::new(
        MockCameraTransport::new(CameraModel::Link2),
        "mock-readback",
    ));
    let mut state = CameraAppState {
        ptz_presets: PtzPresets::new(dir.store()),
        ..CameraAppState::default()
    };
    state.ptz_presets.connect(&ctrl, true, "");
    ctrl.set_pantilt_absolute(-36_000, 18_000).unwrap();
    ctrl.set_zoom(235).unwrap();
    state
        .ptz_presets
        .apply(&ctrl, 2, PresetAction::Save(None))
        .unwrap();

    // A camera acknowledges a recall write, but its active slot never changes.
    ctrl.recall_preset_position(0).unwrap();
    ctrl.set_zoom(100).unwrap();
    ctrl.transport().ignore_set.store(true, Ordering::Relaxed);
    state
        .ptz_presets
        .apply(&ctrl, 2, PresetAction::Recall)
        .unwrap();
    let failed = loop {
        let due = state.ptz_presets.readback_at().unwrap();
        match state.ptz_presets.poll_recall(&ctrl, due) {
            Ok(None) => continue,
            outcome => break outcome,
        }
    };
    assert!(failed
        .unwrap_err()
        .contains("did not report this slot as active"));
    assert_eq!(ctrl.get_zoom().unwrap(), 100);
    assert!(state.ptz_presets.readback_at().is_none());

    // Firmware restores the axes, but does not restore the preset zoom.
    state
        .ptz_presets
        .apply(&ctrl, 2, PresetAction::Recall)
        .unwrap();
    ctrl.set_zoom(100).unwrap();
    let settled = loop {
        let due = state.ptz_presets.readback_at().unwrap();
        if let Some(ptz) = state.ptz_presets.poll_recall(&ctrl, due).unwrap() {
            break ptz;
        }
    };
    assert_eq!(settled, (-36_000, 18_000, 235));

    state
        .ptz_presets
        .apply(&ctrl, 2, PresetAction::Recall)
        .unwrap();
    let due = state.ptz_presets.readback_at().unwrap();
    state.set_manual_zoom(&ctrl, 3.0);
    assert!(state.ptz_presets.poll_recall(&ctrl, due).unwrap().is_none());
    assert_eq!(ctrl.get_zoom().unwrap(), 300);
}

#[test]
fn image_tab_restores_a_local_profile_after_reopening_without_changing_framing() {
    for model in [CameraModel::Link, CameraModel::Link2] {
        let dir = TestDir::new();
        let mut view = ViewTest::new(dir.store(), model, true);
        let camera = &view.controller;
        camera.set_auto_exposure(false).unwrap();
        camera.set_iso(400).unwrap();
        camera.set_shutter_speed(120).unwrap();
        camera.set_auto_white_balance(false).unwrap();
        camera.set_white_balance_temperature(4200).unwrap();
        camera.set_auto_focus(false).unwrap();
        camera.set_focus(37).unwrap();
        camera.set_contrast(61).unwrap();
        let writes = camera.transport().command_log().len();

        view.click("Image", 0);
        view.click("Save profile", 0);
        view.frame(vec![Event::Text("Window light".into())]);
        view.key(Key::Enter);
        view.label_center("Window light", 0);
        view.click("More", 0);
        view.click("Rename", 0);
        view.frame(vec![Event::Text("Morning".into())]);
        view.key(Key::Enter);
        view.label_center("Morning", 0);
        view.click("More", 0);
        view.click("Delete", 0);
        view.label_center("Delete “Morning”?", 0);
        view.key(Key::Escape);
        assert!(!view.frame(vec![]).iter().any(|(label, _)| label == "Cancel"));
        view.click("Save profile", 0);
        view.frame(vec![Event::Text("Morning".into())]);
        view.key(Key::Enter);
        view.label_center("A profile already has this name.", 0);
        view.frame(vec![Event::Text("Unused".into())]);
        view.label_center("Unused", 0);
        view.key(Key::Escape);
        assert!(!view.frame(vec![]).iter().any(|(label, _)| label == "Unused"));
        // Local profiles leave the camera's template slots and live controls alone.
        assert_eq!(view.controller.transport().command_log().len(), writes);
        drop(view);

        let mut view = ViewTest::new(dir.store(), model, true);
        let camera = &view.controller;
        camera.set_auto_exposure(true).unwrap();
        camera.set_auto_white_balance(true).unwrap();
        camera.set_auto_focus(true).unwrap();
        camera.set_contrast(35).unwrap();
        camera.set_pantilt_absolute(-23_400, 32_800).unwrap();
        camera.set_zoom(280).unwrap();

        view.click("Image", 0);
        view.click("Morning", 0);
        let camera = &view.controller;
        assert!(!camera.get_auto_exposure().unwrap());
        assert_eq!(
            (camera.get_iso().unwrap(), camera.get_shutter_speed().unwrap()),
            (400, 120)
        );
        assert!(!camera.get_auto_white_balance().unwrap());
        assert_eq!(camera.get_white_balance_temperature().unwrap(), 4200);
        assert!(!camera.get_auto_focus().unwrap());
        assert_eq!(camera.get_focus().unwrap(), 37);
        assert_eq!(camera.get_contrast().unwrap(), 61);
        assert!(!view.state.auto_exposure && !view.state.auto_white_balance && !view.state.auto_focus);
        assert_eq!(
            (view.state.wb_kelvin, view.state.manual_focus, view.state.contrast),
            (4200, 37, 61)
        );
        assert_eq!(camera.get_pantilt_absolute().unwrap(), (-23_400, 32_800));
        assert_eq!(camera.get_zoom().unwrap(), 280);
    }
}

#[test]
fn all_auto_reports_unconfirmed_exposure_and_applies_it_on_retry() {
    let dir = TestDir::new();
    let camera = TestCamera::new(MockCameraTransport::new(CameraModel::Link), "mock-link");
    let mut view = ViewTest::with_camera(dir.store(), camera, true);
    let ctrl = &view.controller;
    ctrl.set_auto_exposure(false).unwrap();
    ctrl.set_auto_white_balance(false).unwrap();
    ctrl.set_auto_focus(false).unwrap();
    ctrl.set_exposure_compensation(1.5).unwrap();
    ctrl.set_brightness(71).unwrap();
    ctrl.set_zoom(185).unwrap();
    let (_, apply) = crate::device_state::read(ctrl);
    apply(&mut view.state);

    view.click("Image", 0);
    view.controller.transport().ignore_set.store(true, Ordering::Relaxed);
    view.click("All auto", 0);
    assert!(!view.state.auto_exposure);
    assert!(view.state.auto_white_balance && view.state.auto_focus);
    let (message, _, error) = view.state.toast_message.as_ref().unwrap();
    assert!(*error && message.contains("exposure"));
    assert_eq!(view.controller.get_exposure_compensation().unwrap(), 1.5);

    view.click("All auto", 0);
    assert!(view.state.auto_exposure);
    assert_eq!(view.state.ev_compensation, 0.0);
    assert!(!view.state.toast_message.as_ref().unwrap().2);
    let ctrl = &view.controller;
    assert!(ctrl.get_auto_exposure().unwrap());
    assert_eq!(ctrl.get_exposure_compensation().unwrap(), 0.0);
    assert_eq!(ctrl.get_brightness().unwrap(), 71);
    assert_eq!(ctrl.get_zoom().unwrap(), 185);
    let writes = ctrl.transport().mock.command_log().len();
    view.click("All auto", 0);
    assert_eq!(view.controller.transport().mock.command_log().len(), writes);
}

#[test]
fn reset_sliders_uses_camera_defaults_and_preserves_automatic_controls() {
    let dir = TestDir::new();
    let camera = TestCamera::new(MockCameraTransport::new(CameraModel::Link), "mock-link");
    let mut view = ViewTest::with_camera(dir.store(), camera, true);
    view.height = 1100.0;
    let ctrl = &view.controller;
    ctrl.set_brightness(62).unwrap();
    ctrl.set_contrast(92).unwrap();
    ctrl.set_saturation(84).unwrap();
    ctrl.set_sharpness(68).unwrap();
    ctrl.set_auto_exposure(false).unwrap();
    ctrl.set_auto_white_balance(false).unwrap();
    ctrl.set_auto_focus(false).unwrap();
    ctrl.set_exposure_compensation(1.5).unwrap();
    let (_, apply) = crate::device_state::read(ctrl);
    apply(&mut view.state);

    let image_values = |view: &ViewTest<TestCamera>| {
        let ctrl = &view.controller;
        let actual = (
            ctrl.get_brightness().unwrap(),
            ctrl.get_contrast().unwrap(),
            ctrl.get_saturation().unwrap(),
            ctrl.get_sharpness().unwrap(),
        );
        assert_eq!(
            actual,
            (
                view.state.brightness,
                view.state.contrast,
                view.state.saturation,
                view.state.sharpness,
            )
        );
        actual
    };

    view.click("Image", 0);
    // GET_DEF sent one byte instead of the two-byte signed brightness value.
    *view.controller.transport().brightness_default_reply.lock().unwrap() = Some(vec![59]);
    view.click("Reset sliders", 0);
    assert_eq!(image_values(&view), (62, 50, 50, 50));
    let (message, _, error) = view.state.toast_message.as_ref().unwrap();
    assert!(*error && message.contains("brightness"));

    *view.controller.transport().brightness_default_reply.lock().unwrap() = Some(vec![59, 0]);
    view.click("Reset sliders", 0);
    assert_eq!(image_values(&view), (59, 50, 50, 50));
    assert!(!view.state.toast_message.as_ref().unwrap().2);
    let ctrl = &view.controller;
    assert!(!ctrl.get_auto_exposure().unwrap());
    assert!(!ctrl.get_auto_white_balance().unwrap());
    assert!(!ctrl.get_auto_focus().unwrap());
    assert_eq!(ctrl.get_exposure_compensation().unwrap(), 1.5);
}

#[test]
fn image_tab_distinguishes_local_effects_from_camera_filters() {
    use open_360_link_protocol::FilterMode;

    for model in [CameraModel::Link, CameraModel::Link2] {
        let dir = TestDir::new();
        let mut view = ViewTest::new(dir.store(), model, true);
        view.height = 2400.;
        let (_, apply) = crate::device_state::read(&view.controller);
        apply(&mut view.state);
        view.click("Image", 0);
        let labels = view.frame(Vec::new());
        assert!(labels.iter().any(|(label, _)| label == "Preview effects"));
        assert!(labels.iter().any(|(label, _)| label == "Skin retouching"));
        assert_eq!(
            labels.iter().any(|(label, _)| label == "Camera filter"),
            model != CameraModel::Link
        );
        view.click("None", 0);
        view.click("Neon", 0);
        if model == CameraModel::Link {
            assert_eq!(view.state.filter_mode, FilterMode::Style1);
            let unit = view.controller.camera_info().unit_ids.extension_unit2_id;
            assert!(view.controller.transport().command_log().iter().all(|(_, id, selector, _)| {
                *id != unit || *selector != open_360_link_protocol::xu2_selectors::FILTER_MODE
            }));
        } else {
            assert_eq!(view.state.filter_mode, FilterMode::None);
            assert_eq!(view.controller.get_filter().unwrap(), FilterMode::Style1);
            assert_eq!(view.state.camera_filter, Some(FilterMode::Style1));
        }
    }
}
