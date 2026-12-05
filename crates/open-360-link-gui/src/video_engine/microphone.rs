use crate::state::MicrophoneSource;
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Mutex,
    },
    time::{Duration, Instant},
};

pub(super) const SAMPLE_RATE: u32 = 48_000;

#[derive(Clone, Debug, PartialEq)]
pub enum MicrophoneStatus {
    Off,
    Starting,
    Ready(String),
    Active(f32),
    Unavailable(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MicrophoneDevice {
    pub uid: String,
    pub name: String,
}

#[cfg(target_os = "macos")]
pub(super) use native::{microphone_devices, microphone_permission, resolve_microphone};

#[cfg(not(target_os = "macos"))]
const UNSUPPORTED: &str = "Microphone recording is available on macOS.";

#[cfg(not(target_os = "macos"))]
pub(super) fn microphone_devices() -> Vec<MicrophoneDevice> {
    Vec::new()
}

#[cfg(not(target_os = "macos"))]
pub(super) fn microphone_permission(_request: bool) -> Result<(), String> {
    Err(UNSUPPORTED.into())
}

#[cfg(not(target_os = "macos"))]
pub(super) fn resolve_microphone(
    _source: &MicrophoneSource,
    _camera_uid: Option<&str>,
) -> Result<MicrophoneDevice, String> {
    Err(UNSUPPORTED.into())
}

pub(super) struct MicrophoneTrack {
    pub(super) file: tempfile::NamedTempFile,
    pub(super) started_at: Instant,
}

#[derive(Default)]
pub(super) struct MicrophoneOutput {
    pub(super) track: Option<MicrophoneTrack>,
    pub(super) warning: Option<String>,
}

pub(super) struct MicrophoneCapture {
    shared: Arc<State>,
    result: mpsc::Receiver<MicrophoneOutput>,
}

struct State {
    stopped: AtomicBool,
    status: Mutex<MicrophoneStatus>,
}

impl MicrophoneCapture {
    #[cfg(target_os = "macos")]
    pub(super) fn start(device: MicrophoneDevice) -> Self {
        let shared = Arc::new(State {
            stopped: AtomicBool::new(false),
            status: Mutex::new(MicrophoneStatus::Starting),
        });
        let (send, result) = mpsc::channel();
        let capture_state = Arc::clone(&shared);
        std::thread::spawn(move || {
            let output = native::capture(&capture_state, &device);
            if let Some(reason) = &output.warning {
                *capture_state.status.lock().unwrap() =
                    MicrophoneStatus::Unavailable(reason.clone());
            }
            let _ = send.send(output);
        });
        Self { shared, result }
    }

    #[cfg(not(target_os = "macos"))]
    pub(super) fn start(_device: MicrophoneDevice) -> Self {
        Self::unavailable(UNSUPPORTED.into())
    }

    pub(super) fn unavailable(reason: String) -> Self {
        Self::ready(MicrophoneOutput {
            warning: Some(reason),
            ..Default::default()
        })
    }

    fn ready(output: MicrophoneOutput) -> Self {
        let status = match &output.warning {
            Some(reason) => MicrophoneStatus::Unavailable(reason.clone()),
            None => MicrophoneStatus::Active(0.5),
        };
        let shared = Arc::new(State {
            stopped: AtomicBool::new(false),
            status: Mutex::new(status),
        });
        let (send, result) = mpsc::channel();
        let _ = send.send(output);
        Self { shared, result }
    }

    #[cfg(test)]
    pub(super) fn synthetic(track: MicrophoneTrack) -> Self {
        Self::ready(MicrophoneOutput {
            track: Some(track),
            warning: None,
        })
    }

    #[cfg(test)]
    pub(super) fn synthetic_unavailable(reason: &str) -> Self {
        Self::unavailable(reason.into())
    }

    pub(super) fn status(&self) -> MicrophoneStatus {
        self.shared.status.lock().unwrap().clone()
    }

    pub(super) fn request_stop(&self) {
        self.shared.stopped.store(true, Ordering::Release);
    }

    pub(super) fn stop(self) -> MicrophoneOutput {
        self.request_stop();
        self.result
            .recv_timeout(Duration::from_secs(2))
            .unwrap_or_else(|_| MicrophoneOutput {
                warning: Some("Microphone capture did not finish.".into()),
                ..Default::default()
            })
    }
}

impl Drop for MicrophoneCapture {
    fn drop(&mut self) {
        self.request_stop();
    }
}

#[cfg(target_os = "macos")]
mod native {
    use super::{
        MicrophoneDevice, MicrophoneOutput, MicrophoneSource, MicrophoneStatus, MicrophoneTrack,
        State, SAMPLE_RATE,
    };
    use std::{
        ffi::{c_char, c_void, CStr, CString},
        io::{self, BufWriter, Write},
        sync::{atomic::Ordering, Mutex},
        time::{Duration, Instant},
    };

    type DeviceCallback = extern "C" fn(*mut c_void, *const c_char, *const c_char);

    extern "C" {
        fn link_av_microphone_permission(request: bool, error: *mut c_char, capacity: usize);
        fn link_av_list_microphones(context: *mut c_void, found: DeviceCallback);
        fn link_av_resolve_microphone(
            camera_uid: *const c_char,
            manual_uid: *const c_char,
            context: *mut c_void,
            found: DeviceCallback,
            error: *mut c_char,
            capacity: usize,
        );
        fn link_av_microphone(
            uid: *const c_char,
            context: *mut c_void,
            sample_rate: u32,
            stopped: extern "C" fn(*mut c_void) -> bool,
            samples: extern "C" fn(*mut c_void, *const u8, usize, i64, u64) -> bool,
            error: *mut c_char,
            capacity: usize,
        );
    }

    fn reported_error(error: &[c_char]) -> Option<String> {
        // The buffer starts with zeros and the native error writer uses snprintf.
        let error = unsafe { CStr::from_ptr(error.as_ptr()) };
        (!error.to_bytes().is_empty()).then(|| error.to_string_lossy().into_owned())
    }

    extern "C" fn found(context: *mut c_void, uid: *const c_char, name: *const c_char) {
        if uid.is_null() || name.is_null() {
            return;
        }
        // The native operations invoke this callback synchronously with live UTF-8 strings.
        let devices = unsafe { &mut *context.cast::<Vec<MicrophoneDevice>>() };
        let uid = unsafe { CStr::from_ptr(uid) }
            .to_string_lossy()
            .into_owned();
        let name = unsafe { CStr::from_ptr(name) }
            .to_string_lossy()
            .into_owned();
        devices.push(MicrophoneDevice { uid, name });
    }

    pub(in crate::video_engine) fn microphone_permission(request: bool) -> Result<(), String> {
        let mut error = [0; 512];
        unsafe { link_av_microphone_permission(request, error.as_mut_ptr(), error.len()) };
        reported_error(&error).map_or(Ok(()), Err)
    }

    pub(in crate::video_engine) fn microphone_devices() -> Vec<MicrophoneDevice> {
        let mut devices: Vec<MicrophoneDevice> = Vec::new();
        unsafe {
            link_av_list_microphones((&mut devices as *mut Vec<MicrophoneDevice>).cast(), found)
        };
        devices.sort_by(|a, b| (&a.name, &a.uid).cmp(&(&b.name, &b.uid)));
        devices
    }

    pub(in crate::video_engine) fn resolve_microphone(
        source: &MicrophoneSource,
        camera_uid: Option<&str>,
    ) -> Result<MicrophoneDevice, String> {
        let (camera, manual) = match source {
            MicrophoneSource::Camera => (
                Some(camera_uid.ok_or("Connect a camera to use its microphone.")?),
                None,
            ),
            MicrophoneSource::SystemDefault => (None, None),
            MicrophoneSource::Manual(uid) if uid.is_empty() => {
                return Err("Select a microphone in App settings.".into());
            }
            MicrophoneSource::Manual(uid) => (None, Some(uid.as_str())),
        };
        let camera = camera
            .map(CString::new)
            .transpose()
            .map_err(|e| e.to_string())?;
        let manual = manual
            .map(CString::new)
            .transpose()
            .map_err(|e| e.to_string())?;
        let mut error = [0; 512];
        let mut device = Vec::new();
        unsafe {
            link_av_resolve_microphone(
                camera.as_ref().map_or(std::ptr::null(), |uid| uid.as_ptr()),
                manual.as_ref().map_or(std::ptr::null(), |uid| uid.as_ptr()),
                (&mut device as *mut Vec<MicrophoneDevice>).cast(),
                found,
                error.as_mut_ptr(),
                error.len(),
            );
        }
        device.pop().ok_or_else(|| {
            reported_error(&error).unwrap_or_else(|| "No microphone is available.".into())
        })
    }

    struct Audio {
        file: BufWriter<tempfile::NamedTempFile>,
        first_sample: Option<(i64, Instant)>,
        written: u64,
        error: Option<String>,
    }

    impl Audio {
        fn write(&mut self, pcm: &[u8], timestamp_ns: i64, start: Instant) -> io::Result<()> {
            let (first_stamp, first_start) =
                *self.first_sample.get_or_insert((timestamp_ns, start));
            let elapsed = start.saturating_duration_since(first_start);
            let estimated_offset =
                (elapsed.as_nanos() * u128::from(SAMPLE_RATE) / 1_000_000_000) as u64;
            let offset = if first_stamp == i64::MIN || timestamp_ns == i64::MIN {
                estimated_offset
            } else {
                let offset = (i128::from(timestamp_ns.saturating_sub(first_stamp))
                    * i128::from(SAMPLE_RATE)
                    / 1_000_000_000)
                    .max(0) as u64;
                if offset.abs_diff(estimated_offset) > u64::from(SAMPLE_RATE) * 2 {
                    estimated_offset
                } else {
                    offset
                }
            };
            // Tolerate small clock jitter. Keep real gaps on the timeline.
            let tolerance = u64::from(SAMPLE_RATE) / 200;
            let gap = offset.saturating_sub(self.written);
            if gap > tolerance {
                let zeros = [0; 4096];
                let mut bytes = gap * 2;
                while bytes > 0 {
                    let chunk = bytes.min(zeros.len() as u64) as usize;
                    self.file.write_all(&zeros[..chunk])?;
                    bytes -= chunk as u64;
                }
                self.written += gap;
            }
            let overlap = self.written.saturating_sub(offset);
            let skip = if overlap > tolerance {
                (pcm.len() / 2).min(overlap as usize)
            } else {
                0
            };
            let bytes = &pcm[skip * 2..];
            self.file.write_all(bytes)?;
            self.written += (bytes.len() / 2) as u64;
            Ok(())
        }
    }

    struct Callback<'a> {
        state: &'a State,
        audio: Mutex<Audio>,
    }

    extern "C" fn stopped(context: *mut c_void) -> bool {
        let callback = unsafe { &*context.cast::<Callback<'_>>() };
        callback.state.stopped.load(Ordering::Acquire)
    }

    extern "C" fn samples(
        context: *mut c_void,
        pcm: *const u8,
        count: usize,
        timestamp_ns: i64,
        age_ns: u64,
    ) -> bool {
        let callback = unsafe { &*context.cast::<Callback<'_>>() };
        if pcm.is_null() || count == 0 || count > SAMPLE_RATE as usize {
            return false;
        }
        // The delegate owns count complete little-endian 16-bit samples through this call.
        let pcm = unsafe { std::slice::from_raw_parts(pcm, count * 2) };
        let now = Instant::now();
        let start = now.checked_sub(Duration::from_nanos(age_ns)).unwrap_or(now);
        let mut audio = callback.audio.lock().unwrap();
        if let Err(error) = audio.write(pcm, timestamp_ns, start) {
            audio.error = Some(format!("Could not save microphone audio: {error}"));
            return false;
        }
        let power = pcm
            .chunks_exact(2)
            .map(|sample| (f32::from(i16::from_le_bytes([sample[0], sample[1]])) / 32768.0).powi(2))
            .sum::<f32>();
        let db = 10.0 * (power / count as f32).log10();
        let level = ((db + 55.0) / 50.0).clamp(0.0, 1.0);
        *callback.state.status.lock().unwrap() = MicrophoneStatus::Active(level);
        true
    }

    pub(super) fn capture(state: &State, device: &MicrophoneDevice) -> MicrophoneOutput {
        let Ok(uid) = CString::new(device.uid.as_str()) else {
            return MicrophoneOutput {
                warning: Some("The selected microphone has an invalid device ID.".into()),
                ..Default::default()
            };
        };
        let file = match tempfile::NamedTempFile::new() {
            Ok(file) => file,
            Err(error) => {
                return MicrophoneOutput {
                    warning: Some(format!("Could not prepare microphone audio: {error}")),
                    ..Default::default()
                };
            }
        };
        let callback = Callback {
            state,
            audio: Mutex::new(Audio {
                file: BufWriter::new(file),
                first_sample: None,
                written: 0,
                error: None,
            }),
        };
        let mut error = [0; 512];
        // The native capture drains its delegate queue before returning.
        unsafe {
            link_av_microphone(
                uid.as_ptr(),
                (&callback as *const Callback<'_>).cast_mut().cast(),
                SAMPLE_RATE,
                stopped,
                samples,
                error.as_mut_ptr(),
                error.len(),
            );
        }
        let audio = callback.audio.into_inner().unwrap();
        let warning = audio.error.or_else(|| reported_error(&error));
        if let Some((_, started_at)) = audio.first_sample.filter(|_| audio.written > 0) {
            match audio.file.into_inner() {
                Ok(file) => MicrophoneOutput {
                    track: Some(MicrophoneTrack { file, started_at }),
                    warning,
                },
                Err(error) => MicrophoneOutput {
                    warning: Some(format!("Could not save microphone audio: {error}")),
                    ..Default::default()
                },
            }
        } else {
            MicrophoneOutput {
                warning: warning.or_else(|| Some("The microphone sent no audio.".into())),
                ..Default::default()
            }
        }
    }
}
