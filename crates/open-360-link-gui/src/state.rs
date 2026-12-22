use crate::clock::Instant;
use crate::formats::CaptureFormat;
use crate::locale::tr_format;
use crate::preference_file::LocalPreference;
#[cfg(not(target_arch = "wasm32"))]
use crate::video_engine::RecordingCodec;
use egui::Pos2;
pub use open_360_link_protocol::*;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// UI mode matching `Webcam.Controller.curUIMode` (`MainWindow` vs `Toolbar`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiMode {
    MainWindow,
    Toolbar,
}

/// Right sidebar tab matching `Settings.qml` (`View`, `Effects`, `More`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RightSidebarTab {
    View,
    Effects,
    More,
}

/// Active popup in Compact Toolbar Mode (`Toolbar.qml`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolbarPopup {
    None,
    TrackMode,
    PictureSetting,
    GestureCtrl,
    MoreSetting,
}

/// Active tab in the Preferences modal (`preference/MoreSettings.qml`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreferenceTab {
    General,
    Hotkeys,
    About,
    GetLog,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MicrophoneSource {
    #[default]
    Camera,
    SystemDefault,
    Manual(String),
}

/// ISO discrete step values matching `Webcam.Controller.camera.isoList` (`ImageScreen.qml`).
pub const ISO_LIST: [u16; 16] = [
    100, 125, 160, 200, 250, 320, 400, 500, 640, 800, 1000, 1250, 1600, 2000, 2500, 3200,
];

/// Shutter speed denominator list (`1/N` seconds) matching `Webcam.Controller.camera.shutterList`.
pub const SHUTTER_DENOM_LIST: [u32; 20] = [
    30, 40, 50, 60, 80, 100, 120, 160, 200, 240, 320, 400, 500, 640, 800, 1000, 1600, 2000, 4000,
    8000,
];

/// Shared UI & camera state used across `main.rs`, `right_panel.rs`, and `video_engine.rs`.
pub struct CameraAppState {
    // Theme & window mode
    pub appearance: crate::settings::Appearance,
    #[cfg(target_os = "macos")]
    pub(crate) format_lock_placement: crate::settings::FormatLockPlacement,
    #[cfg(not(target_arch = "wasm32"))]
    pub app_icon: crate::app_icon::AppIcon,
    pub ui_mode: UiMode,
    pub right_tab: RightSidebarTab,
    pub toolbar_popup: ToolbarPopup,
    pub show_preferences: bool,
    pub preference_tab: PreferenceTab,
    pub(crate) shortcut_bindings: crate::shortcuts::ShortcutBindings,
    pub(crate) shortcut_capture: Option<crate::shortcut_actions::ShortcutAction>,
    pub(crate) global_hotkeys: crate::global_hotkeys::GlobalHotkeys,
    pub show_factory_reset_pop: bool,
    pub show_pause_track_overlay: bool,
    pub show_deskview_pitch_pop: bool,

