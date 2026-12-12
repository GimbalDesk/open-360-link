use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        State,
    },
    http::StatusCode,
    response::{Html, Response},
    routing::{get, post},
    Extension, Json, Router,
};
use open_360_link_protocol::{
    controller::{validate_directions, validate_roll, validate_zoom},
    list_connected_cameras, AudioCaptureMode, CameraModel, CompositionStyle, DeviceCapabilities,
    DeviceInfo, DiscoveredCamera, ExtendFunction, FilterMode, ForbiddenAreaInfo, Gesture,
    GestureFunction, HostPtzInfo, Insta360CameraController, MockCameraTransport, NusbTransport,
    PowerLineFrequency, PresetFlag, PtzVersionInfo, TrackSpeed, TransportError,
    UvcControlTransport, UvcRequest, VideoMode, VideoModeAuxData,
};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};
use tower_http::cors::CorsLayer;

/// Unified server transport allowing runtime switching between physical USB cameras
/// (`NusbTransport`) and simulated in-memory camera devices (`MockCameraTransport`).
pub enum ServerTransport {
    Usb(NusbTransport),
    Mock(MockCameraTransport),
}

impl UvcControlTransport for ServerTransport {
    fn camera_info(&self) -> &DiscoveredCamera {
        match self {
            Self::Usb(usb) => usb.camera_info(),
            Self::Mock(mock) => mock.camera_info(),
        }
    }

    fn set_cur(&self, unit_id: u8, selector: u8, data: &[u8]) -> Result<(), TransportError> {
        match self {
            Self::Usb(usb) => usb.set_cur(unit_id, selector, data),
            Self::Mock(mock) => mock.set_cur(unit_id, selector, data),
        }
    }

    fn get_req(
        &self,
        req: UvcRequest,
        unit_id: u8,
        selector: u8,
        len: usize,
    ) -> Result<Vec<u8>, TransportError> {
        match self {
            Self::Usb(usb) => usb.get_req(req, unit_id, selector, len),
            Self::Mock(mock) => mock.get_req(req, unit_id, selector, len),
        }
    }

    fn get_len(&self, unit_id: u8, selector: u8) -> Result<u16, TransportError> {
        match self {
            Self::Usb(usb) => usb.get_len(unit_id, selector),
            Self::Mock(mock) => mock.get_len(unit_id, selector),
        }
    }
}

/// Shared application state wrapping the thread-safe camera controller.
pub type AppState = Arc<Mutex<Insta360CameraController<ServerTransport>>>;

/// Creates a new `AppState` instance initialized with an in-memory simulated camera model.
pub fn new_mock_state(model: CameraModel) -> AppState {
    let mock = MockCameraTransport::new(model);
    let ctrl = Insta360CameraController::new(ServerTransport::Mock(mock));
    Arc::new(Mutex::new(ctrl))
}

/// Creates a new `AppState` instance initialized with a physical USB camera transport.
pub fn new_usb_state(transport: NusbTransport) -> AppState {
    let ctrl = Insta360CameraController::new(ServerTransport::Usb(transport));
    Arc::new(Mutex::new(ctrl))
}

/// Full camera hardware and software state snapshot.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CameraStateSnapshot {
    pub model: CameraModel,
    pub capabilities: DeviceCapabilities,
    pub device_info: DeviceInfo,
    pub ptz_info: PtzVersionInfo,
    pub device_status: u32,
    pub pan_arcsec: i32,
    pub tilt_arcsec: i32,
    pub zoom: u16,
    pub real_zoom: u16,
    pub roll: i16,
    pub focus: u16,
    pub auto_focus: bool,
    pub brightness: i16,
    pub contrast: u16,
    pub saturation: u16,
    pub sharpness: u16,
    pub wb_kelvin: u16,
    pub wb_auto: bool,
    pub power_line_frequency: PowerLineFrequency,
    pub shutter_speed: u32,
    pub auto_exposure: bool,
    pub iso: u16,
    pub ev_compensation: f32,
    pub video_mode: VideoMode,
    pub video_aux: VideoModeAuxData,
    pub composition_style: CompositionStyle,
    pub track_speed: TrackSpeed,
    pub gestures: Vec<(Gesture, bool)>,
    pub gesture_bindings: Vec<(Gesture, GestureFunction)>,
    pub forbidden_areas: Vec<ForbiddenAreaInfo>,
    pub extend_functions: Vec<(ExtendFunction, bool)>,
    pub audio_mode: AudioCaptureMode,
    pub audio_denoise: bool,
    pub filter_mode: FilterMode,
    pub privacy_mode: bool,
    pub horizontal_correction: bool,
    pub preset_flags: PresetFlag,
}

