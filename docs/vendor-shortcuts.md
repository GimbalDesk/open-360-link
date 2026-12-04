# Insta360 Link Controller keyboard shortcuts on macOS

This inventory comes from the installed Insta360 Link Controller 2.2.5 app. It
describes the factory key values, the English settings labels, and the conditions
that govern which actions are available. The analysis used the ARM64 slice and
packaged resources offline and cross-checked all 26 default strings in the Intel
slice.

## Camera shortcut defaults

The ordinal is the stable `Webcam::Hotkey::Type` value. The settings row index
can change when model-specific actions are omitted. The key codes are hexadecimal
macOS Carbon virtual key codes. In cells with two codes, the numeric keypad code
comes first. The default strings are shown verbatim.

| Ordinal | Enum case | English settings label | Default value | Virtual key code(s) | Availability |
| ---: | --- | --- | --- | --- | --- |
| 0 | `Device1` | Device 1 | `Ctrl + Option + 1` | `0x53`, `0x12` | Any camera |
| 1 | `Device2` | Device 2 | `Ctrl + Option + 2` | `0x54`, `0x13` | Any camera |
| 2 | `Device3` | Device 3 | `Ctrl + Option + 3` | `0x55`, `0x14` | Any camera |
| 3 | `Device4` | Device 4 | `Ctrl + Option + 4` | `0x56`, `0x15` | Any camera |
| 4 | `AutoTracking` | AI Tracking | `Option + T` | `0x11` | Any camera |
| 5 | `Whiteboard` | Whiteboard | `Option + W` | `0x0d` | Any camera |
| 6 | `Overhead` | Overhead | `Option + O` | `0x1f` | Original Link only |
| 7 | `Deskview` | DeskView | `Option + D` | `0x02` | Any camera |
| 8 | `GimbalUp` | Gimbal up | `Option + Up` | `0x7e` | PTZ drag support |
| 9 | `GimbalDown` | Gimbal down | `Option + Down` | `0x7d` | PTZ drag support |
| 10 | `GimbalLeft` | Gimbal left | `Option + Left` | `0x7b` | PTZ drag support |
| 11 | `GimbalRight` | Gimbal right | `Option + Right` | `0x7c` | PTZ drag support |
| 12 | `GimbalReset` | Center gimbal | `Option + R` | `0x0f` | PTZ drag support |
| 13 | `ZoomIn` | Enlarge | `Option + +` | `0x45`, `0x18` | Any camera |
| 14 | `ZoomOut` | Zoom out | `Option + -` | `0x4e`, `0x1b` | Any camera |
| 15 | `PresetPos1` | Preset 1 | `Option + 1` | `0x53`, `0x12` | Any camera |
| 16 | `PresetPos2` | Preset 2 | `Option + 2` | `0x54`, `0x13` | Any camera |
| 17 | `PresetPos3` | Preset 3 | `Option + 3` | `0x55`, `0x14` | Any camera |
| 18 | `PresetPos4` | Preset 4 | `Option + 4` | `0x56`, `0x15` | Any camera |
| 19 | `PresetPos5` | Preset 5 | `Option + 5` | `0x57`, `0x17` | Any camera |
| 20 | `PresetPos6` | Preset 6 | `Option + 6` | `0x58`, `0x16` | Any camera |
| 21 | `PresetPos7` | Preset 7 | `Option + 7` | `0x59`, `0x1a` | Any camera |
| 22 | `PresetPos8` | Preset 8 | `Option + 8` | `0x5b`, `0x1c` | Any camera |
| 23 | `PresetPos9` | Preset 9 | `Option + 9` | `0x5c`, `0x19` | Any camera |
| 24 | `PresetPos0` | Preset 10 | `Option + 0` | `0x52`, `0x1d` | Any camera |
| 25 | `UiModeSwitch` | Toggle Toolbar Mode | `Option + M` | `0x2e` | Any camera |

