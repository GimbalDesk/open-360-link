use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;

use egui::{Color32, Context, Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, Vec2};
use open_360_link_protocol::{
    xu1_selectors, CameraModel, DiscoveredCamera, MockCameraTransport, TransportError, UvcRequest,
};

use super::*;
use crate::{
    right_panel::render_right_settings_panel, state::CameraAppState, theme::apply_ins_theme,
    video_engine::VideoPreviewEngine,
};

struct TestDir(PathBuf);

impl TestDir {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "open-360-link-presets-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn store(&self) -> PathBuf {
        self.0.join("presets.json")
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct TestCamera {
    mock: MockCameraTransport,
    info: DiscoveredCamera,
    fail_status_in: Mutex<usize>,
    fail_set: AtomicBool,
    ignore_set: AtomicBool,
}

impl TestCamera {
    fn new(mock: MockCameraTransport, usb_address: &str) -> Self {
        let mut info = mock.camera_info().clone();
        info.unique_id = usb_address.into();
        Self {
            mock,
            info,
            fail_status_in: Mutex::new(0),
            fail_set: AtomicBool::new(false),
            ignore_set: AtomicBool::new(false),
        }
    }
}

impl UvcControlTransport for TestCamera {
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

    let image = ColorImage::new(THUMBNAIL_SIZE, Color32::BLUE);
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
    let stored_rgb = restarted
        .metadata(5)
        .unwrap()
        .thumbnail_rgb
        .as_ref()
        .unwrap();
    assert_eq!(
        stored_rgb,
        &[0, 0, 255].repeat(THUMBNAIL_SIZE[0] * THUMBNAIL_SIZE[1])
    );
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
        MockCameraTransport::new(CameraModel::Link),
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
    let thumbnail = ColorImage::new(THUMBNAIL_SIZE, Color32::GREEN);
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
    io.fail_set.store(true, Ordering::Relaxed);
    assert!(presets.apply(&ctrl, 2, PresetAction::Recall).is_err());
    assert!(presets.readback_at.is_none());
    presets.retry(&ctrl);
    presets.apply(&ctrl, 2, PresetAction::Recall).unwrap();
    assert!(presets.readback_at.is_some());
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

    fs::create_dir(dir.store()).unwrap();
    presets
        .apply(&ctrl, 1, PresetAction::Rename("Desk".into()))
        .unwrap();
    assert!(presets.storage_error.is_some());
    assert_eq!(presets.name(1), "Desk");
    fs::remove_dir(dir.store()).unwrap();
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

struct ViewTest {
    ctx: Context,
    state: CameraAppState,
    controller: Insta360CameraController<MockCameraTransport>,
    video: VideoPreviewEngine,
}

impl ViewTest {
    fn new(path: PathBuf, model: CameraModel, connected: bool) -> Self {
        let controller = Insta360CameraController::new(MockCameraTransport::new(model));
        let ctx = Context::default();
        let mut state = CameraAppState {
            ptz_presets: PtzPresets::new(path),
            ..CameraAppState::default()
        };
        state.ptz_presets.connect(&controller, connected, "");
        let mut video = VideoPreviewEngine::new();
        video.set_capture_format(160, 90, 30);
        let _ = ctx.run(RawInput::default(), |ctx| {
            let _ = video.render_frame(ctx, &mut state);
        });
        Self {
            ctx,
            state,
            controller,
            video,
        }
    }

    fn frame(&mut self, events: Vec<Event>) -> Vec<(String, Pos2)> {
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(300.0, 760.0));
        let output = self.ctx.run(
            RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            },
            |ctx| {
                let theme = apply_ins_theme(ctx, false);
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_right_settings_panel(
                        ui,
                        ctx,
                        &mut self.state,
                        &mut self.controller,
                        &self.video,
                        true,
                        &theme,
                    );
                });
            },
        );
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

    fn click(&mut self, label: &str, occurrence: usize) {
        self.frame(Vec::new());
        let positions = self.frame(Vec::new());
        let point = positions
            .iter()
            .filter(|(text, _)| text == label)
            .nth(occurrence)
            .unwrap_or_else(|| panic!("missing {label:?} #{occurrence} among {positions:?}"))
            .1;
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
fn view_panel_saves_names_recalls_and_deletes_a_simulated_gimbal_position() {
    let dir = TestDir::new();
    let mut view = ViewTest::new(dir.store(), CameraModel::Link2, true);
    let labels = view.frame(Vec::new());
    assert!(labels.iter().any(|(text, _)| text == "Gimbal Presets"));
    assert_eq!(labels.iter().filter(|(text, _)| text == "Save").count(), 4);
    view.controller
        .set_pantilt_absolute(108_000, -36_000)
        .unwrap();
    view.controller.set_zoom(235).unwrap();
    view.click("Save", 0);
    assert!(view.state.ptz_presets.occupied(2));
    assert!(view.state.ptz_presets.thumbnail(2, &view.ctx).is_some());
    view.click("⋯", 2);
    view.click("Rename", 0);
    view.click("Preset 3", 1);
    view.frame(vec![
        Event::Key {
            key: Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        },
        Event::Text("Desk".into()),
    ]);
    view.click("Rename", 0);
    assert_eq!(view.state.ptz_presets.name(2), "Desk");

    view.controller.set_pantilt_absolute(0, 0).unwrap();
    view.controller.set_zoom(100).unwrap();
    let before = view.controller.transport().command_log().len();
    view.click("Desk", 0);
    let log = view.controller.transport().command_log();
    let writes: Vec<_> = log[before..]
        .iter()
        .filter(|entry| entry.0 == UvcRequest::SetCur)
        .collect();
    assert_eq!(writes.len(), 1);
    assert_eq!(writes[0].2, xu1_selectors::SYSTEM_AND_PRESET_CMD);
    assert_eq!(writes[0].3, [0, 2, 0, 0]);
    assert_eq!(
        view.controller.get_pantilt_absolute().unwrap(),
        (108_000, -36_000)
    );
    assert_eq!(view.controller.get_zoom().unwrap(), 235);

    view.click("⋯", 2);
    view.click("Delete", 0);
    view.click("Delete preset", 0);
    assert!(!view.state.ptz_presets.occupied(2));
    assert_eq!(view.controller.get_preset_flags().unwrap().slot_mask, 0b11);
}

#[test]
fn view_panel_shows_disconnected_and_fixed_lens_states_without_preset_commands() {
    let dir = TestDir::new();
    for (model, connected, message) in [
        (
            CameraModel::Link2,
            false,
            "Connect a gimbal camera to use presets.",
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
        assert!(!labels.iter().any(|(text, _)| text == "Save"));
        assert!(view.controller.transport().command_log().is_empty());
    }
}