/// Helper function to capture a complete snapshot from any camera controller.
pub fn capture_snapshot<T: UvcControlTransport>(
    ctrl: &Insta360CameraController<T>,
) -> CameraStateSnapshot {
    let model = ctrl.model();
    let capabilities = ctrl.capabilities();
    let device_info = ctrl.get_device_info().unwrap_or_default();
    let ptz_info = ctrl.get_ptz_version_and_angles().unwrap_or_default();
    let device_status = ctrl.get_device_status().map(|s| s.bits()).unwrap_or(0);
    let (pan_arcsec, tilt_arcsec) = ctrl.get_pantilt_absolute().unwrap_or((0, 0));
    let zoom = ctrl.get_zoom().unwrap_or(100);
    let real_zoom = ctrl.get_real_zoom_value().unwrap_or(zoom);
    let roll = ctrl.get_roll().unwrap_or(0);
    let focus = ctrl.get_focus().unwrap_or(0);
    let auto_focus = ctrl.get_auto_focus().unwrap_or(true);
    let brightness = ctrl.get_brightness().unwrap_or(50);
    let contrast = ctrl.get_contrast().unwrap_or(50);
    let saturation = ctrl.get_saturation().unwrap_or(50);
    let sharpness = ctrl.get_sharpness().unwrap_or(50);
    let wb_kelvin = ctrl.get_white_balance_temperature().unwrap_or(5000);
    let wb_auto = ctrl.get_auto_white_balance().unwrap_or(true);
    let power_line_frequency = ctrl.get_power_line_frequency().unwrap_or_default();
    let shutter_speed = ctrl.get_shutter_speed().unwrap_or(0);
    let auto_exposure = ctrl.get_auto_exposure().unwrap_or(true);
    let iso = ctrl.get_iso().unwrap_or(100);
    let ev_compensation = ctrl.get_exposure_compensation().unwrap_or(0.0);
    let (video_mode, video_aux) = ctrl
        .get_video_mode()
        .unwrap_or((VideoMode::Normal, VideoModeAuxData::default()));
    let composition_style = ctrl.get_composition_style().unwrap_or_default();
    let track_speed = ctrl.get_track_speed().unwrap_or_default();
    let gestures = ctrl
        .get_gesture_status()
        .map(|arr| arr.to_vec())
        .unwrap_or_else(|_| Gesture::ALL.iter().map(|&g| (g, false)).collect());
    let gesture_bindings = ctrl
        .get_gesture_binding_map()
        .map(|arr| arr.to_vec())
        .unwrap_or_else(|_| {
            Gesture::ALL
                .iter()
                .map(|&g| (g, GestureFunction::None))
                .collect()
        });
    let forbidden_areas = ctrl.get_track_forbidden_areas().unwrap_or_default();
    let extend_functions = ctrl
        .get_extend_function_status()
        .unwrap_or_else(|_| ExtendFunction::ALL.iter().map(|&f| (f, false)).collect());
    let audio_mode = ctrl.get_audio_capture_mode().unwrap_or_default();
    let audio_denoise = ctrl.get_audio_noise_reduction().unwrap_or(false);
    let filter_mode = ctrl.get_filter().unwrap_or_default();
    let privacy_mode = ctrl.get_privacy_mode().map(|(_, en)| en).unwrap_or(false);
    let horizontal_correction = ctrl.get_horizontal_correction().unwrap_or(false);
    let preset_flags = ctrl.get_preset_flags().unwrap_or_default();

    CameraStateSnapshot {
        model,
        capabilities,
        device_info,
        ptz_info,
        device_status,
        pan_arcsec,
        tilt_arcsec,
        zoom,
        real_zoom,
        roll,
        focus,
        auto_focus,
        brightness,
        contrast,
        saturation,
        sharpness,
        wb_kelvin,
        wb_auto,
        power_line_frequency,
        shutter_speed,
        auto_exposure,
        iso,
        ev_compensation,
        video_mode,
        video_aux,
        composition_style,
        track_speed,
        gestures,
        gesture_bindings,
        forbidden_areas,
        extend_functions,
        audio_mode,
        audio_denoise,
        filter_mode,
        privacy_mode,
        horizontal_correction,
        preset_flags,
    }
}

