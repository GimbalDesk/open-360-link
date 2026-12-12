use open_360_link_protocol::*;

#[test]
fn overhead_mode_preserves_explicit_pitch_in_the_hardware_payload() {
    struct HardwareFixture {
        info: DiscoveredCamera,
        expected_pitch: i16,
    }

    impl UvcControlTransport for HardwareFixture {
        fn camera_info(&self) -> &DiscoveredCamera {
            &self.info
        }

        fn set_cur(&self, unit: u8, selector: u8, data: &[u8]) -> Result<(), TransportError> {
            assert_eq!(unit, self.info.unit_ids.extension_unit_id);
            assert_eq!(selector, xu1_selectors::VIDEO_MODE);
            assert_eq!(data.len(), 56);
            assert_eq!(data[0], VideoMode::OverheadShot as u8);
            assert_eq!(data[0x34..0x36], self.expected_pitch.to_le_bytes());
            Ok(())
        }

        fn get_req(
            &self,
            _: UvcRequest,
            _: u8,
            _: u8,
            _: usize,
        ) -> Result<Vec<u8>, TransportError> {
            panic!("Setting a framing mode should issue one write");
        }
    }

    let mut info = MockCameraTransport::new(CameraModel::Link)
        .camera_info()
        .clone();
    info.unique_id = "fixture-link".into();
    for (pitch, expected_pitch) in [(0, -450), (-802, -802)] {
        let camera = Insta360CameraController::new(HardwareFixture {
            info: info.clone(),
            expected_pitch,
        });
        camera
            .set_video_mode_raw(
                VideoMode::OverheadShot,
                &VideoModeAuxData {
                    pitch,
                    ..Default::default()
                },
            )
            .unwrap();
    }
}

#[test]
fn standard_exposure_readback_uses_shutter_denominators_and_rejects_short_transfers() {
    struct Readback {
        info: DiscoveredCamera,
        bytes: Vec<u8>,
    }

    impl UvcControlTransport for Readback {
        fn camera_info(&self) -> &DiscoveredCamera {
            &self.info
        }

        fn set_cur(&self, _: u8, _: u8, _: &[u8]) -> Result<(), TransportError> {
            panic!("reading image settings must not write to the camera");
        }

        fn get_req(
            &self, _: UvcRequest, unit: u8, selector: u8, _: usize,
        ) -> Result<Vec<u8>, TransportError> {
            if unit == self.info.unit_ids.extension_unit_id && selector == 0x1d {
                return Err(TransportError::Usb("vendor shutter read unavailable".into()));
            }
            assert_eq!(unit, self.info.unit_ids.input_terminal_id);
            assert_eq!(selector, ct_selectors::EXPOSURE_TIME_ABSOLUTE);
            Ok(self.bytes.clone())
        }
    }

    let mut info = MockCameraTransport::new(CameraModel::Link).camera_info().clone();
    info.unique_id = "fixture-link".into();
    let shutter = |bytes| {
        Insta360CameraController::new(Readback { info: info.clone(), bytes }).get_shutter_speed()
    };
    assert_eq!(shutter(167_u32.to_le_bytes().to_vec()).unwrap(), 60);
    assert!(shutter(0_u32.to_le_bytes().to_vec()).is_err());
    assert!(shutter(vec![167]).is_err());
}

