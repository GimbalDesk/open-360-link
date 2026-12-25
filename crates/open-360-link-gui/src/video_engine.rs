pub use crate::capture_status::CaptureStatus;
use crate::formats::FormatCatalog;
use crate::state::{CameraAppState, FilterMode, MicrophoneSource};
use egui::{Color32, ColorImage, Context, TextureHandle, TextureOptions};
use open_360_link_protocol::DiscoveredCamera;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[cfg(any(test, target_os = "linux", target_os = "windows"))]
mod ffmpeg_capture;
#[cfg(target_os = "macos")]
mod macos;
mod advertised;
mod format_lookup;
mod microphone;
mod microphone_setup;
mod recording;
#[cfg(test)]
mod recovery_tests;
mod save;
#[cfg(target_os = "windows")]
mod windows_device;

pub use microphone::{MicrophoneDevice, MicrophoneStatus};
use microphone_setup::MicrophoneSetup;
pub use recording::SavedRecording;
use recording::{Recording, RecordingInput};
use save::PendingSave;

fn ffmpeg_command() -> Command {
    #[cfg(target_os = "macos")]
    if let Ok(exe) = std::env::current_exe() {
        let path = std::env::var_os("PATH").unwrap_or_default();
        let candidates = std::env::split_paths(&path)
            .map(|dir| dir.join("ffmpeg"))
            .chain(["/opt/homebrew/bin/ffmpeg", "/usr/local/bin/ffmpeg"].map(PathBuf::from));
        if let Some(ffmpeg) = bundled_ffmpeg(&exe, candidates) {
            return Command::new(ffmpeg);
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use windows::Win32::System::Threading::CREATE_NO_WINDOW;
        let mut command = Command::new("ffmpeg");
        command.creation_flags(CREATE_NO_WINDOW.0);
        command
    }
    #[cfg(not(windows))]
    Command::new("ffmpeg")
}

#[cfg(target_os = "macos")]
fn bundled_ffmpeg(executable: &Path, candidates: impl Iterator<Item = PathBuf>) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let executable = executable.canonicalize().ok()?;
    let macos = executable.parent()?;
    if !macos.ends_with("Contents/MacOS") {
        return None;
    }
    // The tap supplies its own FFmpeg path. Source-built bundles can move
    // between Macs, and Finder may omit Homebrew from the user's PATH.
    let resource = macos.parent()?.join("Resources/ffmpeg-path");
    std::fs::read_to_string(resource).ok()
        .map(|text| PathBuf::from(text.trim_end_matches(['\r', '\n'])))
        .into_iter()
        .chain(candidates)
        .find(|path| path.is_absolute() && path.metadata().is_ok_and(|m| {
            m.is_file() && m.permissions().mode() & 0o111 != 0
        }))
}

#[derive(Clone, Copy, Debug)]
struct RgbFloat {
    r: f32,
    g: f32,
    b: f32,
}

impl RgbFloat {
    fn from_u8(r: u8, g: u8, b: u8) -> Self {
        Self {
            r: r as f32 / 255.0_f32,
            g: g as f32 / 255.0_f32,
            b: b as f32 / 255.0_f32,
        }
    }

    fn to_color32(self) -> Color32 {
        Color32::from_rgb(
            (self.r.clamp(0.0_f32, 1.0_f32) * 255.0_f32).round() as u8,
            (self.g.clamp(0.0_f32, 1.0_f32) * 255.0_f32).round() as u8,
            (self.b.clamp(0.0_f32, 1.0_f32) * 255.0_f32).round() as u8,
        )
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct PreviewEffects {
    filter: FilterMode,
    retouch: u8,
}

impl PreviewEffects {
    fn is_skin(self, r: u8, g: u8, b: u8) -> bool {
        // The original normalized thresholds are r > 0.32 and 0.04 <= r - g < 0.32.
        self.retouch > 0 && r >= 82 && g > b && (11..=81).contains(&r.saturating_sub(g))
    }

    fn transform(self, r: u8, g: u8, b: u8, skin: bool) -> Color32 {
        let mut p = RgbFloat::from_u8(r, g, b);
        if skin {
            let weight = self.retouch as f32 / 100.0;
            p.r += 0.05 * weight;
            p.g += 0.035 * weight;
            p.b += 0.035 * weight;
        }
        apply_filter(&mut p, self.filter);
        p.to_color32()
    }

    fn table(self, skin: bool) -> [Color32; 256] {
        std::array::from_fn(|i| self.transform(i as u8, i as u8, i as u8, skin))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Format {
    width: usize,
    height: usize,
    fps: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RecordingCodec {
    #[default]
    H264,
    Hevc,
}

impl RecordingCodec {
    fn name(self) -> &'static str {
        match self {
            Self::H264 => "H.264",
            Self::Hevc => "H.265",
        }
    }

    fn requirement(self) -> &'static str {
        match self {
            Self::H264 => "Install FFmpeg with libx264 support.",
            Self::Hevc => "Install FFmpeg with HEVC support or choose H.264 in App settings.",
        }
    }
}

pub enum RecordingAvailability {
    Checking,
    Available,
    Unavailable(RecordingError),
}

#[derive(Clone, Debug)]
pub enum RecordingError {
    MissingFfmpeg,
    Other(String),
}

impl RecordingError {
    pub fn message(&self) -> &str {
        match self {
            Self::MissingFfmpeg => "MP4 recording requires FFmpeg.",
            Self::Other(message) => message,
        }
    }
}

impl From<String> for RecordingError {
    fn from(message: String) -> Self {
        Self::Other(message)
    }
}

impl From<&str> for RecordingError {
    fn from(message: &str) -> Self {
        Self::Other(message.into())
    }
}

#[derive(Clone, Copy)]
enum RecordingEncoder {
    X264,
    X265,
    #[cfg(target_os = "macos")]
    VideoToolbox,
}

type EncoderResult = Result<RecordingEncoder, RecordingError>;

enum EncoderProbe {
    Checking(mpsc::Receiver<EncoderResult>),
    Finished(EncoderResult),
}

fn recording_command(mut cmd: Command, mode: Format, encoder: RecordingEncoder) -> Command {
    let size = format!("{}x{}", mode.width, mode.height);
    let fps = mode.fps.to_string();
    cmd.args([
        "-y",
        "-hide_banner",
        "-loglevel",
        "error",
        "-f",
        "rawvideo",
        "-pix_fmt",
        "rgb24",
        "-s",
        &size,
        "-r",
        &fps,
        "-i",
        "-",
    ]);
    match encoder {
        RecordingEncoder::X264 => cmd.args(["-c:v", "libx264", "-preset", "ultrafast"]),
        RecordingEncoder::X265 => cmd.args([
            "-c:v",
            "libx265",
            "-preset",
            "ultrafast",
            "-tune",
            "zerolatency",
        ]),
        #[cfg(target_os = "macos")]
        RecordingEncoder::VideoToolbox => {
            let bitrate = (mode.width * mode.height * mode.fps as usize / 12).max(250_000);
            cmd.args([
                "-c:v",
                "hevc_videotoolbox",
                "-allow_sw",
                "0",
                "-realtime",
                "1",
                "-b:v",
                &bitrate.to_string(),
            ])
        }
    };
    if !matches!(encoder, RecordingEncoder::X264) {
        cmd.args(["-tag:v", "hvc1"]);
    }
    cmd.args(["-pix_fmt", "yuv420p", "-abort_on", "empty_output"])
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    cmd
}

fn wait_for_process(child: &mut Child, timeout: Duration) -> std::io::Result<ExitStatus> {
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status);
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            return child.wait();
        }
        std::thread::sleep(Duration::from_millis(15));
    }
}