// ============================================================================
// Request Payloads
// ============================================================================

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PtzRequest {
    pub pan_arcsec: Option<i32>,
    pub tilt_arcsec: Option<i32>,
    pub pan_speed: Option<u8>,
    pub pan_dir: Option<i8>,
    pub tilt_speed: Option<u8>,
    pub tilt_dir: Option<i8>,
    pub stop: bool,
    pub zoom: Option<u16>,
    pub roll: Option<i16>,
    pub focus: Option<u16>,
    pub auto_focus: Option<bool>,
    pub bias_x: Option<i16>,
    pub bias_y: Option<i16>,
    pub reset_bias: bool,
    pub host_ptz: Option<HostPtzInfo>,
    pub reset_gimbal: bool,
}

impl PtzRequest {
    fn relative_motion(&self) -> Option<(u8, i8, u8, i8)> {
        if self.pan_speed.is_none()
            && self.pan_dir.is_none()
            && self.tilt_speed.is_none()
            && self.tilt_dir.is_none()
        {
            return None;
        }
        Some((
            self.pan_speed.unwrap_or(0),
            self.pan_dir.unwrap_or(0),
            self.tilt_speed.unwrap_or(0),
            self.tilt_dir.unwrap_or(0),
        ))
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ModeRequest {
    pub mode: VideoMode,
    pub pitch: Option<i16>,
    pub zoom: Option<u16>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PresetRequest {
    pub action: String,
    pub index: u8,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ImageRequest {
    pub brightness: Option<i16>,
    pub contrast: Option<u16>,
    pub saturation: Option<u16>,
    pub sharpness: Option<u16>,
    pub wb_auto: Option<bool>,
    pub wb_kelvin: Option<u16>,
    pub auto_exposure: Option<bool>,
    pub iso: Option<u16>,
    pub shutter_speed: Option<u32>,
    pub ev_compensation: Option<f32>,
    pub hdr: Option<bool>,
    pub filter_mode: Option<FilterMode>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TrackingRequest {
    pub track_speed: Option<TrackSpeed>,
    pub composition_style: Option<CompositionStyle>,
    pub all_gestures: Option<bool>,
    pub gesture: Option<(Gesture, bool)>,
    pub gesture_binding: Option<(Gesture, GestureFunction)>,
    pub forbidden_areas: Option<Vec<ForbiddenAreaInfo>>,
    pub forbidden_area_enabled: Option<bool>,
    pub force_smart_whiteboard: Option<u8>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioRequest {
    pub audio_mode: Option<AudioCaptureMode>,
    pub audio_denoise: Option<bool>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SystemRequest {
    pub privacy_mode: Option<bool>,
    pub horizontal_correction: Option<bool>,
    pub power_line_frequency: Option<PowerLineFrequency>,
    pub extend_function: Option<(ExtendFunction, bool)>,
    pub iq_switch: Option<(u8, bool, u32)>,
    pub factory_reset: Option<bool>,
}

/// Messages received from WebSocket clients.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WsClientMessage {
    GetState,
    Ptz(PtzRequest),
    Mode(ModeRequest),
    Preset(PresetRequest),
    Image(ImageRequest),
    Tracking(TrackingRequest),
    Audio(AudioRequest),
    System(SystemRequest),
}

/// Response payload for `GET /api/cameras`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CamerasResponse {
    pub active: DiscoveredCamera,
    pub connected: Vec<DiscoveredCamera>,
}

// ============================================================================
// Command Application Helpers
// ============================================================================

pub fn apply_ptz<T: UvcControlTransport>(
    ctrl: &Insta360CameraController<T>,
    req: &PtzRequest,
) -> Result<(), TransportError> {
    // Check parameter ranges before moving the camera or disabling autofocus.
    validate_directions(req.pan_dir.unwrap_or(0), req.tilt_dir.unwrap_or(0))?;
    if let Some(zoom) = req.zoom {
        validate_zoom(zoom)?;
    }
    if let Some(roll) = req.roll {
        validate_roll(roll)?;
    }
    if let Some(focus) = req.focus {
        ctrl.validate_focus(focus)?;
    }
    if req.reset_gimbal {
        ctrl.reset_gimbal()?;
    }
    if req.stop {
        ctrl.stop_pantilt_relative()?;
    }
    if let Some((ps, pd, ts, td)) = req.relative_motion() {
        ctrl.set_pantilt_relative_ext(ps, pd, ts, td)?;
    }
    if req.pan_arcsec.is_some() || req.tilt_arcsec.is_some() {
        let (pan, tilt) = match (req.pan_arcsec, req.tilt_arcsec) {
            (Some(pan), Some(tilt)) => (pan, tilt),
            (pan, tilt) => {
                let (current_pan, current_tilt) = ctrl.get_pantilt_absolute()?;
                (pan.unwrap_or(current_pan), tilt.unwrap_or(current_tilt))
            }
        };
        ctrl.set_pantilt_absolute(pan, tilt)?;
    }
    if let Some(zoom) = req.zoom {
        ctrl.set_zoom(zoom)?;
    }
    if let Some(roll) = req.roll {
        ctrl.set_roll(roll)?;
    }
    if let Some(af) = req.auto_focus {
        ctrl.set_auto_focus(af)?;
    }
    if let Some(focus) = req.focus {
        ctrl.set_focus(focus)?;
    }
    if req.reset_bias {
        ctrl.reset_composition_bias()?;
    } else if let (Some(x), Some(y)) = (req.bias_x, req.bias_y) {
        ctrl.set_composition_bias(x, y)?;
    }
    if let Some(hp) = req.host_ptz {
        ctrl.set_host_ptz(&hp)?;
    }
    Ok(())
}

pub fn apply_mode<T: UvcControlTransport>(
    ctrl: &Insta360CameraController<T>,
    req: &ModeRequest,
) -> Result<(), TransportError> {
    let (_, mut aux) = ctrl.get_video_mode().unwrap_or_default();
    if let Some(p) = req.pitch {
        aux.pitch = p;
    }
    if let Some(z) = req.zoom {
        validate_zoom(z)?;
        aux.zoom = z;
    }
    ctrl.set_video_mode(req.mode, &aux)
}

pub fn apply_preset<T: UvcControlTransport>(
    ctrl: &Insta360CameraController<T>,
    req: &PresetRequest,
) -> Result<(), CommandError> {
    match req.action.to_ascii_lowercase().as_str() {
        "save" | "add" => ctrl.add_preset_position(req.index)?,
        "recall" | "set" => ctrl.recall_preset_position(req.index)?,
        "delete" | "del" => ctrl.delete_preset_position(req.index)?,
        _ => return Err(CommandError::InvalidRequest("Unknown preset action.")),
    }
    Ok(())
}

pub fn apply_image<T: UvcControlTransport>(
    ctrl: &Insta360CameraController<T>,
    req: &ImageRequest,
) -> Result<(), TransportError> {
    ctrl.validate_image_settings(
        req.brightness,
        req.contrast,
        req.saturation,
        req.sharpness,
        req.wb_kelvin,
    )?;
    if let Some(b) = req.brightness {
        ctrl.set_brightness(b)?;
    }
    if let Some(c) = req.contrast {
        ctrl.set_contrast(c)?;
    }
    if let Some(s) = req.saturation {
        ctrl.set_saturation(s)?;
    }
    if let Some(s) = req.sharpness {
        ctrl.set_sharpness(s)?;
    }
    if let Some(wb_auto) = req.wb_auto {
        ctrl.set_auto_white_balance(wb_auto)?;
    }
    if let Some(wb_k) = req.wb_kelvin {
        ctrl.set_white_balance_temperature(wb_k)?;
    }
    if let Some(ae) = req.auto_exposure {
        ctrl.set_auto_exposure(ae)?;
    }
    if let Some(iso) = req.iso {
        ctrl.set_iso(iso)?;
    }
    if let Some(shutter) = req.shutter_speed {
        ctrl.set_shutter_speed(shutter)?;
    }
    if let Some(ev) = req.ev_compensation {
        ctrl.set_exposure_compensation(ev)?;
    }
    if let Some(hdr) = req.hdr {
        ctrl.set_hdr(hdr)?;
    }
    if let Some(fm) = req.filter_mode {
        ctrl.set_filter(fm)?;
    }
    Ok(())
}

pub fn apply_tracking<T: UvcControlTransport>(
    ctrl: &Insta360CameraController<T>,
    req: &TrackingRequest,
) -> Result<(), TransportError> {
    if let Some(speed) = req.track_speed {
        ctrl.set_track_speed(speed)?;
    }
    if let Some(style) = req.composition_style {
        ctrl.set_composition_style(style)?;
    }
    if let Some(all) = req.all_gestures {
        ctrl.set_all_gestures_enabled(all)?;
    }
    if let Some((g, en)) = req.gesture {
        ctrl.set_gesture_enabled(g, en)?;
    }
    if let Some((g, func)) = req.gesture_binding {
        ctrl.set_gesture_binding_func(g, func)?;
    }
    if let Some(areas) = &req.forbidden_areas {
        ctrl.set_track_forbidden_areas(areas)?;
    }
    if let Some(en) = req.forbidden_area_enabled {
        ctrl.set_track_forbidden_area_enabled(en)?;
    }
    if let Some(sw) = req.force_smart_whiteboard {
        ctrl.force_smart_whiteboard(sw)?;
    }
    Ok(())
}

pub fn apply_audio<T: UvcControlTransport>(
    ctrl: &Insta360CameraController<T>,
    req: &AudioRequest,
) -> Result<(), TransportError> {
    if let Some(mode) = req.audio_mode {
        ctrl.set_audio_capture_mode(mode)?;
    }
    if let Some(denoise) = req.audio_denoise {
        ctrl.set_audio_noise_reduction(denoise)?;
    }
    Ok(())
}

pub fn apply_system<T: UvcControlTransport>(
    ctrl: &Insta360CameraController<T>,
    req: &SystemRequest,
) -> Result<(), TransportError> {
    if let Some(pm) = req.privacy_mode {
        ctrl.set_privacy_mode(pm)?;
    }
    if let Some(hc) = req.horizontal_correction {
        ctrl.set_horizontal_correction(hc)?;
    }
    if let Some(plf) = req.power_line_frequency {
        ctrl.set_power_line_frequency(plf)?;
    }
    if let Some((func, en)) = req.extend_function {
        ctrl.set_extend_function(func, en)?;
    }
    if let Some((bit, en, mask)) = req.iq_switch {
        ctrl.set_iq_switch(bit, en, mask)?;
    }
    if req.factory_reset == Some(true) {
        ctrl.load_factory_default()?;
        ctrl.restore_factory_settings(false)?;
    }
    Ok(())
}

// ============================================================================
// Axum HTTP & WebSocket Handlers
// ============================================================================

async fn index_handler() -> Html<&'static str> {
    Html(INDEX_HTML)
}

#[derive(Debug)]
pub enum CommandError {
    InvalidRequest(&'static str),
    Transport(TransportError),
}

impl From<TransportError> for CommandError {
    fn from(error: TransportError) -> Self {
        Self::Transport(error)
    }
}

impl CommandError {
    fn status(&self) -> StatusCode {
        match self {
            Self::InvalidRequest(_) | Self::Transport(TransportError::InvalidArgument(_)) => {
                StatusCode::BAD_REQUEST
            }
            Self::Transport(TransportError::DeviceNotFound) => StatusCode::SERVICE_UNAVAILABLE,
            Self::Transport(TransportError::MissingUnit(_)) => StatusCode::UNPROCESSABLE_ENTITY,
            Self::Transport(_) => StatusCode::BAD_GATEWAY,
        }
    }
}

impl std::fmt::Display for CommandError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidRequest(message) => formatter.write_str(message),
            Self::Transport(error) => std::fmt::Display::fmt(error, formatter),
        }
    }
}

impl std::error::Error for CommandError {}

#[derive(Serialize)]
#[serde(untagged)]
enum CommandReply {
    Snapshot(CameraStateSnapshot),
    Failed {
        status: u16,
        error: String,
        state: CameraStateSnapshot,
    },
}

fn run_command(state: &AppState, cmd: WsClientMessage) -> (StatusCode, Json<CommandReply>) {
    let ctrl = state.lock().unwrap_or_else(|p| p.into_inner());
    let result = match cmd {
        WsClientMessage::GetState => Ok(()),
        WsClientMessage::Ptz(req) => apply_ptz(&ctrl, &req).map_err(CommandError::from),
        WsClientMessage::Mode(req) => apply_mode(&ctrl, &req).map_err(CommandError::from),
        WsClientMessage::Preset(req) => apply_preset(&ctrl, &req),
        WsClientMessage::Image(req) => apply_image(&ctrl, &req).map_err(CommandError::from),
        WsClientMessage::Tracking(req) => apply_tracking(&ctrl, &req).map_err(CommandError::from),
        WsClientMessage::Audio(req) => apply_audio(&ctrl, &req).map_err(CommandError::from),
        WsClientMessage::System(req) => apply_system(&ctrl, &req).map_err(CommandError::from),
    };
    let snapshot = capture_snapshot(&ctrl);
    match result {
        Ok(()) => (StatusCode::OK, Json(CommandReply::Snapshot(snapshot))),
        Err(error) => {
            let status = error.status();
            (
                status,
                Json(CommandReply::Failed {
                    status: status.as_u16(),
                    error: error.to_string(),
                    state: snapshot,
                }),
            )
        }
    }
}

async fn get_cameras_handler(State(state): State<AppState>) -> Json<CamerasResponse> {
    let (active, simulated) = {
        let ctrl = state.lock().unwrap_or_else(|p| p.into_inner());
        (
            ctrl.camera_info().clone(),
            matches!(ctrl.transport(), ServerTransport::Mock(_)),
        )
    };
    let mut connected = if simulated {
        Vec::new()
    } else {
        list_connected_cameras().unwrap_or_default()
    };
    if connected.is_empty() {
        connected.push(active.clone());
    }
    Json(CamerasResponse { active, connected })
}

async fn get_state_handler(State(state): State<AppState>) -> Json<CameraStateSnapshot> {
    let ctrl = state.lock().unwrap_or_else(|p| p.into_inner());
    Json(capture_snapshot(&ctrl))
}

// A relative move continues on the camera until a stop arrives. Serialize
// changes of ownership with movement so an old socket cannot stop a new one.
#[derive(Default)]
struct MotionOwner(Mutex<Option<Arc<()>>>);

impl MotionOwner {
    fn command(
        &self,
        state: &AppState,
        req: PtzRequest,
        client: Option<&Arc<()>>,
    ) -> (StatusCode, Json<CommandReply>) {
        let moving = req
            .relative_motion()
            .map(|(ps, pd, ts, td)| (ps != 0 && pd != 0) || (ts != 0 && td != 0));
        if moving.is_none() && !req.stop {
            return run_command(state, WsClientMessage::Ptz(req));
        }
        let mut owner = self.0.lock().unwrap_or_else(|p| p.into_inner());
        let reply = run_command(state, WsClientMessage::Ptz(req));
        if reply.0.is_success() {
            *owner = if moving == Some(true) {
                client.cloned()
            } else {
                None
            };
        } else if reply.0 != StatusCode::BAD_REQUEST && moving == Some(true) {
            // A timed-out write or a later failure may leave the motor running.
            Self::stop(state);
        }
        reply
    }

    fn disconnect(&self, state: &AppState, client: &Arc<()>) {
        let mut owner = self.0.lock().unwrap_or_else(|p| p.into_inner());
        if owner
            .as_ref()
            .is_some_and(|active| Arc::ptr_eq(active, client))
        {
            *owner = None;
            Self::stop(state);
        }
    }

    fn stop(state: &AppState) {
        let ctrl = state.lock().unwrap_or_else(|p| p.into_inner());
        if let Err(error) = ctrl.stop_pantilt_relative() {
            tracing::warn!("Failed to stop remote gimbal movement: {error}");
        }
    }
}

async fn ptz_handler(
    State(state): State<AppState>,
    Extension(motion): Extension<Arc<MotionOwner>>,
    Json(req): Json<PtzRequest>,
) -> (StatusCode, Json<CommandReply>) {
    motion.command(&state, req, None)
}

async fn mode_handler(
    State(state): State<AppState>,
    Json(req): Json<ModeRequest>,
) -> (StatusCode, Json<CommandReply>) {
    run_command(&state, WsClientMessage::Mode(req))
}

async fn preset_handler(
    State(state): State<AppState>,
    Json(req): Json<PresetRequest>,
) -> (StatusCode, Json<CommandReply>) {
    run_command(&state, WsClientMessage::Preset(req))
}

async fn image_handler(
    State(state): State<AppState>,
    Json(req): Json<ImageRequest>,
) -> (StatusCode, Json<CommandReply>) {
    run_command(&state, WsClientMessage::Image(req))
}

async fn tracking_handler(
    State(state): State<AppState>,
    Json(req): Json<TrackingRequest>,
) -> (StatusCode, Json<CommandReply>) {
    run_command(&state, WsClientMessage::Tracking(req))
}

async fn audio_handler(
    State(state): State<AppState>,
    Json(req): Json<AudioRequest>,
) -> (StatusCode, Json<CommandReply>) {
    run_command(&state, WsClientMessage::Audio(req))
}

async fn system_handler(
    State(state): State<AppState>,
    Json(req): Json<SystemRequest>,
) -> (StatusCode, Json<CommandReply>) {
    run_command(&state, WsClientMessage::System(req))
}

async fn ws_handler(
    ws: WebSocketUpgrade,
    State(state): State<AppState>,
    Extension(motion): Extension<Arc<MotionOwner>>,
) -> Response {
    ws.on_upgrade(move |socket| handle_ws_socket(socket, state, motion))
}

async fn handle_ws_socket(mut socket: WebSocket, state: AppState, motion: Arc<MotionOwner>) {
    // 1. Send initial state snapshot upon connection
    let initial_snapshot = {
        let ctrl = state.lock().unwrap_or_else(|p| p.into_inner());
        capture_snapshot(&ctrl)
    };
    if let Ok(json_str) = serde_json::to_string(&initial_snapshot) {
        if socket.send(Message::Text(json_str.into())).await.is_err() {
            return;
        }
    }

    // 2. Process incoming client commands and reply with updated state snapshot
    let client = Arc::new(());
    while let Some(msg_res) = socket.recv().await {
        let msg = match msg_res {
            Ok(m) => m,
            Err(_) => break,
        };

        let text = match msg {
            Message::Text(t) => t,
            Message::Binary(b) => match String::from_utf8(b.to_vec()) {
                Ok(s) => s.into(),
                Err(_) => continue,
            },
            Message::Close(_) => break,
            _ => continue,
        };

        let cmd: WsClientMessage = match serde_json::from_str(&text) {
            Ok(c) => c,
            Err(e) => {
                tracing::warn!("Failed to deserialize WsClientMessage: {}", e);
                continue;
            }
        };

        let (_, Json(reply)) = match cmd {
            WsClientMessage::Ptz(req) => motion.command(&state, req, Some(&client)),
            other => run_command(&state, other),
        };
        if let Ok(json_str) = serde_json::to_string(&reply) {
            if socket.send(Message::Text(json_str.into())).await.is_err() {
                break;
            }
        }
    }
    motion.disconnect(&state, &client);
}

/// Builds the complete Axum router configured with state, CORS, REST, WebSocket, and Web UI.
pub fn build_router(state: AppState) -> axum::Router {
    let cors = CorsLayer::permissive();

    Router::new()
        .route("/", get(index_handler))
        .route("/api/cameras", get(get_cameras_handler))
        .route("/api/state", get(get_state_handler))
        .route("/api/ptz", post(ptz_handler))
        .route("/api/mode", post(mode_handler))
        .route("/api/preset", post(preset_handler))
        .route("/api/image", post(image_handler))
        .route("/api/tracking", post(tracking_handler))
        .route("/api/audio", post(audio_handler))
        .route("/api/system", post(system_handler))
        .route("/ws", get(ws_handler))
        .layer(Extension(Arc::new(MotionOwner::default())))
        .layer(cors)
        .with_state(state)
}

// ============================================================================
// Embedded Dark-Mode Web Remote UI
// ============================================================================

const INDEX_HTML: &str = include_str!("remote.html");
