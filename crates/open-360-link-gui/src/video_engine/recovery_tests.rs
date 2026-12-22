use super::*;
use open_360_link_protocol::CameraModel;

const INPUT: &str = "test Link";
const WIDE: Format = Format {
    width: 16,
    height: 8,
    fps: 60,
};

fn preview() -> VideoPreviewEngine {
    let mut engine = VideoPreviewEngine::idle();
    engine.devices.push(CaptureDevice {
        input: INPUT.into(),
        vid: open_360_link_protocol::INSTA360_VENDOR_ID,
        pid: CameraModel::Link.pid(),
        address: None,
    });
    engine.set_capture_format(WIDE.width, WIDE.height, WIDE.fps);
    engine
}

#[test]
fn preview_recovers_on_the_same_input_and_pause_cancels_the_next_retry() {
    let mut engine = preview();
    let (ready, live) = mpsc::channel();
    let (interrupt, next) = mpsc::channel();
    let mut opens = 0;
    engine.start_capture_with(INPUT, move |device, requested, stream| {
        assert_eq!(device.input, INPUT);
        assert_eq!(requested, WIDE);
        opens += 1;
        let pixels = || Pixels::Rgb(vec![255; 16 * 8 * 3]);
        match opens {
            1 => stream.publish(WIDE, pixels()),
            2 | 3 => {} // Another app temporarily holds the device.
            4 => {
                // A stretch of live video between the meeting preview and joining
                // the call earns a fresh retry budget.
                stream.publish_at(WIDE, pixels(), Instant::now() - Duration::from_secs(10));
                stream.publish(WIDE, pixels());
            }
            5 => {
                stream.publish(
                    Format {
                        width: 8,
                        height: 16,
                        fps: 30,
                    },
                    pixels(),
                );
                ready.send(()).unwrap();
                next.recv().unwrap();
            }
            _ => panic!("a paused camera was reopened"),
        }
        Err(CaptureFailure::Interrupted("camera busy".into()))
    });
    live.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(engine.capture_fps(), 30);
    let ctx = Context::default();
    ctx.run_pass(Default::default(), |ctx| {
        let texture = engine
            .render_frame(ctx, &CameraAppState::default())
            .unwrap();
        assert_eq!(texture.resolution(), [8, 16]);
    })
    .drop_without_applying_deltas();
    assert!(engine.latest_frame_from(INPUT));

    interrupt.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(1);
    while engine.has_live_physical_frame() && Instant::now() < deadline {
        std::thread::yield_now();
    }
    assert_eq!(engine.capture_status(), CaptureStatus::Starting);
    assert!(engine.latest_thumbnail().is_none());
    engine.stop_physical_capture();
    engine.worker.take().unwrap().join().unwrap();
    assert_eq!(engine.capture_status(), CaptureStatus::Idle);
}

#[test]
fn preview_reports_failed_opens_and_limits_retries_even_if_a_frame_slips_through() {
    let mut engine = preview();
    for (was_live, permanent, expected_opens) in
        [(false, true, 1), (false, false, 4), (true, true, 1), (true, false, 4)]
    {
        let mut opens = 0;
        engine.start_capture_with(INPUT, move |_, mode, stream| {
            opens += 1;
            assert!(opens <= expected_opens);
            if was_live {
                stream.publish(mode, Pixels::Rgb(vec![0; 16 * 8 * 3]));
            }
            let detail = format!("capture failed on attempt {opens}");
            Err(if permanent {
                CaptureFailure::Fatal(detail)
            } else {
                CaptureFailure::Interrupted(detail)
            })
        });
        engine.worker.take().unwrap().join().unwrap();
        assert_eq!(
            engine.capture_status(),
            CaptureStatus::Failed(format!("capture failed on attempt {expected_opens}"))
        );
        assert!(engine.latest_thumbnail().is_none());
    }
}

#[test]
#[ignore = "requires FFmpeg with libx264 and ffprobe"]
fn recording_survives_a_reconnect_and_finishes_on_a_live_format_change() {
    let dir = tempfile::tempdir().unwrap();
    let mut engine = preview();
    engine.set_capture_format(128, 72, 30);
    let (ready, frame) = mpsc::channel();
    let (release, next) = mpsc::channel();
    let mut first = true;
    engine.start_capture_with(INPUT, move |_, mode, stream| {
        stream.publish(mode, Pixels::Rgb(vec![100; 128 * 72 * 3]));
        ready.send(()).unwrap();
        next.recv().unwrap();
        if first {
            first = false;
            return Err(CaptureFailure::Interrupted("interrupted".into()));
        }
        stream.publish(
            Format {
                width: 72,
                height: 128,
                fps: 30,
            },
            Pixels::Rgb(vec![200; 128 * 72 * 3]),
        );
        ready.send(()).unwrap();
        next.recv().unwrap();
        Ok(())
    });
    frame.recv_timeout(Duration::from_secs(5)).unwrap();
    engine.set_h264_probe_fixture();
    let path = engine
        .start_recording(dir.path(), RecordingCodec::H264)
        .unwrap();
    release.send(()).unwrap();
    frame.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(engine.poll_saved_recording().is_none());
    assert!(engine.is_recording());

    release.send(()).unwrap();
    frame.recv_timeout(Duration::from_secs(5)).unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    let saved = loop {
        if let Some(result) = engine.poll_saved_recording() {
            break result.unwrap();
        }
        assert!(Instant::now() < deadline, "recording did not finish");
        std::thread::sleep(Duration::from_millis(10));
    };
    assert_eq!(saved.path, path);
    assert!(!engine.is_recording());
    assert!(matches!(
        engine.capture_status(),
        CaptureStatus::Live {
            width: 72,
            height: 128,
            ..
        }
    ));
    engine.stop_physical_capture();
    release.send(()).unwrap();
    engine.worker.take().unwrap().join().unwrap();

    let probe = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-count_frames",
            "-show_entries",
            "stream=width,height,nb_read_frames",
            "-of",
            "csv=p=0",
        ])
        .arg(path)
        .output()
        .unwrap();
    assert!(probe.status.success());
    let info = String::from_utf8(probe.stdout).unwrap();
    let count = info
        .trim()
        .strip_prefix("128,72,")
        .unwrap()
        .parse::<usize>()
        .unwrap();
    assert!(count > 1, "recording ended before the resumed frame");
}