#[test]
fn uses_discovered_control_interface_and_units_in_uvc_requests() {
    #[rustfmt::skip]
    let descriptor = [
        // VideoControl interface, camera terminal and processing unit.
        9, 0x04, 2, 0, 1, 0x0e, 0x01, 0, 0,
        18, 0x24, 0x02, 3, 0x01, 0x02, 0, 0, 0, 0, 0, 0, 0, 0, 3, 0xff, 0xff, 0x0f,
        13, 0x24, 0x05, 5, 3, 0, 0, 3, 0xff, 0xff, 0x00, 0, 0,
        // Insta360 extension units 1 and 2, with their GUIDs in USB byte order.
        24, 0x24, 0x06, 11, 0x2d, 0x67, 0xf1, 0xfa, 0x1b, 0xb7, 0x93, 0x47,
        0x8c, 0x91, 0x7b, 0x1c, 0x9b, 0x7f, 0x95, 0xf8, 15, 1, 5, 0,
        24, 0x24, 0x06, 12, 0x49, 0xe6, 0x07, 0xe3, 0x18, 0x46, 0xff, 0xa3,
        0x82, 0xfc, 0x2d, 0x8b, 0x5f, 0x21, 0x67, 0x73, 15, 1, 11, 0,
        // VideoStreaming interface with a descriptor that must leave the control units intact.
        9, 0x04, 3, 0, 1, 0x0e, 0x02, 0, 0,
        6, 0x24, 0x05, 99, 0, 0,
    ];
    let units = parse_uvc_vc_descriptors(&descriptor);
    assert_eq!(units.input_terminal_id, 3);
    assert_eq!(units.processing_unit_id, 5);
    assert_eq!(
        UvcControlPacketHeader::new(
            UvcRequest::SetCur,
            0x02,
            units.extension_unit_id,
            units.control_interface,
        ),
        UvcControlPacketHeader {
            bm_request_type: 0x21,
            b_request: 0x01,
            w_value: 0x0200,
            w_index: 0x0b02,
        }
    );
    assert_eq!(
        UvcControlPacketHeader::new(
            UvcRequest::GetCur,
            0x03,
            units.extension_unit2_id,
            units.control_interface,
        ),
        UvcControlPacketHeader {
            bm_request_type: 0xa1,
            b_request: 0x81,
            w_value: 0x0300,
            w_index: 0x0c02,
        }
    );
}

#[test]
fn identified_models_send_their_video_mode_payloads() {
    use CameraModel::*;

    assert!(!is_insta360_link_device(0x2e1a, 0x9999));
    let aux = VideoModeAuxData {
        flags: 1,
        rect: [10, 20, 300, 400],
        pitch: -450,
        zoom: 150,
        extra: [0xaa; 14],
    };
    let expected_payload = [
        6, 1, 10, 0, 0, 0, 20, 0, 0, 0, 44, 1, 0, 0, 144, 1, 0, 0, 62, 254, 150, 0, 0xaa, 0xaa,
        0xaa, 0xaa, 0xaa, 0xaa, 0xaa, 0xaa, 0xaa, 0xaa, 0xaa, 0xaa, 0xaa, 0xaa,
    ];
    for (pid, model, code, payload_len) in [
        (0x4c01, Link, "link1", 8),
        (0x4c02, Puc3Gimbal(0x4c02), "link2_gimbal", 8),
        (0x4c03, Link2C, "link2_main", 36),
        (0x4c04, Link2, "link2_gimbal", 8),
        (0x4c05, Puc3Host, "link2_main", 36),
        (0x4c06, Puc3Gimbal(0x4c06), "link2_gimbal", 8),
    ] {
        assert!(is_insta360_link_device(0x2e1a, pid), "{model:?}");
        assert!(!is_insta360_link_device(0x1234, pid), "{model:?}");
        let mock = MockCameraTransport::new(CameraModel::from_pid(pid));
        let ctrl = Insta360CameraController::new(mock.clone());
        assert_eq!(ctrl.model(), model);
        assert_eq!(ctrl.camera_info().product_id, pid);
        assert_eq!(ctrl.model().internal_code(), code, "{model:?}");
        let mut payload = expected_payload[..payload_len].to_vec();
        let mode = if payload_len == 36 {
            payload[0] = 7; // AutoFraming
            VideoMode::AutoFraming
        } else {
            VideoMode::DeskView
        };
        ctrl.set_video_mode(mode, &aux).unwrap();
        assert_eq!(
            mock.command_log(),
            [(UvcRequest::SetCur, 9, 0x02, payload)],
            "{model:?}"
        );
        if payload_len == 36 {
            let (read_mode, readback) = ctrl.get_video_mode().unwrap();
            assert_eq!(read_mode, mode, "{model:?}");
            assert_eq!(readback.rect, aux.rect, "{model:?}");
            assert_eq!(readback.pitch, aux.pitch, "{model:?}");
            assert_eq!(readback.zoom, aux.zoom, "{model:?}");
        }
    }

    assert!(is_insta360_link_device(0x2e1a, 0x00c2));
    assert!(!is_insta360_link_device(0x1234, 0x00c2));
    assert_eq!(CameraModel::from_pid(0x00c2), LinkSimpleClass);
}