fn probe_encoder(codec: RecordingCodec, mode: Format, ffmpeg: fn() -> Command) -> EncoderResult {
    let candidates: &[RecordingEncoder] = match codec {
        RecordingCodec::H264 => &[RecordingEncoder::X264],
        RecordingCodec::Hevc => &[
            #[cfg(target_os = "macos")]
            RecordingEncoder::VideoToolbox,
            RecordingEncoder::X265,
        ],
    };
    for &encoder in candidates {
        // A sparse RGB frame tests the recorder's input format without a camera or a pipe writer.
        let frame = tempfile::tempfile()
            .and_then(|frame| {
                frame.set_len((mode.width * mode.height * 3) as u64)?;
                Ok(frame)
            })
            .map_err(|e| format!("Could not prepare the recording test frame: {e}"))?;
        let mut child = recording_command(ffmpeg(), mode, encoder)
            .args(["-f", "mp4", "-movflags", "+empty_moov+frag_keyframe", "-"])
            .stdin(Stdio::from(frame))
            .spawn()
            .map_err(|e| match e.kind() {
                std::io::ErrorKind::NotFound => RecordingError::MissingFfmpeg,
                _ => RecordingError::Other(format!(
                    "Could not run FFmpeg to check {}: {e}", codec.name()
                )),
            })?;
        if wait_for_process(&mut child, Duration::from_secs(5)).is_ok_and(|status| status.success())
        {
            return Ok(encoder);
        }
    }
    Err(RecordingError::Other(format!(
        "FFmpeg could not encode {} at {}×{} ({} fps). {}",
        codec.name(), mode.width, mode.height, mode.fps, codec.requirement(),
    )))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct CaptureDevice {
    input: String,
    vid: u16,
    pid: u16,
    address: Option<(u8, u8)>,
}

impl CaptureDevice {
    fn matches(&self, camera: &DiscoveredCamera) -> bool {
        self.vid == camera.vendor_id
            && self.pid == camera.product_id
            && self.address.map_or(true, |addr| {
                addr == (camera.bus_number, camera.device_address)
            })
    }

    pub(super) fn for_camera<'a>(
        devices: &'a [Self],
        selected: &DiscoveredCamera,
        connected: &[DiscoveredCamera],
    ) -> Option<&'a Self> {
        if !connected.iter().any(|cam| cam.unique_id == selected.unique_id) {
            return None;
        }
        let mut matches = devices.iter().filter(|dev| dev.matches(selected));
        let mut exact = matches.clone().filter(|dev| dev.address.is_some());
        let device = match exact.next() {
            Some(device) if exact.next().is_none() => device,
            Some(_) => return None,
            None => {
                let device = matches.next()?;
                if matches.next().is_some() {
                    return None;
                }
                device
            }
        };
        (connected.iter().filter(|cam| device.matches(cam)).count() == 1).then_some(device)
    }
}

enum Pixels {
    #[cfg(any(test, not(target_os = "macos")))]
    Rgb(Vec<u8>),
    #[cfg(target_os = "macos")]
    Bgra(Vec<u8>),
}

impl Pixels {
    fn map_rgb(&self, mode: Format, convert: impl Fn(u8, u8, u8) -> Color32) -> ColorImage {
        let pixels = match self {
            #[cfg(any(test, not(target_os = "macos")))]
            Self::Rgb(bytes) => bytes
                .chunks_exact(3)
                .map(|p| convert(p[0], p[1], p[2]))
                .collect(),
            #[cfg(target_os = "macos")]
            Self::Bgra(bytes) => bytes
                .chunks_exact(4)
                .map(|p| convert(p[2], p[1], p[0]))
                .collect(),
        };
        ColorImage::new([mode.width, mode.height], pixels)
    }

    fn color_image(&self, mode: Format, effects: PreviewEffects) -> ColorImage {
        if effects == PreviewEffects::default() {
            return self.map_rgb(mode, Color32::from_rgb);
        }
        // Vintage 1 mixes all three channels. The other filters act on each channel independently.
        if effects.filter == FilterMode::Style2 {
            return self.map_rgb(mode, |r, g, b| {
                effects.transform(r, g, b, effects.is_skin(r, g, b))
            });
        }
        let normal = effects.table(false);
        let retouched = effects.table(true);
        self.map_rgb(mode, |r, g, b| {
            let table = if effects.is_skin(r, g, b) {
                &retouched
            } else {
                &normal
            };
            Color32::from_rgb(table[r as usize].r(), table[g as usize].g(), table[b as usize].b())
        })
    }

    fn rgb<'a>(&'a self, _scratch: &'a mut Vec<u8>) -> &'a [u8] {
        match self {
            #[cfg(any(test, not(target_os = "macos")))]
            Self::Rgb(rgb) => rgb,
            #[cfg(target_os = "macos")]
            Self::Bgra(bgra) => {
                _scratch.resize(bgra.len() / 4 * 3, 0);
                for (src, dst) in bgra.chunks_exact(4).zip(_scratch.chunks_exact_mut(3)) {
                    dst.copy_from_slice(&[src[2], src[1], src[0]]);
                }
                _scratch
            }
        }
    }
}

struct Frame {
    mode: Format,
    pixels: Pixels,
    captured_at: Instant,
}

const FIRST_FRAME_TIMEOUT: Duration = Duration::from_secs(6);

enum CaptureFailure {
    Interrupted(String),
    Fatal(String),
}

struct Stream {
    stop: AtomicBool,
    state: Mutex<StreamState>,
}

#[cfg(target_os = "macos")]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum FormatLock {
    Off,
    Pending,
    Held,
    Unavailable,
}

pub(crate) struct PreviewDiagnostics {
    pub status: CaptureStatus,
    pub incoming_fps: Option<f64>,
    pub retries: u32,
    pub skipped: u64,
    #[cfg(target_os = "macos")]
    pub lock: FormatLock,
}

#[derive(Default)]
struct PreviewStats {
    sample_start: Option<Instant>,
    intervals: u32,
    incoming_fps: Option<f64>,
    retries: u32,
    frames_since_draw: Option<u64>,
    skipped: u64,
}

impl PreviewStats {
    fn received(&mut self, now: Instant, changed: bool) {
        if let Some(frames) = &mut self.frames_since_draw {
            *frames += 1;
        }
        // Measure intervals at capture, independent of UI speed. A new format
        // or a reopened stream needs its own sample without the gap in between.
        if changed {
            self.sample_start = Some(now);
            self.intervals = 0;
            self.incoming_fps = None;
            return;
        }
        self.intervals += 1;
        let elapsed = now.saturating_duration_since(*self.sample_start.get_or_insert(now));
        if elapsed >= Duration::from_secs(1) {
            self.incoming_fps = Some(f64::from(self.intervals) / elapsed.as_secs_f64());
            self.sample_start = Some(now);
            self.intervals = 0;
        }
    }
}

