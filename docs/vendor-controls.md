# Insta360 Link Controller controls

Reference for **macOS 2.2.5**, inspected on 2026-12-04. The installed `/Applications/Insta360 Link Controller.app/Contents/Info.plist` reports `2.2.5` for both bundle version fields. **Bundle** evidence below comes from the English and Simplified Chinese files in `Contents/translations/`, the embedded QML under `:/qml/qml/` in `Contents/MacOS/Webcam-desktop`, and the named native handlers in its arm64 slice. **Insta360** links document product behavior. Hardware, firmware gating and macOS shortcut delivery were not exercised.

See [Vendor shortcuts](vendor-shortcuts.md) for the configurable Hotkeys entries and their factory bindings. A button, gesture, mouse hold or focused-window key can invoke an action independently of that table.

## Device, preview and recording

| Area | User-facing controls and scope |
| --- | --- |
| Device and preview | Choose a connected camera from the device selector. Toggle live preview and set aspect ratio, resolution, frame rate and horizontal or vertical flip where available. On Windows, Insta360 documents closing the preview before another app opens the camera stream. **Bundle** `RightSettingTopBar.qml`, `BottomControl.qml`. [Insta360 interface overview][interface], [v2.2.1+ interface guide, Chinese][layout] |
| Audio | Enable or disable audio in the client, select a camera or external microphone, and adjust input level on the Link 2 series. Link 2/2C offer Voice Focus, Voice Suppression and Music Balance. The Pro pair offer Standard, Wide, Focus and Original. The v2.2.1 layout exposes audio controls by the microphone in the lower left. Earlier versions put the volume control under Settings. [Insta360 audio guide][audio], [audio specifications by model][audio-specs], [model comparison, Chinese][comparison] |
| Capture | Save a screenshot or start, pause, resume and stop local video recording. The controller asks before a switch to Toolbar Mode ends video recording. AI Recording is a separate InSight sign-in flow for audio capture, transcription and summaries, with controls for marks, settings and recording history. **Bundle** `BottomControl.qml`, `webcam.qml`, `ExitRecordingToolbarPop.qml`. [Insta360 interface overview][interface], [v2.2.1+ interface guide, Chinese][layout] |
| Remote control | Open **Remote Control** and scan the QR code on a phone on the same network as the computer. The remote UI can recall scenes, adjust framing and change modes, effects, image, audio, gesture and mirror settings while the camera remains connected to the desktop client. [Insta360 connection guide][connect], [v2.2.1+ interface guide, Chinese][layout] |

## View, modes and presets

- **Pan, tilt and zoom.** In View or Toolbar Mode, use the onscreen joystick/directional controls and reset the motorized gimbal. Click a direction to nudge it, hold the onscreen direction to keep moving, or drag the joystick or live preview to aim. The preview wheel zooms. The View zoom buttons can be held to repeat, and the numeric control accepts a zoom value. The documented digital zoom limit is 4×. **Bundle** `DefControlPanel.qml`, `DefCamera.qml`, `DefAdjustment.qml`. [Insta360 gimbal reset][reset], [v2.2.1+ interface guide, Chinese][layout]
- **Tracking and presentation.** Toggle motorized AI Tracking or digital Auto Framing on the device that supports it. Available options include single/group tracking, target selection, composition and zoom, tracking speed, tracking boundaries and pause-track areas. Use standard Whiteboard or the virtual-camera Smart Whiteboard where offered. DeskView corrects perspective for a downward desk shot. Original Link also has Overhead Mode for a dedicated mount. The gesture switches cover palm tracking/framing, L-sign zoom and V-sign whiteboard where supported. [Insta360 AI Tracking][tracking], [Whiteboard][whiteboard], [DeskView][deskview], [gestures][gestures]
- **Scene presets.** Save and recall up to ten scenes. Scenes can store view, AI mode, effects and image settings, and the 2.2.5 tooltip also lists audio mode and overlays. Preset actions include update, rename and delete. The menu exposes **Set as default** / **Remove as default** when the camera supports firmware presets. The tooltip describes applying a default scene when the camera connects. Image color presets are separate. **Bundle** `RightTopPreset.qml`, `CustomPresetContextMenu.qml`, `new_preset_scene_tooltip`, `set_default_preset_tooltip`. [Insta360 v2.2.1+ interface guide, Chinese][layout]

## Effects, settings and window controls