    // Preview & recording state
    pub preview_open: bool,
    pub format_preset: CaptureFormat,
    #[cfg(target_os = "macos")]
    pub lock_video_format: bool,
    pub(crate) preparing_recording: bool,
    pub is_recording: bool,
    pub recording_started: Option<Instant>,
    #[cfg(not(target_arch = "wasm32"))]
    pub screenshot_dir: PathBuf,
    #[cfg(not(target_arch = "wasm32"))]
    pub recording_dir: PathBuf,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) recording_codec: Option<RecordingCodec>,
    pub(crate) recording_microphone: bool,
    pub(crate) microphone_source: MicrophoneSource,
    pub toast_message: Option<(String, Instant, bool)>,

    // Device Info & Status
    pub device_info: DeviceInfo,
    pub ptz_info: PtzVersionInfo,

    // Gimbal / View / PTZ state
    pub pan_deg: f32,
    pub tilt_deg: f32,
    pub zoom_x: f32,        // 1.0 .. 4.0
    pub roll_deg: f32,      // -1.0 .. +1.0 (tenths of degree in hardware)
    pub deskview_pitch: i16, // -900 .. 0
    pub host_ptz_x: f32,    // 0.0 .. 1.0 normalized center X (Link 2C)
    pub host_ptz_y: f32,    // 0.0 .. 1.0 normalized center Y (Link 2C)
    pub ptz_presets: crate::presets::PtzPresets,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) rotation: crate::rotation::RotationRestore,

    // Video Mode & Tracking state
    pub video_mode: VideoMode,
    pub default_track_mode: u8, // 0 = Single Tracking, 1 = Group Tracking (Link 2)
    pub track_speed: TrackSpeed,
    pub enable_single_tap_tracking: bool,
    pub forbidden_areas: [ForbiddenAreaInfo; 4],
    pub tracked_targets: Vec<UvcRect>,
    pub selected_target_id: i16,
    pub whiteboard_corners: [Pos2; 4], // normalized [0..1] corners for Smart Whiteboard

    // Color & Exposure state (`ImageScreen.qml`)
    pub auto_exposure: bool,
    pub ev_compensation: f32, // -3.0 .. +3.0
    pub iso_index: usize,     // index into ISO_LIST
    pub shutter_index: usize, // index into SHUTTER_DENOM_LIST
    pub spline_points: Vec<(f32, f32)>, // normalized (0..1, 0..1) control points for DefSplineCanvas
    pub auto_focus: bool,
    pub manual_focus: u16, // 0..100
    pub auto_white_balance: bool,
    pub wb_kelvin: u16,       // 2000..10000
    pub open_more_color: bool, // Show/Collapse in Color section
    pub brightness: i16,      // 0..100
    pub contrast: u16,        // 0..100
    pub saturation: u16,      // 0..100
    pub sharpness: u16,       // 0..100
    pub hdr_enabled: bool,
    pub anti_flicker: PowerLineFrequency,
    pub startup_params_enabled: bool,
    pub(crate) image_profiles: crate::image_profiles::ImageProfiles,

    // Background, Makeup & Filter state (`ImageBackground.qml`, `ImageBeauty.qml`, `ImageFilter.qml`)
    pub makeup_enabled: bool,
    pub makeup_intensity: u8, // 0..100
    /// Host-side filter for the original Link preview and screenshots.
    pub filter_mode: FilterMode,
    pub camera_filter: Option<FilterMode>,

    // More Tab state (`MoreSettings.qml`)
    pub enable_all_gestures: bool,
    pub use_gesture_palm: bool,
    pub use_gesture_v: bool,
    pub use_gesture_l: bool,
    pub audio_capture_mode: AudioCaptureMode,
    pub audio_denoise: bool,
    pub horizontal_mirror: bool,
    pub vertical_mirror: bool,
    pub smart_adjustment: bool,
    pub horizontal_correction: bool,
    pub vertical_resolution_mode: bool,
    pub forced_vertical_lock: bool,
    pub low_resolution_mode: bool,

    // Real-time hardware sync, continuous PTZ velocity, and AI target polling
    pub stream_initialized: bool,
    pub zoom_wheel: crate::wheel_zoom::ZoomWheel,
    pub preview_drag: Option<crate::framing::PreviewDrag>,
    pub joystick_dragging: bool,
    pub last_ptz_cmd: (u8, i8, u8, i8),
    pub last_ptz_send_time: Option<Instant>,
    pub nudge_stop_at: Option<Instant>,
    pub pending_ptz_restore: Option<(Instant, i32, i32)>,
    pub ready_auto_track: bool,
    pub last_track_poll: Option<Instant>,
    pub(crate) activate_tracking_at: Option<Instant>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) camera_reads: crate::camera_sync::CameraReads,
    pub last_hw_sync: Option<Instant>,
    pub last_saved_settings: Option<PersistedAppSettings>,
}