struct StreamState {
    status: CaptureStatus,
    stats: PreviewStats,
    repaint: Option<Context>,
    repaint_on_frame: bool,
    #[cfg(target_os = "macos")]
    format_lock: FormatLock,
    frame: Option<Arc<Frame>>,
    live_since: Instant,
    recording: Option<(Format, RecordingInput)>,
}

impl Stream {
    fn new(status: CaptureStatus) -> Self {
        Self {
            stop: false.into(),
            state: Mutex::new(StreamState {
                status,
                stats: PreviewStats::default(),
                repaint: None,
                repaint_on_frame: false,
                #[cfg(target_os = "macos")]
                format_lock: FormatLock::Off,
                frame: None,
                live_since: Instant::now(),
                recording: None,
            }),
        }
    }
    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }

    // Take the subscription once per UI pass. A burst only replaces the latest
    // frame, and the capture mutex is never held while calling into egui.
    fn wake_ui(mut state: std::sync::MutexGuard<'_, StreamState>) {
        let repaint = state.repaint.take();
        drop(state);
        if let Some(ctx) = repaint {
            // egui schedules two passes for a zero delay. A video frame needs one.
            ctx.request_repaint_after_for(Duration::from_nanos(1), egui::ViewportId::ROOT);
        }
    }

    #[cfg(target_os = "macos")]
    fn report_format_lock(&self, held: bool) {
        let mut state = self.state.lock().unwrap();
        let next = if held {
            FormatLock::Held
        } else {
            FormatLock::Unavailable
        };
        if state.format_lock != FormatLock::Off && state.format_lock != next {
            state.format_lock = next;
            Self::wake_ui(state);
        }
    }
    fn publish(&self, mode: Format, pixels: Pixels) {
        self.publish_at(mode, pixels, Instant::now());
    }
    fn publish_at(&self, mode: Format, pixels: Pixels, captured_at: Instant) {
        if self.stopped() {
            return;
        }
        let frame = Arc::new(Frame {
            mode,
            pixels,
            captured_at,
        });
        let mut state = self.state.lock().unwrap();
        if state.frame.is_none() {
            state.live_since = captured_at;
        }
        if let Some((recorded_mode, input)) = &state.recording {
            if *recorded_mode == mode {
                input.publish(&frame);
            } else {
                // Finalize the current clip before any new-format pixels reach FFmpeg.
                state.recording.take();
            }
        }
        let live = CaptureStatus::Live {
            width: mode.width,
            height: mode.height,
            fps: mode.fps,
        };
        let changed = state.status != live;
        state.stats.received(captured_at, changed);
        state.status = live;
        state.frame = Some(frame);
        if changed || state.repaint_on_frame {
            Self::wake_ui(state);
        }
    }
}

pub struct VideoPreviewEngine {
    devices: Vec<CaptureDevice>,
    capture_discovery_error: Option<String>,
    formats: format_lookup::FormatLookup,
    active_device: Option<String>,
    requested: Format,
    stream: Arc<Stream>,
    worker: Option<std::thread::JoinHandle<()>>,
    recording: Option<Recording>,
    saving_recording: Option<PendingSave<SavedRecording>>,
    saving_screenshot: Option<PendingSave<PathBuf>>,
    microphone_setup: MicrophoneSetup,
    encoder_probes: [Option<(Format, EncoderProbe)>; 2],
    recording_ffmpeg: fn() -> Command,
    texture_handle: Option<TextureHandle>,
    rendered: Option<(Arc<Frame>, Arc<ColorImage>)>,
    last_effects: PreviewEffects,
}

impl Drop for VideoPreviewEngine {
    fn drop(&mut self) {
        self.stop_physical_capture();
        if let Some(save) = self.saving_recording.take() {
            save.finish_on_exit();
        }
        if let Some(save) = self.saving_screenshot.take() {
            save.finish_on_exit();
        }
    }
}
impl VideoPreviewEngine {
    pub(crate) fn idle() -> Self {
        Self {
            devices: Vec::new(),
            capture_discovery_error: None,
            formats: Default::default(),
            active_device: None,
            requested: Format {
                width: 1920,
                height: 1080,
                fps: 30,
            },
            stream: Arc::new(Stream::new(CaptureStatus::Idle)),
            worker: None,
            recording: None,
            saving_recording: None,
            saving_screenshot: None,
            microphone_setup: MicrophoneSetup::default(),
            encoder_probes: [None, None],
            recording_ffmpeg: ffmpeg_command,
            texture_handle: None,
            rendered: None,
            last_effects: PreviewEffects::default(),
        }
    }

    #[cfg(test)]
    pub(super) fn live_fixture(camera: &DiscoveredCamera) -> (Self, Vec<CaptureDevice>) {
        let device = CaptureDevice {
            input: "\0in-memory Link".into(),
            vid: camera.vendor_id,
            pid: camera.product_id,
            address: Some((camera.bus_number, camera.device_address)),
        };
        let mut engine = Self::idle();
        engine.active_device = Some(device.input.clone());
        engine.devices = vec![device.clone()];
        engine.publish_fixture_frame(16, 8, 30);
        (engine, vec![device])
    }

    #[cfg(test)]
    pub(super) fn publish_fixture_frame(&self, width: usize, height: usize, fps: u32) {
        self.publish_fixture_frame_at(width, height, fps, Instant::now());
    }

    #[cfg(test)]
    pub(super) fn publish_fixture_frame_at(&self, width: usize, height: usize, fps: u32, at: Instant) {
        self.stream.publish_at(
            Format { width, height, fps },
            Pixels::Rgb(vec![100; width * height * 3]),
            at,
        );
    }

    #[cfg(test)]
    pub(super) fn recording_fixture_frame(&self, [r, g, b]: [u8; 3], elapsed: Duration) {
        let at = self
            .recording
            .as_ref()
            .map_or_else(Instant::now, |recording| recording.started_at() + elapsed);
        self.stream.publish_at(
            Format {
                width: 128,
                height: 128,
                fps: 30,
            },
            #[cfg(target_os = "macos")]
            Pixels::Bgra([b, g, r, 255].repeat(128 * 128)),
            #[cfg(not(target_os = "macos"))]
            Pixels::Rgb([r, g, b].repeat(128 * 128)),
            at,
        );
    }

    #[cfg(test)]
    pub(super) fn set_recording_ffmpeg(&mut self, ffmpeg: fn() -> Command) {
        self.recording_ffmpeg = ffmpeg;
        self.encoder_probes = [None, None];
    }

    #[cfg(test)]
    pub(super) fn set_requested_fps_fixture(&mut self, fps: u32) {
        self.requested.fps = fps;
    }

    #[cfg(test)]
    pub(super) fn set_h264_probe_fixture(&mut self) {
        let stream = self.stream.state.lock().unwrap();
        let mode = stream.frame.as_ref().unwrap().mode;
        self.encoder_probes[RecordingCodec::H264 as usize] =
            Some((mode, EncoderProbe::Finished(Ok(RecordingEncoder::X264))));
    }

    #[cfg(test)]
    pub(super) fn set_microphone_permission_failure_fixture(&mut self) {
        self.microphone_setup
            .set_permission_failure_fixture(self.active_device.clone().unwrap());
    }