#[test]
fn detected_models_expose_their_camera_controls() {
    let capabilities = |pid| {
        Insta360CameraController::new(MockCameraTransport::new(CameraModel::from_pid(pid)))
            .capabilities()
    };

    let link = capabilities(0x4c01);
    assert!(link.has_physical_gimbal && link.support_roll_adjustment);
    assert!(!link.support_auto_framing);
    assert!(!link.support_privacy_mode);
    assert!(!link.support_audio_capture_mode);
    assert!(!link.support_horizontal_correction);
    assert!(!link.support_sound_wall);

    let link2 = capabilities(0x4c04);
    assert!(link2.has_physical_gimbal);
    assert!(!link2.support_roll_adjustment);
    assert!(link2.support_auto_framing);
    assert!(link2.support_privacy_mode);
    assert!(link2.support_area_track);
    assert!(link2.support_speak_tracking);
    assert!(link2.support_audio_capture_mode);
    assert!(link2.support_horizontal_correction);
    assert!(!link2.support_sound_wall);

    let link2c = capabilities(0x4c03);
    assert!(!link2c.has_physical_gimbal);
    assert!(!link2c.support_ptz_drag);
    assert!(!link2c.support_track_speed);
    assert!(link2c.support_auto_framing);
    assert!(link2c.support_image_template);
    assert!(link2c.support_privacy_mode);
    assert!(link2c.support_audio_capture_mode);
    assert!(!link2c.support_area_track);
    assert!(!link2c.support_horizontal_correction);

    let gimbal_pro = capabilities(0x4c06);
    assert!(gimbal_pro.has_physical_gimbal);
    assert!(gimbal_pro.support_area_track);
    assert!(gimbal_pro.support_speak_tracking);
    assert!(gimbal_pro.support_sound_wall);
    assert!(!gimbal_pro.support_horizontal_correction);

    let host_pro = capabilities(0x4c05);
    assert!(!host_pro.has_physical_gimbal);
    assert!(host_pro.support_sound_wall);
    assert!(host_pro.support_auto_framing);
}

#[test]
fn test_controller_ptz_presets_and_gimbal_commands() {
    let mock = MockCameraTransport::new(CameraModel::Link2);
    let ctrl = Insta360CameraController::new(mock.clone());

    // 1. Absolute Pan/Tilt & Zoom
    ctrl.set_pantilt_absolute(36000, -18000).unwrap();
    assert_eq!(ctrl.get_pantilt_absolute().unwrap(), (36000, -18000));

    ctrl.set_zoom(250).unwrap();
    assert_eq!(ctrl.get_zoom().unwrap(), 250);
    let zoom_range = ctrl.get_zoom_range().unwrap();
    assert_eq!((zoom_range.min, zoom_range.max, zoom_range.default), (100, 400, 100));

    // 2. One step left and up. Stopping must leave the new position intact.
    ctrl.set_pantilt_relative_ext(5, -1, 3, 1).unwrap();
    assert_eq!(mock.command_log().last().unwrap().3, [0xff, 5, 1, 3]);
    assert_eq!(ctrl.get_pantilt_absolute().unwrap(), (18000, -7200));
    ctrl.stop_pantilt_relative().unwrap();
    assert_eq!(ctrl.get_pantilt_absolute().unwrap(), (18000, -7200));

    // 3. Presets (XU1 0x01: [sub_op, index, 0, 0])
    ctrl.add_preset_position(4).unwrap();
    let flags = ctrl.get_preset_flags().unwrap();
    assert_ne!(flags.slot_mask & (1 << 4), 0);
    assert_eq!(flags.current_slot, 4);

    ctrl.recall_preset_position(1).unwrap();
    assert_eq!(ctrl.get_preset_flags().unwrap().current_slot, 1);

    ctrl.delete_preset_position(4).unwrap();
    assert_eq!(ctrl.get_preset_flags().unwrap().slot_mask & (1 << 4), 0);

    // 4. Composition bias & Reset Gimbal
    ctrl.set_composition_bias(-120, 80).unwrap();
    ctrl.reset_composition_bias().unwrap();
    ctrl.reset_gimbal().unwrap();
    assert_eq!(ctrl.get_pantilt_absolute().unwrap(), (0, 0));
    assert_eq!(ctrl.get_zoom().unwrap(), 100);

    // 5. Host Digital PTZ (XU2 0x09)
    let host_crop = HostPtzInfo {
        x: 500,
        y: 600,
        width: 2570,
        height: 2570,
    };
    ctrl.set_host_ptz(&host_crop).unwrap();

    use UvcRequest::SetCur;
    assert_eq!(
        mock.command_log(),
        [
            (
                SetCur,
                1,
                0x0d,
                [36000i32.to_le_bytes(), (-18000i32).to_le_bytes()].concat()
            ),
            (SetCur, 1, 0x0b, 250u16.to_le_bytes().to_vec()),
            (SetCur, 9, 0x0b, vec![0xff, 5, 1, 3]),
            (SetCur, 9, 0x0b, vec![0, 1, 0, 1]),
            (SetCur, 9, 0x01, vec![1, 4, 0, 0]),
            (SetCur, 9, 0x01, vec![0, 1, 0, 0]),
            (SetCur, 9, 0x01, vec![2, 4, 0, 0]),
            (SetCur, 9, 0x01, vec![6, 136, 255, 80, 0]),
            (SetCur, 9, 0x01, vec![6, 0xff, 0x7f, 0xff, 0x7f]),
            (SetCur, 9, 0x01, vec![3, 0, 0, 0]),
            (SetCur, 10, 0x09, vec![244, 1, 88, 2, 10, 10, 10, 10]),
        ]
    );
}

