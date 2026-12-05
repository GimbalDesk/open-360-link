use super::{Audio, MicrophoneDevice, MicrophoneOutput, MicrophoneSource, State, SAMPLE_RATE};
use crate::video_engine::wait_for_process;
use serde::Deserialize;
use serde_json::Value;
use std::{
    collections::HashMap,
    io::{self, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    thread,
    time::{Duration, Instant},
};

const INSTALL_TOOLS: &str =
    "Install the PulseAudio client tools (pactl and parec) to record microphone audio.";

#[derive(Deserialize)]
struct Source {
    name: String,
    description: String,
    monitor_source: Option<String>,
    #[serde(default)]
    properties: HashMap<String, Value>,
}

impl Source {
    fn device(self) -> MicrophoneDevice {
        MicrophoneDevice {
            uid: self.name,
            name: self.description,
        }
    }

    fn usb_device(&self) -> Option<PathBuf> {
        if let Some(device) = self
            .properties
            .get("sysfs.path")
            .and_then(Value::as_str)
            .and_then(|path| path.strip_prefix("/devices/"))
            .and_then(|path| usb_device(&Path::new("/sys/devices").join(path)))
        {
            return Some(device);
        }
        // PulseAudio and PipeWire expose the capture card under different keys.
        ["alsa.card", "api.alsa.pcm.card", "api.alsa.card"]
            .iter()
            .filter_map(|key| self.properties.get(*key))
            .filter_map(|card| card.as_u64().or_else(|| card.as_str()?.parse().ok()))
            .find_map(|card| {
                usb_device(&Path::new("/sys/class/sound").join(format!("card{card}/device")))
            })
    }
}

fn usb_device(path: &Path) -> Option<PathBuf> {
    let path = path.canonicalize().ok()?;
    path.ancestors()
        .find(|path| path.join("idVendor").is_file() && path.join("idProduct").is_file())
        .map(Path::to_owned)
}

fn camera_usb(uid: &str) -> Option<PathBuf> {
    let node = uid.strip_prefix("/dev/video")?;
    if node.is_empty() || !node.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    usb_device(&Path::new("/sys/class/video4linux").join(format!("video{node}/device")))
}

fn spawn_error(error: io::Error) -> String {
    if error.kind() == io::ErrorKind::NotFound {
        INSTALL_TOOLS.into()
    } else {
        format!("Could not start the Linux audio tools. {error}")
    }
}

fn command_output(tool: &str, args: &[&str]) -> Result<String, String> {
    let read_error = |error| format!("Could not read the microphone list. {error}");
    // Redirect output so a long device list cannot fill a pipe during the bounded wait.
    let mut output = tempfile::tempfile().map_err(read_error)?;
    let mut child = Command::new(tool)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::from(output.try_clone().map_err(read_error)?))
        .stderr(Stdio::null())
        .spawn()
        .map_err(spawn_error)?;
    let status = wait_for_process(&mut child, Duration::from_secs(2)).map_err(read_error)?;
    if !status.success() {
        return Err("Could not reach the PulseAudio or PipeWire audio server.".into());
    }
    output.seek(SeekFrom::Start(0)).map_err(read_error)?;
    let mut text = String::new();
    output
        .take(1024 * 1024)
        .read_to_string(&mut text)
        .map_err(read_error)?;
    Ok(text)
}

fn sources() -> Result<Vec<Source>, String> {
    let list = command_output("pactl", &["-f", "json", "list", "sources"])?;
    let mut sources: Vec<Source> = serde_json::from_str(&list)
        .map_err(|error| format!("Could not read the Linux microphone list. {error}"))?;
    sources.retain(|source| {
        !source.name.ends_with(".monitor")
            && source
                .monitor_source
                .as_deref()
                .is_none_or(|sink| matches!(sink, "" | "n/a"))
            && source
                .properties
                .get("device.class")
                .and_then(Value::as_str)
                != Some("monitor")
    });
    Ok(sources)
}

pub(in crate::video_engine) fn microphone_devices() -> Vec<MicrophoneDevice> {
    let mut devices: Vec<_> = sources()
        .unwrap_or_default()
        .into_iter()
        .map(Source::device)
        .collect();
    devices.sort_by(|a, b| (&a.name, &a.uid).cmp(&(&b.name, &b.uid)));
    devices
}

pub(in crate::video_engine) fn microphone_permission(_request: bool) -> Result<(), String> {
    command_output("parec", &["--version"])?;
    command_output("pactl", &["info"])?;
    Ok(())
}