    #[cfg(test)]
    pub(super) fn recording_fixture_microphone(&mut self, failure: Option<&str>) {
        use microphone::{MicrophoneCapture, MicrophoneTrack, SAMPLE_RATE};
        use std::io::Write;

        let fixture = if let Some(reason) = failure {
            MicrophoneCapture::synthetic_unavailable(reason)
        } else {
            let mut file = tempfile::NamedTempFile::new().unwrap();
            let tone: Vec<_> = (0..SAMPLE_RATE * 3)
                .flat_map(|sample| {
                    let value = if sample / 48 % 2 == 0 {
                        12_000_i16
                    } else {
                        -12_000_i16
                    };
                    value.to_le_bytes()
                })
                .collect();
            file.write_all(&tone).unwrap();
            MicrophoneCapture::synthetic(MicrophoneTrack {
                file,
                started_at: Instant::now() - Duration::from_millis(50),
            })
        };
        self.microphone_setup.set_capture_fixture(fixture);
    }

    pub fn set_capture_format(&mut self, width: usize, height: usize, fps: u32) {
        let new = Format {
            width: width.clamp(1, 8192),
            height: height.clamp(1, 8192),
            fps: fps.clamp(1, 120),
        };
        if self.requested != new {
            self.requested = new;
            self.retry_capture();
        }
    }

    pub(super) fn watch_preview(&self, ctx: &Context, app: &CameraAppState) {
        let visible = app.ui_mode == crate::state::UiMode::MainWindow
            && ctx.input(|i| i.viewport().visible() != Some(false));
        let mut state = self.stream.state.lock().unwrap();
        if !visible || !app.preview_open {
            state.stats.frames_since_draw = None;
        }
        if !app.preview_open
            || !matches!(
                state.status,
                CaptureStatus::Starting | CaptureStatus::Live { .. }
            )
        {
            return;
        }
        state.repaint = Some(ctx.clone());
        // render_frame opts in when the preview is actually drawn. The compact
        // toolbar only needs frame-rate updates for the recording level meter.
        state.repaint_on_frame = app.recording_busy();
        drop(state);

        // Keep hardware sync running even if the stream stalls or the preview
        // is hidden. Nudge, tracking and input deadlines can still wake us sooner.
        let fallback_ms = if app.recording_busy() && self.capture_fps() < 30 {
            33
        } else {
            250
        };
        ctx.request_repaint_after(Duration::from_millis(fallback_ms));
    }

    pub fn capture_fps(&self) -> u32 {
        match self.capture_status() {
            CaptureStatus::Live { fps, .. } => fps,
            _ => self.requested.fps,
        }
    }
    pub fn is_recording(&self) -> bool {
        self.recording.is_some()
    }
    pub fn capture_status(&self) -> CaptureStatus {
        self.stream.state.lock().unwrap().status.clone()
    }

    pub(super) fn preview_diagnostics(&self) -> PreviewDiagnostics {
        let state = self.stream.state.lock().unwrap();
        PreviewDiagnostics {
            status: state.status.clone(),
            incoming_fps: state.frame.as_ref().and_then(|frame| {
                if frame.captured_at.elapsed() >= Duration::from_secs(1) {
                    Some(0.0)
                } else {
                    state.stats.incoming_fps
                }
            }),
            retries: state.stats.retries,
            skipped: state.stats.skipped,
            #[cfg(target_os = "macos")]
            lock: state.format_lock,
        }
    }

    #[cfg(target_os = "macos")]
    pub fn format_lock(&self) -> FormatLock {
        self.stream.state.lock().unwrap().format_lock
    }

    #[cfg(all(test, target_os = "macos"))]
    pub(super) fn report_format_lock_fixture(&self, held: bool) {
        self.stream.report_format_lock(held);
    }

    #[cfg(target_os = "macos")]
    pub fn set_format_lock(&self, enable: bool) {
        let mut state = self.stream.state.lock().unwrap();
        if !enable {
            state.format_lock = FormatLock::Off;
        } else if state.format_lock == FormatLock::Off {
            state.format_lock = FormatLock::Pending;
        }
    }

    pub fn active_capture_device(&self) -> Option<&str> {
        self.active_device.as_deref()
    }
    pub fn has_live_physical_frame(&self) -> bool {
        matches!(self.capture_status(), CaptureStatus::Live { .. })
    }

    // The Link can already be pointing at zero while the last landscape
    // buffer is still displayed. Do not assign those readings to that frame.
    pub(super) fn fresh_orientation(&self, now: Instant) -> Option<bool> {
        let state = self.stream.state.lock().unwrap();
        let frame = state.frame.as_ref()?;
        (now.saturating_duration_since(frame.captured_at) <= Duration::from_millis(150))
            .then_some(frame.mode.height > frame.mode.width)
    }

    pub(super) fn discover_capture_devices() -> Result<Vec<CaptureDevice>, String> {
        #[cfg(target_os = "macos")]
        let mut devices = macos::devices();
        #[cfg(target_os = "linux")]
        let mut devices = ffmpeg_capture::devices();
        #[cfg(target_os = "windows")]
        let mut devices = ffmpeg_capture::devices()?;
        devices.retain(|d| open_360_link_protocol::is_insta360_link_device(d.vid, d.pid));
        Ok(devices)
    }

    pub(super) fn set_capture_devices(&mut self, devices: Result<Vec<CaptureDevice>, String>) {
        self.invalidate_format_catalog();
        self.capture_discovery_error = devices.as_ref().err().cloned();
        self.devices = devices.unwrap_or_default();
    }

    pub(super) fn capture_discovery_error(&self) -> Option<&str> {
        self.capture_discovery_error.as_deref()
    }

    pub(super) fn prepare_format_catalog(
        &mut self,
        camera: &DiscoveredCamera,
        connected: &[DiscoveredCamera],
        compatibility: (bool, bool),
        opening: bool,
        ctx: &Context,
    ) {
        let device = CaptureDevice::for_camera(&self.devices, camera, connected);
        self.formats.prepare(device, compatibility, opening, ctx);
    }

    pub(super) fn invalidate_format_catalog(&mut self) {
        self.formats.invalidate();
    }

    pub(super) fn format_catalog(&self) -> Option<&FormatCatalog> {
        self.formats.catalog.as_ref()
    }

    #[cfg(test)]
    pub(super) fn with_format_catalog_fixture(&mut self, catalog: FormatCatalog) {
        self.formats.catalog = Some(catalog);
    }

    pub(super) fn format_catalog_pending(&self) -> bool {
        self.formats.pending()
    }

    pub(super) fn format_catalog_generation(&self) -> u64 {
        self.formats.generation
    }

    pub fn capture_device_for(
        &self,
        selected: &DiscoveredCamera,
        connected: &[DiscoveredCamera],
    ) -> Option<&str> {
        CaptureDevice::for_camera(&self.devices, selected, connected).map(|d| d.input.as_str())
    }

    pub fn start_physical_capture(&mut self, source: &str) {
        #[cfg(target_os = "macos")]
        self.start_capture_with(source, macos::run);
        #[cfg(any(target_os = "linux", target_os = "windows"))]
        self.start_capture_with(source, ffmpeg_capture::capture());
    }

