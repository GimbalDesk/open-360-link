# Video recording

With a live camera preview, click **Record video** and then **Stop recording**. The app saves an MP4 in the recording folder shown in **App settings → General**. Wait for the save notification before opening the clip.

## Recording codec

- **H.264** is the default for new and existing installations. It requires FFmpeg with `libx264`.
- **H.265 (HEVC)** is optional. macOS prefers hardware encoding with `hevc_videotoolbox`. `libx265` provides software encoding on macOS, Windows, and Linux. HEVC files use the `hvc1` tag for Apple playback compatibility.

The app remembers your choice and uses it for the next recording. It checks the recorder's FFmpeg by encoding a synthetic frame in the background when you open **General** or request an HEVC recording. If neither HEVC encoder works for the capture format, the app explains why and lets you choose H.264. Live preview and video calls use the camera independently of this setting.

## Microphone on macOS

The app checks microphone permission when the camera preview goes live with audio enabled. Allow access if macOS asks. You can manage that permission in **System Settings → Privacy & Security → Microphone**. The app opens the audio input after you press **Record video**.

Choose your source in **App settings → General → Microphone input**.

- **Camera microphone** is the default. It follows the selected Insta360 camera using its USB identity.
- **Mac default microphone** follows the input in **System Settings → Sound → Input**.
- Select a **named microphone** to keep using that device. A disconnected selection stays saved so it can be used after reconnecting.

The preview and compact toolbar show a green microphone when enabled and a red crossed microphone when off or unavailable. While recording, the green icon fills smoothly from bottom to top with the input level. Hover over the icon for the microphone name or an explanation. Click the icon while idle to toggle audio for the next recording.

With audio enabled, the app waits for the microphone's first samples before recording. If access is blocked or the selected input cannot start, the app shows a warning and saves video without audio. Microphone recording requires a macOS app bundle with `NSMicrophoneUsageDescription` in its `Info.plist`. The repository's macOS app builder includes it. Windows and Linux recordings contain video only.

## Capture stalls

The recorder timestamps incoming frames and holds the last available image across short capture stalls, including stalls during a macOS appearance change. This preserves elapsed time and keeps microphone audio aligned. Motion can briefly freeze when the camera stops delivering frames.

## Developer verification

Run the workspace suite and the recording integration test with FFmpeg and `ffprobe` installed. The recording test uses synthetic video and audio through the app recorder, including a simulated frame gap and a denied microphone.

```sh
cargo test --locked --workspace
cargo test --locked -p open-360-link-gui refreshing_during_recording_keeps_a_decodable_video -- --ignored --nocapture
```