pub(in crate::video_engine) fn resolve_microphone(
    source: &MicrophoneSource,
    camera_uid: Option<&str>,
) -> Result<MicrophoneDevice, String> {
    let sources = sources()?;
    let device = match source {
        MicrophoneSource::Camera => {
            let usb = camera_uid.and_then(camera_usb)
                .ok_or("The selected camera's USB device could not be identified. Choose a microphone in App settings.")?;
            let mut matching = sources
                .into_iter()
                .filter(|source| source.usb_device().as_ref() == Some(&usb));
            let source = matching.next().ok_or(
                "This camera has no available microphone. Choose another input in App settings.",
            )?;
            if matching.next().is_some() {
                return Err("Multiple microphones match this camera. Select one manually.".into());
            }
            source
        }
        MicrophoneSource::SystemDefault => {
            let default = command_output("pactl", &["get-default-source"])?;
            sources
                .into_iter()
                .find(|source| source.name == default.trim_end())
                .ok_or("No default microphone is available. Check Linux sound settings.")?
        }
        MicrophoneSource::Manual(uid) => sources
            .into_iter()
            .find(|source| source.name == *uid)
            .ok_or(
                "The selected microphone is disconnected. Choose another input in App settings.",
            )?,
    };
    Ok(device.device())
}

pub(super) fn capture(state: &State, device: &MicrophoneDevice) -> MicrophoneOutput {
    const PACKET: Duration = Duration::from_millis(20);
    const PACKET_BYTES: usize = SAMPLE_RATE as usize / 50 * 2;

    let mut audio = match Audio::new() {
        Ok(audio) => audio,
        Err(error) => {
            return MicrophoneOutput {
                warning: Some(format!("Could not prepare microphone audio. {error}")),
                ..Default::default()
            }
        }
    };
    if state.stopped.load(Ordering::Acquire) {
        return audio.finish(None);
    }
    let mut child = match Command::new("parec")
        .args([
            "--raw",
            "--verbose",
            "--format=s16le",
            "--channels=1",
            "--latency-msec=20",
            "--client-name=Open 360 Link",
            "--property=node.dont-reconnect=true",
            "--property=node.dont-fallback=true",
        ])
        .arg(format!("--rate={SAMPLE_RATE}"))
        .arg(format!("--device={}", device.uid))
        // The stream-move message must arrive unlocalized on the child pipe.
        .env("LC_ALL", "C")
        .env_remove("PULSE_LOG_SYSLOG")
        .env_remove("PULSE_LOG_JOURNAL")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(child) => child,
        Err(error) => return audio.finish(Some(spawn_error(error))),
    };
    let mut stdout = child.stdout.take().unwrap();
    let mut stderr = child.stderr.take().unwrap();
    let moved = Arc::new(AtomicBool::new(false));
    let observer = Arc::clone(&moved);
    let events = thread::spawn(move || {
        const MOVE: &[u8] = b"Stream moved to device ";
        let mut bytes = [0; 1024];
        let mut carry = 0;
        while let Ok(count) = stderr.read(&mut bytes[carry..]) {
            if count == 0 {
                break;
            }
            let end = carry + count;
            if bytes[..end]
                .windows(MOVE.len())
                .any(|window| window == MOVE)
            {
                observer.store(true, Ordering::Release);
                break;
            }
            carry = end.min(MOVE.len() - 1);
            bytes.copy_within(end - carry..end, 0);
        }
    });
    let (send, receive) = mpsc::sync_channel(4);
    let reader = thread::spawn(move || loop {
        let mut bytes = [0; PACKET_BYTES];
        if stdout.read_exact(&mut bytes).is_err() || send.send((bytes, Instant::now())).is_err() {
            break;
        }
    });
    let mut last_packet = Instant::now();
    let mut first_sample = None;
    let mut offset = Duration::ZERO;
    let warning = loop {
        if state.stopped.load(Ordering::Acquire) || moved.load(Ordering::Acquire) {
            break None;
        }
        match receive.recv_timeout(Duration::from_millis(50)) {
            Ok((pcm, received)) => {
                last_packet = received;
                // parec emits contiguous PCM. Packet arrival jitter must not drop or insert samples.
                let origin =
                    *first_sample.get_or_insert(received.checked_sub(PACKET).unwrap_or(received));
                let timestamp_ns = i64::try_from(offset.as_nanos()).unwrap_or(i64::MAX);
                if let Err(error) =
                    state.write_audio(&mut audio, &pcm, timestamp_ns, origin + offset)
                {
                    break Some(format!("Could not save microphone audio. {error}"));
                }
                offset += PACKET;
            }
            Err(mpsc::RecvTimeoutError::Timeout)
                if last_packet.elapsed() < Duration::from_secs(2) => {}
            Err(_) => {
                break Some(
                    "The microphone stopped sending audio. Check Linux sound settings.".into(),
                )
            }
        }
    };
    drop(receive);
    let _ = child.kill();
    let _ = child.wait();
    let _ = reader.join();
    let _ = events.join();
    if moved.load(Ordering::Acquire) {
        // PulseAudio can move a stream. The CLI cannot delimit which input produced each sample.
        return MicrophoneOutput {
            warning: Some(
                "The selected microphone changed during recording. Its audio was omitted.".into(),
            ),
            ..Default::default()
        };
    }
    audio.finish(warning)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::video_engine::{microphone::MicrophoneCapture, MicrophoneStatus};

    fn pulse_list(kind: &str) -> Vec<Value> {
        serde_json::from_str(&command_output("pactl", &["-f", "json", "list", kind]).unwrap())
            .unwrap()
    }

    fn assert_saved_pcm(capture: MicrophoneCapture) {
        let output = capture.stop();
        assert!(output.warning.is_none(), "{:?}", output.warning);
        let track = output.track.unwrap();
        assert!(track.file.as_file().metadata().unwrap().len() >= u64::from(SAMPLE_RATE) / 50 * 2);
    }

    #[test]
    #[ignore = "requires a PulseAudio server with open360_default and open360_manual synthetic sources"]
    fn linux_microphone_captures_the_selected_pulse_input() {
        microphone_permission(false).unwrap();
        let devices = microphone_devices();
        assert!(devices
            .iter()
            .all(|device| !device.uid.ends_with(".monitor")));
        let default = resolve_microphone(&MicrophoneSource::SystemDefault, None).unwrap();
        assert_eq!(default.uid, "open360_default");
        let selected =
            resolve_microphone(&MicrophoneSource::Manual("open360_manual".into()), None).unwrap();
        assert_eq!(selected.uid, "open360_manual");
        assert!(devices.contains(&selected));
        assert!(
            resolve_microphone(&MicrophoneSource::Manual("open360_missing".into()), None).is_err()
        );

        let start = |input: &MicrophoneDevice| {
            let source_index = pulse_list("sources")
                .into_iter()
                .find(|source| source["name"] == input.uid)
                .unwrap()["index"]
                .as_u64()
                .unwrap();
            let capture = MicrophoneCapture::start(input.clone());
            let deadline = Instant::now() + Duration::from_secs(3);
            loop {
                match capture.status() {
                    MicrophoneStatus::Active(_) => break,
                    MicrophoneStatus::Unavailable(reason) => panic!("{reason}"),
                    _ if Instant::now() < deadline => thread::sleep(Duration::from_millis(20)),
                    _ => panic!("Synthetic microphone {} did not start in time", input.uid),
                }
            }
            let stream = pulse_list("source-outputs")
                .into_iter()
                .find(|stream| stream["properties"]["application.name"] == "Open 360 Link")
                .unwrap();
            assert_eq!(stream["source"].as_u64(), Some(source_index));
            (capture, stream["index"].as_u64().unwrap(), source_index)
        };

        for input in [&default, &selected] {
            let (capture, _, _) = start(input);
            assert_saved_pcm(capture);
        }

        let info: Value =
            serde_json::from_str(&command_output("pactl", &["-f", "json", "info"]).unwrap())
                .unwrap();
        let pipewire = info["server_name"]
            .as_str()
            .unwrap()
            .contains(" (on PipeWire ");
        let (capture, stream, source) = start(&selected);
        let moved = Command::new("pactl")
            .args(["move-source-output", &stream.to_string(), "open360_default"])
            .env("LC_ALL", "C")
            .output()
            .unwrap();
        let error = String::from_utf8_lossy(&moved.stderr);
        if pipewire {
            // PipeWire rejects a move of a node with node.dont-reconnect=true.
            assert!(!moved.status.success(), "PipeWire moved a pinned stream");
            assert!(
                error.contains("Invalid argument"),
                "Unexpected move error: {error}"
            );
            let stream = pulse_list("source-outputs")
                .into_iter()
                .find(|entry| entry["index"].as_u64() == Some(stream))
                .expect("PipeWire closed the pinned stream");
            assert_eq!(stream["source"].as_u64(), Some(source));
            assert!(matches!(capture.status(), MicrophoneStatus::Active(_)));
            assert_saved_pcm(capture);
            return;
        }

        assert!(
            moved.status.success(),
            "PulseAudio could not move the stream: {error}"
        );
        let deadline = Instant::now() + Duration::from_secs(3);
        while !matches!(capture.status(), MicrophoneStatus::Unavailable(_)) {
            assert!(
                Instant::now() < deadline,
                "Audio continued after the source moved"
            );
            thread::sleep(Duration::from_millis(20));
        }
        let output = capture.stop();
        assert!(output.track.is_none());
        assert!(output.warning.unwrap().contains("changed during recording"));
    }
}