    fn start_capture_with(
        &mut self,
        source: &str,
        mut capture: impl FnMut(&CaptureDevice, Format, &Stream) -> Result<(), CaptureFailure>
            + Send
            + 'static,
    ) {
        #[cfg(target_os = "macos")]
        let lock_requested = self.format_lock() != FormatLock::Off;
        self.stop_physical_capture();
        let Some(device) = self.devices.iter().find(|dev| dev.input == source).cloned() else {
            return;
        };
        self.active_device = Some(device.input.clone());
        self.stream = Arc::new(Stream::new(CaptureStatus::Starting));
        #[cfg(target_os = "macos")]
        self.set_format_lock(lock_requested);
        let stream = Arc::clone(&self.stream);
        let mode = self.requested;
        // AVFoundation and DirectShow cannot reliably open the new format until
        // the previous session has fully released the same physical input.
        let previous = self.worker.take();
        self.worker = Some(std::thread::spawn(move || {
            if let Some(old) = previous {
                let _ = old.join();
            }
            // A meeting client may still be opening the camera on our very
            // first attempt. Share one bounded retry budget with live stalls.
            const DELAYS_MS: [u64; 3] = [200, 500, 1000];
            let mut retries = DELAYS_MS.into_iter();
            let mut first = true;
            while !stream.stopped() {
                if !first {
                    stream.state.lock().unwrap().stats.retries += 1;
                }
                first = false;
                let opened_at = Instant::now();
                let result = capture(&device, mode, &stream);
                if stream.stopped() {
                    return;
                }
                let mut state = stream.state.lock().unwrap();
                let timed_out = state.frame.is_none() && opened_at.elapsed() >= FIRST_FRAME_TIMEOUT;
                if let Some(last) = state.frame.take() {
                    // A single stray frame should never create an endless loop.
                    let live_for = last.captured_at.saturating_duration_since(state.live_since);
                    if live_for >= Duration::from_secs(5) {
                        retries = DELAYS_MS.into_iter();
                    }
                }
                let (message, delay_ms) = match result {
                    Err(CaptureFailure::Interrupted(error)) => {
                        // Don't multiply a full first-frame watchdog timeout.
                        (error, if timed_out { None } else { retries.next() })
                    }
                    Err(CaptureFailure::Fatal(error)) => (error, None),
                    Ok(()) => ("Video capture ended.".into(), None),
                };
                let Some(delay_ms) = delay_ms else {
                    state.recording.take();
                    state.status = CaptureStatus::Failed(message);
                    Stream::wake_ui(state);
                    return;
                };
                // Keep the same input and recorder. The writer fills a short
                // gap if the format survives, and publish ends the clip otherwise.
                state.stats.frames_since_draw = None;
                state.status = CaptureStatus::Starting;
                Stream::wake_ui(state);
                tracing::info!(delay_ms, "Preview interrupted, reopening the selected Link");
                std::thread::park_timeout(Duration::from_millis(delay_ms));
            }
        }));
    }

    pub fn retry_capture(&mut self) {
        if let Some(dev) = self.active_device.clone() {
            self.start_physical_capture(&dev);
        }
    }

    pub fn stop_physical_capture(&mut self) {
        self.cancel_recording_microphone();
        self.microphone_setup.clear_preview();
        self.stream.stop.store(true, Ordering::Release);
        if let Some(worker) = &self.worker {
            worker.thread().unpark();
        }
        if self.recording.is_some() {
            let _ = self.queue_recording_save(None);
        }
        self.stream = Arc::new(Stream::new(CaptureStatus::Idle));
        self.active_device = None;
        self.rendered = None;
        self.texture_handle = None;
    }

    pub fn latest_frame_from(&self, source: &str) -> bool {
        self.active_capture_device() == Some(source)
            && self.rendered.is_some()
            && self.has_live_physical_frame()
    }

    fn preview_effects(&self, state: &CameraAppState) -> PreviewEffects {
        let filter = if state.filter_mode != FilterMode::None && self.devices.iter().any(|device| {
            self.active_capture_device() == Some(device.input.as_str())
                && device.pid == open_360_link_protocol::pids::LINK_1
        }) {
            state.filter_mode
        } else {
            FilterMode::None
        };
        PreviewEffects {
            filter,
            retouch: if state.makeup_enabled { state.makeup_intensity } else { 0 },
        }
    }

    fn rendered_image(&self, frame: &Arc<Frame>, effects: PreviewEffects) -> Option<&Arc<ColorImage>> {
        self.rendered
            .as_ref()
            .filter(|(prev, _)| Arc::ptr_eq(prev, frame) && effects == self.last_effects)
            .map(|(_, image)| image)
    }

    pub fn render_frame(&mut self, ctx: &Context, state: &CameraAppState) -> Option<TextureHandle> {
        let frame = {
            let mut stream = self.stream.state.lock().unwrap();
            stream.repaint_on_frame = true;
            let frame = stream.frame.clone()?;
            // Only count frames replaced between visible preview draws.
            if let Some(received) = stream.stats.frames_since_draw.replace(0) {
                stream.stats.skipped += received.saturating_sub(1);
            }
            frame
        };
        let effects = self.preview_effects(state);
        if self.rendered_image(&frame, effects).is_some() {
            return self.texture_handle.clone();
        }
        let image = Arc::new(frame.pixels.color_image(frame.mode, effects));
        if let Some(texture) = self.texture_handle.as_mut() {
            texture.set(Arc::clone(&image), TextureOptions::LINEAR);
        } else {
            self.texture_handle =
                Some(ctx.load_texture("link_preview", Arc::clone(&image), TextureOptions::LINEAR));
        }
        self.rendered = Some((frame, image));
        self.last_effects = effects;
        self.texture_handle.clone()
    }

    pub fn latest_thumbnail(&self) -> Option<ColorImage> {
        if !self.has_live_physical_frame() {
            return None;
        }
        let (_, src) = self.rendered.as_ref()?;
        let [w, h] = crate::presets::THUMBNAIL_SIZE;
        let [sw, sh] = src.resolution();
        let pixels = (0..h)
            .flat_map(|y| (0..w).map(move |x| src.pixels()[(y * sh / h) * sw + x * sw / w]))
            .collect();
        Some(ColorImage::new([w, h], pixels))
    }

    pub fn is_saving_screenshot(&self) -> bool {
        self.saving_screenshot.is_some()
    }

    pub fn poll_saved_screenshot(&mut self) -> Option<Result<PathBuf, String>> {
        PendingSave::poll(&mut self.saving_screenshot)
    }