#[test]
fn tracking_settings_send_the_wire_commands_and_read_back() {
    let mock = MockCameraTransport::new(CameraModel::Link2);
    let ctrl = Insta360CameraController::new(mock.clone());

    ctrl.set_track_speed(TrackSpeed::Fast).unwrap();
    assert_eq!(ctrl.get_track_speed().unwrap(), TrackSpeed::Fast);

    ctrl.set_composition_style(CompositionStyle::WholeBody)
        .unwrap();
    assert_eq!(
        ctrl.get_composition_style().unwrap(),
        CompositionStyle::WholeBody
    );

    ctrl.set_gesture_enabled(Gesture::VShape, false).unwrap();
    let gestures = ctrl.get_gesture_status().unwrap();
    assert_eq!(gestures[3], (Gesture::VShape, false));
    assert_eq!(gestures[0], (Gesture::Ok, true));
    ctrl.set_all_gestures_enabled(false).unwrap();

    assert!(ctrl
        .get_extend_function_status()
        .unwrap()
        .contains(&(ExtendFunction::AllGestures, false)));

    let log = mock.command_log();
    for (command, subcommand, value) in [
        (&log[0], 5, TrackSpeed::Fast as u8),
        (&log[1], 6, CompositionStyle::WholeBody as u8),
    ] {
        let mut payload = vec![0; 16];
        payload[..2].copy_from_slice(&[subcommand, value]);
        assert_eq!(*command, (UvcRequest::SetCur, 9, 0x03, payload));
    }
}

