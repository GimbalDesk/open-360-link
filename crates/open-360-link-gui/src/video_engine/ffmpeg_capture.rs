use super::{
    ffmpeg_command, CaptureDevice, CaptureFailure, Format, Pixels, Stream, FIRST_FRAME_TIMEOUT,
};
#[cfg(windows)]
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::{
    io::{BufRead, BufReader, Read},
    process::{Command, Stdio},
    sync::Mutex,
    time::{Duration, Instant},
};
#[cfg(windows)]
use windows::Win32::{
    Foundation::HANDLE,
    System::JobObjects::{AssignProcessToJobObject, CreateJobObjectW, TerminateJobObject},
};

type InputOption = (Format, Option<String>, String);

#[cfg(target_os = "windows")]
mod directshow_formats;
#[cfg(any(test, target_os = "windows"))]
mod directshow_rate;
#[cfg(any(target_os = "linux", test))]
mod v4l2_input;

#[cfg(target_os = "windows")]
pub(super) fn formats(device: &CaptureDevice) -> Vec<crate::formats::CaptureFormat> {
    directshow_formats::formats(device)
}

#[cfg(target_os = "linux")]
pub(super) fn formats(device: &CaptureDevice) -> Vec<crate::formats::CaptureFormat> {
    open_node(device, false)
        .map(|file| v4l2_input::formats(&file))
        .unwrap_or_default()
}

#[cfg(target_os = "linux")]
type CaptureInput = std::fs::File;
#[cfg(target_os = "windows")]
type CaptureInput = CaptureDevice;

#[cfg(target_os = "linux")]
fn open_node(device: &CaptureDevice, writable: bool) -> Result<CaptureInput, CaptureFailure> {
    let node = std::fs::OpenOptions::new()
        .read(true)
        .write(writable)
        .open(&device.input)
        .map_err(|e| {
            let message = format!("Cannot open the selected Link: {e}");
            match e.kind() {
                std::io::ErrorKind::ResourceBusy | std::io::ErrorKind::WouldBlock => {
                    CaptureFailure::Interrupted(message)
                }
                _ => CaptureFailure::Fatal(message),
            }
        })?;
    // Pin the node before verifying its USB identity, including through FFmpeg startup.
    if !devices().contains(device) {
        return Err(CaptureFailure::Fatal(
            "The selected Link was disconnected.".into(),
        ));
    }
    Ok(node)
}

#[cfg(target_os = "linux")]
fn capture_options(
    input: &CaptureInput,
    mode: Format,
) -> impl Iterator<Item = (Option<String>, String)> {
    let native = v4l2_input::input_options(input, mode);
    let mut options: Vec<_> = native
        .into_iter()
        .map(|(pixel, rate)| (Some(pixel), rate))
        .collect();
    if options.is_empty() {
        options.push((Some("mjpeg".to_owned()), mode.fps.to_string()));
    }
    options.push((None, mode.fps.to_string()));
    options.into_iter()
}

#[cfg(target_os = "windows")]
fn capture_options(
    input: &CaptureInput,
    mode: Format,
) -> impl Iterator<Item = (Option<String>, String)> + '_ {
    let nominal = mode.fps.to_string();
    // The usual integer rate opens immediately. Only bind the DirectShow pin a
    // second time if it requires an exact native interval, such as 29.97 fps.
    std::iter::once((None, nominal.clone())).chain(
        std::iter::once_with(move || directshow_formats::input_rates(input, mode))
            .flatten()
            .filter(move |rate| rate != &nominal)
            .map(|rate| (None, rate)),
    )
}