    pub fn save_screenshot(
        &mut self,
        ctx: &Context,
        state: &CameraAppState,
    ) -> Result<(), String> {
        if self.is_saving_screenshot() {
            return Err("A screenshot is already being saved.".into());
        }
        let frame = self
            .stream
            .state
            .lock()
            .unwrap()
            .frame
            .clone()
            .ok_or("Wait for a live Link frame before taking a photo.")?;
        let effects = self.preview_effects(state);
        let rendered = self.rendered_image(&frame, effects).cloned();
        let save_dir = state.screenshot_dir.clone();
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        self.saving_screenshot = Some(PendingSave::start(Some(ctx.clone()), move || {
            std::fs::create_dir_all(&save_dir).map_err(|e| e.to_string())?;
            let path = save_dir.join(format!("insta360_screenshot_{ts}.png"));
            let mut buffer = Vec::new();
            let rgb = if effects == PreviewEffects::default() {
                frame.pixels.rgb(&mut buffer)
            } else {
                let image = rendered
                    .unwrap_or_else(|| Arc::new(frame.pixels.color_image(frame.mode, effects)));
                buffer = image
                    .pixels()
                    .iter()
                    .flat_map(|p| [p.r(), p.g(), p.b()])
                    .collect();
                &buffer
            };
            image::save_buffer(
                &path,
                rgb,
                frame.mode.width as u32,
                frame.mode.height as u32,
                image::ExtendedColorType::Rgb8,
            )
            .map_err(|e| e.to_string())?;
            Ok(path)
        }));
        Ok(())
    }

    /// Probe the selected codec at the actual capture size before starting the microphone.
    pub fn encoder_availability(
        &mut self,
        codec: RecordingCodec,
        ctx: &Context,
    ) -> RecordingAvailability {
        let mode = match self.capture_status() {
            CaptureStatus::Live { width, height, fps } => Format { width, height, fps },
            _ => Format {
                width: 128,
                height: 128,
                fps: 30,
            },
        };
        let slot = &mut self.encoder_probes[codec as usize];
        if let Some((_, probe)) = slot
            .as_mut()
            .filter(|(checked_mode, _)| *checked_mode == mode)
        {
            if let EncoderProbe::Checking(reply) = probe {
                *probe = EncoderProbe::Finished(match reply.try_recv() {
                    Ok(result) => result,
                    Err(mpsc::TryRecvError::Empty) => return RecordingAvailability::Checking,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        Err("The FFmpeg encoder check stopped unexpectedly.".into())
                    }
                });
            }
            return match probe {
                EncoderProbe::Checking(_) => RecordingAvailability::Checking,
                EncoderProbe::Finished(Ok(_)) => RecordingAvailability::Available,
                EncoderProbe::Finished(Err(reason)) => RecordingAvailability::Unavailable(reason.clone()),
            };
        }
        let (send, reply) = mpsc::channel();
        let ctx = ctx.clone();
        let ffmpeg = self.recording_ffmpeg;
        std::thread::spawn(move || {
            if send.send(probe_encoder(codec, mode, ffmpeg)).is_ok() {
                ctx.request_repaint();
            }
        });
        *slot = Some((mode, EncoderProbe::Checking(reply)));
        RecordingAvailability::Checking
    }

    pub fn retry_failed_encoder(&mut self, codec: RecordingCodec) {
        let slot = &mut self.encoder_probes[codec as usize];
        if matches!(slot, Some((_, EncoderProbe::Finished(Err(_))))) {
            *slot = None;
        }
    }

    /// Starts recording the live video feed at the selected capture resolution to an `.mp4` file.
    pub fn start_recording(
        &mut self,
        save_dir: &Path,
        codec: RecordingCodec,
    ) -> Result<PathBuf, RecordingError> {
        if self.recording.is_some() || self.saving_recording.is_some() {
            return Err("Finish the current recording before starting another one.".into());
        }
        let first = self
            .stream
            .state
            .lock()
            .unwrap()
            .frame
            .clone()
            .ok_or("Wait for a live Link frame before recording.")?;
        let mode = first.mode;
        let encoder = match &self.encoder_probes[codec as usize] {
            Some((checked_mode, EncoderProbe::Finished(result))) if *checked_mode == mode => {
                *result.as_ref().map_err(Clone::clone)?
            }
            _ => return Err("The recording format changed. Try starting the recording again.".into()),
        };
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let path = save_dir.join(format!("insta360_video_{ts}.mp4"));
        let (recording, input) = Recording::start(
            first,
            path.clone(),
            codec,
            encoder,
            self.microphone_setup.take_capture(),
            self.recording_ffmpeg,
        )?;
        let mut state = self.stream.state.lock().unwrap();
        if state.frame.as_ref().is_some_and(|frame| frame.mode == mode) {
            state.recording = Some((mode, input));
        }
        self.recording = Some(recording);
        Ok(path)
    }

    pub fn microphone_status(&self) -> MicrophoneStatus {
        self.recording.as_ref().map_or_else(
            || self.microphone_setup.status(),
            Recording::microphone_status,
        )
    }

    pub fn update_preview_microphone(
        &mut self,
        enabled: bool,
        source: &MicrophoneSource,
        ctx: &Context,
    ) {
        let camera = if enabled && self.has_live_physical_frame() {
            self.active_device.as_deref()
        } else {
            None
        };
        self.microphone_setup.update_preview(camera, source, ctx);
    }

    pub fn microphone_devices(&mut self, ctx: &Context) -> Option<Vec<MicrophoneDevice>> {
        self.microphone_setup.list_devices(ctx)
    }

    pub fn prepare_recording_microphone(&mut self, ctx: &Context) -> bool {
        self.microphone_setup.prepare_recording(ctx)
    }

    pub fn refresh_selected_microphone(&mut self) {
        self.microphone_setup.refresh_selected_input();
    }

    pub fn cancel_recording_microphone(&mut self) {
        drop(self.microphone_setup.take_capture());
    }

    pub fn is_saving_recording(&self) -> bool {
        self.saving_recording.is_some()
    }

    pub fn save_recording(&mut self, ctx: &Context) -> Result<(), String> {
        self.queue_recording_save(Some(ctx.clone()))
    }

    pub fn poll_saved_recording(&mut self) -> Option<Result<SavedRecording, String>> {
        let encoder_exited = self
            .recording
            .as_mut()
            .is_some_and(Recording::encoder_exited);
        if self.recording.is_some()
            && (encoder_exited || self.stream.state.lock().unwrap().recording.is_none())
        {
            let _ = self.queue_recording_save(None);
        }
        PendingSave::poll(&mut self.saving_recording)
    }

    fn queue_recording_save(&mut self, ctx: Option<Context>) -> Result<(), String> {
        let recording = self
            .recording
            .take()
            .ok_or("No active recording to stop.")?;
        self.stream.state.lock().unwrap().recording.take();
        recording.stop_microphone();
        self.saving_recording = Some(PendingSave::start(ctx, move || recording.finish()));
        Ok(())
    }
}

