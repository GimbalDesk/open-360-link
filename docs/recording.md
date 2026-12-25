# Video recording

With a live camera preview, click **Record video** and then **Stop recording**. The app saves an MP4 in the recording folder shown in **App settings → General**. Wait for the save notification before opening the clip.

Switching to **Compact controls** keeps recording. The toolbar shows the elapsed time and **Stop recording**. During setup, **Cancel recording setup** stops the attempt before recording starts. You can also return to **Full window** at any time.

## Set up FFmpeg

On macOS, preview, camera controls and screenshots work without FFmpeg. To record MP4 video, install FFmpeg separately. The app looks for it in your Homebrew installation and on your PATH.

If you choose **Record video** without FFmpeg, click **Copy install command**, paste `brew install ffmpeg` into Terminal and run it. Return to the app and click **Retry recording** when installation finishes. Copying the command leaves the preview running and does not start a recording. If you have the app in compact mode, it returns to the full window for setup.

On Windows and Linux, live preview also requires FFmpeg. See [platform setup](development.md#platform-notes). If FFmpeg is installed but cannot encode the selected format, check codec support or try a lower resolution.

## Recording codec

- **H.264** is the default for new and existing installations. It requires FFmpeg with `libx264`.
- **H.265 (HEVC)** is optional. macOS prefers hardware encoding with `hevc_videotoolbox`. `libx265` provides software encoding on macOS, Windows, and Linux. HEVC files use the `hvc1` tag for Apple playback compatibility.

The app remembers your choice and uses it for the next recording. It tests the selected encoder with a synthetic frame before recording. Opening **General** also checks HEVC support. Use **Check again** after upgrading FFmpeg. If neither HEVC encoder works for the capture format, the app explains why and lets you choose H.264. Live preview and video calls use the camera independently of this setting.

## Microphone

Choose your source in **App settings → General → Microphone input**.

- **Camera microphone** is the default. It follows the selected Insta360 camera when the operating system can match its audio input to the same USB device. Choose a named microphone if the camera input cannot be identified.
- **System default microphone** follows the operating system's default recording input.
- Select a **named microphone** to keep using that device. A disconnected selection stays saved so it can be used after reconnecting.

The preview and compact toolbar show a green microphone when enabled and a red crossed microphone when off or unavailable. While recording, the green icon fills smoothly from bottom to top with the input level. Hover over the icon for the microphone name or an explanation. Click the icon while idle to toggle audio for the next recording.

With audio enabled, the preview checks microphone availability. The app opens the audio input when you press **Record video** and waits for its first samples. If access is blocked or the input cannot start, the app shows a warning and saves video without audio. Once access is restored, start a new recording to retry the input.

- **macOS.** Allow microphone access if macOS asks when the preview goes live. Manage access in **System Settings → Privacy & Security → Microphone**. The repository's macOS bundle builder includes the required `NSMicrophoneUsageDescription` in `Info.plist`.
- **Windows.** Recording uses WASAPI. Allow desktop microphone access in **Settings → Privacy & security → Microphone** and set the default input in **System → Sound**.
- **Linux.** Run a PulseAudio server or PipeWire with its PulseAudio-compatible server. Install `pactl` and `parec`, provided by `pulseaudio-utils` on Debian and Ubuntu.

## Capture stalls

The recorder timestamps incoming frames and holds the last available image across short capture stalls, including stalls during a macOS appearance change. This preserves elapsed time and keeps microphone audio aligned. Motion can briefly freeze when the camera stops delivering frames.

## Developer verification

Run the workspace suite and the recording integration test with FFmpeg and `ffprobe` installed. The recording test uses synthetic video and audio through the app recorder, including a simulated frame gap and a denied microphone.

```sh
cargo test --locked --workspace
cargo test --locked -p open-360-link-gui refreshing_during_recording_keeps_a_decodable_video -- --ignored --nocapture
```

From a source checkout on Linux, use the fixture launcher to check PCM data from the default and manually selected inputs. The fixture verifies that PulseAudio capture drops the audio track after a stream move and that PipeWire keeps the pinned stream on the selected input. Install the server and client tools for the backend you want to test. The launcher creates an isolated audio server and two synthetic inputs.

```sh
bash scripts/ci/test-linux-microphone.sh pulseaudio
bash scripts/ci/test-linux-microphone.sh pipewire
```