- **Image and effects.** Adjust exposure (auto or manual, compensation, ISO and shutter where offered), white balance, brightness, contrast, saturation, sharpness, focus, anti-flicker and HDR. On supported Link 2-series cameras, toggle the Virtual Camera for background blur, bokeh and replacement, green-screen keying, filters, makeup, beautify and Smart Whiteboard. Overlays can add text, images or videos, reorder layers, and hide or lock them. Select **Insta360 Virtual Camera** in the receiving app to transmit virtual effects. The 2.2.5 UI reports a 50/60 fps limit for the virtual stream and disables overlays at 4K. **Bundle** `ImageScreen.qml`, `OverlayControl.qml`, `virtual_camera_not_support_high_framerate`, `overlay_control_unsupported_4k_tooltip`. [Insta360 interface overview][interface], [virtual-camera setup in OBS][virtual], [v2.2.1+ interface guide, Chinese][layout]
- **Settings and maintenance.** Choose language, appearance and screenshot/recording folders. Camera settings include supported compatibility options such as portrait/high frame rates, low resolution and leveling. Other areas cover gestures, audio, AI Recording and Hotkeys. About provides controller and firmware versions and serial number. The client also offers firmware/update checks, factory reset, and client/camera log retrieval. Version 2.2.1 moved several camera and audio settings out of the older **More** pane. **Bundle** `SettingLeftPane.qml`, `VideoSettings.qml`, `Convention.qml`. [Insta360 version guide][version], [portrait setup][portrait], [privacy settings][privacy], [factory reset][factory], [model comparison, Chinese][comparison]
- **Windows and menus.** Switch between the full window and compact Toolbar Mode, or use the macOS window buttons for minimize, full screen and restore. The main close-button preference chooses **Minimize to Tray** or **Exit Application**. The status menu exposes Preferences, Show Main Window, Toolbar Mode and Quit. Teleprompter has a script editor/TXT import, playback, text styling, scroll speed, countdown, reading guide, loop and Always on Top. **Bundle** `TopBarWin.qml`, `Convention.qml`, `webcam.qml`, `TeleprompterScriptEditor.qml`, `TeleprompterPlayerWindow.qml`. [Insta360 v2.2.1+ interface guide, Chinese][layout]

## Fixed inputs and holds

| Input | Effect and evidence |
| --- | --- |
| **Space**, **↑**, **↓** in the Teleprompter player | Space starts/pauses/resumes playback and ignores auto-repeat. Up/Down move one line per activation. The hooks are scoped to the visible player window and ignore input during countdown. **Bundle** `TeleprompterPlayerWindow.qml`, `togglePlayPause`, `moveByLine`. |
| **↑** and **↓** on an active adjustable slider | Step the slider while its adjustment buttons are visible. **Return/Enter** submits inline zoom or preset-name editing. **Esc** dismisses the overlay add menu. These bindings belong to the relevant widget. **Bundle** `DefSlider.qml`, `CustomZoomButton.qml`, `CustomPresetItem.qml`, `OverlayControl.qml`. |
| Tracking Area boundary editor | Drag the preview or click and hold its onscreen direction arrows to move the gimbal. The English tooltip says “arrow keys,” while the Chinese tooltip specifies clicking the arrows around the image. The packaged editor wires mouse controls without a corresponding keyboard handler, and the native hotkey dispatcher checks for the open editor. A fixed keyboard arrow binding here is unconfirmed. **Bundle** `tracking_angle_tip` in both locales, `TrackingAngleSetting.qml`, `Webcam::HotkeyManager::onHotkeyTriggered`. |
| Assigned gimbal movement key | The native dispatcher starts pan/tilt for the bound direction and has a release path that stops motion. The assigned chord comes from Hotkeys. **Bundle** `Webcam::HotkeyManager::onHotkeyTriggered` and `onHotkeyReleased`. |
| Camera touch key and Stream Deck | Tap to toggle tracking on Link, Link 2 and Link 2 Pro or framing on Link 2C Pro. Double tap recenters Link, Link 2 and Link 2 Pro or switches Link 2C Pro zoom between 1× and 1.5×. On the Pro pair, triple tap then hold for five seconds to enter firmware U-Disk mode. A configured Stream Deck preset key recalls on a click and overwrites on a three-second hold. [Insta360 AI Tracking][tracking], [gimbal reset][reset], [Pro touch-key guide][touch], [Pro manual, Stream Deck presets][streamdeck] |