`Option` is Carbon `optionKey` (`0x0800`). `Ctrl + Option` is the physical
Control and Option keys, `controlKey | optionKey` (`0x1800`). The editor's Qt
mapping agrees: on macOS `Qt.Key_Meta` is labeled `Ctrl`, `Qt.Key_Alt` is
`Option`, and `Qt.Key_Control` is `Command`. The two Enlarge key codes are
keypad Add and the ANSI Equal/Plus position. Both use the same Option mask.
The default has no Shift bit.

`InitHotkeyGroup` requires a current camera. Original Link means USB PID
`0x4c01` (`CameraInsta::isLink()`). Of the cameras in the
[protocol model table](PROTOCOL.md), PTZ drag is available on `0x4c01`,
`0x4c02`, `0x4c04`, and `0x4c06`. The five gimbal rows are omitted on
`0x4c03` and `0x4c05`. The resulting inventory has 26 rows on an original Link,
25 on later gimbal models, and 20 on those fixed-lens models. All four Device
slots appear with a camera connected. The Device labels can be edited. The
settings UI appends a connected camera's short serial to the displayed label.

## Activation and other keyboard handling

- Without saved settings, `AppSettings::enableGlobalHotkey()` returns false.
  `AppSettings::HotkeyEnabled(int)` checks the per-action setting, then falls
  back to the global flag and finally to false. The listed defaults therefore
  describe the initial key values.
- The active settings UI has a toggle for each row. When a row is toggled,
  `HotkeyManager::setHotkeyEnabled` sets the global flag to whether any active
  row is enabled and restarts the monitor. The separate global checkbox is
  commented out in the packaged QML.
- With the global flag on, `KMMonitor::startMonitor` installs Carbon press
  and release handlers. `KMMonitor::RegisterHotkeys` calls
  `RegisterEventHotKey` with `GetApplicationEventTarget()` and reports
  failures to the settings UI. `HotkeyManager::onHotkeyTriggered` checks the
  row's enabled flag before dispatch. It also checks application activity if
  the global flag is false. The traced startup path skips Carbon registration
  when that flag is false. Foreground-only dispatch for these 26 actions
  remains unverified.
- Focusing a binding editor suspends global monitoring so it can capture a
  combination. On focus loss, the manager restores monitoring according to
  the saved global flag.
- The AI Tracking handler uses `CameraInsta::defaultTrackMode()` to choose
  between `autoTrackClicked` and `autoFramingClicked`. Holding a zoom shortcut
  repeats it through a 100 ms timer until release. The four direction shortcuts
  call `PtzController::movePanTilt` with a signed step of 0.5 on one axis.
- The teleprompter defines a separate, window-local shortcut set in
  `:/qml/qml/modules/teleprompter/TeleprompterPlayerWindow.qml`. Space toggles
  play/pause except during a countdown. Up and Down move one line. These use
  `Qt.WindowShortcut` while the player is visible.

## Evidence and verification

- Bundle path `/Applications/Insta360 Link Controller.app`. Both
  `CFBundleShortVersionString` and `CFBundleVersion` are `2.2.5`.
- Universal executable `Contents/MacOS/Webcam-desktop`. SHA-256
  `11658e5df6a5ab848d3644757f3aa62e54facee50eabcfd5a6e1d8a5463635b7`.
  ARM64 UUID `2747A4C3-C514-3936-A59C-940688CF7DA0`.
- `Webcam::Hotkey::staticMetaObject` (`0x10c024ac8`) points to the string and
  metadata tables at `0x1013901d4` and `0x10137ec60`. The `Type` enum's
  26 name/value pairs start at word 41 of the metadata table.
- `HotkeyManager::InitHotkeyGroup` (`0x1001ed214`) pairs each
  `AppSettings::Hotkey…` getter with an ordinal. The initializer at
  `0x1001ef134` also calls `getDefaultHotkeyValue` and passes the result with
  the settings value to the normalization helper at `0x1001e9e18`.
  All 26 absent-setting getter literals (`0x1002a44f0–0x1002a5bb0`) agree with
  `getDefaultHotkeyValue` (`0x1001ee2a8`). The latter dispatches through
  26 unsigned 16-bit offsets at `0x10136c748`, in units of four bytes from
  `0x1001ee324`. Both per-row and bulk key reset reference this function.
  The Intel slice's corresponding function at `0x10021f9f0` uses signed
  32-bit displacements from the table at `0x100220048`.