#[cfg(target_os = "linux")]
pub(super) fn devices() -> Vec<CaptureDevice> {
    use std::{fs, path::Path};
    fn inspect(entry: &Path) -> Option<CaptureDevice> {
        if fs::read_to_string(entry.join("index")).ok()?.trim() != "0" {
            return None;
        }
        let interface = entry.join("device").canonicalize().ok()?;
        let port = interface
            .ancestors()
            .find(|p| p.join("idVendor").is_file())?;
        let attr = |name| {
            fs::read_to_string(port.join(name))
                .ok()
                .map(|s| s.trim().to_owned())
        };
        Some(CaptureDevice {
            input: format!("/dev/{}", entry.file_name()?.to_str()?),
            vid: u16::from_str_radix(&attr("idVendor")?, 16).ok()?,
            pid: u16::from_str_radix(&attr("idProduct")?, 16).ok()?,
            address: Some((attr("busnum")?.parse().ok()?, attr("devnum")?.parse().ok()?)),
        })
    }
    fs::read_dir("/sys/class/video4linux")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| inspect(&entry.path()))
        .collect()
}

#[cfg(any(test, target_os = "windows"))]
fn directshow_devices(
    list: &str,
    address_for: impl Fn(&str) -> Option<(u8, u8)>,
) -> Result<Vec<CaptureDevice>, String> {
    let mut result = Vec::new();
    let mut video = false;
    for line in list.lines() {
        if line.contains("Alternative name") {
            let is_video = std::mem::take(&mut video);
            let Some(input) = line.split('"').nth(1).filter(|_| is_video) else {
                continue;
            };
            let path = input.to_ascii_lowercase();
            if !path.starts_with("@device_pnp_") || !path.contains("usb#") {
                continue;
            }
            let parse = |tag: &str| u16::from_str_radix(path.split_once(tag)?.1.get(..4)?, 16).ok();
            let (Some(vid), Some(pid)) = (parse("vid_"), parse("pid_")) else {
                continue;
            };
            if open_360_link_protocol::is_insta360_link_device(vid, pid) {
                result.push(CaptureDevice {
                    input: input.into(),
                    vid,
                    pid,
                    address: address_for(input),
                });
            }
        } else if line.contains('"') {
            video = line.trim_end().ends_with("(video)");
        }
    }
    // FFmpeg deliberately returns a non-success status after listing devices.
    if !result.is_empty() {
        return Ok(result);
    }
    if let Some(detail) = list.lines().find(|line| {
        let line = line.to_ascii_lowercase();
        line.contains("unknown input format") || line.contains("unrecognized option")
    }) {
        return Err(format!(
            "Install FFmpeg 5.1 or later with DirectShow support and add it to PATH. {detail}"
        ));
    }
    let detail = list.lines().find(|line| {
        line.contains("Could not enumerate video devices")
            || line.contains("Could not enumerate system devices")
            || line.contains("Could not create capture graph")
    });
    let mut message = "DirectShow did not list the selected Link. In Windows Settings → Privacy & security → Camera, allow desktop apps to access the camera, then refresh.".to_owned();
    if let Some(detail) = detail {
        message.push(' ');
        message.push_str(detail);
    }
    Err(message)
}

#[cfg(target_os = "windows")]
pub(super) fn devices() -> Result<Vec<CaptureDevice>, String> {
    let output = ffmpeg_command()
        .args([
            "-hide_banner",
            "-f",
            "dshow",
            "-list_devices",
            "true",
            "-i",
            "dummy",
        ])
        .output()
        .map_err(|error| {
            format!("Could not start FFmpeg for the preview. Install FFmpeg 5.1 or later with DirectShow support and add it to PATH. {error}")
        })?;
    let cameras = open_360_link_protocol::transport::windows_camera_addresses();
    directshow_devices(&String::from_utf8_lossy(&output.stderr), |input| {
        super::windows_device::camera_address(input, &cameras)
    })
}

