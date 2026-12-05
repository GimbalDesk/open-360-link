# Keyboard shortcuts

Open **App settings → Controls** to view or change the 26 camera shortcuts. The defaults are active while the Open 360 Link window is focused. **Allow shortcuts in the background** is off by default on macOS, Windows, and Linux X11. Wayland uses focused-window shortcuts.

## Default keys

Use **Option** on macOS and **Alt** on Windows and Linux. **Ctrl** means the physical Control key. The app matches the physical key position when available and requires the exact modifiers. To zoom in, hold **Option/Alt** and press the key at the US **= / +** position or keypad **+**. Leave **Shift** released. The digit and minus bindings also accept the corresponding keypad keys.

| Default | Action |
| --- | --- |
| **Option/Alt + T** | Toggle AI Tracking or Auto Framing. |
| **Option/Alt + W** | Toggle standard Whiteboard. |
| **Option/Alt + O** | Toggle Overhead on the original Link. |
| **Option/Alt + D** | Toggle DeskView. |
| **Option/Alt + ↑ / ↓ / ← / →** | Nudge the motorized gimbal up, down, left, or right in **Manual**. |
| **Option/Alt + R** | Reset the view on a motorized model. |
| **Option/Alt + = / keypad +**, **Option/Alt + −** | Zoom in or out by 0.1×, from 1× to 4×. |
| **Option/Alt + M** | Switch between the main window and the compact toolbar. An active recording continues. |
| **Option/Alt + 1–9**, **Option/Alt + 0** | Recall saved positions 1–9 or 10 on the selected camera. |
| **Ctrl + Option/Alt + 1–4** | Select camera 1–4 in the current camera list. |

- **Tracking and presentation.** The tracking key uses AI Tracking on the original Link and Auto Framing on fixed-lens models. When the camera offers both, its default tracking setting determines the choice. AI Tracking looks for a person before it locks on. Press the active mode's shortcut again to return to **Manual**. The tracking shortcut is paused in Whiteboard and Overhead. To enter DeskView, use a landscape format and leave Whiteboard or Overhead first.
- **Pan, tilt, zoom, and reset.** Zoom and directional nudges accept key repeat. Zoom shortcuts are paused in Smart Whiteboard. **Reset view** centers the gimbal and returns zoom to 1× in Manual or Whiteboard, clears the framing offset in AI Tracking or Auto Framing, and restores the default angle in DeskView or Overhead. The fixed-lens Link 2C and Link 2C Pro skip the gimbal and reset commands.
- **Camera selection.** The numbers follow the USB camera order in the selector, from top to bottom. They can change when devices are rediscovered. A number beyond the current list does nothing. Stop recording before switching cameras.
- **Position recall.** The shortcuts count saved cards in display order, skipping empty slots. Deleting a card can shift the numbers of later cards. A number with no saved card does nothing. Use **Manual** and let the gimbal stop before recalling a position. The original Link stores up to ten positions on this computer for each camera. This version opens existing six-slot preset files, and you need this version or later to reopen a file with a saved position in any of slots 7–10. Other motorized models use the slots reported by the camera, up to six. Position recall requires a motorized model. [Save a position](../README.md#save-a-position)

On macOS, Windows, and X11, the compact toolbar asks the window manager to stay above other windows. On Wayland, the desktop manages window stacking.

All shortcut rows are editable, including when a camera is disconnected. Framing and position recall require available camera controls and can pause during discovery, privacy mode, a drag, or a pending move. The window-mode shortcut also works without a camera.

## Change, disable, or restore a shortcut

1. In **App settings → Controls**, expand the group that contains the action. **Camera & window modes** starts open. The numbered shortcuts are under **Saved positions** and **Camera selection**.
2. Select the action or its displayed key, then press the new combination. The app saves it immediately. If the combination is reserved or already assigned, the editor stays open so you can try another. **Esc** or **Cancel** ends editing. Switching settings tabs or taking focus away from the app also cancels capture.
3. While editing a row, choose **Clear** to remove its binding or **Reset** to restore a customized binding. Use **Tab** to reach these buttons from the keyboard. If another action uses the default, clear or change that binding first. **Reset all** at the top restores all 26 assignments and keeps your background preference.

Close Settings before trying the keys. Camera shortcuts pause in Settings, menus, camera dialogs, and the Smart Whiteboard preview, and while you edit text. Release and press a key again if you held it while closing one of these controls. With focused-window input, arrow shortcuts also yield to controls that have keyboard focus. The editor reserves the App settings shortcut wherever the comma appears on your keyboard layout. On macOS, the default zoom-in shortcut uses **Option** with the physical US **= / +** position or keypad **+**.

Background shortcuts use system registration while another app is active. On macOS, use Control, Option, or Command, or a function key from **F1** through **F20**. On Windows and X11, use Ctrl or Alt, or a function key supported by the system. Windows resolves physical positions using the active keyboard layout. If a group shows an issue count, expand it to see which key failed to register. Other physical keys for the same shortcut can still work. In the background, holding a zoom command repeats at 100 ms intervals on macOS and Windows. On X11, motion uses desktop key repeat with a 100 ms minimum interval.

## Fixed controls and differences from Insta360 Link Controller

- **Command + ,** on macOS or **Ctrl + ,** on Windows/Linux opens App settings. **Esc** closes Settings or the preview format picker, or exits the toolbar after its panel is closed. **Tab / Shift + Tab** moves focus and **Enter / Space** activates a focused control. Drag the preview to pan and tilt where supported, or scroll over it to zoom. These controls sit outside the camera shortcut editor.
- The default camera keys follow Insta360 Link Controller 2.2.5 on macOS. Insta360 starts with the actions disabled and uses per-action enable switches. Open 360 Link starts with the keys active in the focused window and uses one background opt-in where supported. [Vendor shortcut reference](vendor-shortcuts.md)
- Use the app's on-screen controls for preview, screenshots, recording, Smart Whiteboard, image profiles, and audio settings. The vendor's scene presets can store additional settings beyond a saved view. Its teleprompter has its own player keys, and gestures, the camera touch key, the phone remote, and Stream Deck controls are separate from desktop shortcut assignments. See [Insta360 Link Controller controls](vendor-controls.md).

## Possible improvements

- Show which shortcuts the selected camera supports and why an action is temporarily unavailable.
- Show the current shortcut on each preset card and next to each camera in the selector. Offer camera assignments that stay with the same device after reconnecting.
- Add optional keys for common on-screen actions such as pausing preview or taking a screenshot.
