# Open 360 Link

Set up your Insta360 Link webcam for calls, streams, or recordings. Open 360 Link is a free, open-source app for **macOS, Windows, and Linux**. Preview your shot, adjust the camera, and save settings you want to use again. Camera controls work offline over USB, desktop downloads are under 10 MiB.

**[Download the latest release](https://github.com/GimbalDesk/open-360-link/releases/latest)** · **[Try the interactive browser demo](https://gimbaldesk.github.io/open-360-link/)**

[Supported cameras](docs/development.md#supported-hardware) · [Keyboard shortcuts](docs/shortcuts.md)

![A camera preview beside controls for presets, pan, tilt, zoom, and tracking](docs/images/open-360-link.webp)

*The browser demo lets you try the controls with a simulated Link 2.*

Compatible with **Insta360 Link**, **Link 2**, **Link 2C**, **Link 2 Pro**, and **Link 2C Pro**. Available controls vary by model.

## Install

Use the **Downloads** table on the [latest release page](https://github.com/GimbalDesk/open-360-link/releases/latest) to pick the build for your computer.

- **macOS** — Drag **Open 360 Link** to **Applications**, then launch it. If macOS blocks it on first launch, follow [Apple’s Open Anyway instructions](https://support.apple.com/en-us/102445). Allow Camera access for preview and Microphone access to record sound.
- **Windows and Linux** — Extract the download and run `open-360-link-gui.exe` on Windows or `./open-360-link-gui` on Linux. For live preview, install FFmpeg 5.1 or later and make sure `ffmpeg` is on your `PATH`. [Platform setup](docs/development.md#platform-notes)

## Getting started

1. Plug in your camera by USB and select **Manual** below the preview.
2. On motorized models, drag the preview to aim. Scroll over it to zoom. Use the format picker below the preview to change resolution, aspect ratio, or frame rate.
3. If your meeting or streaming app needs the camera, click **Pause** next to the format picker to free the video stream. You can still use the camera controls.

On supported cameras, the buttons below the preview also let you follow a person with **Tracking**, keep them in frame with **Auto frame**, show a whiteboard, or switch to **Desk view** or **Overhead** for a tabletop shot.

### Save a position

On motorized models, open **Framing → Presets** and click **Add preset** to save your current angle and zoom. For example, save one shot for your face and one for your desk. Click a preset thumbnail to return to that shot.

### Adjust the image

Use the **Image** tab to adjust exposure, focus, white balance, and color. Click **Save profile** to keep a setup you like for later, or **All auto** to return exposure, white balance, and focus to automatic control.

In **1.2.0 and later**, **Color → Reset sliders** restores the camera’s defaults for brightness, contrast, saturation, and sharpness. Click **More adjustments** first if the color controls are collapsed.

## More you can do

- **Capture video and stills.** The desktop app can save PNG screenshots and record MP4s in H.264 or H.265 (HEVC) with a microphone of your choice. [Recording setup and FFmpeg requirements](docs/recording.md)
- **Keep controls handy during a call.** Switch to the compact toolbar or customize your keyboard shortcuts under **App settings → Controls**. [Keyboard shortcuts](docs/shortcuts.md)
- **Tune the camera itself.** On supported models, the **Device** tab offers gesture controls, microphone modes, mirroring, and horizon leveling.
- **Install with Homebrew.** The tap packages the Mac app and command-line tools together.

  ```sh
  brew install gimbaldesk/tap/open-360-link
  open "$(brew --prefix gimbaldesk/tap/open-360-link)/Open 360 Link.app"
  ```

  Update with `brew upgrade gimbaldesk/tap/open-360-link`. See [GimbalDesk Homebrew tap](https://github.com/GimbalDesk/homebrew-tap) for versioned installs.
- **Automate your camera.** Use the CLI or local HTTP/WebSocket server with scripts, Stream Deck, or OBS. [CLI and server guide](docs/development.md#cli-and-server-usage)
- **Build from source.** [Developer guide](docs/development.md#building-from-source)

## App size and Mac startup comparison

### Package and app sizes (v1.2.0)

| Platform | Desktop download | App bundle / GUI executable |
| --- | ---: | ---: |
| macOS (Apple Silicon) | **4.36 MiB** (`.dmg`) | **9.80 MiB** (`.app` bundle) |
| macOS (Intel) | **5.81 MiB** (`.dmg`) | **10.77 MiB** (`.app` bundle) |
| Windows (x64) | **7.50 MiB** (`.zip`) | **10.88 MiB** (`open-360-link-gui.exe`) |
| Linux (x86-64) | **9.58 MiB** (`.tar.gz`) | **15.85 MiB** (`open-360-link-gui`) |
| Linux (ARM64) | **8.88 MiB** (`.tar.gz`) | **13.59 MiB** (`open-360-link-gui`) |

The download column is the size of the file you download. The app column counts the Mac app bundle or the Windows/Linux GUI executable after extraction. Windows and Linux downloads also include the CLI, server, and docs. Sizes exclude separately installed dependencies such as FFmpeg. [1.2.0 release assets](https://github.com/GimbalDesk/open-360-link/releases/tag/v1.2.0)

### How it compares on Mac

| Metric | Open 360 Link (GimbalDesk) | Insta360 Link Controller 2.2.5 (build 25) |
| --- | ---: | ---: |
| First live frame (1080p 30 fps) | **1.30 s** | 5.06 s |
| First live frame (1080p 60 fps) | **1.19 s** | 4.34 s |
| Installer download | **4.36 MiB** `.dmg` (Apple Silicon) | 736.73 MiB `.pkg` (universal) |
| Installed `.app` size | **9.80 MiB** (Apple Silicon) | 1,191.29 MiB (universal) |

Startup is the median of four launches per setting on an Apple Silicon Mac (macOS 15.7.1) with an original Insta360 Link. The Open 360 Link timings are from an earlier build (`5245c2b`). Sizes compare the 1.2.0 Apple Silicon build with Insta360’s universal app, which includes both Mac architectures, effects, and a camera extension. [Benchmark methodology](docs/development.md#benchmarks-and-measurement-methodology)

## Support and credits

Include your camera model, operating system, and Open 360 Link version when [reporting an issue](https://github.com/GimbalDesk/open-360-link/issues).

GimbalDesk builds on [Open 360 Link by Lucas Oskorep](https://github.com/lucasoskorep/open-360-link). Available under the MIT or Apache-2.0 license.

## Roadmap

- [x] Save and recall framing presets
- [ ] Put the camera to sleep and mute its microphone in privacy mode
- [ ] Choose head, half-body, or whole-body framing during AI tracking
