# Desktop preview and capture performance

At 4K with Warm and 50% skin retouching, the median CPU time to prepare a new preview texture fell from **36.23 ms to 6.81 ms**. A 30 fps stream allows 33.33 ms per frame for all work. With effects off, the same step took about 1.7 ms in both versions.

This comparison covers [`81ff11d`](https://github.com/GimbalDesk/open-360-link/commit/81ff11de36088f4f8ed6c19ec9403add53bd7595) through `3ab7c3a` on 22 December 2026. A separate [control latency investigation](control-performance.md) covers USB requests, delayed gimbal stops and idle compact controls.

## Preview

The [preview renderer](../crates/open-360-link-gui/src/video_engine.rs) reuses the texture when the frame and effective settings match. For new frames, `Pixels::color_image` unpacks BGRA or RGB and applies effects in one pass. Disabled retouching and intensity zero take the same path. The [original Link](../crates/open-360-link-gui/src/right_panel.rs#L885-L924) uses software color filters. Other models can still use software skin retouching.

Median milliseconds per new BGRA frame, with the 95th percentile in parentheses.

| Preview setting | 1080p before | 1080p after | 4K before | 4K after |
| --- | ---: | ---: | ---: | ---: |
| Effects off | 1.04 (1.37) | 1.02 (1.30) | 1.68 (1.99) | 1.69 (1.92) |
| Retouching enabled at 0% | 5.90 (6.89) | 1.14 (1.42) | 20.19 (23.10) | 1.69 (1.98) |
| Retouching at 50% | 7.22 (8.36) | 2.38 (2.94) | 25.65 (29.35) | 6.73 (7.68) |
| Warm | 8.68 (10.23) | 2.29 (2.68) | 31.80 (36.31) | 6.19 (7.10) |
| Warm and 50% retouching | 9.73 (11.46) | 2.44 (3.01) | 36.23 (41.68) | 6.81 (7.93) |
| Vintage 1 | 10.85 (12.59) | 8.30 (9.51) | 40.57 (45.79) | 30.08 (34.13) |

Seven filters act on each channel independently. `PreviewEffects` computes two 256-entry tables per frame with the original float math and rounding. The second includes retouching. Select it on the original bytes when intensity is positive, red ≥ 82, green > blue and red minus green is 11–81 inclusive. Vintage 1 mixes channels, so it still uses per-pixel arithmetic. Its 4K p95 exceeds the 30 fps interval before GPU work.

The original and new paths matched for every one of the 16,777,216 RGB triples in opaque BGRA for all eight filters and no filter at 0%, 37%, 50% and 100% retouching. The [headless preview and photo scenario](../crates/open-360-link-gui/src/video_engine.rs) checks held frames, thumbnails, screenshots and model restrictions. A 1080p RGB fixture on the same Mac took 9.57 → 2.46 ms with Warm and 50% retouching.

## Recording

The [macOS capture callback](../crates/open-360-link-gui/src/video_engine/macos.rs) delivers BGRA. The [writer](../crates/open-360-link-gui/src/video_engine/recording.rs#L38-L78) reuses one RGB24 buffer, preserving the bounded queue and the frame timestamps. [Windows and Linux](../crates/open-360-link-gui/src/video_engine/ffmpeg_capture.rs) already supply RGB that the writer borrows. The original and new conversions produced identical bytes on both fixtures.

| Work measured | Before, median | After, median |
| --- | ---: | ---: |
| Convert one 1080p frame | 1.76 ms | 0.23 ms |
| Convert one 4K frame | 6.86 ms | 0.95 ms |
| Encode 60 frames at 1080p, H.264 | 244 ms | 186 ms |
| Encode 30 frames at 4K, H.264 | 382 ms | 276 ms |

The encoding benchmark ran as fast as possible through the app’s FFmpeg command. It includes process startup, conversion, pipe writes and encoding. It excludes capture pacing, the frame queue and audio. Short runs are sensitive to scheduling, especially at 1080p where the slowest new clip took 472 ms versus 405 ms before. The separate [recording scenario](recording.md#developer-verification) decodes red frames held through a stall and the subsequent blue frame, and checks audio and microphone denial.

## Screenshots

The [shutter button](../crates/open-360-link-gui/src/workspace.rs) queues one [background save](../crates/open-360-link-gui/src/video_engine/save.rs) at a time. It keeps the frame, effective settings and folder from the click. A matching rendered image can supply filtered pixels. The worker otherwise processes the captured frame. The UI reports success after the write finishes and waits for pending saves when closing.

In ten 4K saves with 50% retouching, the median time to **queue** the save was 0.013 ms. The earlier synchronous benchmark spent 42.33 ms on the UI thread through file creation. The new timing stops when control returns to the UI. PNG compression and disk I/O continue afterward.

## Measurement method

- Apple M4 Pro, macOS 15.7.1, Rust 1.99.1, FFmpeg 9.0.2, [release profile](../Cargo.toml#L31-L35). A temporary build included the original pixel routines alongside the implementation. Inputs were integer gradients with `R = x/8 + y/16`, `G = y/5 + x/16`, `B = x/9 + y/11` modulo 256 and opaque alpha.
- Publish a fresh frame before each timed `render_frame` call inside an egui pass. Discard texture deltas afterward. Rotate case order, discard five warmups and collect 60 samples per case. The timing excludes camera delivery, GPU upload and presentation.
- Alternate the gradient and a copy shifted by 12 rows for H.264. Alternate implementations, discard one warmup each and time six clips each through FFmpeg exit. FFprobe decoded the expected frame count in every clip. Check screenshot dimensions outside the timer.
- For real devices, measure capture-to-display age, dropped and repeated frames, CPU, peak memory and power at 1080p60 and 4K30. Include effects off, retouching on, and concurrent recording. Measure first frame and control readiness separately. The [published startup timings](development.md#macos-time-to-first-live-frame) used an older build.
