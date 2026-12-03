use crate::state::{CameraAppState, FilterMode};
use crate::formats::FormatCatalog;
use egui::{Color32, ColorImage, Context, TextureHandle, TextureOptions};
use open_360_link_protocol::DiscoveredCamera;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[cfg(any(test, target_os = "linux", target_os = "windows"))]
mod ffmpeg_capture;
#[cfg(target_os = "macos")]
mod macos;
mod advertised;
mod format_lookup;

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
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CaptureStatus {
    Idle,
    Starting,
    Live {
        width: usize,
        height: usize,
        fps: u32,
    },
    Failed(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Format {
    width: usize,
    height: usize,
    fps: u32,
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

    fn for_camera<'a>(
        devices: &'a [Self],
        selected: &DiscoveredCamera,
        connected: &[DiscoveredCamera],
    ) -> Option<&'a Self> {
        if !connected.iter().any(|cam| cam.unique_id == selected.unique_id) {
            return None;
        }
        let mut matches = devices.iter().filter(|dev| dev.matches(selected));
        let device = matches.next()?;
        (matches.next().is_none()
            && connected.iter().filter(|cam| device.matches(cam)).count() == 1)
            .then_some(device)
    }
}

enum Pixels {
    #[cfg(any(test, not(target_os = "macos")))]
    Rgb(Vec<u8>),
    #[cfg(target_os = "macos")]
    Bgra(Vec<u8>),
}

impl Pixels {
    fn color_image(&self, mode: Format, state: &CameraAppState, filter: FilterMode) -> ColorImage {
        let size = [mode.width, mode.height];
        let mut image = match self {
            #[cfg(any(test, not(target_os = "macos")))]
            Self::Rgb(bytes) => ColorImage::from_rgb(size, bytes),
            #[cfg(target_os = "macos")]
            Self::Bgra(bytes) => ColorImage {
                size,
                pixels: bytes
                    .chunks_exact(4)
                    .map(|p| Color32::from_rgb(p[2], p[1], p[0]))
                    .collect(),
            },
        };
        if filter != FilterMode::None || state.makeup_enabled {
            let weight = if state.makeup_enabled {
                state.makeup_intensity as f32 / 100.0
            } else {
                0.0
            };
            for color in &mut image.pixels {
                let mut p = RgbFloat::from_u8(color.r(), color.g(), color.b());
                if weight > 0.0
                    && p.r > p.g
                    && p.g > p.b
                    && (0.04..0.32).contains(&(p.r - p.g))
                    && p.r > 0.32
                {
                    p.r += 0.05 * weight;
                    p.g += 0.035 * weight;
                    p.b += 0.035 * weight;
                }
                apply_filter_lut(&mut p, filter);
                *color = p.to_color32();
            }
        }
        image
    }

    fn write_rgb(&self, stdin: &mut ChildStdin) -> std::io::Result<()> {
        match self {
            #[cfg(any(test, not(target_os = "macos")))]
            Self::Rgb(rgb) => stdin.write_all(rgb),
            #[cfg(target_os = "macos")]
            Self::Bgra(bgra) => {
                let mut rgb = Vec::with_capacity(bgra.len() / 4 * 3);
                for p in bgra.chunks_exact(4) {
                    rgb.extend_from_slice(&[p[2], p[1], p[0]]);
                }
                stdin.write_all(&rgb)
            }
        }
    }
}

struct Frame {
    mode: Format,
    pixels: Pixels,
}

struct Stream {
    stop: AtomicBool,
    state: Mutex<(CaptureStatus, Option<Arc<Frame>>)>,
    recording: Mutex<Option<mpsc::SyncSender<Arc<Frame>>>>,
}