fn frame_header(reader: &mut impl BufRead) -> Result<(usize, usize), String> {
    let mut lines = (0..3).map(|_| {
        let mut line = String::new();
        (&mut *reader)
            .take(100)
            .read_line(&mut line)
            .map_err(|e| e.to_string())?;
        Ok::<_, String>(line)
    });
    if lines.next().unwrap()?.trim_end() != "P6" {
        return Err("The capture stream ended.".into());
    }
    let size = lines.next().unwrap()?;
    let mut dimensions = size.split_ascii_whitespace().map(str::parse::<usize>);
    let (Some(Ok(w @ 1..=8192)), Some(Ok(h @ 1..=8192))) = (dimensions.next(), dimensions.next())
    else {
        return Err("Invalid frame dimensions.".into());
    };
    if dimensions.next().is_some() || lines.next().unwrap()?.trim_end() != "255" {
        return Err("Invalid RGB frame.".into());
    }
    Ok((w, h))
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
fn fallback_modes(
    requested: Format,
    advertised: Vec<crate::formats::CaptureFormat>,
) -> Vec<Format> {
    let score = |mode: &Format| {
        let spatial = (mode.width as f64 / requested.width as f64).log2().abs()
            + (mode.height as f64 / requested.height as f64).log2().abs();
        spatial * 1000. + f64::from(mode.fps.abs_diff(requested.fps))
    };
    let nearest = advertised
        .into_iter()
        .filter(|mode| {
            (1..=8192).contains(&mode.width)
                && (1..=8192).contains(&mode.height)
                && (1..=120).contains(&mode.fps)
                && mode.is_vertical() == (requested.height > requested.width)
        })
        .map(|mode| Format {
            width: mode.width as usize,
            height: mode.height as usize,
            fps: mode.fps,
        })
        .filter(|mode| *mode != requested)
        .min_by(|a, b| score(a).total_cmp(&score(b)));
    let mut modes: Vec<_> = nearest.into_iter().collect();
    let mut add = |mode| {
        if !modes.contains(&mode) {
            modes.push(mode);
        }
    };
    if requested.fps > 30 {
        add(Format {
            fps: 30,
            ..requested
        });
    }
    if requested.width > requested.height && (requested.width, requested.height) != (1280, 720) {
        add(Format {
            width: 1280,
            height: 720,
            fps: 30,
        });
    }
    modes
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
pub(super) fn capture() -> impl FnMut(&CaptureDevice, Format, &Stream) -> Result<(), CaptureFailure>
{
    let mut negotiated = None;
    move |device, requested, stream| {
        #[cfg(target_os = "linux")]
        let input = &open_node(device, true)?;
        #[cfg(target_os = "windows")]
        let input = device;
        run(input, requested, stream, &mut negotiated)
    }
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
fn run(
    input: &CaptureInput,
    requested: Format,
    stream: &Stream,
    negotiated: &mut Option<InputOption>,
) -> Result<(), CaptureFailure> {
    let modes = std::iter::once(requested).chain(
        std::iter::once_with(|| {
            if stream.stopped() {
                return Vec::new();
            }
            #[cfg(target_os = "linux")]
            let advertised = v4l2_input::formats(input);
            #[cfg(target_os = "windows")]
            let advertised = directshow_formats::formats(input);
            fallback_modes(requested, advertised)
        })
        .flatten(),
    );
    let options = modes.flat_map(|mode| {
        capture_options(input, mode).map(move |(pixel, rate)| (mode, pixel, rate))
    });
    negotiate(
        stream,
        negotiated,
        options,
        |mode, pixel, rate, deadline| attempt(input, mode, stream, pixel, rate, deadline),
    )
}

fn negotiate(
    stream: &Stream,
    negotiated: &mut Option<InputOption>,
    options: impl IntoIterator<Item = InputOption>,
    mut open: impl FnMut(Format, Option<&str>, &str, Instant) -> Result<(), CaptureFailure>,
) -> Result<(), CaptureFailure> {
    // All pixel formats and fallback rates share a single startup budget.
    // Once live, reopen only the known working mode on subsequent recovery.
    let deadline = Instant::now() + FIRST_FRAME_TIMEOUT;
    if let Some((mode, pixel, rate)) = negotiated {
        return open(*mode, pixel.as_deref(), rate, deadline);
    }
    let timed_out = || CaptureFailure::Fatal("Timed out waiting for the first Link frame.".into());
    let mut error = "No supported capture mode was available.".to_owned();
    for (mode, pixel, rate) in options {
        if stream.stopped() {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err(timed_out());
        }
        match open(mode, pixel.as_deref(), &rate, deadline) {
            Err(CaptureFailure::Interrupted(message)) => {
                // Fallback modes are for negotiation failures. After live
                // video, reopen the same Link with a fresh device handle.
                if stream.state.lock().unwrap().frame.is_some() {
                    *negotiated = Some((mode, pixel, rate));
                    return Err(CaptureFailure::Interrupted(message));
                }
                if Instant::now() >= deadline {
                    return Err(timed_out());
                }
                // Trying other pixel formats cannot free a busy device.
                // Let the preview worker back off before opening it again.
                if device_busy(&message) {
                    return Err(CaptureFailure::Interrupted(message));
                }
                error = message;
            }
            other => return other,
        }
    }
    if stream.stopped() {
        Ok(())
    } else {
        Err(CaptureFailure::Fatal(error))
    }
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
fn attempt(
    input: &CaptureInput,
    mode: Format,
    stream: &Stream,
    pixel: Option<&str>,
    rate: &str,
    deadline: Instant,
) -> Result<(), CaptureFailure> {
    if stream.stopped() {
        return Ok(());
    }
    let mut cmd = ffmpeg_command();
    cmd.env("LC_ALL", "C")
        .args(["-hide_banner", "-loglevel", "info", "-nostats", "-nostdin"]);
    #[cfg(target_os = "linux")]
    {
        cmd.stdin(
            input
                .try_clone()
                .map_err(|e| CaptureFailure::Fatal(e.to_string()))?,
        )
        .args(["-f", "v4l2"]);
    }
    #[cfg(target_os = "windows")]
    cmd.stdin(Stdio::null()).args(["-f", "dshow"]);
    if let Some(pixel) = pixel {
        cmd.args(["-input_format", pixel]);
    }
    cmd.args([
        "-framerate",
        rate,
        "-video_size",
        &format!("{}x{}", mode.width, mode.height),
    ]);
    #[cfg(target_os = "windows")]
    let input = format!("video={}", input.input);
    #[cfg(target_os = "linux")]
    let input = "/proc/self/fd/0".to_owned();
    cmd.args(["-i", &input]);
    capture_pipe(cmd, mode, stream, deadline)
}

fn device_busy(message: &str) -> bool {
    let message = message.to_ascii_lowercase();
    message.contains("device or resource busy")
        || message.contains("device is busy")
        || message.contains("already in use")
}

// A launcher (such as a package manager shim) can leave its FFmpeg child
// holding both pipes open. Stop only the process tree that we started.
struct CaptureProcess {
    child: std::process::Child,
    #[cfg(windows)]
    job: Option<OwnedHandle>,
}

impl CaptureProcess {
    fn spawn(cmd: &mut Command) -> std::io::Result<Self> {
        #[cfg(target_os = "linux")]
        {
            use std::os::unix::process::CommandExt;
            cmd.process_group(0);
        }
        let child = cmd.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
        #[cfg(windows)]
        let job = Self::attach_job(&child)
            .inspect_err(|error| {
                tracing::warn!(%error, "Cannot supervise FFmpeg descendants");
            })
            .ok();
        Ok(Self {
            child,
            #[cfg(windows)]
            job,
        })
    }

    #[cfg(windows)]
    fn attach_job(child: &std::process::Child) -> windows::core::Result<OwnedHandle> {
        // CreateJobObjectW transfers ownership of a new, unnamed handle. The
        // process handle is borrowed from Child for this assignment only.
        unsafe {
            let job = CreateJobObjectW(None, None)?;
            let owned = OwnedHandle::from_raw_handle(job.0);
            AssignProcessToJobObject(job, HANDLE(child.as_raw_handle()))?;
            Ok(owned)
        }
    }

    fn stop(&mut self) {
        #[cfg(target_os = "linux")]
        {
            use rustix::process::{kill_process_group, Pid, Signal};
            // The leader is not reaped until the watchdog has joined.
            if kill_process_group(Pid::from_child(&self.child), Signal::KILL).is_ok() {
                return;
            }
        }
        #[cfg(windows)]
        if let Some(job) = &self.job {
            // The job belongs exclusively to this capture attempt.
            if unsafe { TerminateJobObject(HANDLE(job.as_raw_handle()), 1) }.is_ok() {
                return;
            }
        }
        let _ = self.child.kill();
    }
}

fn capture_pipe(
    mut cmd: Command,
    mode: Format,
    stream: &Stream,
    deadline: Instant,
) -> Result<(), CaptureFailure> {
    cmd.args([
        "-an",
        "-fps_mode",
        "passthrough",
        "-f",
        "image2pipe",
        "-vcodec",
        "ppm",
        "pipe:1",
    ]);
    let mut process = CaptureProcess::spawn(&mut cmd).map_err(|e| {
        CaptureFailure::Fatal(format!("Could not start FFmpeg for the selected Link: {e}"))
    })?;
    let mut reader = BufReader::new(process.child.stdout.take().unwrap());
    let stderr = process.child.stderr.take().unwrap();
    let child = Mutex::new(process);
    let progress = Mutex::new(Some(deadline));
    let fps = std::sync::atomic::AtomicU32::new(mode.fps);
    std::thread::scope(|scope| {
        let watchdog = scope.spawn(|| loop {
            let Some(deadline) = *progress.lock().unwrap() else {
                break;
            };
            if stream.stopped() || Instant::now() >= deadline {
                child.lock().unwrap().stop();
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        });
        let log = scope.spawn(|| {
            let mut last_error = String::new();
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                if let Some(actual) = stream_fps(&line) {
                    fps.store(actual, std::sync::atomic::Ordering::Relaxed);
                } else if device_busy(&line)
                    || (line.to_ascii_lowercase().contains("error") && !device_busy(&last_error))
                {
                    last_error = line;
                }
            }
            last_error
        });
        let mut result = loop {
            if stream.stopped() {
                break Ok(());
            }
            let (w, h) = match frame_header(&mut reader) {
                Ok(size) => size,
                Err(e) => break Err(e),
            };
            let mut pixels = vec![0; w * h * 3];
            if reader.read_exact(&mut pixels).is_err() {
                break Err("Incomplete video frame.".into());
            }
            // Opening a camera can take several seconds. Once live, a stalled
            // pipe should begin recovery promptly, even if FFmpeg stays alive.
            let fps = fps.load(std::sync::atomic::Ordering::Relaxed);
            let timeout = Duration::from_secs(if fps <= 1 { 2 } else { 1 });
            *progress.lock().unwrap() = Some(Instant::now() + timeout);
            stream.publish(
                Format {
                    width: w,
                    height: h,
                    fps,
                },
                Pixels::Rgb(pixels),
            );
        };
        *progress.lock().unwrap() = None;
        let _ = watchdog.join();
        let mut process = child.lock().unwrap();
        process.stop();
        let _ = process.child.wait();
        let detail = log.join().unwrap_or_default();
        if result.is_err() && !detail.is_empty() {
            result = Err(detail);
        }
        result
    })
    .map_err(CaptureFailure::Interrupted)
}

fn stream_fps(line: &str) -> Option<u32> {
    if !line.contains("Stream #") || !line.contains("Video:") {
        return None;
    }
    let (_, info) = line.split_once("Video:")?;
    info.split(',').find_map(|part| {
        let fps: f32 = part.trim().strip_suffix(" fps")?.parse().ok()?;
        (fps.is_finite() && fps >= 1.0 && fps <= 240.0).then_some(fps.round() as u32)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::video_engine::{CaptureStatus, VideoPreviewEngine};
    use open_360_link_protocol::{CameraModel, MockCameraTransport, UvcControlTransport};

    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "requires FFmpeg and the Linux vivid test driver on /dev/video0"]
    fn preview_recovers_when_another_v4l2_client_releases_the_camera() {
        use std::{fs, io::Read, sync::mpsc};
        // Never open a real webcam in this scenario.
        let name = fs::read_to_string("/sys/class/video4linux/video0/name").unwrap();
        assert!(name.starts_with("vivid-"));
        let mut owner = ffmpeg_command()
            .args([
                "-nostdin",
                "-loglevel",
                "error",
                "-f",
                "v4l2",
                "-video_size",
                "640x360",
                "-i",
                "/dev/video0",
                "-f",
                "rawvideo",
                "-",
            ])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        owner.stdout.as_mut().unwrap().read_exact(&mut [0]).unwrap();
        let camera = MockCameraTransport::new(CameraModel::Link);
        let (mut engine, devices) = VideoPreviewEngine::live_fixture(camera.camera_info());
        engine.requested = Format {
            width: 1280,
            height: 720,
            fps: 30,
        };
        let (failed, wait) = mpsc::channel();
        let mut negotiated = None;
        engine.start_capture_with(&devices[0].input, move |_, mode, stream| {
            let input = fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open("/dev/video0")
                .unwrap();
            let result = run(&input, mode, stream, &mut negotiated);
            let _ = failed.send(());
            result
        });
        let first = wait.recv_timeout(Duration::from_secs(5));
        let _ = owner.kill();
        owner.wait().unwrap();
        first.unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while engine.capture_status() == CaptureStatus::Starting && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(
            engine.capture_status(),
            CaptureStatus::Live {
                width: 1280,
                height: 720,
                fps: 30
            }
        );
        engine.stop_physical_capture();
        engine.worker.take().unwrap().join().unwrap();
    }

    #[test]
    #[ignore = "requires FFmpeg with lavfi"]
    fn silent_ffmpeg_does_not_restart_the_timeout_for_each_fallback() {
        let camera = MockCameraTransport::new(CameraModel::Link);
        let (mut engine, devices) = VideoPreviewEngine::live_fixture(camera.camera_info());
        engine.set_requested_fps_fixture(60);
        let started = Instant::now();
        engine.start_capture_with(&devices[0].input, move |_, mode, stream| {
            let options = [60, 30].map(|fps| (Format { fps, ..mode }, None, fps.to_string()));
            negotiate(stream, &mut None, options, |mode, _, _, deadline| {
                assert_eq!(
                    mode.fps, 60,
                    "started a fallback after the startup deadline"
                );
                // Package managers can put a launcher between us and FFmpeg.
                // Its child inherits the video pipe and must also stop at the deadline.
                #[cfg(target_os = "linux")]
                let mut cmd = {
                    let mut shim = Command::new("sh");
                    shim.args(["-c", r#"ffmpeg "$@"; exit $?"#, "shim"]);
                    shim
                };
                #[cfg(windows)]
                let mut cmd = {
                    let mut shim = Command::new("cmd.exe");
                    shim.args(["/d", "/c", "ffmpeg"]);
                    shim
                };
                #[cfg(target_os = "macos")]
                let mut cmd = ffmpeg_command();
                cmd.args([
                    "-nostdin",
                    "-nostats",
                    "-re",
                    "-f",
                    "lavfi",
                    "-i",
                    "testsrc=size=16x8:rate=30:duration=12",
                    "-vf",
                    "select=0",
                ]);
                capture_pipe(cmd, mode, stream, deadline)
            })
        });
        engine.worker.take().unwrap().join().unwrap();
        assert!(
            matches!(engine.capture_status(), CaptureStatus::Failed(s) if s.contains("Timed out"))
        );
        assert!(started.elapsed() < Duration::from_secs(9));
    }

    #[test]
    #[ignore = "requires FFmpeg with lavfi"]
    fn preview_recovers_when_ffmpeg_stays_alive_but_stops_writing_frames() {
        let camera = MockCameraTransport::new(CameraModel::Link);
        let (mut engine, devices) = VideoPreviewEngine::live_fixture(camera.camera_info());
        let mut opens = 0;
        engine.start_capture_with(&devices[0].input, move |_, mode, stream| {
            opens += 1;
            assert!(opens <= 2);
            let mut cmd = ffmpeg_command();
            cmd.args(["-nostdin", "-nostats", "-re", "-f", "lavfi", "-i"]);
            if opens == 1 {
                // Emit a frame and keep the process alive with its pipe open.
                cmd.args(["testsrc=size=16x8:rate=30", "-vf", "select=not(n)"]);
            } else {
                cmd.arg("testsrc=size=8x16:rate=30");
            }
            capture_pipe(cmd, mode, stream, Instant::now() + FIRST_FRAME_TIMEOUT)
        });
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let status = engine.capture_status();
            if matches!(
                status,
                CaptureStatus::Live {
                    width: 8,
                    height: 16,
                    ..
                }
            ) {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "preview did not recover: {status:?}"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        engine.stop_physical_capture();
        engine.worker.take().unwrap().join().unwrap();
    }

    #[test]
    fn preview_binds_to_the_selected_camera_and_refuses_ambiguous_devices() {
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
        engine.set_capture_devices(Ok(vec![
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
        ]));
        let connected = vec![a.clone(), b.clone()];
        assert_eq!(engine.capture_device_for(&a, &connected), Some("Link A"));
        assert_eq!(engine.capture_device_for(&b, &connected), Some("Link B"));
        assert!(engine.capture_device_for(&a, &[]).is_none());
        const FIRST: &str = r"@device_pnp_\\?\usb#vid_2e1a&pid_4c01&mi_00#first#{video}\global";
        const SECOND: &str = r"@device_pnp_\\?\usb#vid_2e1a&pid_4c01&mi_00#second#{video}\global";
        let listing = r#"[dshow @ 1] "OBS Camera" (video)
[dshow @ 1]   Alternative name "@device_sw_virtual"
[dshow @ 1] "Insta360 Link" (video)
[dshow @ 1]   Alternative name "@device_pnp_\\?\usb#vid_2e1a&pid_4c01&mi_00#second#{video}\global"
[dshow @ 1] "Insta360 Link" (video)
[dshow @ 1]   Alternative name "@device_pnp_\\?\usb#vid_2e1a&pid_4c01&mi_00#first#{video}\global"
[dshow @ 1] "Insta360 Link" (audio)
[dshow @ 1]   Alternative name "@device_pnp_usb#vid_2e1a&pid_4c01#mic""#;
        engine.set_capture_devices(directshow_devices(listing, |input| match input {
            FIRST => Some((a.bus_number, a.device_address)),
            SECOND => Some((b.bus_number, b.device_address)),
            _ => panic!("unexpected DirectShow input: {input}"),
        }));
        assert_eq!(engine.capture_device_for(&a, &connected), Some(FIRST));
        assert_eq!(engine.capture_device_for(&b, &connected), Some(SECOND));

        engine.set_capture_devices(directshow_devices(listing, |input| {
            (input == FIRST).then_some((a.bus_number, a.device_address))
        }));
        assert_eq!(engine.capture_device_for(&a, &connected), Some(FIRST));
        assert!(engine.capture_device_for(&b, &connected).is_none());

        engine.set_capture_devices(directshow_devices(listing, |_| None));
        assert!(engine.capture_device_for(&a, &connected).is_none());

        let listing = r#"[dshow @ 1] "Insta360 Link" (video)
[dshow @ 1]   Alternative name "@device_pnp_\\?\usb#vid_2e1a&pid_4c01&mi_00#first#{video}\global""#;
        engine.set_capture_devices(directshow_devices(listing, |_| None));
        assert_eq!(engine.capture_device_for(&a, &[a.clone()]), Some(FIRST));
    }
}
