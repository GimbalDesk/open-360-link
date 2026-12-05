# Open 360 Link

Frame a video call, save a favorite shot, and adjust focus and exposure on **macOS, Windows, and Linux**. Open 360 Link works offline with the Insta360 Link, Link 2, Link 2C, Link 2 Pro, and Link 2C Pro. The controls you see depend on your camera.

## How it compares on Mac

| Metric | Open 360 Link (GimbalDesk) | Insta360 Link Controller 2.2.5 (build 25) |
| --- | ---: | ---: |
| First live frame (1080p 30 fps) | **1.30 s** | 5.06 s |
| First live frame (1080p 60 fps) | **1.19 s** | 4.34 s |
| Installer download | **4.35 MiB** `.dmg` | 736.7 MiB `.pkg` |
| Installed `.app` size | **9.80 MiB** | 1,191.3 MiB |

Startup is the median of four launches per setting on an Apple Silicon Mac with an original Link, measured on an earlier GimbalDesk build. Sizes compare the GimbalDesk 1.1.0 Apple Silicon build with the official universal Mac package. [Measurements, including Intel and 1.0.0](docs/development.md#benchmarks-and-measurement-methodology)

## Install

Open the [latest GitHub release](https://github.com/GimbalDesk/open-360-link/releases/latest) and pick the download for your computer under **Assets**.

| Computer | Download ends in | Install and open |
| --- | --- | --- |
| Mac with Apple Silicon (M-series) | `-macos-arm64.dmg` | Open the `.dmg`, drag **Open 360 Link** to **Applications**, then launch it from **Applications**. |
| Mac with an Intel processor | `-macos-x86_64.dmg` | Open the `.dmg`, drag **Open 360 Link** to **Applications**, then launch it from **Applications**. |
| Windows x64 | `-windows-x86_64.zip` | Right-click the ZIP, choose **Extract All**, and run `open-360-link-gui.exe`. |
| Linux x86-64 or ARM64 | `-linux-x86_64.tar.gz` or `-linux-arm64.tar.gz` | Extract the archive, open a terminal in that folder, and run `./open-360-link-gui`. |

### First launch on macOS

If macOS blocks the app, click **Done**. Open 360 Link is distributed without Apple notarization. If you trust your download from the project's releases page, go to **System Settings → Privacy & Security → Open Anyway** and confirm. Allow **Camera** access for preview and **Microphone** access if you want to record audio. [Apple’s first-launch guide](https://support.apple.com/en-us/102445)

### Install with Homebrew on macOS

Homebrew installs the prebuilt app, CLI, and server. Run these commands to install and open the app.

```sh
brew install gimbaldesk/tap/open-360-link
open "$(brew --prefix gimbaldesk/tap/open-360-link)/Open 360 Link.app"
```

Update with `brew upgrade gimbaldesk/tap/open-360-link`. [Versioned installs and tap details](https://github.com/GimbalDesk/homebrew-tap)

### Enable video preview and recording

macOS has built-in live preview. On **Windows**, install FFmpeg with `scoop install ffmpeg` or `winget install --id Gyan.FFmpeg --exact`. On **Ubuntu**, use `sudo apt install ffmpeg pulseaudio-utils xdg-utils` for preview, microphone input, and opening saved recordings. Windows and Linux need FFmpeg 5.1 or later on your PATH for preview.

Click **Record video** below the preview to save an MP4. H.264 is the default. In 1.1.0, **App settings → General** lets you select H.265 (HEVC) and choose a microphone or turn audio off. Recording needs a compatible FFmpeg build. Homebrew installs one on Apple Silicon. On Intel Macs or after installing the DMG, you can add it with `brew install ffmpeg`. [Recording guide](docs/recording.md)

## Frame your first call

Connect your camera by USB and select **Manual**. On a motorized Link, drag the preview or use the arrows under **Framing** to aim. Scroll over the preview to zoom. Click the format below it to change aspect ratio, resolution, or frame rate. Pause the preview when you want to use the camera in your meeting app.

### Save a position

Under **Framing → Presets**, click **Add preset**. Click its thumbnail to return to that shot, or open the card’s menu to rename it. To save exposure, focus, and color together, choose **Image → Save profile**. You can also recall positions with a [keyboard shortcut](docs/shortcuts.md).

## More information

See the [developer guide](docs/development.md) for source builds, hardware support, the Linux desktop launcher, and CLI and server examples. You can also [read the guides online](https://github.com/GimbalDesk/open-360-link#readme) or [report an issue](https://github.com/GimbalDesk/open-360-link/issues).

GimbalDesk builds on [Open 360 Link by Lucas Oskorep](https://github.com/lucasoskorep/open-360-link). Available under the MIT or Apache-2.0 license.

## Roadmap

- [x] Save and recall framing presets
- [ ] Put the camera to sleep and mute its microphone in privacy mode
- [ ] Choose head, half-body, or whole-body framing during AI tracking