impl Stream {
    fn new(status: CaptureStatus) -> Self {
        Self {
            stop: false.into(),
            state: Mutex::new((status, None)),
            recording: Mutex::new(None),
        }
    }
    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }
    fn publish(&self, mode: Format, pixels: Pixels) {
        if self.stopped() {
            return;
        }
        let frame = Arc::new(Frame { mode, pixels });
        if let Some(sender) = self.recording.lock().unwrap().as_ref() {
            // A slow encoder must never stall live preview or a capture restart.
            let _ = sender.try_send(Arc::clone(&frame));
        }
        *self.state.lock().unwrap() = (
            CaptureStatus::Live {
                width: mode.width,
                height: mode.height,
                fps: mode.fps,
            },
            Some(frame),
        );
    }
}

struct Recording {
    process: Child,
    writer: std::thread::JoinHandle<std::io::Result<()>>,
    path: PathBuf,
}

pub struct VideoPreviewEngine {
    devices: Vec<CaptureDevice>,
    formats: format_lookup::FormatLookup,
    active_device: Option<String>,
    requested: Format,
    stream: Arc<Stream>,
    worker: Option<std::thread::JoinHandle<()>>,
    recording: Option<Recording>,
    texture_handle: Option<TextureHandle>,
    rendered: Option<(Arc<Frame>, Arc<ColorImage>)>,
    last_effects_key: (FilterMode, bool, u8),
}

