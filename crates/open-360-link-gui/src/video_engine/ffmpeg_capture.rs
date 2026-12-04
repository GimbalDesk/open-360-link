use super::CaptureDevice;

#[cfg(any(target_os = "linux", target_os = "windows"))]
use super::{ffmpeg_command, Format, Pixels, Stream};
#[cfg(any(target_os = "linux", target_os = "windows"))]
use std::{
    io::{BufRead, BufReader, Read},
    process::Stdio,
    sync::Mutex,
    time::{Duration, Instant},
};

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
fn open_node(device: &CaptureDevice, writable: bool) -> Result<CaptureInput, String> {
    let node = std::fs::OpenOptions::new()
        .read(true)
        .write(writable)
        .open(&device.input)
        .map_err(|e| format!("Cannot open the selected Link: {e}"))?;
    // Pin the node before verifying its USB identity, including through FFmpeg startup.
    if !devices().contains(device) {
        return Err("The selected Link was disconnected.".into());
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
fn directshow_devices(list: &str) -> Vec<CaptureDevice> {
    let mut result = Vec::new();
    let mut video = false;
    for line in list.lines() {
        if line.contains("Alternative name") {
            if video {
                if let Some(input) = line.split('"').nth(1) {
                    let path = input.to_ascii_lowercase();
                    let parse =
                        |tag: &str| u16::from_str_radix(path.split_once(tag)?.1.get(..4)?, 16).ok();
                    if path.starts_with("@device_pnp_") && path.contains("usb#") {
                        if let (Some(vid), Some(pid)) = (parse("vid_"), parse("pid_")) {
                            result.push(CaptureDevice {
                                input: input.into(),
                                vid,
                                pid,
                                address: None,
                            });
                        }
                    }
                }
            }
            video = false;
        } else if line.contains('"') {
            video = line.trim_end().ends_with("(video)");
        }
    }
    result
}

#[cfg(target_os = "windows")]
pub(super) fn devices() -> Vec<CaptureDevice> {
    ffmpeg_command()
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
        .map(|out| directshow_devices(&String::from_utf8_lossy(&out.stderr)))
        .unwrap_or_default()
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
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
pub(super) fn run(
    device: &CaptureDevice,
    requested: Format,
    stream: &Stream,
) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    let input = &open_node(device, true)?;
    #[cfg(target_os = "windows")]
    let input = device;
    let mut modes = vec![requested];
    if requested.fps > 30 {
        modes.push(Format {
            fps: 30,
            ..requested
        });
    }
    if requested.width > requested.height && (requested.width, requested.height) != (1280, 720) {
        modes.push(Format {
            width: 1280,
            height: 720,
            fps: 30,
        });
    }
    let mut error = "No supported capture mode was available.".to_owned();
    for mode in modes {
        for (pixel, rate) in capture_options(input, mode) {
            if stream.stopped() {
                return Ok(());
            }
            *stream.state.lock().unwrap() = (super::CaptureStatus::Starting, None);
            match attempt(input, mode, stream, pixel.as_deref(), &rate) {
                Ok(()) => return Ok(()),
                Err(message) => {
                    // A recording ends at a gap; a retry may negotiate a different format.
                    stream.recording.lock().unwrap().take();
                    error = message;
                }
            }
        }
    }
    Err(error)
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
fn attempt(
    input: &CaptureInput,
    mode: Format,
    stream: &Stream,
    pixel: Option<&str>,
    rate: &str,
) -> Result<(), String> {
    let mut cmd = ffmpeg_command();
    cmd.args(["-hide_banner", "-loglevel", "info", "-nostats", "-nostdin"]);
    #[cfg(target_os = "linux")]
    {
        cmd.stdin(input.try_clone().map_err(|e| e.to_string())?)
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
    cmd.args([
        "-i",
        &input,
        "-an",
        "-fps_mode",
        "passthrough",
        "-f",
        "image2pipe",
        "-vcodec",
        "ppm",
        "pipe:1",
    ]);
    let mut child = cmd
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Could not start FFmpeg for the selected Link: {e}"))?;
    let mut reader = BufReader::new(child.stdout.take().unwrap());
    let stderr = child.stderr.take().unwrap();
    let child = Mutex::new(child);
    let progress = Mutex::new(Some(Instant::now()));
    let fps = std::sync::atomic::AtomicU32::new(mode.fps);
    std::thread::scope(|scope| {
        let watchdog = scope.spawn(|| loop {
            let since = *progress.lock().unwrap();
            let Some(since) = since else { break };
            if stream.stopped() || since.elapsed() >= Duration::from_secs(6) {
                let _ = child.lock().unwrap().kill();
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        });
        let log = scope.spawn(|| {
            let mut last_error = String::new();
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                if let Some(actual) = stream_fps(&line) {
                    fps.store(actual, std::sync::atomic::Ordering::Relaxed);
                } else if line.to_ascii_lowercase().contains("error") {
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
            *progress.lock().unwrap() = Some(Instant::now());
            stream.publish(
                Format {
                    width: w,
                    height: h,
                    fps: fps.load(std::sync::atomic::Ordering::Relaxed),
                },
                Pixels::Rgb(pixels),
            );
        };
        *progress.lock().unwrap() = None;
        let mut process = child.lock().unwrap();
        let _ = process.kill();
        let _ = process.wait();
        drop(process);
        let _ = watchdog.join();
        let detail = log.join().unwrap_or_default();
        if result.is_err() && !detail.is_empty() {
            result = Err(detail);
        }
        result
    })
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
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
    use crate::video_engine::VideoPreviewEngine;
    use open_360_link_protocol::{CameraModel, MockCameraTransport, UvcControlTransport};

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
        engine.set_capture_devices(vec![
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
        ]);
        let connected = vec![a.clone(), b.clone()];
        assert_eq!(engine.capture_device_for(&a, &connected), Some("Link A"));
        assert_eq!(engine.capture_device_for(&b, &connected), Some("Link B"));
        assert!(engine.capture_device_for(&a, &[]).is_none());
        let windows_input = "@device_pnp_usb#vid_2e1a&pid_4c01#xyz";
        let listing = r#"[dshow @ 1] "OBS Camera" (video)
[dshow @ 1]   Alternative name "@device_sw_virtual"
[dshow @ 1] "Insta360 Link" (video)
[dshow @ 1]   Alternative name "@device_pnp_usb#vid_2e1a&pid_4c01#xyz"
[dshow @ 1] "Insta360 Link" (audio)
[dshow @ 1]   Alternative name "@device_pnp_usb#vid_2e1a&pid_4c01#mic""#;
        engine.set_capture_devices(directshow_devices(listing));
        assert!(engine.capture_device_for(&a, &connected).is_none());
        assert_eq!(
            engine.capture_device_for(&a, &[a.clone()]),
            Some(windows_input)
        );
    }

}
