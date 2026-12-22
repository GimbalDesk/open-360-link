use super::{
    microphone::{MicrophoneCapture, MicrophoneTrack, SAMPLE_RATE},
    recording_command, wait_for_process, Frame, MicrophoneStatus, RecordingCodec, RecordingEncoder,
};
use egui::Context;
use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::{mpsc, Arc, Mutex},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const NANOS_PER_SECOND: u128 = Duration::from_secs(1).as_nanos();
const ENCODER_LOG: &str = "encoder.log";

pub(super) struct RecordingInput {
    sender: mpsc::SyncSender<Arc<Frame>>,
    ended_at: Arc<Mutex<Option<Instant>>>,
}

impl RecordingInput {
    pub(super) fn publish(&self, frame: &Arc<Frame>) {
        // A slow encoder must never stall live preview or a capture restart.
        let _ = self.sender.try_send(Arc::clone(frame));
    }
}

impl Drop for RecordingInput {
    fn drop(&mut self) {
        // Set the end time before closing the channel, so drain time is excluded.
        *self.ended_at.lock().unwrap() = Some(Instant::now());
    }
}

fn write_video(
    mut stdin: ChildStdin,
    mut current: Arc<Frame>,
    frames: mpsc::Receiver<Arc<Frame>>,
    started_at: Instant,
    ended_at: Arc<Mutex<Option<Instant>>>,
) -> io::Result<()> {
    let mode = current.mode;
    let scaled =
        |at: Instant| at.saturating_duration_since(started_at).as_nanos() * u128::from(mode.fps);
    let mut slot = 0;
    // The writer owns the conversion buffer. RGB capture never needs to allocate it.
    let mut scratch = Vec::new();
    for frame in frames {
        if frame.mode != mode {
            break;
        }
        let next = (scaled(frame.captured_at) + NANOS_PER_SECOND / 2) / NANOS_PER_SECOND;
        if next < slot {
            continue;
        }
        if next > slot {
            // Hold the most recent image across dropped frames instead of shortening the clip.
            let rgb = current.pixels.rgb(&mut scratch);
            for _ in slot..next {
                stdin.write_all(rgb)?;
            }
            slot = next;
        }
        current = frame;
    }
    let end = ended_at
        .lock()
        .unwrap()
        .map_or(0, |at| scaled(at).div_ceil(NANOS_PER_SECOND));
    let rgb = current.pixels.rgb(&mut scratch);
    for _ in slot..end.max(slot + 1) {
        stdin.write_all(rgb)?;
    }
    stdin.flush()
}

pub struct SavedRecording {
    pub path: PathBuf,
    pub audio_warning: Option<String>,
}

pub(super) struct Recording {
    process: Child,
    writer: JoinHandle<io::Result<()>>,
    staging: tempfile::TempDir,
    path: PathBuf,
    codec: RecordingCodec,
    started_at: Instant,
    microphone: Option<MicrophoneCapture>,
    ffmpeg: fn() -> Command,
}

impl Recording {
    pub(super) fn start(
        first: Arc<Frame>,
        path: PathBuf,
        codec: RecordingCodec,
        encoder: RecordingEncoder,
        microphone: Option<MicrophoneCapture>,
        ffmpeg: fn() -> Command,
    ) -> Result<(Self, RecordingInput), String> {
        let directory = path.parent().expect("recording path has a parent");
        fs::create_dir_all(directory)
            .map_err(|e| format!("Failed to create video directory: {e}"))?;
        let staging = tempfile::tempdir_in(directory)
            .map_err(|e| format!("Could not prepare the recording directory: {e}"))?;
        let log = fs::File::create(staging.path().join(ENCODER_LOG))
            .map_err(|error| format!("Could not prepare the FFmpeg log: {error}"))?;
        let mut process = recording_command(ffmpeg(), first.mode, encoder)
            .arg(staging.path().join("video.mp4"))
            .stdin(Stdio::piped())
            .stderr(log)
            .spawn()
            .map_err(|error| match error.kind() {
                io::ErrorKind::NotFound => format!("FFmpeg was not found. {}", codec.requirement()),
                _ => format!("Could not start the FFmpeg recorder: {error}"),
            })?;
        let stdin = process.stdin.take().expect("FFmpeg stdin was piped");

        let started_at = Instant::now();
        let (sender, frames) = mpsc::sync_channel(2);
        let ended_at = Arc::new(Mutex::new(None));
        let writer_end = Arc::clone(&ended_at);
        let writer =
            thread::spawn(move || write_video(stdin, first, frames, started_at, writer_end));
        Ok((
            Self {
                process,
                writer,
                staging,
                path,
                codec,
                started_at,
                microphone,
                ffmpeg,
            },
            RecordingInput { sender, ended_at },
        ))
    }

    pub(super) fn microphone_status(&self) -> MicrophoneStatus {
        self.microphone
            .as_ref()
            .map_or(MicrophoneStatus::Off, MicrophoneCapture::status)
    }