impl Drop for VideoPreviewEngine {
    fn drop(&mut self) {
        self.stop_physical_capture();
    }
}
impl VideoPreviewEngine {
    pub(crate) fn idle() -> Self {
        Self {
            devices: Vec::new(),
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
            texture_handle: None,
            rendered: None,
            last_effects_key: (FilterMode::None, false, 0),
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
        engine.stream.publish(Format { width: 16, height: 8, fps: 30 }, Pixels::Rgb(vec![100; 16 * 8 * 3]));
        (engine, vec![device])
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

    pub fn capture_fps(&self) -> u32 {
        self.requested.fps
    }
    pub fn is_recording(&self) -> bool {
        self.recording.is_some()
    }
    pub fn capture_status(&self) -> CaptureStatus {
        self.stream.state.lock().unwrap().0.clone()
    }
    pub fn active_capture_device(&self) -> Option<&str> {
        self.active_device.as_deref()
    }
    pub fn has_live_physical_frame(&self) -> bool {
        matches!(self.capture_status(), CaptureStatus::Live { .. })
    }

    pub(super) fn discover_capture_devices() -> Vec<CaptureDevice> {
        #[cfg(target_os = "macos")]
        let mut devices = macos::devices();
        #[cfg(any(target_os = "linux", target_os = "windows"))]
        let mut devices = ffmpeg_capture::devices();
        devices.retain(|d| open_360_link_protocol::is_insta360_link_device(d.vid, d.pid));
        devices
    }

    pub(super) fn set_capture_devices(&mut self, devices: Vec<CaptureDevice>) {
        self.invalidate_format_catalog();
        self.devices = devices;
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
        self.stop_physical_capture();
        let Some(device) = self.devices.iter().find(|dev| dev.input == source).cloned() else {
            return;
        };
        self.active_device = Some(device.input.clone());
        self.stream = Arc::new(Stream::new(CaptureStatus::Starting));
        let stream = Arc::clone(&self.stream);
        let mode = self.requested;
        // AVFoundation and DirectShow cannot reliably open the new format until
        // the previous session has fully released the same physical input.
        let previous = self.worker.take();
        self.worker = Some(std::thread::spawn(move || {
            if let Some(old) = previous {
                let _ = old.join();
            }
            if stream.stopped() {
                return;
            }
            #[cfg(target_os = "macos")]
            let result = macos::run(&device, mode, &stream);
            #[cfg(any(target_os = "linux", target_os = "windows"))]
            let result = ffmpeg_capture::run(&device, mode, &stream);
            if !stream.stopped() {
                stream.recording.lock().unwrap().take();
                *stream.state.lock().unwrap() = (
                    CaptureStatus::Failed(
                        result
                            .err()
                            .unwrap_or_else(|| "Video capture ended.".into()),
                    ),
                    None,
                );
            }
        }));
    }

    pub fn retry_capture(&mut self) {
        if let Some(dev) = self.active_device.clone() {
            self.start_physical_capture(&dev);
        }
    }

    pub fn stop_physical_capture(&mut self) {
        self.stream.stop.store(true, Ordering::Release);
        if self.recording.is_some() {
            let _ = self.stop_recording();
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

    fn preview_filter(&self, state: &CameraAppState) -> FilterMode {
        if state.filter_mode != FilterMode::None && self.devices.iter().any(|device| {
            self.active_capture_device() == Some(device.input.as_str())
                && device.pid == open_360_link_protocol::pids::LINK_1
        }) {
            state.filter_mode
        } else {
            FilterMode::None
        }
    }

    pub fn render_frame(&mut self, ctx: &Context, state: &CameraAppState) -> Option<TextureHandle> {
        let frame = self.stream.state.lock().unwrap().1.clone()?;
        let filter = self.preview_filter(state);
        let key = (
            filter,
            state.makeup_enabled,
            state.makeup_intensity,
        );
        if self
            .rendered
            .as_ref()
            .is_some_and(|(prev, _)| Arc::ptr_eq(prev, &frame))
            && key == self.last_effects_key
        {
            return self.texture_handle.clone();
        }
        let image = Arc::new(frame.pixels.color_image(frame.mode, state, filter));
        if let Some(texture) = self.texture_handle.as_mut() {
            texture.set(Arc::clone(&image), TextureOptions::LINEAR);
        } else {
            self.texture_handle =
                Some(ctx.load_texture("link_preview", Arc::clone(&image), TextureOptions::LINEAR));
        }
        self.rendered = Some((frame, image));
        self.last_effects_key = key;
        self.texture_handle.clone()
    }

    pub fn latest_thumbnail(&self) -> Option<ColorImage> {
        if !self.has_live_physical_frame() {
            return None;
        }
        let (_, src) = self.rendered.as_ref()?;
        let [w, h] = crate::presets::THUMBNAIL_SIZE;
        let [sw, sh] = src.size;
        let pixels = (0..h)
            .flat_map(|y| (0..w).map(move |x| src.pixels[(y * sh / h) * sw + x * sw / w]))
            .collect();
        Some(ColorImage {
            size: [w, h],
            pixels,
        })
    }

    pub fn save_screenshot(
        &self,
        save_dir: &Path,
        state: &CameraAppState,
    ) -> Result<PathBuf, String> {
        let frame = self
            .stream
            .state
            .lock()
            .unwrap()
            .1
            .clone()
            .ok_or("Wait for a live Link frame before taking a photo.")?;
        let image = frame.pixels.color_image(frame.mode, state, self.preview_filter(state));
        let rgb: Vec<_> = image
            .pixels
            .iter()
            .flat_map(|p| [p.r(), p.g(), p.b()])
            .collect();
        std::fs::create_dir_all(save_dir).map_err(|e| e.to_string())?;
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        let path = save_dir.join(format!("insta360_screenshot_{ts}.png"));
        image::save_buffer(
            &path,
            &rgb,
            frame.mode.width as u32,
            frame.mode.height as u32,
            image::ExtendedColorType::Rgb8,
        )
        .map_err(|e| e.to_string())?;
        Ok(path)
    }
    /// Starts recording the live video feed at the selected capture resolution to an `.mp4` file.
    pub fn start_recording(&mut self, save_dir: &Path) -> Result<PathBuf, String> {
        let CaptureStatus::Live {
            width: w,
            height: h,
            fps,
        } = self.capture_status()
        else {
            return Err("Wait for a live Link frame before recording.".into());
        };
        let _ = self.stop_recording();
        std::fs::create_dir_all(save_dir)
            .map_err(|e| format!("Failed to create video directory: {e}"))?;

        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let path = save_dir.join(format!("insta360_video_{ts}.mp4"));

        let size_arg = format!("{w}x{h}");
        let fps_arg = fps.to_string();

        let mut cmd = ffmpeg_command();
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
            &size_arg,
            "-r",
            &fps_arg,
            "-i",
            "-",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-pix_fmt",
            "yuv420p",
        ])
        .arg(&path)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Failed to spawn ffmpeg recorder: {e}"))?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| "Failed to open ffmpeg recorder stdin".to_string())?;

        let (sender, frames) = mpsc::sync_channel::<Arc<Frame>>(2);
        // Include the current frame even when capture ends immediately after Record.
        let first = self.stream.state.lock().unwrap().1.clone();
        let writer = std::thread::spawn(move || {
            let mut stdin = stdin;
            for frame in first.into_iter().chain(frames) {
                if frame.mode
                    != (Format {
                        width: w,
                        height: h,
                        fps,
                    })
                {
                    break;
                }
                frame.pixels.write_rgb(&mut stdin)?;
            }
            stdin.flush()
        });
        *self.stream.recording.lock().unwrap() = Some(sender);
        self.recording = Some(Recording {
            process: child,
            writer,
            path: path.clone(),
        });
        Ok(path)
    }

    /// Finalize pending frames, including a recording whose camera disconnected.
    pub fn stop_recording(&mut self) -> Result<PathBuf, String> {
        self.stream.recording.lock().unwrap().take();
        let Some(mut recording) = self.recording.take() else {
            return Err("No active recording to stop.".into());
        };
        let deadline = Instant::now() + Duration::from_secs(5);
        let status = loop {
            if let Some(exit) = recording.process.try_wait().map_err(|e| e.to_string())? {
                break exit;
            }
            if Instant::now() >= deadline {
                let _ = recording.process.kill();
                break recording.process.wait().map_err(|e| e.to_string())?;
            }
            std::thread::sleep(Duration::from_millis(15));
        };
        recording
            .writer
            .join()
            .map_err(|_| "Recording writer stopped.".to_string())?
            .map_err(|e| e.to_string())?;
        if !status.success() {
            return Err("FFmpeg could not finish the recording.".into());
        }
        Ok(recording.path)
    }
}

fn apply_filter_lut(p: &mut RgbFloat, mode: FilterMode) {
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
mod preset_preview_tests {
    use super::*;
    use crate::transport::{DeviceSelection, GuiTransport};
    use crate::Insta360App;
    use open_360_link_protocol::{
        CameraModel, Insta360CameraController, MockCameraTransport, UvcControlTransport,
    };
    use std::time::Instant;

    #[test]
    fn refuses_ambiguous_or_unrelated_capture_devices() {
        let mock = MockCameraTransport::new(CameraModel::Link);
        let a = mock.camera_info().clone();
        let mut b = a.clone();
        b.device_address += 1;
        b.unique_id.push('b');
        let mut engine = VideoPreviewEngine::idle();
        let make = |input: &str, pid, address| CaptureDevice {
            input: input.into(),
            vid: a.vendor_id,
            pid,
            address,
        };
        engine.devices = vec![
            make("Mac camera", 0x9999, None),
            make(
                "Link A",
                a.product_id,
                Some((a.bus_number, a.device_address)),
            ),
            make(
                "Link B",
                a.product_id,
                Some((b.bus_number, b.device_address)),
            ),
        ];
        let connected = vec![a.clone(), b.clone()];
        assert_eq!(engine.capture_device_for(&a, &connected), Some("Link A"));
        assert_eq!(engine.capture_device_for(&b, &connected), Some("Link B"));
        assert!(engine.capture_device_for(&a, &[]).is_none());
        engine.devices = vec![make("DirectShow Link", a.product_id, None)];
        assert!(engine.capture_device_for(&a, &connected).is_none());
        assert_eq!(
            engine.capture_device_for(&a, &[a.clone()]),
            Some("DirectShow Link")
        );
    }

    #[test]
    fn only_original_link_frames_receive_a_software_filter_in_previews_and_photos() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = Context::default();
        let state = CameraAppState {
            filter_mode: FilterMode::Warm,
            ..Default::default()
        };
        let mut engine = VideoPreviewEngine::idle();
        let plain = [100, 120, 140];
        for model in [CameraModel::Link, CameraModel::Link2, CameraModel::Link2C] {
            let input = model.display_name().to_owned();
            engine.devices = vec![CaptureDevice {
                input: input.clone(),
                vid: open_360_link_protocol::INSTA360_VENDOR_ID,
                pid: model.pid(),
                address: None,
            }];
            engine.active_device = Some(input);
            engine.stream.publish(Format { width: 1, height: 1, fps: 30 }, Pixels::Rgb(plain.to_vec()));
            let _ = ctx.run(Default::default(), |ctx| {
                assert!(engine.render_frame(ctx, &state).is_some());
            });
            let color = engine.rendered.as_ref().unwrap().1.pixels[0];
            let pixel = [color.r(), color.g(), color.b()];
            assert_eq!(pixel == plain, model != CameraModel::Link);
            let path = engine.save_screenshot(dir.path(), &state).unwrap();
            let photo = image::open(path).unwrap().to_rgb8();
            assert_eq!(photo.get_pixel(0, 0).0, pixel);
        }
    }

    #[test]
    fn no_frame_until_an_image_from_the_active_session_arrives() {
        let mut engine = VideoPreviewEngine::idle();
        let ctx = Context::default();
        let state = CameraAppState::default();
        engine.active_device = Some("selected".into());
        let _ = ctx.run(Default::default(), |ctx| {
            assert!(engine.render_frame(ctx, &state).is_none());
        });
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
        let _ = ctx.run(Default::default(), |ctx| {
            assert!(engine.render_frame(ctx, &state).is_some());
        });
        assert!(engine.latest_frame_from("selected"));
        assert!(!engine.latest_frame_from("other"));
        assert!(engine
            .latest_thumbnail()
            .unwrap()
            .pixels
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

    #[test]
    #[ignore = "requires an FFmpeg installation with libx264"]
    fn stopping_capture_finalizes_a_decodable_recording() {
        let directory = tempfile::tempdir().unwrap();
        let mut engine = VideoPreviewEngine::idle();
        let mode = Format {
            width: 16,
            height: 8,
            fps: 30,
        };
        engine.active_device = Some("selected".into());
        engine
            .stream
            .publish(mode, Pixels::Rgb(vec![100; 16 * 8 * 3]));
        let path = engine.start_recording(directory.path()).unwrap();
        engine
            .stream
            .publish(mode, Pixels::Rgb(vec![200; 16 * 8 * 3]));
        engine.stop_physical_capture();
        let output = ffmpeg_command()
            .args(["-hide_banner", "-loglevel", "error", "-i"])
            .arg(path)
            .args(["-frames:v", "1", "-f", "null", "-"])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(engine.capture_status(), CaptureStatus::Idle);
    }

    #[test]
    fn switching_cameras_drops_queued_deskview_and_nudge_commands() {
        let model = CameraModel::Link;
        let mut app = Insta360App {
            state: CameraAppState::default(),
            controller: Insta360CameraController::new(GuiTransport::Mock(
                MockCameraTransport::new(model),
            )),
            video_engine: VideoPreviewEngine::idle(),
            connected_cameras: vec![],
            selected_device: DeviceSelection::Simulate(model),
            startup: Default::default(),
        };
        app.state.pending_ptz_restore = Some((Instant::now(), -90_000, 15_000));
        app.state.nudge_stop_at = Some(Instant::now());
        app.state.last_ptz_cmd = (4, 1, 4, -1);
        app.state.joystick_dragging = true;
        app.switch_to_simulator(CameraModel::Link2C);
        assert!(app.state.pending_ptz_restore.is_none());
        assert!(app.state.nudge_stop_at.is_none());
        assert_eq!(app.state.last_ptz_cmd, (0, 0, 0, 0));
        assert!(!app.state.joystick_dragging);
    }
}

#[cfg(all(test, target_os = "macos"))]
mod ffmpeg_tests {
    use super::*;
    use std::{fs, os::unix::fs::{symlink, PermissionsExt}};

    #[test]
    fn resolves_the_packaged_ffmpeg_through_a_cli_symlink() {
        let root = std::env::temp_dir().join(format!(
            "open360-ffmpeg-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
        ));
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
        fs::remove_dir_all(root).unwrap();
    }
}