The official Pro manual screenshot labeled **v2.2.0_build30** shows the **Hotkeys** settings entry. The **v2.2.1+** guide documents the Hotkeys settings location and the Toolbar Mode button. These sources leave desktop keyboard defaults and changes between versions unspecified. In the **2.2.5 bundle**, each action has its own enable switch under **Global Shortcuts**. The column tooltip describes allowing assigned actions while the client is in the background. The fixed player and widget bindings above have their own focus rules. Native macOS menu accelerators were unverified. **Bundle** `HotKeySettings.qml`, `hotkey_switch_tips`. [Insta360 v2.2.0 screenshot][older], [v2.2.1+ interface guide, Chinese][layout]

## Model differences

| Models | Differences relevant to control parity |
| --- | --- |
| **Link** | Motorized pan/tilt and single-person AI Tracking with gimbal reset. Only Link has Overhead Mode and can use its gimbal for portrait rotation. Standard Whiteboard and DeskView are available. Virtual Camera and its effects are unavailable. [Insta360 model comparison, Chinese][comparison], [AI Tracking][tracking], [portrait setup][portrait] |
| **Link 2 / Link 2 Pro** | Motorized pan/tilt, single/group AI Tracking, pause-track areas, gimbal reset, desk/whiteboard modes and virtual effects. The gimbal tilts down for privacy and can be lifted to wake. Link 2 has a configurable **Mute in Privacy Mode** setting. Link 2 Pro mutes in Privacy Mode by default. [Insta360 model comparison, Chinese][comparison], [AI Tracking][tracking], [privacy guide][privacy] |
| **Link 2C / Link 2C Pro** | Fixed camera body, digital zoom and Auto Framing. DeskView, whiteboard modes and virtual effects are available. The physical privacy switch covers the lens. Control microphone input separately. [Insta360 model comparison, Chinese][comparison], [privacy guide][privacy], [Pro touch-key guide][touch] |

Insta360 distinguishes camera-stored settings such as digital zoom and image parameters, client-stored settings such as shortcuts and Toolbar Mode, and session-only settings such as manual gimbal offsets on Link 2/2 Pro. These persistence rules are separate from factory key defaults. [Insta360 model comparison, Chinese][comparison]

[audio]: https://onlinemanual.insta360.com/link2/en-us/operating-tutorials/audio/audio-microphone
[audio-specs]: https://onlinemanual.insta360.com/link2cpro/en-us/faq/specs/audio
[comparison]: https://onlinemanual.insta360.com/link/zh-cn/operating_tutorials/client/feature-comparison
[connect]: https://onlinemanual.insta360.com/link/en-us/operating-tutorials/camera-connect/connect
[deskview]: https://onlinemanual.insta360.com/link2cpro/en-us/operate-guide/feature/deskview
[factory]: https://onlinemanual.insta360.com/link2pro/en-us/faq/operation-guide/factory-reset
[gestures]: https://onlinemanual.insta360.com/link/en-us/operating-tutorials/function-mode/gesture-control
[interface]: https://onlinemanual.insta360.com/link2pro/en-us/tutorial/link-controller/software-interface
[layout]: https://onlinemanual.insta360.com/link/zh-cn/operating_tutorials/client/new-version-intro
[older]: https://wassets.insta360.com/common/015a6aed7df5484b84fcbd84fae8d088/Link%202C%20Pro%20%26%20Link%202%20Pro_User%20Manual_EN.pdf#page=49
[portrait]: https://onlinemanual.insta360.com/link/en-us/operating-tutorials/reframe-live/portrait-mode
[privacy]: https://onlinemanual.insta360.com/link/en-us/operating-tutorials/function-mode/privacy-mode
[reset]: https://onlinemanual.insta360.com/link/en-us/operating-tutorials/step/gimbal-reset
[streamdeck]: https://wassets.insta360.com/common/015a6aed7df5484b84fcbd84fae8d088/Link%202C%20Pro%20%26%20Link%202%20Pro_User%20Manual_EN.pdf#page=41
[touch]: https://onlinemanual.insta360.com/link2pro/en-us/tutorial/first-use/basic-use
[tracking]: https://onlinemanual.insta360.com/link/en-us/operating-tutorials/track/ai-track
[version]: https://onlinemanual.insta360.com/link/en-us/operating-tutorials/client/view-upgrade
[virtual]: https://onlinemanual.insta360.com/link/en-us/operating-tutorials/reframe-live/obs
[whiteboard]: https://onlinemanual.insta360.com/link/en-us/operating-tutorials/function-mode/whiteboard-mode