    pub(super) fn encoder_exited(&mut self) -> bool {
        self.writer.is_finished() || self.process.try_wait().is_ok_and(|status| status.is_some())
    }

    pub(super) fn stop_microphone(&self) {
        if let Some(microphone) = &self.microphone {
            microphone.request_stop();
        }
    }

    #[cfg(test)]
    pub(super) fn started_at(&self) -> Instant {
        self.started_at
    }

    fn finish(mut self) -> Result<SavedRecording, String> {
        let microphone = self.microphone.take().map(MicrophoneCapture::stop);
        let status = wait_for_process(&mut self.process, Duration::from_secs(15))
            .map_err(|e| e.to_string())?;
        let written = self.writer.join();
        if !status.success() {
            let mut diagnostic = Vec::new();
            if let Ok(log) = fs::File::open(self.staging.path().join(ENCODER_LOG)) {
                let _ = log.take(4096).read_to_end(&mut diagnostic);
            }
            let diagnostic = String::from_utf8_lossy(&diagnostic);
            let detail = diagnostic.lines().find(|line| !line.trim().is_empty());
            let message = format!("FFmpeg could not finish the recording. {}", self.codec.requirement());
            return Err(match detail {
                Some(detail) => format!("{message} {detail}"),
                None => message,
            });
        }
        written
            .map_err(|_| "Recording writer stopped.".to_string())?
            .map_err(|e| e.to_string())?;

        let mut video = self.staging.path().join("video.mp4");
        let mut audio_warning = None;
        if let Some(output) = microphone {
            if let Some(track) = output.track {
                let muxed = self.staging.path().join("with-microphone.mp4");
                match mux_microphone(
                    (self.ffmpeg)(),
                    self.codec,
                    self.started_at,
                    &video,
                    &track,
                    &muxed,
                ) {
                    Ok(()) => {
                        video = muxed;
                        audio_warning = output.warning;
                    }
                    Err(error) => {
                        tracing::warn!(%error, "Could not add microphone audio to recording");
                        audio_warning = Some(
                            "Saved without microphone audio. FFmpeg could not add the audio track."
                                .into(),
                        );
                    }
                }
            } else {
                audio_warning = Some(format!(
                    "Saved without microphone audio. {}",
                    output
                        .warning
                        .as_deref()
                        .unwrap_or("The microphone did not deliver audio.")
                ));
            }
        }
        if let Err(error) = fs::rename(&video, &self.path) {
            let _directory = self.staging.keep();
            return Err(format!(
                "Could not move the saved recording: {error}. It is still at {}.",
                video.display()
            ));
        }
        Ok(SavedRecording {
            path: self.path,
            audio_warning,
        })
    }
}

fn mux_microphone(
    mut cmd: Command,
    codec: RecordingCodec,
    started_at: Instant,
    video: &Path,
    track: &MicrophoneTrack,
    output: &Path,
) -> Result<(), String> {
    let samples = |offset: Duration| offset.as_nanos() * u128::from(SAMPLE_RATE) / NANOS_PER_SECOND;
    let align = if track.started_at < started_at {
        let trim = samples(started_at.duration_since(track.started_at));
        format!("atrim=start_sample={trim},asetpts=PTS-STARTPTS,apad")
    } else {
        let delay = samples(track.started_at.duration_since(started_at));
        format!("adelay={delay}S,apad")
    };
    cmd.args(["-nostdin", "-hide_banner", "-loglevel", "error", "-i"])
        .arg(video)
        .args([
            "-f",
            "s16le",
            "-ar",
            &SAMPLE_RATE.to_string(),
            "-ac",
            "1",
            "-i",
        ])
        .arg(track.file.path())
        .args([
            "-map", "0:v:0", "-map", "1:a:0", "-c:v", "copy", "-c:a", "aac", "-af",
        ])
        .arg(align)
        .arg("-shortest");
    if codec == RecordingCodec::Hevc {
        cmd.args(["-tag:v", "hvc1"]);
    }
    let result = cmd.arg(output).output().map_err(|e| e.to_string())?;
    if !result.status.success() {
        return Err(String::from_utf8_lossy(&result.stderr).trim().to_owned());
    }
    Ok(())
}

pub(super) struct RecordingSave {
    result: mpsc::Receiver<Result<SavedRecording, String>>,
    worker: JoinHandle<()>,
}

impl RecordingSave {
    pub(super) fn start(recording: Recording, ctx: Option<Context>) -> Self {
        let (send, result) = mpsc::channel();
        let worker = thread::spawn(move || {
            let _ = send.send(recording.finish());
            if let Some(ctx) = ctx {
                ctx.request_repaint();
            }
        });
        Self { result, worker }
    }

    pub(super) fn poll(&self) -> Option<Result<SavedRecording, String>> {
        match self.result.try_recv() {
            Ok(result) => Some(result),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => {
                Some(Err("Recording save stopped unexpectedly.".into()))
            }
        }
    }

    pub(super) fn finish_on_exit(self) {
        let _ = self.worker.join();
    }
}