#[test]
fn test_image_controls_exposure_wb_audio_filters_templates_and_extend_functions() {
    let mock = MockCameraTransport::new(CameraModel::Link2);
    let ctrl = Insta360CameraController::new(mock.clone());

    // 1. Standard Processing Unit (PU) controls
    ctrl.set_brightness(72).unwrap();
    assert_eq!(ctrl.get_brightness().unwrap(), 72);

    ctrl.set_contrast(64).unwrap();
    assert_eq!(ctrl.get_contrast().unwrap(), 64);

    ctrl.set_saturation(80).unwrap();
    assert_eq!(ctrl.get_saturation().unwrap(), 80);

    ctrl.set_sharpness(45).unwrap();
    assert_eq!(ctrl.get_sharpness().unwrap(), 45);

    ctrl.set_auto_white_balance(false).unwrap();
    assert!(!ctrl.get_auto_white_balance().unwrap());

    ctrl.set_white_balance_temperature(6500).unwrap();
    assert_eq!(ctrl.get_white_balance_temperature().unwrap(), 6500);

    ctrl.set_power_line_frequency(PowerLineFrequency::Hz50).unwrap();
    assert_eq!(ctrl.get_power_line_frequency().unwrap(), PowerLineFrequency::Hz50);

    // 2. Standard Camera Terminal (CT) focus, roll, shutter
    ctrl.set_auto_focus(false).unwrap();
    assert!(!ctrl.get_auto_focus().unwrap());
    ctrl.set_focus(85).unwrap();
    assert_eq!(ctrl.get_focus().unwrap(), 85);
    ctrl.set_roll(-150).unwrap();
    assert_eq!(ctrl.get_roll().unwrap(), -150);
    ctrl.set_shutter_speed(500).unwrap();
    assert_eq!(ctrl.get_shutter_speed().unwrap(), 500);

    // 3. Exposure Curve / Auto Exposure / ISO (XU1 0x07, 259 bytes) & EV Compensation (XU1 0x08, 4 bytes)
    ctrl.set_auto_exposure(false).unwrap();
    assert!(!ctrl.get_auto_exposure().unwrap());
    ctrl.set_iso(800).unwrap();
    assert_eq!(ctrl.get_iso().unwrap(), 800);
    ctrl.set_exposure_compensation(-1.5).unwrap();
    assert!((ctrl.get_exposure_compensation().unwrap() - (-1.5)).abs() < 1e-6);

    // 4. Audio Control (XU1 0x04, 2 bytes)
    ctrl.set_audio_noise_reduction(false).unwrap();
    assert!(!ctrl.get_audio_noise_reduction().unwrap());
    ctrl.set_audio_capture_mode(AudioCaptureMode::MusicBalance).unwrap();
    assert_eq!(ctrl.get_audio_capture_mode().unwrap(), AudioCaptureMode::MusicBalance);

    // 5. Filter Mode (XU2 0x06, 1 byte)
    ctrl.set_filter(FilterMode::Amber).unwrap();
    assert_eq!(ctrl.get_filter().unwrap(), FilterMode::Amber);

    // 6. Privacy Mode (XU2 0x08, 4 bytes) & Horizontal Correction (XU2 0x0d, 1 byte)
    ctrl.set_privacy_mode(true).unwrap();
    let (_, priv_enabled) = ctrl.get_privacy_mode().unwrap();
    assert!(priv_enabled);
    assert!(ctrl.get_device_status().unwrap().contains(DeviceStatus::PRIVACY_SLEEP));

    ctrl.set_horizontal_correction(false).unwrap();
    assert!(!ctrl.get_horizontal_correction().unwrap());

    // 7. Image Templates (XU2 0x04 & 0x05)
    ctrl.set_image_template(3, ImageOperation::SaveOrUpdate).unwrap();
    ctrl.set_image_template_name(3, "Podcast Look").unwrap();
    let tmpl_info = ctrl.get_image_template_info().unwrap();
    assert_eq!(tmpl_info.current_id, 3);
    assert_ne!(tmpl_info.bitmask & (1 << 3), 0);
    ctrl.delete_image_template(3).unwrap();
    assert_eq!(ctrl.get_image_template_info().unwrap().bitmask & (1 << 3), 0);

    // HDR updates bit 2 and preserves the already-enabled gestures and tracking.
    ctrl.set_hdr(true).unwrap();
    let functions = ctrl.get_extend_function_status().unwrap();
    assert!(functions.contains(&(ExtendFunction::Hdr, true)));
    assert!(functions.contains(&(ExtendFunction::AllGestures, true)));
    assert!(functions.contains(&(ExtendFunction::AutoTracking, true)));
    assert_eq!(
        mock.command_log().last(),
        Some(&(
            UvcRequest::SetCur,
            9,
            0x0a,
            vec![0x04, 0, 0, 0, 0x14, 1, 0, 0]
        ))
    );

    // Verify specific wire payloads in command_log()
    let log = mock.command_log();
    // Find EV compensation command
    let ev_cmd = log
        .iter()
        .find(|(_, u, s, _)| *u == DEFAULT_EXTENSION_UNIT_ID && *s == xu1_selectors::EXPOSURE_COMPENSATION)
        .expect("EV compensation command logged");
    assert_eq!(ev_cmd.3, (-1.5f32).to_le_bytes().to_vec());

    // Find Privacy Mode command
    let priv_cmd = log
        .iter()
        .find(|(_, u, s, _)| *u == DEFAULT_EXTENSION_UNIT2_ID && *s == xu2_selectors::PRIVACY_AND_FILL_LIGHT)
        .expect("Privacy mode command logged");
    assert_eq!(priv_cmd.3, vec![0x02, 0x01, 0x00, 0x00]);

    // Find Filter Mode command
    let filter_cmd = log
        .iter()
        .find(|(_, u, s, _)| *u == DEFAULT_EXTENSION_UNIT2_ID && *s == xu2_selectors::FILTER_MODE)
        .expect("Filter mode command logged");
    assert_eq!(filter_cmd.3, [4]);
}

