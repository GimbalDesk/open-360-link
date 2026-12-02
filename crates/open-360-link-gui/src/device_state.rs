use crate::state::CameraAppState;
use open_360_link_protocol::{DeviceInfo, Insta360CameraController, UvcControlTransport};

/// Only hardware-backed values travel from the connection worker back to the UI.
pub(crate) fn read<T: UvcControlTransport>(
    ctrl: &Insta360CameraController<T>,
) -> (
    DeviceInfo,
    impl FnOnce(&mut CameraAppState) + Send + 'static,
) {
    let info = ctrl.get_device_info().unwrap_or_else(|_| DeviceInfo {
        device_name: ctrl.camera_info().name.clone(),
        firmware_version: String::new(),
        serial_number: String::new(),
    });
    let ptz_version_and_angles = ctrl.get_ptz_version_and_angles().ok();
    let device_status = ctrl.get_device_status().ok();
    let video_mode = ctrl.get_video_mode().ok();
    let brightness = ctrl.get_brightness().ok();
    let contrast = ctrl.get_contrast().ok();
    let saturation = ctrl.get_saturation().ok();
    let sharpness = ctrl.get_sharpness().ok();
    let auto_white_balance = ctrl.get_auto_white_balance().ok();
    let white_balance_temperature = ctrl.get_white_balance_temperature().ok();
    let extend_function_status = ctrl.get_extend_function_status().ok();
    let composition_style = ctrl.get_composition_style().ok();
    let track_speed = ctrl.get_track_speed().ok();
    let gesture_status = ctrl.get_gesture_status().ok();
    let auto_exposure = ctrl.get_auto_exposure().ok();
    let exposure_compensation = ctrl.get_exposure_compensation().ok();
    let iso = ctrl.get_iso().ok();
    let shutter_speed = ctrl.get_shutter_speed().ok();
    let auto_focus = ctrl.get_auto_focus().ok();
    let focus = ctrl.get_focus().ok();
    let power_line_frequency = ctrl.get_power_line_frequency().ok();
    let roll = ctrl.get_roll().ok();
    let camera_filter = if ctrl.model().supports_hardware_filter() {
        ctrl.get_filter().ok()
    } else {
        None
    };
    let audio_noise_reduction = ctrl.get_audio_noise_reduction().ok();
    (info, move |state| {
        state.camera_filter = camera_filter;
        if let Some(ptz) = ptz_version_and_angles {
            state.pan_deg = (ptz.pan as f32 / 10.0_f32).clamp(-130.0_f32, 130.0_f32);
            state.tilt_deg = (ptz.tilt as f32 / 10.0_f32).clamp(-90.0_f32, 90.0_f32);
            state.zoom_x = (ptz.zoom as f32 / 100.0_f32).clamp(1.0_f32, 4.0_f32);
            state.ptz_info = ptz;
        }
        if let Some(status) = device_status {
            state.device_status = status;
        }
        if let Some((mode, _)) = video_mode {
            state.video_mode = mode;
        }
        if let Some(b) = brightness {
            state.brightness = b.clamp(0, 100);
        }
        if let Some(c) = contrast {
            state.contrast = c.clamp(0, 100);
        }
        if let Some(s) = saturation {
            state.saturation = s.clamp(0, 100);
        }
        if let Some(sh) = sharpness {
            state.sharpness = sh.clamp(0, 100);
        }
        if let Some(wb_auto) = auto_white_balance {
            state.auto_white_balance = wb_auto;
        }
        if let Some(wb) = white_balance_temperature {
            state.wb_kelvin = wb.clamp(2000, 10000);
        }
        if let Some(ext) = extend_function_status {
            for (func, en) in ext {
                match func {
                    open_360_link_protocol::ExtendFunction::AiZoom => state.ai_zoom_enabled = en,
                    open_360_link_protocol::ExtendFunction::AllGestures => {
                        state.enable_all_gestures = en
                    }
                    open_360_link_protocol::ExtendFunction::AutoTracking => {
                        state.enable_auto_tracking = en
                    }
                    open_360_link_protocol::ExtendFunction::SingleTapTracking => {
                        state.enable_single_tap_tracking = en
                    }
                    open_360_link_protocol::ExtendFunction::Hdr => state.hdr_enabled = en,
                    open_360_link_protocol::ExtendFunction::HorizontalMirror => {
                        state.horizontal_mirror = en
                    }
                    open_360_link_protocol::ExtendFunction::VerticalMirror => {
                        state.vertical_mirror = en
                    }
                    open_360_link_protocol::ExtendFunction::VerticalMode => {
                        state.vertical_resolution_mode = en
                    }
                    open_360_link_protocol::ExtendFunction::ForcedVertical => {
                        state.forced_vertical_lock = en
                    }
                    open_360_link_protocol::ExtendFunction::LowResolution => {
                        state.low_resolution_mode = en
                    }
                    open_360_link_protocol::ExtendFunction::SmartAdjustment => {
                        state.smart_adjustment = en
                    }
                    open_360_link_protocol::ExtendFunction::StartupParams => {
                        state.startup_params_enabled = en
                    }
                    open_360_link_protocol::ExtendFunction::UltimatePrivacyMode => {
                        state.ultimate_privacy = en
                    }
                    _ => {}
                }
            }
        }
        if let Some(style) = composition_style {
            state.composition_style = style;
        }
        if let Some(speed) = track_speed {
            state.track_speed = speed;
        }
        if let Some(gestures) = gesture_status {
            for (g, en) in gestures {
                match g {
                    open_360_link_protocol::Gesture::Ok => state.use_gesture_ok = en,
                    open_360_link_protocol::Gesture::Palm => state.use_gesture_palm = en,
                    open_360_link_protocol::Gesture::LShape => state.use_gesture_l = en,
                    open_360_link_protocol::Gesture::VShape => state.use_gesture_v = en,
                    open_360_link_protocol::Gesture::Rock => state.use_gesture_rock = en,
                }
            }
        }
        if let Some(ae) = auto_exposure {
            state.auto_exposure = ae;
        }
        if let Some(ev) = exposure_compensation {
            state.ev_compensation = ev.clamp(-3.0_f32, 3.0_f32);
        }
        if let Some(iso) = iso {
            if let Some(idx) = crate::state::ISO_LIST.iter().position(|&v| v == iso) {
                state.iso_index = idx;
            }
        }
        if let Some(shutter) = shutter_speed {
            if let Some(idx) = crate::state::SHUTTER_DENOM_LIST
                .iter()
                .position(|&v| v == shutter)
            {
                state.shutter_index = idx;
            }
        }
        if let Some(af) = auto_focus {
            state.auto_focus = af;
        }
        if let Some(focus) = focus {
            state.manual_focus = focus.min(100);
        }
        if let Some(pl) = power_line_frequency {
            state.anti_flicker = pl;
        }
        if let Some(roll) = roll {
            state.roll_deg = (roll as f32 / 10.0_f32).clamp(-1.0_f32, 1.0_f32);
        }
        if let Some(denoise) = audio_noise_reduction {
            state.audio_denoise = denoise;
        }
    })
}