/// User settings persisted across sessions in `~/.config/open-360-link/settings.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PersistedAppSettings {
    #[serde(default, deserialize_with = "crate::formats::load_preference")]
    pub format_preset: CaptureFormat,
    #[cfg(target_os = "macos")]
    #[serde(default)]
    pub lock_video_format: bool,
    #[serde(default = "recording_microphone_default")]
    pub recording_microphone: bool,
    #[serde(default)]
    pub microphone_source: MicrophoneSource,
    pub auto_exposure: bool,
    pub ev_compensation: f32,
    pub iso_index: usize,
    pub shutter_index: usize,
    pub auto_focus: bool,
    pub manual_focus: u16,
    pub auto_white_balance: bool,
    pub wb_kelvin: u16,
    pub brightness: i16,
    pub contrast: u16,
    pub saturation: u16,
    pub sharpness: u16,
    pub hdr_enabled: bool,
    pub anti_flicker: PowerLineFrequency,
    pub startup_params_enabled: bool,
    pub filter_mode: FilterMode,
    pub makeup_enabled: bool,
    pub makeup_intensity: u8,
    pub track_speed: TrackSpeed,
    pub enable_single_tap_tracking: bool,
    pub enable_all_gestures: bool,
    pub use_gesture_palm: bool,
    pub use_gesture_v: bool,
    pub use_gesture_l: bool,
    pub audio_denoise: bool,
    pub horizontal_mirror: bool,
    pub vertical_mirror: bool,
    pub smart_adjustment: bool,
    pub horizontal_correction: bool,
    pub roll_deg: f32,
    pub vertical_resolution_mode: bool,
    pub forced_vertical_lock: bool,
    pub low_resolution_mode: bool,
}

const fn recording_microphone_default() -> bool {
    true
}

