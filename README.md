# Open 360 Link

A cross-platform webcam controller suite built in Rust. It runs on **Linux**, **Windows**, and **macOS** and supports the **Insta360 Link**, **Insta360 Link 2**, **Insta360 Link 2C**, and **Insta360 Link 2 Pro (PUC3)** 4K AI webcams.

## Install

Open the [latest GitHub release](https://github.com/GimbalDesk/open-360-link/releases/latest). Under **Assets**, choose the download for your computer.

| Computer | Download ends in | Install and open |
| --- | --- | --- |
| Mac with Apple silicon (M-series) | `-macos-arm64.dmg` | Open the disk image, drag **Open 360 Link** into **Applications**, then open it from **Applications**. |
| Mac with an Intel processor | `-macos-x86_64.dmg` | Open the disk image, drag **Open 360 Link** into **Applications**, then open it from **Applications**. |
| Windows x64 | `-windows-x86_64.zip` | Right-click the ZIP, choose **Extract All**, then open `open-360-link-gui.exe` inside the extracted folder. |
| Linux x86-64 or ARM64 | `-linux-x86_64.tar.gz` or `-linux-arm64.tar.gz` | Extract the archive. Open a terminal in the folder containing the executables and run `./open-360-link-gui`. |

For live preview on **Windows and Linux**, install FFmpeg 5.1 or later and make sure `ffmpeg` is on your `PATH`. macOS uses the built-in camera framework for preview. For Mac recording, install FFmpeg with `brew install ffmpeg` or provide a compatible build. MP4 recording on all three platforms defaults to H.264. [Recording requirements](#mp4-recording)

The Windows and Linux archives include the GUI, CLI, and server. On macOS, use the DMG for the desktop app and its camera and microphone permission metadata. Use the matching `.tar.gz` for command-line access to `open-360-link-ctl` and `open-360-link-server`. Linux binaries are built on Ubuntu 24.04. Distributions with an older glibc can [build from source](#building-from-source).

### First launch on macOS

Apple hasn’t notarized Open 360 Link, so macOS may block the first launch. If you trust your download from the project’s GitHub Releases page, click **Done** in the alert. Go to **System Settings → Privacy & Security**, scroll to **Security**, click **Open Anyway** beside **Open 360 Link**, and confirm. [Apple’s Gatekeeper guide](https://support.apple.com/en-us/102445)

### Package manager options

**macOS — Homebrew.** The tap installs the prebuilt stable app, CLI, and server. Add `--HEAD` to build the current `master`. On Apple Silicon the tap installs FFmpeg. On Intel, install a compatible FFmpeg separately for recording. [GimbalDesk Homebrew tap](https://github.com/GimbalDesk/homebrew-tap)

```sh
brew install gimbaldesk/tap/open-360-link
open "$(brew --prefix gimbaldesk/tap/open-360-link)/Open 360 Link.app"
```

Run `brew upgrade gimbaldesk/tap/open-360-link` to update. To install a specific release, use its versioned formula, for example `brew install gimbaldesk/tap/open-360-link@1.0.0`.

**Windows — Scoop or WinGet.** Install the controller from the ZIP above. To add FFmpeg, run `scoop install ffmpeg` or `winget install --id Gyan.FFmpeg --exact` in PowerShell.

**Ubuntu — APT.** Install the controller from the Linux archive above. Install FFmpeg, the microphone clients, and the folder opener with `sudo apt install ffmpeg pulseaudio-utils xdg-utils`. Use an X11 or Wayland desktop with OpenGL and XKB runtime libraries. On a minimal Ubuntu installation, install `libgl1 libxkbcommon0` if those libraries are missing. Run PulseAudio or the PulseAudio-compatible server from PipeWire for microphone recording.

To add the Linux GUI to your Applications menu, install its launcher, icon, and executable from the extracted archive. Ensure your desktop session has `~/.local/bin` on `PATH`.

```sh
install -Dm755 open-360-link-gui "$HOME/.local/bin/open-360-link-gui"
install -Dm644 assets/open-360-link.desktop "${XDG_DATA_HOME:-$HOME/.local/share}/applications/open-360-link.desktop"
install -Dm644 assets/open-360-link.svg "${XDG_DATA_HOME:-$HOME/.local/share}/icons/hicolor/scalable/apps/open-360-link.svg"
```

## Quickstart

Connect your Link by USB and select **Manual**. Drag a point in the preview to reframe it, or use the arrows under **Framing**. Scroll over the image or use **+** and **−** to zoom. Pause the preview to release the video stream for another app.

| Desktop feature | How it works |
| --- | --- |
| Preview format | Click the format below the preview. Choosing a ratio, resolution, or frame rate applies it immediately. The picker stays open for further changes. Press Escape or click outside to close it. |
| Preview startup | Select 16:9 for landscape or 9:16 for portrait. If a requested format fails, the app looks for a supported format in that orientation. |
| Framing and presets | Pan, tilt, and zoom beside the preview. Even in a small window, each saved preset has a menu to rename it. Enter saves the new name and Escape cancels. |
| App settings | Choose your camera at the top of the sidebar. **App settings** stays at the bottom while you scroll through camera controls. On macOS, the icon you choose in **General** appears in the Dock and Command-Tab while the app runs. Finder displays Orbit Lens. |
| Record video | Use **Record video** below the live preview, then **Stop recording** to save an MP4. Choose the codec and microphone input in **App settings → General**. [Recording guide](docs/recording.md) |
| Keyboard shortcuts | Change camera shortcuts in **App settings → Controls**. See the [defaults and setup guide](docs/shortcuts.md). |

### Save a position

In **Framing → Presets**, click **Add preset** to save the current shot. Click a saved card to recall it. Use its menu to rename or delete it. The original Link stores up to ten positions on this computer for each camera. Link 2 uses the camera’s preset slots.

### Save image settings

In **Image**, adjust exposure, white balance, focus, and color. Choose **Save profile** and enter a name. Click the saved profile to apply it again. Each camera keeps its profiles on this computer.

Choose **All auto** to enable automatic exposure, white balance, and focus with 0 EV compensation. Your framing, HDR, and color grading stay as set.

### macOS time to first live frame

Median time from process launch to the first visible camera frame on macOS 15.7.1 with an original Insta360 Link. Each value comes from four launches, with 12 seconds idle between runs. A display observer timed the preview. GimbalDesk and upstream drew a test marker with their first camera frame. Upstream used FFmpeg 9.0.2.

| App | 1080p at 30 fps | 1080p at 60 fps |
| --- | ---: | ---: |
| GimbalDesk | **1.30 s** | **1.19 s** |
| [Upstream Open 360 Link (`bbdcde3`)](https://github.com/lucasoskorep/open-360-link/commit/bbdcde3f0f74cb9ab68c7f45fa99a8cb253f73a6) | 2.30 s | 1.88 s |
| Insta360 Link Controller 2.2.5 build 25 | 5.06 s | 4.34 s |

### macOS package size

| Controller | Installed app bundle | Installer download |
| --- | ---: | --- |
| GimbalDesk ([measured build](https://github.com/GimbalDesk/open-360-link/commit/615b49653916e4a45fe0e2321b6e2dff177e3079), Apple Silicon) | **9.62 MiB** | **4.31 MiB** `.dmg` |
| Insta360 Link Controller 2.2.5 build 25 (Apple Silicon and Intel) | **1,191.3 MiB** | [736.7 MiB `.pkg`](https://wassets.insta360.com/common/5691fa4c032d4c15bbaa33dee8188008/Insta360LinkController_2.2.5%28build25%29.pkg) |

Installed size is the sum of regular files inside each `.app`. The measured GimbalDesk disk image contains only the desktop app. The Homebrew package also installs the CLI and server, plus FFmpeg on Apple Silicon.

## Workspace Crates

| Crate / Binary | Description |
| :--- | :--- |
| **`open-360-link-protocol`** | Core Rust library implementing USB device discovery, UVC VideoControl descriptor parsing, standard UVC `CT_*`/`PU_*` controls, proprietary `XU1`/`XU2` codecs, `NusbTransport` (pure-Rust USB via `nusb`), and a stateful `MockCameraTransport` simulator. |
| **`open-360-link-ctl`** (`open-360-link-cli`) | Command-line tool for scripting PTZ movement, presets, video modes (`Normal`, `AutoTracking`, `WhiteBoard`, `OverheadShot`, `DeskView`, `AutoFraming`, `SmartWhiteBoard`), exposure/ISO, white balance, audio beamforming modes, filters, and extended hardware switches. |
| **`open-360-link-server`** | Asynchronous HTTP REST & WebSocket daemon (`axum` + `tokio`) for remote control, Stream Deck / OBS integration, and camera state snapshots. |
| **`open-360-link-gui`** | Native cross-platform desktop GUI (`egui` / `eframe`) featuring a virtual gimbal PTZ joystick, AI mode switcher, image adjustment sliders, audio & filter controls, and live camera preview/recording. |

---

## Supported Hardware

All cameras under Arashi Vision USB Vendor ID `0x2e1a`:

| Model | USB `idVendor:idProduct` | Physical Gimbal | Supported Features |
| :--- | :--- | :---: | :--- |
| **Insta360 Link** (1st Gen) | `2e1a:4c01` | 3-Axis | PTZ, Roll, AI Tracking, Whiteboard, Overhead, DeskView, Gestures, HDR, Exposure Curve |
| **Insta360 Link 2** | `2e1a:4c04` | 2-Axis | PTZ, AI Tracking, Auto Framing, Smart Whiteboard, DeskView, Overhead, Audio Modes, Filters, Templates, Horizon Leveling, Forbidden Areas |
| **Insta360 Link 2C** | `2e1a:4c03` | Fixed (Digital Host PTZ) | Digital Host PTZ, Auto Framing, Smart Whiteboard, DeskView, Audio Modes, Filters, Templates, Privacy Mode |
| **Insta360 Link 2 Pro (PUC3)** | `2e1a:4c02` / `4c05` / `4c06` | 2-Axis / Fixed | Full Link 2 / 2C feature set + Sound Wall (`AudioCaptureMode::SoundWall`) |

---

## Building from Source

To run the GUI from a checkout on any supported platform, use [mise](https://mise.jdx.dev/).

```sh
mise trust
mise install
mise run gui
```

### Build the macOS app

To try a newer Mac preview, sign in to GitHub and download the `open-360-link-macos-arm64` or `open-360-link-macos-x86_64` artifact from a successful [preview build](https://github.com/GimbalDesk/open-360-link/actions/workflows/test.yaml). Unzip the artifact to find the disk image.

Install the Xcode Command Line Tools (`xcode-select --install`), `uv`, and a current stable Rust toolchain. Run these commands from the repository root. `uv` uses the Python version specified in `.python-version`. [Install uv](https://docs.astral.sh/uv/getting-started/installation/)

```sh
uv run --no-project python scripts/ci/build-macos-app.py
open "dist/Open 360 Link.app"
```

The script builds for the native architecture of your Mac and signs the bundle locally. You can move it to Applications. Live preview uses AVFoundation. For MP4 recording, install FFmpeg with `brew install ffmpeg` or make a compatible FFmpeg build available on your `PATH`. [Recording requirements](#mp4-recording)

To package the app in a drag-to-install disk image, create a virtual environment with `uv` and install the pinned packaging dependencies.

```sh
uv venv
uv pip install --python .venv/bin/python --require-hashes -r scripts/ci/dmg/requirements.txt
.venv/bin/python scripts/ci/build-macos-app.py --output "dist/Open 360 Link.dmg"
```

### Build the command-line tools and GUI

Use a current stable Rust toolchain. On Ubuntu, install the [GUI build dependencies](https://github.com/GimbalDesk/open-360-link/blob/master/scripts/ci/install-linux-gui-dependencies.sh). For the Windows MSVC target, install the Visual Studio C++ Build Tools and Windows SDK. USB control uses [`nusb`](https://docs.rs/nusb).

```bash
cargo build --locked --release --workspace
```

The compiled binaries will be placed in `target/release/`:
- `target/release/open-360-link-ctl`
- `target/release/open-360-link-server`
- `target/release/open-360-link-gui`

---

## Platform Notes

For video preview on Linux and Windows, install standard **FFmpeg 5.1 or later** and make sure `ffmpeg` is on your `PATH`. Use a build with V4L2 on Linux or DirectShow on Windows. The preview uses `-fps_mode`, introduced in [FFmpeg 5.1](https://github.com/FFmpeg/FFmpeg/blob/n5.1/fftools/ffmpeg_opt.c#L3859-L3863).

### MP4 recording

The `v1.0.0` downloads support H.264. HEVC and host microphone selection are available in builds of current `master`.

H.264 is the default on all platforms and requires FFmpeg with `libx264`. To record in H.265, open **App settings → General** and choose **H.265 (HEVC)** under **Recording codec** next to the recording folder. The app remembers your choice and uses it for the next MP4 recording.

On macOS, the app prefers FFmpeg's `hevc_videotoolbox` hardware encoder. It can use `libx265` for software encoding on macOS, Windows, and Linux. If FFmpeg can't encode HEVC on your machine, the option is disabled and the settings explain why. Use **Check again** after installing a compatible encoder.

On macOS, Windows, and Linux, recordings use the selected camera's microphone by default. You can use the system default input, choose another microphone, or turn audio off. Linux microphone capture uses `pactl` and `parec` with PulseAudio or PipeWire's PulseAudio server. [Microphone controls and recording behavior](docs/recording.md)

### Linux (`V4L2` & `uvcvideo`)

On Linux, `open-360-link-protocol` communicates directly with the primary V4L2 video capture node (`/dev/video*`) using `UVCIOC_CTRL_QUERY` for proprietary Insta360 Extension Unit (`XU1`/`XU2`) commands and standard V4L2 `VIDIOC_G_CTRL`/`VIDIOC_S_CTRL` ioctls for Processing Unit / Camera Terminal controls, while reading USB descriptors from sysfs. On a standard desktop, `systemd-logind` grants the active user access to `/dev/video*`. For a headless server or system service, give its service account access to the specific camera node using your distribution’s device ACL or `video` group policy.

### Windows

Allow desktop app access under **Settings → Privacy & security → Camera**. USB camera commands require a WinUSB-accessible control interface. DirectShow preview can work when the control interface is unavailable. The app reports an unavailable control interface separately from preview. [Windows access requirements](https://docs.rs/nusb/0.2.9/nusb/#windows)

### macOS

On macOS, preview uses AVFoundation directly. Allow Camera access when the app asks so it can show the live preview.

---

## Usage Examples

### 1. Command-Line Interface (`open-360-link-ctl`)

> **Tip**: Pass `--mock link2` (`link`, `link2`, or `link2c`) to test any command against the simulated camera without physical hardware attached.

```bash
# List connected Insta360 Link cameras and discovered UVC unit IDs
cargo run -p open-360-link-cli -- list

# Show complete camera status, firmware version, PTZ angles, and active features
cargo run -p open-360-link-cli -- info

# Move gimbal to absolute pan/tilt angles and set zoom (100 = 1.0x, 200 = 2.0x)
cargo run -p open-360-link-cli -- ptz set --pan 54000 --tilt -36000
cargo run -p open-360-link-cli -- ptz zoom 150

# Center / home the gimbal
cargo run -p open-360-link-cli -- ptz reset

# Switch AI Video Mode (normal, auto-tracking, whiteboard, overhead, deskview, auto-framing, smart-whiteboard)
cargo run -p open-360-link-cli -- mode set auto-tracking
cargo run -p open-360-link-cli -- tracking speed fast

# Configure image settings (brightness, contrast, saturation, sharpness, white balance, HDR)
cargo run -p open-360-link-cli -- image set --brightness 60
cargo run -p open-360-link-cli -- image set --hdr true

# Configure microphone beamforming mode (voice-focus, voice-suppression, music-balance, original, sound-wall)
cargo run -p open-360-link-cli -- audio mode voice-focus
cargo run -p open-360-link-cli -- audio denoise true
```

### 2. HTTP & WebSocket Server (`open-360-link-server`)

Start the daemon on `127.0.0.1:9360` (use `--mock link2` if no physical camera is connected):

```bash
cargo run -p open-360-link-server -- --bind 127.0.0.1:9360 --mock link2
```

Example REST API calls:

```bash
# List discovered cameras
curl http://127.0.0.1:9360/api/cameras

# Fetch full camera state snapshot
curl http://127.0.0.1:9360/api/state

# Set PTZ pan, tilt, or zoom
curl -X POST http://127.0.0.1:9360/api/ptz \
  -H "Content-Type: application/json" \
  -d '{"pan_arcsec": 72000, "tilt_arcsec": -18000, "zoom": 180}'

# Switch video mode
curl -X POST http://127.0.0.1:9360/api/mode \
  -H "Content-Type: application/json" \
  -d '{"mode": "DeskView"}'
```

Connect to `ws://127.0.0.1:9360/ws` for an initial camera snapshot and one reply per command. Use `{"type":"get_state"}` to refresh after a change made elsewhere. Failed commands return `status`, `error`, and the current `state` over REST and WebSocket.

### 3. Desktop GUI (`open-360-link-gui`)

Launch the native cross-platform GUI (automatically connects to a physical Insta360 Link camera if found):

```bash
cargo run -p open-360-link-gui
```

---

## Roadmap / TODO

- [x] [PTZ presets in the Framing tab](#save-a-position)
- [ ] **Privacy Mode / Sleep Mode**: Hardware privacy sleep toggle (`XU2 0x0f`) and Mute in Privacy Mode (`XU1 0x1b` `UltimatePrivacyMode` bit 11) with gimbal-down standby synchronization.
- [ ] **Smart Composition**: AI Zoom (`XU1 0x1b` bit 0) and Head / Half Body / Whole Body / Custom composition framing (`XU1 0x13` & `0x18`) during AI Tracking.

---

## Protocol Documentation

Built by reverse-engineering the proprietary USB & UVC Extension Unit (`XU1` and `XU2`) protocol from the official Insta360 Link Controller desktop binary, this workspace provides model-aware hardware controls on macOS, Windows, and Linux.

For full reverse-engineering details—including disassembly addresses from `Webcam-desktop` v2.0.2, mixed-endian UVC Extension Unit GUIDs, `XU1` and `XU2` selector tables, `ExtendFunction` bitmasks, and the USB firmware upgrade state machine—see **[`docs/PROTOCOL.md`](docs/PROTOCOL.md)**.

## License

Licensed under either of **MIT** or **Apache-2.0** at your option.

GimbalDesk builds on [Open 360 Link by Lucas Oskorep](https://github.com/lucasoskorep/open-360-link).
