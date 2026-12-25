# Development and Reference

This guide covers building Open 360 Link from source, platform requirements, the CLI, the HTTP and WebSocket server, supported USB hardware, and benchmark methodology. For installation and desktop app usage, see the [main README](../README.md).

## Workspace Crates

| Crate or Binary | Description |
| :--- | :--- |
| **`open-360-link-protocol`** | Core Rust library implementing USB device discovery, UVC VideoControl descriptor parsing, standard UVC `CT_*` and `PU_*` controls, proprietary `XU1` and `XU2` codecs, `NusbTransport` (pure-Rust USB via `nusb`), and a stateful `MockCameraTransport` simulator. |
| **`open-360-link-ctl`** (`open-360-link-cli`) | Command-line tool for scripting PTZ movement, presets, video modes (`Normal`, `AutoTracking`, `WhiteBoard`, `OverheadShot`, `DeskView`, `AutoFraming`, `SmartWhiteBoard`), exposure and ISO, white balance, audio beamforming modes, filters, and extended hardware switches. |
| **`open-360-link-server`** | Asynchronous HTTP REST and WebSocket daemon (`axum` + `tokio`) for remote camera control from scripts, Stream Deck, or OBS. |
| **`open-360-link-gui`** | Native cross-platform desktop GUI (`egui` / `eframe`) featuring a virtual gimbal PTZ joystick, AI mode switcher, image adjustment sliders, audio and filter controls, and live camera preview and recording. |

## Supported Hardware

All supported cameras enumerate under Arashi Vision USB Vendor ID `0x2e1a`.

| Model | USB `idVendor:idProduct` | Physical Gimbal | Supported Features |
| :--- | :--- | :---: | :--- |
| **Insta360 Link** (1st Gen) | `2e1a:4c01` | 3-Axis | PTZ, Roll, AI Tracking, Whiteboard, Overhead, DeskView, Gestures, HDR, Exposure Curve |
| **Insta360 Link 2** | `2e1a:4c04` | 2-Axis | PTZ, AI Tracking, Auto Framing, Smart Whiteboard, DeskView, Overhead, Audio Modes, Filters, Templates, Horizon Leveling, Forbidden Areas |
| **Insta360 Link 2C** | `2e1a:4c03` | Fixed (Digital Host PTZ) | Digital Host PTZ, Auto Framing, Smart Whiteboard, DeskView, Audio Modes, Filters, Templates, Privacy Mode |
| **Insta360 Link 2 Pro / Link 2C Pro (PUC3)** | `2e1a:4c02` / `4c05` / `4c06` | 2-Axis / Fixed | Gimbal or digital framing according to the model, with Sound Wall audio mode on supported devices |

The original Link stores up to ten saved positions on the host computer per camera, while Link 2 uses the camera's own preset slots (up to six). Fixed-lens models such as Link 2C and Link 2C Pro skip motorized gimbal and reset commands.

## Building from Source