#[test]
fn test_system_info_tracking_rects_and_mode_switch_commands() {
    let mock = MockCameraTransport::new(CameraModel::Link2);
    let ctrl = Insta360CameraController::new(mock.clone());

    // Device Info (XU2 0x03, 150 bytes)
    let dev_info = ctrl.get_device_info().unwrap();
    assert_eq!(dev_info.device_name, "Insta360 Link 2");
    assert_eq!(dev_info.firmware_version, "v2.5.8.8_build1");
    assert_eq!(dev_info.serial_number, "INSTA360SIM0001");

    // PTZ Version & Angles (XU1 0x0d, 30 bytes)
    ctrl.set_pantilt_absolute(3600, -7200).unwrap();
    let ptz_info = ctrl.get_ptz_version_and_angles().unwrap();
    assert_eq!(ptz_info.version, "v1.3.1.0_build0");
    assert_eq!(ptz_info.pan, 10);
    assert_eq!(ptz_info.tilt, -20);
    assert_eq!(ptz_info.zoom, 100);

    // Select Tracked Object (XU1 0x05, 10 bytes)
    let target = UvcRect {
        x: 100,
        y: 200,
        width: 300,
        height: 400,
        track_id: 7,
    };
    ctrl.select_track_object(&target).unwrap();

    // Default Track Mode (XU2 0x0c, 1 byte)
    ctrl.set_default_track_mode(1).unwrap();
    assert_eq!(ctrl.get_default_track_mode().unwrap(), 1);

    // System Timestamp, IQ Switch, Factory Restore (XU2 0x02, 10 bytes)
    ctrl.set_timestamp(0x0102_0304_0506_0708).unwrap();
    ctrl.set_iq_switch(1, true, 0x01).unwrap();
    ctrl.restore_factory_settings(true).unwrap();
    ctrl.restore_factory_settings(false).unwrap();

    // Factory Default (XU1 0x01 sub-opcode 4) & MSC Switch (XU1 0x0f sub-opcode 2)
    ctrl.load_factory_default().unwrap();
    ctrl.switch_msc_readonly_class().unwrap();

    let log = mock.command_log();
    assert!(log.iter().any(|(_, u, s, p)| {
        *u == DEFAULT_EXTENSION_UNIT_ID
            && *s == xu1_selectors::TRACK_OBJECT_SELECT
            && p == &[100, 0, 200, 0, 44, 1, 144, 1, 7, 0]
    }));
    assert!(log.iter().any(|(_, u, s, p)| {
        *u == DEFAULT_EXTENSION_UNIT2_ID
            && *s == xu2_selectors::SYSTEM_TIME_AND_IQ
            && p[0] == 0x01
            && &p[1..9] == &0x0102_0304_0506_0708u64.to_le_bytes()
    }));
    assert!(log.iter().any(|(_, u, s, p)| {
        *u == DEFAULT_EXTENSION_UNIT2_ID
            && *s == xu2_selectors::SYSTEM_TIME_AND_IQ
            && p == &[0x02, 0x03, 0x00, 0x00, 0x00, 0, 0, 0, 0, 0]
    }));
    assert!(log.iter().any(|(_, u, s, p)| {
        *u == DEFAULT_EXTENSION_UNIT_ID
            && *s == xu1_selectors::USB_MODE_SWITCH
            && p == &[0x02, 0x00, 0x00, 0x00]
    }));

    // Gesture bindings (XU2 selector 0x01)
    ctrl.set_gesture_binding_func(Gesture::Palm, GestureFunction::AutoFraming)
        .unwrap();
    let bindings = ctrl.get_gesture_binding_map().unwrap();
    assert_eq!(bindings[1], (Gesture::Palm, GestureFunction::AutoFraming));

    // Tracking Forbidden Areas (XU1 selector 0x01 opcodes 7/8 + XU2 selector 0x0b)
    ctrl.enter_track_forbidden_area_setting().unwrap();
    let areas = vec![
        ForbiddenAreaInfo {
            enabled: true,
            index: 0,
            pan_min: -300,
            pan_max: -100,
            tilt_min: -150,
            tilt_max: 150,
        },
        ForbiddenAreaInfo {
            enabled: false,
            index: 1,
            pan_min: 100,
            pan_max: 300,
            tilt_min: -100,
            tilt_max: 100,
        },
    ];
    ctrl.set_track_forbidden_areas(&areas).unwrap();
    let read_areas = ctrl.get_track_forbidden_areas().unwrap();
    assert_eq!(read_areas, areas);
    ctrl.exit_track_forbidden_area_setting().unwrap();

    // Real zoom & Fill light param
    ctrl.set_zoom(250).unwrap();
    assert_eq!(ctrl.get_real_zoom_value().unwrap(), 250);
    assert_eq!(ctrl.get_fill_light_param().unwrap(), (0, 0));
}