impl PersistedAppSettings {
    fn base_config_dir() -> PathBuf {
        if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
            if !xdg.trim().is_empty() {
                return PathBuf::from(xdg);
            }
        }
        let home = std::env::var("HOME")
            .or_else(|_| std::env::var("USERPROFILE"))
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("."));
        home.join(".config")
    }

    pub fn config_path() -> PathBuf {
        Self::base_config_dir()
            .join("open-360-link")
            .join("settings.json")
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn load() -> Option<Self> {
        let data = std::fs::read(Self::config_path()).ok()?;
        serde_json::from_slice(&data).ok()
    }

    #[cfg(target_arch = "wasm32")]
    pub fn load() -> Option<Self> {
        crate::browser::load("settings.json")
    }

    pub fn save(&self) {
        if let Err(error) = self.try_save() {
            tracing::warn!(%error, "Could not save app settings");
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn try_save(&self) -> std::io::Result<()> {
        let path = Self::config_path();
        let parent = path.parent().expect("app settings have a config directory");
        std::fs::create_dir_all(parent)?;
        let mut file = tempfile::NamedTempFile::new_in(parent)?;
        serde_json::to_writer_pretty(&mut file, self)?;
        file.persist(path).map_err(|error| error.error)?;
        Ok(())
    }
    #[cfg(target_arch = "wasm32")]
    fn try_save(&self) -> std::io::Result<()> {
        crate::browser::save("settings.json", self)
    }
}

impl Default for CameraAppState {
    fn default() -> Self {
        #[cfg(not(target_arch = "wasm32"))]
        let home = std::env::var("HOME")
            .or_else(|_| std::env::var("USERPROFILE"))
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("."));

        Self {
            appearance: Default::default(),
            #[cfg(target_os = "macos")]
            format_lock_placement: Default::default(),
            ui_mode: UiMode::MainWindow,
            #[cfg(not(target_arch = "wasm32"))]
            app_icon: Default::default(),
            right_tab: RightSidebarTab::View,
            toolbar_popup: ToolbarPopup::None,
            show_preferences: false,
            preference_tab: PreferenceTab::General,
            shortcut_bindings: Default::default(),
            shortcut_capture: None,
            global_hotkeys: Default::default(),
            show_factory_reset_pop: false,
            show_pause_track_overlay: false,
            show_deskview_pitch_pop: false,

            preview_open: true,
            format_preset: CaptureFormat::default(),
            #[cfg(target_os = "macos")]
            lock_video_format: false,
            preparing_recording: false,
            is_recording: false,
            recording_started: None,
            #[cfg(not(target_arch = "wasm32"))]
            screenshot_dir: home.join("Pictures"),
            #[cfg(not(target_arch = "wasm32"))]
            recording_dir: home.join("Movies"),
            #[cfg(not(target_arch = "wasm32"))]
            recording_codec: None,
            recording_microphone: recording_microphone_default(),
            microphone_source: MicrophoneSource::default(),
            toast_message: None,

            device_info: DeviceInfo::default(),
            ptz_info: PtzVersionInfo {
                version: String::new(),
                pan: 0,
                tilt: 0,
                zoom: 100,
                status: 0,
            },

            pan_deg: 0.0,
            tilt_deg: 0.0,
            zoom_x: 1.0,
            #[cfg(not(target_arch = "wasm32"))]
            rotation: Default::default(),
            roll_deg: 0.0,
            deskview_pitch: 0,
            host_ptz_x: 0.5,
            host_ptz_y: 0.5,
            ptz_presets: Default::default(),

            video_mode: VideoMode::Normal,
            default_track_mode: 0,
            track_speed: TrackSpeed::Normal,
            enable_single_tap_tracking: true,
            forbidden_areas: [
                ForbiddenAreaInfo {
                    enabled: false,
                    index: 0,
                    pan_min: -350,
                    pan_max: -150,
                    tilt_min: -200,
                    tilt_max: 200,
                },
                ForbiddenAreaInfo {
                    enabled: false,
                    index: 1,
                    pan_min: 150,
                    pan_max: 350,
                    tilt_min: -200,
                    tilt_max: 200,
                },
                ForbiddenAreaInfo {
                    enabled: false,
                    index: 2,
                    pan_min: -200,
                    pan_max: 200,
                    tilt_min: 100,
                    tilt_max: 300,
                },
                ForbiddenAreaInfo {
                    enabled: false,
                    index: 3,
                    pan_min: -200,
                    pan_max: 200,
                    tilt_min: -300,
                    tilt_max: -100,
                },
            ],
            tracked_targets: Vec::new(),
            selected_target_id: 0,
            whiteboard_corners: [
                Pos2::new(0.18, 0.16),
                Pos2::new(0.82, 0.16),
                Pos2::new(0.82, 0.78),
                Pos2::new(0.18, 0.78),
            ],

            auto_exposure: true,
            ev_compensation: 0.0,
            iso_index: 0,
            shutter_index: 5, // 1/100s
            spline_points: vec![(0.0, 0.0), (0.33, 0.33), (0.67, 0.67), (1.0, 1.0)],
            auto_focus: true,
            manual_focus: 50,
            auto_white_balance: true,
            wb_kelvin: 5000,
            open_more_color: false,
            brightness: 50,
            contrast: 50,
            saturation: 50,
            sharpness: 50,
            hdr_enabled: false,
            anti_flicker: PowerLineFrequency::Auto,
            startup_params_enabled: false,
            image_profiles: Default::default(),

            makeup_enabled: false,
            makeup_intensity: 45,
            filter_mode: FilterMode::None,
            camera_filter: None,

            enable_all_gestures: true,
            use_gesture_palm: true,
            use_gesture_v: true,
            use_gesture_l: true,
            audio_capture_mode: AudioCaptureMode::VoiceFocus,
            audio_denoise: true,
            horizontal_mirror: false,
            vertical_mirror: false,
            smart_adjustment: false,
            horizontal_correction: false,
            vertical_resolution_mode: false,
            forced_vertical_lock: false,
            low_resolution_mode: false,

            stream_initialized: false,
            zoom_wheel: Default::default(),
            preview_drag: None,
            joystick_dragging: false,
            last_ptz_cmd: (0, 0, 0, 0),
            last_ptz_send_time: None,
            nudge_stop_at: None,
            pending_ptz_restore: None,
            ready_auto_track: false,
            last_track_poll: None,
            activate_tracking_at: None,
            #[cfg(not(target_arch = "wasm32"))]
            camera_reads: Default::default(),
            last_hw_sync: None,
            last_saved_settings: None,
        }
    }
}

impl CameraAppState {
    pub(crate) fn recording_busy(&self) -> bool {
        self.is_recording || self.preparing_recording
    }

    pub(crate) fn recording_timer(&self) -> String {
        let seconds = self.recording_started.map_or(0, |t| t.elapsed().as_secs());
        format!("{:02}:{:02}", seconds / 60, seconds % 60)
    }

    pub(crate) fn cancel_camera_reads(&mut self) {
        self.activate_tracking_at = None;
        #[cfg(not(target_arch = "wasm32"))]
        self.camera_reads.cancel();
    }

    pub fn cancel_framing_restore(&mut self) {
        self.ptz_presets.cancel_recall();
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.rotation = Default::default();
            self.camera_reads.cancel();
        }
    }

    pub fn set_manual_zoom<T: UvcControlTransport>(
        &mut self, ctrl: &Insta360CameraController<T>, zoom: f32,
    ) {
        self.cancel_framing_restore();
        let percent = (zoom.clamp(1.0, 4.0) * 100.0).round() as u16;
        match ctrl.set_zoom(percent) {
            Ok(()) => self.zoom_x = percent as f32 / 100.0,
            Err(error) => self.show_toast(
                tr_format!(
                    "Couldn't change zoom: {error}",
                    "Не удалось изменить зум: {error}"
                ),
                true,
            ),
        }
    }

    pub fn load() -> Self {
        let mut state = Self {
            #[cfg(target_os = "macos")]
            format_lock_placement: crate::settings::FormatLockPlacement::load(),
            shortcut_bindings: crate::shortcuts::ShortcutBindings::load(),
            ..Self::default()
        };
        if let Some(saved) = PersistedAppSettings::load() {
            state.apply_persisted(&saved);
            state.last_saved_settings = Some(saved);
        }
        state
    }

    pub fn show_toast(&mut self, msg: impl Into<String>, is_error: bool) {
        self.toast_message = Some((msg.into(), Instant::now(), is_error));
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn recording_codec(&mut self) -> RecordingCodec {
        // The preference only matters when opening General or starting a recording.
        *self
            .recording_codec
            .get_or_insert_with(RecordingCodec::load)
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn set_recording_microphone(&mut self, enabled: bool) -> std::io::Result<()> {
        self.recording_microphone = enabled;
        let mut saved = PersistedAppSettings::load().unwrap_or_else(|| self.to_persisted());
        saved.recording_microphone = enabled;
        saved.try_save()?;
        if let Some(last_saved) = &mut self.last_saved_settings {
            last_saved.recording_microphone = enabled;
        }
        Ok(())
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn set_microphone_source(
        &mut self,
        source: MicrophoneSource,
    ) -> std::io::Result<()> {
        let mut saved = PersistedAppSettings::load().unwrap_or_else(|| self.to_persisted());
        saved.microphone_source = source.clone();
        saved.try_save()?;
        if let Some(last_saved) = &mut self.last_saved_settings {
            last_saved.microphone_source = source.clone();
        }
        self.microphone_source = source;
        Ok(())
    }

    pub fn to_persisted(&self) -> PersistedAppSettings {
        PersistedAppSettings {
            format_preset: self.format_preset,
            #[cfg(target_os = "macos")]
            lock_video_format: self.lock_video_format,
            recording_microphone: self.recording_microphone,
            microphone_source: self.microphone_source.clone(),
            auto_exposure: self.auto_exposure,
            ev_compensation: (self.ev_compensation * 10.0).round() / 10.0,
            iso_index: self.iso_index,
            shutter_index: self.shutter_index,
            auto_focus: self.auto_focus,
            manual_focus: self.manual_focus,
            auto_white_balance: self.auto_white_balance,
            wb_kelvin: self.wb_kelvin,
            brightness: self.brightness,
            contrast: self.contrast,
            saturation: self.saturation,
            sharpness: self.sharpness,
            hdr_enabled: self.hdr_enabled,
            anti_flicker: self.anti_flicker,
            startup_params_enabled: self.startup_params_enabled,
            filter_mode: self.filter_mode,
            makeup_enabled: self.makeup_enabled,
            makeup_intensity: self.makeup_intensity,
            track_speed: self.track_speed,
            enable_single_tap_tracking: self.enable_single_tap_tracking,
            enable_all_gestures: self.enable_all_gestures,
            use_gesture_palm: self.use_gesture_palm,
            use_gesture_v: self.use_gesture_v,
            use_gesture_l: self.use_gesture_l,
            audio_denoise: self.audio_denoise,
            horizontal_mirror: self.horizontal_mirror,
            vertical_mirror: self.vertical_mirror,
            smart_adjustment: self.smart_adjustment,
            horizontal_correction: self.horizontal_correction,
            roll_deg: (self.roll_deg * 10.0).round() / 10.0,
            vertical_resolution_mode: self.vertical_resolution_mode,
            forced_vertical_lock: self.forced_vertical_lock,
            low_resolution_mode: self.low_resolution_mode,
        }
    }

    pub fn apply_persisted(&mut self, p: &PersistedAppSettings) {
        self.format_preset = p.format_preset;
        #[cfg(target_os = "macos")]
        {
            self.lock_video_format = p.lock_video_format;
        }
        self.recording_microphone = p.recording_microphone;
        self.microphone_source = p.microphone_source.clone();
        self.auto_exposure = p.auto_exposure;
        self.ev_compensation = p.ev_compensation;
        self.iso_index = p.iso_index.min(ISO_LIST.len() - 1);
        self.shutter_index = p.shutter_index.min(SHUTTER_DENOM_LIST.len() - 1);
        self.auto_focus = p.auto_focus;
        self.manual_focus = p.manual_focus.min(100);
        self.auto_white_balance = p.auto_white_balance;
        self.wb_kelvin = p.wb_kelvin.clamp(2000, 10000);
        self.brightness = p.brightness.clamp(0, 100);
        self.contrast = p.contrast.min(100);
        self.saturation = p.saturation.min(100);
        self.sharpness = p.sharpness.min(100);
        self.hdr_enabled = p.hdr_enabled;
        self.anti_flicker = p.anti_flicker;
        self.startup_params_enabled = p.startup_params_enabled;
        self.filter_mode = p.filter_mode;
        self.makeup_enabled = p.makeup_enabled;
        self.makeup_intensity = p.makeup_intensity.min(100);
        self.track_speed = p.track_speed;
        self.enable_single_tap_tracking = p.enable_single_tap_tracking;
        self.enable_all_gestures = p.enable_all_gestures;
        self.use_gesture_palm = p.use_gesture_palm;
        self.use_gesture_v = p.use_gesture_v;
        self.use_gesture_l = p.use_gesture_l;
        self.audio_denoise = p.audio_denoise;
        self.horizontal_mirror = p.horizontal_mirror;
        self.vertical_mirror = p.vertical_mirror;
        self.smart_adjustment = p.smart_adjustment;
        self.horizontal_correction = p.horizontal_correction;
        self.roll_deg = p.roll_deg.clamp(-1.0, 1.0);
        self.vertical_resolution_mode = p.vertical_resolution_mode;
        self.forced_vertical_lock = p.forced_vertical_lock;
        self.low_resolution_mode = p.low_resolution_mode;
    }
}