To run the GUI from a checkout on any supported platform, use [mise](https://mise.jdx.dev/).

```sh
mise trust
mise install
mise run gui
```

### Build the macOS app

To try a newer Mac preview build, sign in to GitHub and download the `open-360-link-macos-arm64` or `open-360-link-macos-x86_64` artifact from a successful [preview build](https://github.com/GimbalDesk/open-360-link/actions/workflows/test.yaml). Unzip the artifact to find the disk image.

Install the Xcode Command Line Tools (`xcode-select --install`), `uv`, and a current stable Rust toolchain. Run these commands from the repository root. `uv` uses the Python version specified in [`.python-version`](https://github.com/GimbalDesk/open-360-link/blob/master/.python-version). [Install uv](https://docs.astral.sh/uv/getting-started/installation/)

```sh
uv run --no-project python scripts/ci/build-macos-app.py
open "dist/Open 360 Link.app"
```

The script builds for the native architecture of your Mac and signs the bundle locally. You can move it to Applications. Live preview uses AVFoundation. For MP4 recording, install FFmpeg with `brew install ffmpeg` or make a compatible FFmpeg build available on your `PATH`. [Recording guide](recording.md)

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

Compiled binaries are written to `target/release/`.

- `target/release/open-360-link-ctl`
- `target/release/open-360-link-server`
- `target/release/open-360-link-gui`

### Build the landing page and browser demo

The landing page renders the interactive camera controller demo directly in HTML, CSS, and JavaScript without WebAssembly.

Stage the static files and serve the output locally with Python 3:

```sh
bash scripts/ci/build-pages.sh
python3 -m http.server 4173 --bind 127.0.0.1 --directory dist/pages
```

Open [localhost:4173](http://127.0.0.1:4173).

To test the staged demo and the embedded remote with Node.js 22+ and Google Chrome, run these commands from the project root. The tests use isolated browser profiles and intercept requests locally. They do not need a running server or camera.

```sh
bash scripts/ci/build-pages.sh
npm install --prefix dist/test --no-save --ignore-scripts playwright-core@1.66.0
NODE_PATH=dist/test/node_modules node --test scripts/ci/test-pages.cjs
```

Set **Settings → Pages → Build and deployment → Source** to **GitHub Actions**. The [Pages workflow](https://github.com/GimbalDesk/open-360-link/actions/workflows/pages.yaml) checks the build on pull requests and publishes it from `master`.

## Platform Notes

For live video preview on Windows and Linux, install standard **FFmpeg 5.1 or later** and make sure `ffmpeg` is on your `PATH`. Use a build with DirectShow on Windows or V4L2 on Linux. Preview relies on `-fps_mode`, introduced in [FFmpeg 5.1](https://github.com/FFmpeg/FFmpeg/blob/n5.1/fftools/ffmpeg_opt.c#L3859-L3863).

H.264 recording requires FFmpeg with `libx264`. HEVC uses `hevc_videotoolbox` on supported Macs or `libx265` on any platform. The app checks encoder availability. [Microphone selection, recording, and troubleshooting](recording.md)

### Linux (`V4L2` and `uvcvideo`)

On Linux, `open-360-link-protocol` communicates directly with the primary V4L2 video capture node (`/dev/video*`) using `UVCIOC_CTRL_QUERY` for proprietary Insta360 Extension Unit (`XU1` and `XU2`) commands and standard V4L2 `VIDIOC_G_CTRL` and `VIDIOC_S_CTRL` ioctls for Processing Unit and Camera Terminal controls, while reading USB descriptors from sysfs. On standard desktops, `systemd-logind` grants the active user access to the camera. For a headless server or system service, give its account access to the camera node using your distribution’s device ACL or `video` group policy.

Release binaries for Linux are built on Ubuntu 24.04. Distributions with an older glibc can build from source using the steps above.

Microphone recording uses PulseAudio or the PulseAudio-compatible server from PipeWire. On Ubuntu, install `ffmpeg pulseaudio-utils xdg-utils`. A minimal desktop also needs OpenGL and XKB runtime libraries (`libgl1 libxkbcommon0` on Ubuntu). For X11 or XWayland, include `libxkbcommon-x11-0`.

Preview opens the V4L2 capture node directly. A second reader can get `EBUSY` while the first is streaming. Pause preview to give a meeting client access. The app makes a few attempts to reopen a busy device. It does not impose a format lock on other clients or route video through PipeWire.

To exercise recovery with a synthetic camera in an isolated Linux VM, load the kernel's `vivid` driver with a single capture node. The test checks that `/dev/video0` belongs to `vivid` before starting FFmpeg. It holds the stream in a second process until the first open fails and then checks that preview recovers.

```sh
cargo test --locked -p open-360-link-gui preview_recovers_when_another_v4l2_client_releases_the_camera -- --ignored
```

To add the Linux GUI to your Applications menu, install its launcher, icon, and executable from the extracted archive. Ensure your desktop session has `~/.local/bin` on `PATH`.

```sh
install -Dm755 open-360-link-gui "$HOME/.local/bin/open-360-link-gui"
install -Dm644 assets/open-360-link.desktop "${XDG_DATA_HOME:-$HOME/.local/share}/applications/open-360-link.desktop"
install -Dm644 assets/open-360-link.svg "${XDG_DATA_HOME:-$HOME/.local/share}/icons/hicolor/scalable/apps/open-360-link.svg"
```

### Windows

Allow desktop app access under **Settings → Privacy & security → Camera**. USB controls need a WinUSB-accessible control interface. DirectShow can still show a preview if camera controls are unavailable. For recorded audio, allow desktop microphone access. [Windows USB requirements](https://docs.rs/nusb/0.2.9/nusb/#windows)

### macOS

On macOS, preview uses AVFoundation directly without requiring FFmpeg. Launch the app bundle installed from the DMG or Homebrew for its camera and microphone permission metadata. Allow Camera access for preview and Microphone access to record audio. On Apple Silicon and Intel, run `brew install ffmpeg` for MP4 recording if needed. See [recording setup](recording.md#set-up-ffmpeg).

The preview format picker applies each change to aspect ratio, resolution, or frame rate immediately. If the requested format fails, the app looks for a supported format in the selected orientation. In **App settings → General**, changing the icon updates the Dock and Command-Tab while the app runs. Finder displays the bundled Orbit Lens icon.

#### Native recording experiment

Run `swift scripts/ci/probe-macos-recording.swift` on a Mac with the Command Line Tools installed. The probe sends synthetic 1280×720 BGRA frames to AVAssetWriter, writes H.264 and HEVC MP4 files, and decodes each with AVAssetReader. It checks presentation timestamps across a 200 ms gap without a camera, microphone or FFmpeg. The probe runs outside the app.

The native writer can accept the same pixel format as the AVFoundation preview. A production backend would need a bounded queue on the recording worker to avoid blocking preview, a common clock for video and 48 kHz microphone samples, and AAC encoding. Before changing the default, verify audio sync, failed microphone fallback, variable capture rates, reconnects, and finalization after a format change or quit. Keep the existing FFmpeg path available on Macs without the selected native encoder.

## CLI and Server Usage

The Mac disk image and Homebrew cask contain the GUI. Install `gimbaldesk/tap/open-360-link-tools` for just the CLI and server. The original `gimbaldesk/tap/open-360-link` formula and release archives include all three programs. Use `brew install --HEAD gimbaldesk/tap/open-360-link` to compile the current `master` from source. If you installed the CLI or server, substitute `open-360-link-ctl` or `open-360-link-server` for the corresponding `cargo run -p … --` prefix below.

### Command-Line Interface (`open-360-link-ctl`)

Pass `--mock link2` (`link`, `link2`, or `link2c`) to test any command against the simulated camera without physical hardware attached.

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
cargo run -p open-360-link-cli -- image set --brightness 60 --hdr true

# Configure microphone beamforming mode (voice-focus, voice-suppression, music-balance, original, sound-wall)
cargo run -p open-360-link-cli -- audio mode voice-focus
cargo run -p open-360-link-cli -- audio denoise true
```

### HTTP and WebSocket Server (`open-360-link-server`)

Start the daemon on `127.0.0.1:9360`, adding `--mock link2` if no physical camera is connected.

```bash
cargo run -p open-360-link-server -- --bind 127.0.0.1:9360 --mock link2
```

Open [the remote](http://127.0.0.1:9360/) in a browser on the same computer. Hold an arrow with the mouse, touch, Space or Enter. Release it or press Escape to stop. The arrows require a live WebSocket connection. If that connection drops, the server stops the movement when it detects the disconnect. Other controls can still use HTTP.

Use zoom values from 100 to 400 (1× to 4×) and hardware preset indices from 0 to 5. For relative moves, use direction −1, 0 or 1 and speed 0 to 10 on each axis. A scripted HTTP move needs a separate `{"stop":true}` request to `/api/ptz`.

Example REST API requests follow.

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

Connect to `ws://127.0.0.1:9360/ws` for an initial camera snapshot and one reply per command. Send `{"type":"get_state"}` to refresh after a change made elsewhere. Failed camera commands return `status`, `error`, and the current `state` over REST and WebSocket.

Send a standalone `{"type":"ptz","stop":true}` on release. The worker prioritizes stops between snapshot reads and while waiting for tracking. A USB transfer already in progress must finish first. A queued move canceled by a stop returns status `409`. When the queue is full, HTTP requests can receive `503` without a snapshot and WebSocket clients can be disconnected. Reconnect and use the fresh snapshot before sending new commands.

### Running the Desktop GUI from Source

Launch the native GUI, which connects automatically to a physical Insta360 Link camera if present.

```bash
cargo run -p open-360-link-gui
```

## Benchmarks and Measurement Methodology

### macOS time to first live frame

The benchmark used one Apple Silicon Mac running macOS 15.7.1 and an original Insta360 Link. Each cell gives the median from process launch to the first visible camera frame, followed by the range over four interleaved launches with 12 seconds idle between runs.

| App | 1080p at 30 fps | 1080p at 60 fps |
| --- | ---: | ---: |
| [GimbalDesk `5245c2b`](https://github.com/GimbalDesk/open-360-link/commit/5245c2b3a01082c73b06a7d998faf3b0c4c48a77) | **1.30 s** (1.29–1.36) | **1.19 s** (1.16–1.31) |
| [Upstream Open 360 Link `bbdcde3`](https://github.com/lucasoskorep/open-360-link/commit/bbdcde3f0f74cb9ab68c7f45fa99a8cb253f73a6) | 2.30 s (2.16–2.36) | 1.88 s (1.65–1.90) |
| Insta360 Link Controller 2.2.5 build 25 | 5.06 s (3.98–6.56) | 4.34 s (4.17–4.71) |

One ScreenCaptureKit observer timed all three apps. The open-source builds marked the first frame drawn from the physical camera. For the unmodified Insta360 app, the observer detected the preview visually and the camera format was checked against its log. Upstream used FFmpeg 9.0.2. These runs predate the GimbalDesk 1.0.0 and 1.1.0 packages. [Benchmark report](https://github.com/GimbalDesk/open-360-link/commit/f608dbf6ee83920cb3ab69ca918e99a6bf301ae2)

### macOS package size

Download size is the installer file length. Installed size is the sum of regular files in the app bundle, counting each file once and excluding symlinks. One MiB is 1,048,576 bytes. Each GimbalDesk DMG contains one architecture. Insta360 ships a single universal package with additional effects and a camera extension.

| Mac build | Installed app | Desktop installer | Archive used by Homebrew |
| --- | ---: | ---: | ---: |
| Preview `5632158` Apple Silicon | 9.80 MiB | 4.36 MiB | 7.57 MiB |
| Preview `5632158` Intel | 10.77 MiB | 5.81 MiB | 8.06 MiB |
| 1.2.0 Apple Silicon | 9.80 MiB | 4.36 MiB | 7.48 MiB |
| 1.2.0 Intel | 10.77 MiB | 5.81 MiB | 7.96 MiB |
| 1.1.0 Apple Silicon | 9.80 MiB | 4.35 MiB | 7.47 MiB |
| 1.1.0 Intel | 10.76 MiB | 5.80 MiB | 7.95 MiB |
| 1.0.0 Apple Silicon | 10.14 MiB | 5.13 MiB | 8.85 MiB |
| 1.0.0 Intel | 10.32 MiB | 5.28 MiB | 8.98 MiB |
| Insta360 Link Controller 2.2.5 build 25 | 1,191.29 MiB | 736.73 MiB | — |

The [preview](https://github.com/GimbalDesk/open-360-link/commit/5632158acec8d5d31624181471daecaa5cb1b5bd) uses locally packaged release builds for both architectures. The archives include the GUI, CLI, server and documentation, now with the setup screenshot. The screenshot is outside the app bundle and DMG.

For [1.2.0](https://github.com/GimbalDesk/open-360-link/releases/tag/v1.2.0), we verified all seven downloads against the release checksum manifest, mounted both Mac installers and measured the apps inside. The [full platform comparison](../README.md#package-and-app-sizes-v120) excludes separately installed dependencies.

For [1.1.0](https://github.com/GimbalDesk/open-360-link/commit/5f8fec9fa2ae2d444e3e72f7a500c6302c2d9921), we inspected locally packaged release builds. For [1.0.0](https://github.com/GimbalDesk/open-360-link/releases/tag/v1.0.0), we checked the published downloads against GitHub’s SHA-256 digests. We mounted each DMG for those two versions to measure its app. [Official installer](https://wassets.insta360.com/common/5691fa4c032d4c15bbaa33dee8188008/Insta360LinkController_2.2.5%28build25%29.pkg)

## Protocol Documentation

Open 360 Link reverse-engineers the proprietary USB and UVC Extension Unit (`XU1` and `XU2`) protocol from the official Insta360 Link Controller desktop binary to provide model-specific camera controls on macOS, Windows, and Linux.

For disassembly addresses from `Webcam-desktop` v2.0.2, mixed-endian UVC Extension Unit GUIDs, `XU1` and `XU2` selector tables, `ExtendFunction` bitmasks, and the USB firmware upgrade state machine, see [`docs/PROTOCOL.md`](PROTOCOL.md).
