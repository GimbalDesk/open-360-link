use super::CaptureDevice;
use std::io::{BufRead, Read};

#[cfg(any(target_os = "linux", target_os = "windows"))]
use super::{ffmpeg_command, Format, Pixels, Stream};
#[cfg(any(target_os = "linux", target_os = "windows"))]
use std::{
    io::BufReader,
    process::Stdio,
    sync::Mutex,
    time::{Duration, Instant},
};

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
    let mut legacy_video_section = false;
    for line in list.lines() {
        if line.contains("DirectShow video devices") {
            legacy_video_section = true;
            continue;
        }
        if line.contains("DirectShow audio devices") {
            legacy_video_section = false;
            video = false;
            continue;
        }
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
            video = legacy_video_section || line.trim_end().ends_with("(video)");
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
        #[cfg(target_os = "linux")]
        let input_options: &[&[&str]] = &[&["-input_format", "mjpeg"], &[]];
        #[cfg(target_os = "windows")]
        let input_options: &[&[&str]] = &[&[]];
        for options in input_options {
            if stream.stopped() {
                return Ok(());
            }
            *stream.state.lock().unwrap() = (super::CaptureStatus::Starting, None);
            match attempt(device, mode, stream, options) {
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
    device: &CaptureDevice,
    mode: Format,
    stream: &Stream,
    input_options: &[&str],
) -> Result<(), String> {
    let mut cmd = ffmpeg_command();
    cmd.args(["-hide_banner", "-loglevel", "info", "-nostats", "-nostdin"]);
    #[cfg(target_os = "linux")]
    {
        // Hold the device node open across the sysfs check and into FFmpeg so a
        // USB unplug/replug cannot redirect the stream to a recycled /dev/videoN.
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&device.input)
            .map_err(|e| format!("Cannot open the selected Link: {e}"))?;
        if !devices().contains(device) {
            return Err("The selected Link was disconnected.".into());
        }
        cmd.stdin(file).args(["-f", "v4l2"]);
    }
    #[cfg(target_os = "windows")]
    cmd.stdin(Stdio::null()).args(["-f", "dshow"]);
    cmd.args(input_options);
    cmd.args([
        "-framerate",
        &mode.fps.to_string(),
        "-video_size",
        &format!("{}x{}", mode.width, mode.height),
    ]);
    #[cfg(target_os = "windows")]
    let input = format!("video={}", device.input);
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
    #[test]
    fn dshow_uses_physical_video_device_paths() {
        let dshow = r#"[dshow @ 1] "OBS Camera" (video)
[dshow @ 1]   Alternative name "@device_sw_virtual"
[dshow @ 1] "Insta360 Link" (video)
[dshow @ 1]   Alternative name "@device_pnp_usb#vid_2e1a&pid_4c01#xyz"
[dshow @ 1] "Insta360 Link" (audio)
[dshow @ 1]   Alternative name "@device_pnp_usb#vid_2e1a&pid_4c01#mic""#;
        let devices = directshow_devices(dshow);
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].pid, 0x4c01);
        assert!(devices[0].input.ends_with("xyz"));
    }
    #[test]
    fn reads_dimensions_and_rate_from_stream() {
        let mut ppm = &b"P6\n1920 1080\n255\n"[..];
        assert_eq!(frame_header(&mut ppm), Ok((1920, 1080)));
        assert_eq!(
            stream_fps("Stream #0: Video: mjpeg, 1920x1080, 59.94 fps, 60 tbr"),
            Some(60)
        );
    }
}
