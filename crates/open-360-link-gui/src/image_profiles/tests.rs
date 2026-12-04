use std::sync::atomic::{AtomicBool, Ordering};

use open_360_link_protocol::{
    pu_selectors, CameraModel, DiscoveredCamera, MockCameraTransport, UvcRequest,
};

use super::*;

struct TestCamera {
    mock: MockCameraTransport,
    fail_focus: AtomicBool,
    truncate_wb_mode: AtomicBool,
}

impl TestCamera {
    fn new(model: CameraModel) -> Self {
        Self {
            mock: MockCameraTransport::new(model),
            fail_focus: false.into(),
            truncate_wb_mode: false.into(),
        }
    }
}

impl UvcControlTransport for TestCamera {
    fn camera_info(&self) -> &DiscoveredCamera {
        self.mock.camera_info()
    }

    fn set_cur(&self, unit: u8, selector: u8, data: &[u8]) -> Result<(), TransportError> {
        if self.fail_focus.load(Ordering::Relaxed)
            && unit == self.camera_info().unit_ids.input_terminal_id
            && selector == open_360_link_protocol::ct_selectors::FOCUS_AUTO
        {
            return Err(TransportError::Usb("injected focus failure".into()));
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
        if self.truncate_wb_mode.load(Ordering::Relaxed)
            && unit == self.camera_info().unit_ids.processing_unit_id
            && selector == pu_selectors::WHITE_BALANCE_TEMPERATURE_AUTO
        {
            return Ok(vec![]);
        }
        self.mock.get_req(req, unit, selector, len)
    }
}

#[test]
fn local_edits_merge_and_failed_reads_do_not_create_or_overwrite_profiles() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("profiles.json");
    let camera = Insta360CameraController::new(TestCamera::new(CameraModel::Link));
    let mut first = ImageProfiles::new(path.clone());
    let mut second = ImageProfiles::new(path.clone());
    let key = Some("camera-a".to_owned());
    first.select_camera(key.clone());
    second.select_camera(key.clone());
    first.save("A", &camera).unwrap();
    second.save("B", &camera).unwrap();
    assert!(first.rename("A", "B").is_err());
    first.rename("A", "Daylight").unwrap();
    assert!(first.entries.contains_key("B"));
    camera
        .transport()
        .truncate_wb_mode
        .store(true, Ordering::Relaxed);
    assert!(first.save("Bad", &camera).is_err());
    first.delete("B").unwrap();
    second.select_camera(Some("camera-b".into()));
    assert!(second.entries.is_empty());
    second.select_camera(key);
    assert_eq!(second.entries.keys().collect::<Vec<_>>(), ["Daylight"]);
    fs::write(&path, "broken").unwrap();
    assert!(first.delete("Daylight").is_err());
    assert_eq!(fs::read_to_string(path).unwrap(), "broken");
}

#[test]
fn partial_recall_reports_failed_control_and_preserves_unapplied_state() {
    let camera = Insta360CameraController::new(TestCamera::new(CameraModel::Link2));
    camera.set_auto_exposure(true).unwrap();
    camera.set_exposure_compensation(1.0).unwrap();
    camera.set_auto_white_balance(false).unwrap();
    camera.set_white_balance_temperature(4400).unwrap();
    camera.set_sharpness(70).unwrap();
    let profile = ImageSettings::read(&camera).unwrap();
    camera.set_auto_white_balance(true).unwrap();
    camera.set_sharpness(35).unwrap();
    camera.transport().fail_focus.store(true, Ordering::Relaxed);
    let mut ui = CameraAppState::default();
    ui.sharpness = 35;
    let message = profile.apply(&camera, &mut ui).unwrap_err();
    assert!(message.contains("focus mode"));
    assert_eq!(ui.wb_kelvin, 4400);
    assert!(!camera.get_auto_white_balance().unwrap());
    assert_eq!(ui.sharpness, 35);
    assert_eq!(camera.get_sharpness().unwrap(), 35);
}

#[test]
fn hdr_conflict_stops_manual_recall_before_any_camera_write() {
    let camera = Insta360CameraController::new(MockCameraTransport::new(CameraModel::Link));
    camera.set_auto_exposure(false).unwrap();
    let profile = ImageSettings::read(&camera).unwrap();
    camera.set_hdr(true).unwrap();
    let before = camera.transport().command_log().len();
    let msg = profile
        .apply(&camera, &mut CameraAppState::default())
        .unwrap_err();
    assert!(msg.contains("HDR"));
    assert_eq!(camera.transport().command_log().len(), before);
}