- Model filters are at `0x1001ed3e0` and `0x1001ed474`.
  `CameraInsta::isLink` (`0x100138944`) checks for `0x4c01`.
  `CameraDeviceSupporter::UpdateUIStatus` assigns the PTZ-drag flag with the PID
  comparisons at `0x100127f58` and the store at `0x100128068`.
  `supportPTZDrag` reads that field at `0x100128dc4`.
- `HotkeyManager::InitHotkeyNames` (`0x1001e6650`) uses the translation keys
  in `Contents/translations/en-US.json`. It appends the slot number to the
  localized Device and Preset labels. Device default names are assembled by
  `getDefaultHotkeyName` (`0x1001e62ac`).
- In `KMMonitor::RegisterHotkeys` (`0x1001f7db8`), the Ctrl and Option
  token handling leads to `0x1001f7e90` and `0x1001f7f74`. The arrow key
  parser is at `0x1001f851c`. The single-character mapper at `0x1001f9520`
  dispatches on ASCII minus `0x2b` using unsigned 16-bit offsets from
  `0x10136ca7a`, in units of four bytes from `0x1001f955c`. Its digit
  and plus/minus cases append both virtual key codes.
- Startup gates Carbon registration at `0x1001f7864`. Dispatch in
  `HotkeyManager::onHotkeyTriggered` starts at `0x1001e8410`, with mode
  selection at `0x1001e8f1c`. `KMMonitor::onKeyPressed` sets the zoom timer
  interval at `0x1001f7438` and starts it for ordinals 13–14 at `0x1001f75c8`.
- The Qt resource registration at `0x1003a88b4` uses version 3 and the
  resource tree, names, and data arrays at `0x1075a55c8`, `0x1075a7c32`,
  and `0x1075ac130`. The resource paths are
  `:/qml/qml/modules/preference/HotKeySettings.qml`,
  `:/qml/qml/def/DefHotKeyEditor.qml`, and the teleprompter resource above.
  Their payloads start at universal-file offsets `0x186c0256`,
  `0x18660b22`, and `0x186992d7`, with lengths 4180, 12084, and 8880 bytes.
  Settings and teleprompter payloads use Qt's four-byte uncompressed size
  followed by a zlib stream. The key editor payload is plain UTF-8.

The following commands print the dispatch tables, related disassembly, and
the English translation entries without launching the vendor application.

```bash
app='/Applications/Insta360 Link Controller.app'
bin="$app/Contents/MacOS/Webcam-desktop"
shasum -a 256 "$bin"
dwarfdump --uuid "$bin"
lldb --batch \
  -o "target create --arch arm64 '$bin'" \
  -o 'memory read --format x --size 2 --count 26 0x10136c748' \
  -o 'disassemble --start-address 0x1001ee2a8 --end-address 0x1001ee8f0' \
  -o 'disassemble --start-address 0x1001ed214 --end-address 0x1001ed94c' \
  -o 'disassemble --start-address 0x1002a44f0 --end-address 0x1002a5bb0' \
  -o 'memory read --format x --size 2 --count 48 0x10136ca7a' \
  -o 'disassemble --start-address 0x1001f9520 --end-address 0x1001fcf30'
lldb --batch \
  -o "target create --arch x86_64 '$bin'" \
  -o 'memory read --format x --size 4 --count 26 0x100220048' \
  -o 'disassemble --start-address 0x10021f9f0 --end-address 0x100220048'
rg -n '"moreset_key_' "$app/Contents/translations/en-US.json"
```

These observations establish the bindings and code paths for this build.
Successful registration alongside other macOS shortcuts, physical layouts
other than ANSI, and execution on a connected camera were not tested.
