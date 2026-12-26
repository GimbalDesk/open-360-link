# Open 360 Link

Set up your Insta360 Link webcam for calls, streams, or recordings. Open 360 Link is a free, open-source app for **macOS, Windows, and Linux**. Preview your shot, adjust the camera, and save settings you want to use again. Camera controls work offline over USB.

**[Download the latest release](https://github.com/GimbalDesk/open-360-link/releases/latest)** · **[Try the interactive browser demo](https://gimbaldesk.github.io/open-360-link/)**

[Supported cameras](docs/development.md#supported-hardware) · [Keyboard shortcuts](docs/shortcuts.md)

![A camera preview beside controls for presets, pan, tilt, zoom, and tracking](docs/images/open-360-link.webp)

*The browser demo lets you try the controls with a simulated Link 2.*

Compatible with **Insta360 Link**, **Link 2**, **Link 2C**, **Link 2 Pro**, and **Link 2C Pro**. Available controls vary by model.

## Install

Use the **Downloads** table on the [latest release page](https://github.com/GimbalDesk/open-360-link/releases/latest) to pick the build for your computer.

- **macOS** — Choose the file ending in `macos-arm64.dmg` for Apple Silicon or `macos-x86_64.dmg` for Intel. Open it, drag **Open 360 Link** to **Applications**, then launch it from there. If macOS blocks the app, see [first-launch instructions](#if-macos-blocks-open-360-link).
- **Windows** — Extract the `windows-x86_64.zip` file and run `open-360-link-gui.exe`. Allow desktop apps to use the camera in **Settings → Privacy & security → Camera**.
- **Linux** — Extract the `linux-x86_64.tar.gz` or `linux-arm64.tar.gz` file for your processor. Run `./open-360-link-gui` from the extracted folder.

On **Windows and Linux**, live preview requires [FFmpeg 5.1 or later](docs/development.md#platform-notes). Check that `ffmpeg -version` works in a new terminal, then restart Open 360 Link. On **macOS**, preview works without FFmpeg. [MP4 recording](docs/recording.md) requires FFmpeg on all three platforms.

### Update the desktop app

Open **App settings → About** to check for a new release. Turn on **Check for updates automatically** for a daily check while the app is open. The app shows an **Update available** badge next to Settings. On supported installations, choose **Install and restart** or separately enable **Automatically install updates on quit**. Both automatic options start off.

Automatic checks run at most once every 24 hours per installation channel. Manual checks reuse a recent result for one minute. Installing an update separately downloads its signed details and the package. If installation fails, choose **Download directly** or use the [release page](https://github.com/GimbalDesk/open-360-link/releases/latest).

On **Windows and Linux**, versions through 1.4.1 need one manual upgrade to a package with the installer. Extract the whole download into its own writable folder and keep personal files outside it. Updates replace the app, CLI and server together. Close the CLI and server before updating. The previous folder stays beside the app with a `.previous-vX.Y.Z` suffix. You can remove that backup once you've checked the new version. If installation is unavailable, choose **View release** and extract the download into a fresh folder.

### Install with Homebrew on macOS

For the desktop app in **Applications**, run `brew install --cask gimbaldesk/tap/open-360-link-app`. This installs the same app as the Mac disk image. Choose either method for a single copy. Use **App settings → About** to check for updates and optionally install them on quit on macOS 12 or later.

- For MP4 recording, run `brew install ffmpeg` if needed. Camera controls, screenshots and preview work without it.
- For the CLI and server alongside the app, run `brew install gimbaldesk/tap/open-360-link-tools`.
- Already using the original `gimbaldesk/tap/open-360-link` formula? Keep updating through Homebrew or [switch to the cask](https://github.com/GimbalDesk/homebrew-tap#switch-from-the-original-formula) to put the app in Applications.

### If macOS blocks Open 360 Link

The DMG and Homebrew cask install the same app. Apple hasn’t notarized it, so you may see **“Open 360 Link” Not Opened** on first launch. These steps apply only when Apple says it couldn’t verify the app. If macOS reports damage or malware, stop and follow [Apple’s security guide](https://support.apple.com/en-us/102445).

1. Click **Done** to keep the app in Applications.
2. If you trust the download, open **System Settings → Privacy & Security**. Under **Security**, click **Open Anyway** next to **Open 360 Link**.
3. Click **Open Anyway** again (or **Open**) and authenticate if asked.

[See all three prompts and what to do if the button is missing](https://github.com/GimbalDesk/open-360-link/blob/master/docs/macos-first-launch.md)

## Getting started

On macOS, allow **Camera** access for preview and **Microphone** access to record sound.

1. Connect the Link by USB. The app detects it automatically. If you have several cameras, choose one from the list on the right. Click **Refresh cameras** if a camera is missing.
2. Select **Manual** below the preview. On motorized models, drag the preview to aim. Scroll over it to zoom. Use the format picker to change resolution, aspect ratio, or frame rate.
3. If your meeting app needs the camera to itself, click **Pause** next to the format picker to release the video stream. You can still use the camera controls. After the call, click **Resume preview**.

The app remembers the format for each camera it can identify. After an upgrade, the first identified camera inherits your previous settings. Other cameras start at 1080p30 with locking off. If the app can't identify a camera, your changes last for that session.

On macOS, the preview follows format changes made by another app. When live video differs from your selection, the picker shows the live format. Click **Restore** to try your saved format again if the camera lists it as supported. A change in resolution or frame rate ends and saves an active recording.

On macOS, select a format and click the padlock beside the format picker to keep a meeting app from rotating the Link. The padlock stays closed while the camera switches formats and dims if the switch takes longer than half a second. Hover over the padlock or format picker to confirm **Format locked**. You can still pan, tilt and zoom. To move the padlock into the format menu, open **Settings → General → Preview toolbar** and uncheck **Show format lock button**. This keeps your lock setting.

The format lock is available on macOS only. It lasts while preview runs, including in compact mode. Turning it off, pausing, switching cameras, losing the stream or quitting releases it. The app remembers your choice per camera and tries again when preview starts. If another app holds the lock, Open 360 Link keeps showing the shared feed and retries briefly. **Lock unavailable** means other apps can still change the format. Turn the lock off if another app has trouble opening the camera.

On the original Link, returning to the previous orientation in **Manual** restores pan, tilt and zoom if rotation reset them. Moving the camera, recalling a position, enabling tracking or pausing preview cancels the restore. The original Link supports native 4K in landscape only. Its padded portrait formats appear under **9:16** with their exact pixel dimensions.

If the camera is briefly busy or live video stops, Open 360 Link retries automatically. If the camera remains busy, stop video in the other app and click **Retry preview**. After a USB disconnect, the app reconnects when it recognizes the same camera. A paused preview stays paused. If the app can't tell which camera returned, choose one from the list.

Open **Settings → Camera logs** to check the incoming frame rate, automatic retries and frames skipped by the preview. On macOS you can also check whether the format lock is active. Viewing these details leaves the camera running.

On supported cameras, the buttons below the preview also let you follow a person with **Tracking**, keep them in frame with **Auto frame**, show a whiteboard, or switch to **Desk view** or **Overhead** for a tabletop shot.

### Save a position

On motorized models, open **Framing → Presets** and click **Add preset** to save your current angle and zoom. For example, save one shot for your face and one for your desk. Click a preset thumbnail to return to that shot.

### Adjust the image

Use the **Image** tab to adjust exposure, focus, white balance, and color. Click **Save profile** to keep a setup you like for later, or **All auto** to return exposure, white balance, and focus to automatic control.

In **1.2.0 and later**, **Color → Reset sliders** restores the camera’s defaults for brightness, contrast, saturation, and sharpness. Click **More adjustments** first if the color controls are collapsed.

## More you can do

- **Capture video and stills.** Save PNG screenshots or record MP4s in H.264 or H.265 (HEVC) with a microphone of your choice. To find your files, go to **App settings → General → Capture folders** and click **Open folder** next to **Screenshots** or **Recordings**. [Recording setup and FFmpeg requirements](docs/recording.md)
- **Keep controls handy during a call.** Switch to the compact toolbar or customize your keyboard shortcuts under **App settings → Controls**. [Keyboard shortcuts](docs/shortcuts.md)
- **Tune the camera itself.** On supported models, the **Device** tab offers gesture controls, microphone modes, mirroring, and horizon leveling.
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

The app column counts the Mac app bundle or the Windows/Linux GUI executable after extraction. Windows and Linux downloads also include the CLI, server, and docs. Sizes exclude separately installed dependencies such as FFmpeg. [1.2.0 release assets](https://github.com/GimbalDesk/open-360-link/releases/tag/v1.2.0) · [Mac preview and Homebrew archive sizes](docs/development.md#macos-package-size)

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