fn apply_filter(p: &mut RgbFloat, mode: FilterMode) {
    match mode {
        FilterMode::None => {}
        FilterMode::Style1 => {
            // Neon cyan / magenta
            p.r = (p.r * 1.15_f32 + 0.05_f32).clamp(0.0_f32, 1.0_f32);
            p.g = (p.g * 0.85_f32).clamp(0.0_f32, 1.0_f32);
            p.b = (p.b * 1.25_f32 + 0.08_f32).clamp(0.0_f32, 1.0_f32);
        }
        FilterMode::Style2 => {
            // Vintage1 Sepia
            let r_s = 0.393_f32 * p.r + 0.769_f32 * p.g + 0.189_f32 * p.b;
            let g_s = 0.349_f32 * p.r + 0.686_f32 * p.g + 0.168_f32 * p.b;
            let b_s = 0.272_f32 * p.r + 0.534_f32 * p.g + 0.131_f32 * p.b;
            p.r = (p.r * 0.25_f32 + r_s * 0.75_f32).clamp(0.0_f32, 1.0_f32);
            p.g = (p.g * 0.25_f32 + g_s * 0.75_f32).clamp(0.0_f32, 1.0_f32);
            p.b = (p.b * 0.25_f32 + b_s * 0.75_f32).clamp(0.0_f32, 1.0_f32);
        }
        FilterMode::Fresh => {
            // Crisp clean clarity
            p.r = (p.r * 0.96_f32).clamp(0.0_f32, 1.0_f32);
            p.g = (p.g * 1.04_f32 + 0.01_f32).clamp(0.0_f32, 1.0_f32);
            p.b = (p.b * 1.08_f32 + 0.03_f32).clamp(0.0_f32, 1.0_f32);
        }
        FilterMode::Amber => {
            // Vintage2 golden amber
            p.r = (p.r * 1.22_f32 + 0.06_f32).clamp(0.0_f32, 1.0_f32);
            p.g = (p.g * 1.05_f32 + 0.02_f32).clamp(0.0_f32, 1.0_f32);
            p.b = (p.b * 0.78_f32).clamp(0.0_f32, 1.0_f32);
        }
        FilterMode::Film1 => {
            // Daylight film stock
            p.r = (p.r * 1.08_f32 + 0.03_f32).clamp(0.0_f32, 1.0_f32);
            p.g = (p.g * 1.02_f32 + 0.02_f32).clamp(0.0_f32, 1.0_f32);
            p.b = (p.b * 0.94_f32 + 0.04_f32).clamp(0.0_f32, 1.0_f32);
        }
        FilterMode::Film2 => {
            // Portrait warm skin tone
            p.r = (p.r * 1.12_f32 + 0.04_f32).clamp(0.0_f32, 1.0_f32);
            p.g = (p.g * 1.03_f32 + 0.01_f32).clamp(0.0_f32, 1.0_f32);
            p.b = (p.b * 0.96_f32).clamp(0.0_f32, 1.0_f32);
        }
        FilterMode::Cool => {
            // Chilled blue cool tone
            p.r = (p.r * 0.88_f32).clamp(0.0_f32, 1.0_f32);
            p.g = (p.g * 0.98_f32).clamp(0.0_f32, 1.0_f32);
            p.b = (p.b * 1.20_f32 + 0.06_f32).clamp(0.0_f32, 1.0_f32);
        }
        FilterMode::Warm => {
            // Cozy sunset warm tone
            p.r = (p.r * 1.18_f32 + 0.05_f32).clamp(0.0_f32, 1.0_f32);
            p.g = (p.g * 1.06_f32 + 0.02_f32).clamp(0.0_f32, 1.0_f32);
            p.b = (p.b * 0.88_f32).clamp(0.0_f32, 1.0_f32);
        }
    }
}

#[cfg(test)]
mod preview_tests {
    use super::*;
    use open_360_link_protocol::CameraModel;

    #[test]
    fn camera_logs_distinguish_incoming_rate_from_nominal_and_preview_skips() {
        let ctx = Context::default();
        crate::theme::configure(&ctx);
        let mut app = crate::Insta360App::disconnected(CameraAppState {
            show_preferences: true,
            preference_tab: crate::state::PreferenceTab::GetLog,
            format_preset: crate::formats::CaptureFormat::new(16, 8, 60),
            #[cfg(target_os = "macos")]
            lock_video_format: true,
            ..Default::default()
        });
        let camera = app.controller.camera_info().clone();
        let (_, devices) = VideoPreviewEngine::live_fixture(&camera);
        app.selected_device = crate::DeviceSelection::Usb(camera);
        app.video_engine.set_capture_devices(Ok(devices.clone()));
        app.video_engine.set_capture_format(16, 8, 60);
        #[cfg(target_os = "macos")]
        app.video_engine.set_format_lock(true);

        let (ready, live) = mpsc::channel();
        let (finish, done) = mpsc::channel();
        let mut first = true;
        app.video_engine.start_capture_with(&devices[0].input, move |_, mode, stream| {
            if std::mem::take(&mut first) {
                return Err(CaptureFailure::Interrupted("busy".into()));
            }
            #[cfg(target_os = "macos")]
            stream.report_format_lock(true);
            let start = Instant::now() - Duration::from_secs(1);
            for i in 0..=25 {
                let at = start + Duration::from_millis(i * 40);
                stream.publish_at(mode, Pixels::Rgb(vec![0; 16 * 8 * 3]), at);
            }
            ready.send(()).unwrap();
            let _ = done.recv_timeout(Duration::from_secs(5));
            Ok(())
        });
        live.recv_timeout(Duration::from_secs(5)).unwrap();
        let paint = |app: &mut crate::Insta360App| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(760., 500.),
                )),
                ..Default::default()
            };
            let output = ctx.run_pass(input, |ctx| {
                assert!(app.video_engine.render_frame(ctx, &app.state).is_some());
                app.render_modals(ctx, &crate::theme::InsTheme::new(false));
            });
            let mut labels = Vec::new();
            for entry in &output.shapes {
                if let egui::Shape::Text(text) = &entry.shape {
                    labels.push(text.galley.text().to_owned());
                }
            }
            output.drop_without_applying_deltas();
            labels
        };
        paint(&mut app);
        for _ in 0..3 {
            app.video_engine.publish_fixture_frame(16, 8, 60);
        }
        let labels = paint(&mut app);
        for pair in [
            ["Nominal format", "16 × 8 · 60 fps"],
            ["Incoming frame rate", "25.0 fps"],
            ["Automatic retries", "1"],
            ["Frames skipped by preview", "2"],
            #[cfg(target_os = "macos")]
            ["Format lock", "Format locked"],
        ] {
            assert!(labels.windows(2).any(|w| w == pair), "{pair:?} in {labels:?}");
        }
        // A hidden preview does not attempt to draw these frames.
        app.state.ui_mode = crate::state::UiMode::Toolbar;
        app.video_engine.watch_preview(&ctx, &app.state);
        for _ in 0..3 {
            app.video_engine.publish_fixture_frame(8, 16, 30);
        }
        app.state.ui_mode = crate::state::UiMode::MainWindow;
        let labels = paint(&mut app);
        assert!(labels.windows(2).any(|w| w == ["Frames skipped by preview", "2"]));
        assert!(labels.iter().any(|label| label == "Measuring…"));
        assert!(!labels.iter().any(|label| label == "Format locked"));
        finish.send(()).unwrap();
        app.video_engine.stop_physical_capture();
    }

    fn wait_for_photo(engine: &mut VideoPreviewEngine) -> Result<PathBuf, String> {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(result) = engine.poll_saved_screenshot() {
                return result;
            }
            assert!(Instant::now() < deadline, "screenshot did not finish");
            std::thread::yield_now();
        }
    }

    #[test]
    fn preview_and_photos_retouch_skin_and_only_filter_the_original_link() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = Context::default();
        let mut state = CameraAppState {
            makeup_enabled: true,
            screenshot_dir: dir.path().to_owned(),
            ..Default::default()
        };
        let mut engine = VideoPreviewEngine::idle();
        for model in [CameraModel::Link, CameraModel::Link2, CameraModel::Link2C] {
            let input = model.display_name().to_owned();
            engine.devices = vec![CaptureDevice {
                input: input.clone(),
                vid: open_360_link_protocol::INSTA360_VENDOR_ID,
                pid: model.pid(),
                address: None,
            }];
            engine.active_device = Some(input);
            // Only the first pixel qualifies for retouching. Change effects on a held frame.
            for pixels in [
                Pixels::Rgb(vec![180, 140, 110, 160, 150, 90]),
                #[cfg(target_os = "macos")]
                Pixels::Bgra(vec![110, 140, 180, 255, 90, 150, 160, 255]),
            ] {
                engine.stream.publish(Format { width: 2, height: 1, fps: 30 }, pixels);
                for (filter, intensity, original) in [
                    (FilterMode::None, 0, [[180, 140, 110], [160, 150, 90]]),
                    (FilterMode::Warm, 0, [[225, 154, 97], [202, 164, 79]]),
                    (FilterMode::Warm, 40, [[231, 157, 100], [202, 164, 79]]),
                    (FilterMode::Style2, 40, [[200, 173, 135], [186, 168, 124]]),
                ] {
                    state.filter_mode = filter;
                    state.makeup_intensity = intensity;
                    let expected = match model {
                        CameraModel::Link => original,
                        _ if intensity == 0 => [[180, 140, 110], [160, 150, 90]],
                        _ => [[185, 144, 114], [160, 150, 90]],
                    };
                    ctx.run_pass(Default::default(), |ctx| {
                        assert!(engine.render_frame(ctx, &state).is_some());
                    })
                    .drop_without_applying_deltas();
                    let thumbnail = engine.latest_thumbnail().unwrap();
                    engine.save_screenshot(&ctx, &state).unwrap();
                    let path = wait_for_photo(&mut engine).unwrap();
                    let photo = image::open(path).unwrap().to_rgb8();
                    for (x, rgb) in expected.into_iter().enumerate() {
                        let color = thumbnail.pixels()[x * thumbnail.resolution()[0] / 2];
                        assert_eq!([color.r(), color.g(), color.b()], rgb);
                        assert_eq!(photo.get_pixel(x as u32, 0).0, rgb);
                    }
                }
            }
        }
    }

    #[test]
    fn screenshot_keeps_the_clicked_frame_and_allows_retry_after_a_write_error() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = Context::default();
        let mut state = CameraAppState {
            screenshot_dir: dir.path().join("blocked"),
            ..Default::default()
        };
        std::fs::write(&state.screenshot_dir, b"file in place of directory").unwrap();
        let mut engine = VideoPreviewEngine::idle();
        let mode = Format { width: 1, height: 1, fps: 30 };
        engine.stream.publish(mode, Pixels::Rgb(vec![10, 20, 30]));
        engine.save_screenshot(&ctx, &state).unwrap();
        assert!(wait_for_photo(&mut engine).is_err());

        state.screenshot_dir = dir.path().join("photos");
        ctx.run_pass(Default::default(), |ctx| {
            assert!(engine.render_frame(ctx, &state).is_some());
        })
        .drop_without_applying_deltas();
        // The camera delivered a newer frame after the last paint and before the click.
        engine.stream.publish(mode, Pixels::Rgb(vec![180, 140, 110]));
        state.makeup_enabled = true;
        state.makeup_intensity = 40;
        engine.save_screenshot(&ctx, &state).unwrap();
        assert!(engine.save_screenshot(&ctx, &state).is_err());
        engine.stop_physical_capture();
        let path = wait_for_photo(&mut engine).unwrap();
        assert_eq!(path.parent(), Some(state.screenshot_dir.as_path()));
        let photo = image::open(path).unwrap().to_rgb8();
        assert_eq!(photo.get_pixel(0, 0).0, [185, 144, 114]);
        assert_eq!(std::fs::read_dir(state.screenshot_dir).unwrap().count(), 1);
    }

    #[test]
    fn no_frame_until_an_image_from_the_active_session_arrives() {
        let mut engine = VideoPreviewEngine::idle();
        let ctx = Context::default();
        let state = CameraAppState::default();
        engine.active_device = Some("selected".into());
        ctx.run_pass(Default::default(), |ctx| {
            assert!(engine.render_frame(ctx, &state).is_none());
        })
        .drop_without_applying_deltas();
        assert!(engine.latest_thumbnail().is_none());
        let session = Arc::clone(&engine.stream);
        session.publish(
            Format {
                width: 2,
                height: 2,
                fps: 60,
            },
            Pixels::Rgb(vec![255; 12]),
        );
        assert!(!engine.latest_frame_from("selected"));
        ctx.run_pass(Default::default(), |ctx| {
            assert!(engine.render_frame(ctx, &state).is_some());
        })
        .drop_without_applying_deltas();
        assert!(engine.latest_frame_from("selected"));
        assert!(!engine.latest_frame_from("other"));
        assert!(engine
            .latest_thumbnail()
            .unwrap()
            .pixels()
            .iter()
            .all(|p| *p == Color32::WHITE));
        engine.stop_physical_capture();
        session.publish(
            Format {
                width: 2,
                height: 2,
                fps: 60,
            },
            Pixels::Rgb(vec![0; 12]),
        );
        assert!(engine.latest_thumbnail().is_none());
        assert!(!engine.latest_frame_from("selected"));
    }
}

#[cfg(all(test, target_os = "macos"))]
mod ffmpeg_tests {
    use super::*;
    use std::{fs, os::unix::fs::{symlink, PermissionsExt}};

    #[test]
    fn resolves_the_packaged_ffmpeg_through_a_cli_symlink() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let contents = root.join("Open 360 Link.app/Contents");
        fs::create_dir_all(contents.join("MacOS")).unwrap();
        fs::create_dir(contents.join("Resources")).unwrap();
        let executable = contents.join("MacOS/open-360-link-gui");
        fs::write(&executable, []).unwrap();
        let cli = root.join("open-360-link-gui");
        symlink(executable, &cli).unwrap();
        let shell_ffmpeg = root.join("shell ffmpeg");
        fs::write(&shell_ffmpeg, []).unwrap();
        fs::set_permissions(&shell_ffmpeg, fs::Permissions::from_mode(0o755)).unwrap();
        let resolve = || bundled_ffmpeg(&cli, std::iter::once(shell_ffmpeg.clone()));
        assert_eq!(resolve().as_ref(), Some(&shell_ffmpeg));

        let ffmpeg = root.join("test ffmpeg");
        fs::write(&ffmpeg, []).unwrap();
        fs::set_permissions(&ffmpeg, fs::Permissions::from_mode(0o755)).unwrap();
        let resource = contents.join("Resources/ffmpeg-path");
        fs::write(&resource, format!("{}\n", ffmpeg.display())).unwrap();
        assert_eq!(resolve().as_ref(), Some(&ffmpeg));
        fs::set_permissions(&ffmpeg, fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(resolve().as_ref(), Some(&shell_ffmpeg));
        fs::write(&resource, "relative/ffmpeg\n").unwrap();
        assert_eq!(resolve().as_ref(), Some(&shell_ffmpeg));
        assert_eq!(bundled_ffmpeg(&cli, std::iter::empty()), None);
    }
}
