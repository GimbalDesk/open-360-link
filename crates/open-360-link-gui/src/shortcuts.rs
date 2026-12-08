use crate::locale::tr_format;
use std::{
    collections::{HashMap, HashSet},
    fmt,
};

use egui::{Context, Event, Id, InputState, Key, Modifiers};
use serde::{de, Deserialize, Deserializer, Serialize, Serializer};

use crate::{preference_file::LocalPreference, shortcut_actions::ShortcutAction};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Deserialize, Serialize)]
#[serde(default)]
struct ShortcutModifiers {
    ctrl: bool,
    alt: bool,
    shift: bool,
    cmd: bool,
}

impl ShortcutModifiers {
    const ALT: Self = Self {
        ctrl: false,
        alt: true,
        shift: false,
        cmd: false,
    };

    const PRIMARY: Self = Self {
        ctrl: !cfg!(target_os = "macos"),
        alt: false,
        shift: false,
        cmd: cfg!(target_os = "macos"),
    };

    fn from_egui(modifiers: Modifiers) -> Self {
        let mac = cfg!(target_os = "macos");
        Self {
            ctrl: modifiers.ctrl || (!mac && modifiers.command),
            alt: modifiers.alt,
            shift: modifiers.shift,
            cmd: modifiers.mac_cmd || (mac && modifiers.command),
        }
    }

    fn to_egui(self) -> Modifiers {
        Modifiers {
            ctrl: self.ctrl,
            alt: self.alt,
            shift: self.shift,
            mac_cmd: self.cmd,
            command: if cfg!(target_os = "macos") {
                self.cmd
            } else {
                self.ctrl
            },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize, Serialize)]
pub(crate) struct Shortcut {
    modifiers: ShortcutModifiers,
    #[serde(serialize_with = "write_key", deserialize_with = "read_key")]
    key: Key,
}

fn write_key<S: Serializer>(key: &Key, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(key.name())
}

fn read_key<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Key, D::Error> {
    let name = String::deserialize(deserializer)?;
    Key::from_name(&name).ok_or_else(|| de::Error::custom(format!("Unknown key {name}")))
}

const OPEN_SETTINGS: Shortcut = Shortcut::new(ShortcutModifiers::PRIMARY, Key::Comma);

impl Shortcut {
    const fn new(modifiers: ShortcutModifiers, key: Key) -> Self {
        Self { modifiers, key }
    }

    fn from_key(key: Key, physical_key: Option<Key>, modifiers: Modifiers) -> Self {
        // The native hotkey API uses keycodes. Option can also change the logical symbol on macOS.
        Self::new(
            ShortcutModifiers::from_egui(modifiers),
            physical_key.unwrap_or(key),
        )
    }

    fn matches(self, other: Self) -> bool {
        self.modifiers == other.modifiers
            && (self.key == other.key || (self.key == Key::Plus && other.key == Key::Equals))
    }

    fn conflicts_with(self, other: Self) -> bool {
        self.matches(other) || other.matches(self)
    }

    fn reserved(self) -> bool {
        let modifiers = self.modifiers.to_egui();
        self == OPEN_SETTINGS
            || matches!(
                self.key,
                Key::Escape
                    | Key::Tab
                    | Key::Enter
                    | Key::Space
                    | Key::Cut
                    | Key::Copy
                    | Key::Paste
            )
            || (self.modifiers == ShortcutModifiers::default() && is_arrow(self.key))
            || (modifiers.command && matches!(self.key, Key::X | Key::C | Key::V))
            || (cfg!(target_os = "windows")
                && ((modifiers.shift && matches!(self.key, Key::Delete | Key::Insert))
                    || (modifiers.ctrl && self.key == Key::Insert)))
    }
}

fn is_arrow(key: Key) -> bool {
    matches!(
        key,
        Key::ArrowUp | Key::ArrowDown | Key::ArrowLeft | Key::ArrowRight
    )
}

impl fmt::Display for Shortcut {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let names = egui::ModifierNames {
            mac_cmd: "Command",
            concat: " + ",
            ..egui::ModifierNames::NAMES
        };
        let modifiers = names.format(&self.modifiers.to_egui(), cfg!(target_os = "macos"));
        if !modifiers.is_empty() {
            write!(formatter, "{modifiers} + ")?;
        }
        let key = if self.key == Key::Plus {
            "+ / ="
        } else if is_arrow(self.key) {
            self.key.name()
        } else {
            self.key.symbol_or_name()
        };
        formatter.write_str(key)
    }
}

fn factory(action: ShortcutAction) -> Shortcut {
    use ShortcutAction::*;

    // Insta360 registers ZoomIn on both keypad Add and the ANSI Equals position with Option alone.
    let (key, ctrl) = match action {
        Tracking => (Key::T, false),
        Whiteboard => (Key::W, false),
        Overhead => (Key::O, false),
        DeskView => (Key::D, false),
        GimbalUp => (Key::ArrowUp, false),
        GimbalDown => (Key::ArrowDown, false),
        GimbalRight => (Key::ArrowRight, false),
        GimbalLeft => (Key::ArrowLeft, false),
        GimbalReset => (Key::R, false),
        ZoomIn => (Key::Plus, false),
        ZoomOut => (Key::Minus, false),
        SwitchUiMode => (Key::M, false),
        PresetPosition1 => (Key::Num1, false),
        PresetPosition2 => (Key::Num2, false),
        PresetPosition3 => (Key::Num3, false),
        PresetPosition4 => (Key::Num4, false),
        PresetPosition5 => (Key::Num5, false),
        PresetPosition6 => (Key::Num6, false),
        PresetPosition7 => (Key::Num7, false),
        PresetPosition8 => (Key::Num8, false),
        PresetPosition9 => (Key::Num9, false),
        PresetPosition10 => (Key::Num0, false),
        Device1 => (Key::Num1, true),
        Device2 => (Key::Num2, true),
        Device3 => (Key::Num3, true),
        Device4 => (Key::Num4, true),
    };
    Shortcut::new(
        ShortcutModifiers {
            ctrl,
            ..ShortcutModifiers::ALT
        },
        key,
    )
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct ShortcutBindings {
    #[serde(deserialize_with = "read_overrides")]
    overrides: HashMap<ShortcutAction, Option<Shortcut>>,
    background_enabled: bool,
}

impl LocalPreference for ShortcutBindings {
    const FILE_NAME: &'static str = "keyboard-shortcuts.json";
}

fn read_overrides<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<HashMap<ShortcutAction, Option<Shortcut>>, D::Error> {
    let bindings = ShortcutBindings {
        overrides: HashMap::deserialize(deserializer)?,
        ..Default::default()
    };
    let mut assigned = Vec::new();
    for action in ShortcutAction::ALL.iter().copied() {
        if let Some(shortcut) = bindings.get(action) {
            if shortcut.reserved() || assigned.iter().any(|other| shortcut.conflicts_with(*other)) {
                return Err(de::Error::custom(format!(
                    "Conflicting shortcut {shortcut} for {}",
                    action.label(),
                )));
            }
            assigned.push(shortcut);
        }
    }
    Ok(bindings.overrides)
}

impl ShortcutBindings {
    pub(crate) fn get(&self, action: ShortcutAction) -> Option<Shortcut> {
        self.overrides
            .get(&action)
            .copied()
            .unwrap_or_else(|| Some(factory(action)))
    }

    pub(crate) fn assign(
        &mut self,
        action: ShortcutAction,
        shortcut: Shortcut,
    ) -> Result<(), String> {
        if shortcut.reserved() {
            return Err(tr_format!(
                "{shortcut} is reserved for app controls.",
                "«{shortcut}» зарезервировано для управления приложением."
            ));
        }
        if let Some(other) = ShortcutAction::ALL.iter().copied().find(|other| {
            *other != action
                && self
                    .get(*other)
                    .is_some_and(|assigned| shortcut.conflicts_with(assigned))
        }) {
            return Err(tr_format!(
                "{shortcut} is assigned to {}.",
                "«{shortcut}» уже назначено действию «{}».",
                other.label()
            ));
        }
        if shortcut == factory(action) {
            self.overrides.remove(&action);
        } else {
            self.overrides.insert(action, Some(shortcut));
        }
        Ok(())
    }

    pub(crate) fn reset(&mut self) {
        self.overrides.clear();
    }

    pub(crate) fn reset_action(&mut self, action: ShortcutAction) -> Result<(), String> {
        self.assign(action, factory(action))
    }

    pub(crate) fn is_custom(&self, action: ShortcutAction) -> bool {
        self.overrides.contains_key(&action)
    }

    pub(crate) fn unassign(&mut self, action: ShortcutAction) {
        self.overrides.insert(action, None);
    }

    pub(crate) fn background_enabled(&self) -> bool {
        self.background_enabled
    }

    pub(crate) fn set_background_enabled(&mut self, enabled: bool) {
        self.background_enabled = enabled;
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = (ShortcutAction, Modifiers, Key)> + '_ {
        ShortcutAction::ALL.iter().copied().filter_map(|action| {
            let shortcut = self.get(action)?;
            Some((action, shortcut.modifiers.to_egui(), shortcut.key))
        })
    }

    fn action_for(&self, shortcut: Shortcut, has_physical_key: bool) -> Option<ShortcutAction> {
        ShortcutAction::ALL.iter().copied().find(|action| {
            self.get(*action).is_some_and(|assigned| {
                // egui-winit reports macOS keypad Equals with only a logical key.
                let needs_physical_key = cfg!(target_os = "macos")
                    && *action == ShortcutAction::ZoomIn
                    && assigned == factory(*action);
                assigned.matches(shortcut) && (!needs_physical_key || has_physical_key)
            })
        })
    }
}

pub(crate) fn open_settings_label() -> String {
    OPEN_SETTINGS.to_string()
}

pub(crate) fn keyboard_editing(ctx: &Context) -> bool {
    let focused = ctx.memory(|memory| memory.focused());
    focused.is_some_and(|id| egui::TextEdit::load_state(ctx, id).is_some())
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum KeyIdentity {
    Physical(Key),
    Logical(Key),
}

impl KeyIdentity {
    fn new(key: Key, physical_key: Option<Key>) -> Self {
        physical_key.map_or(Self::Logical(key), Self::Physical)
    }
}

pub(crate) fn track_key_presses(ctx: &Context) {
    let id = Id::unique(("camera-shortcut-keys-down", ctx.viewport_id()));
    let mut keys_down = ctx
        .data_mut(|data| data.remove_temp::<HashSet<KeyIdentity>>(id))
        .unwrap_or_default();
    ctx.input_mut(|input| {
        if !input.focused {
            keys_down.clear();
            return;
        }
        // egui counts repeats by logical key. Recompute before any widget consumes a key.
        for event in &mut input.events {
            match event {
                Event::WindowFocused(_) => keys_down.clear(),
                Event::Key {
                    key,
                    physical_key,
                    pressed,
                    repeat,
                    ..
                } => {
                    let key = KeyIdentity::new(*key, *physical_key);
                    if *pressed {
                        *repeat = !keys_down.insert(key);
                    } else {
                        keys_down.remove(&key);
                    }
                }
                _ => {}
            }
        }
    });
    if !keys_down.is_empty() {
        ctx.data_mut(|data| data.insert_temp(id, keys_down));
    }
}

pub(crate) fn take_open_settings(ctx: &Context) -> bool {
    take_fresh_key(ctx, |logical| logical == OPEN_SETTINGS).is_some()
}

pub(crate) fn take_captured_key(ctx: &Context) -> Option<Result<Shortcut, String>> {
    let (logical, physical) = take_fresh_key(ctx, |logical| {
        // Keep the inline editor's Clear, Reset and Cancel buttons keyboard-accessible.
        let modifiers = logical.modifiers.to_egui();
        match logical.key {
            Key::Tab => !modifiers.is_none() && modifiers != Modifiers::SHIFT,
            Key::Enter | Key::Space => !modifiers.is_none(),
            _ => true,
        }
    })?;
    if logical == OPEN_SETTINGS && logical != physical {
        Some(Err(tr_format!(
            "{physical} is reserved for App settings ({logical} on this keyboard layout).",
            "«{physical}» зарезервировано для настроек приложения ({logical} в этой раскладке)."
        )))
    } else {
        Some(Ok(physical))
    }
}

pub(crate) fn take_escape(ctx: &Context) -> bool {
    take_fresh_key(ctx, |logical| {
        logical == Shortcut::new(ShortcutModifiers::default(), Key::Escape)
    })
    .is_some()
}

pub(crate) fn window_focused(ctx: &Context) -> bool {
    ctx.input(focused)
}

fn focused(input: &InputState) -> bool {
    input.focused
        && !input
            .events
            .iter()
            .any(|event| matches!(event, Event::WindowFocused(false)))
}

fn take_fresh_key(
    ctx: &Context,
    mut matches: impl FnMut(Shortcut) -> bool,
) -> Option<(Shortcut, Shortcut)> {
    ctx.input_mut(|input| {
        if !focused(input) {
            return None;
        }
        let (index, logical, physical) =
            input.events.iter().enumerate().find_map(|(index, event)| {
                let Event::Key {
                    key,
                    physical_key,
                    modifiers,
                    pressed: true,
                    repeat: false,
                } = *event
                else {
                    return None;
                };
                let logical = Shortcut::from_key(key, None, modifiers);
                matches(logical).then(|| {
                    (
                        index,
                        logical,
                        Shortcut::from_key(key, physical_key, modifiers),
                    )
                })
            })?;
        input.events.remove(index);
        Some((logical, physical))
    })
}

pub(crate) fn take_actions(
    ctx: &Context,
    bindings: &ShortcutBindings,
    blocked: bool,
) -> Vec<ShortcutAction> {
    let id = Id::unique(("camera-shortcut-repeats", ctx.viewport_id()));
    let blocked = blocked || keyboard_editing(ctx) || ctx.any_popup_open();
    let widget_focused = ctx.egui_wants_keyboard_input();
    let mut repeating = ctx
        .data_mut(|data| data.remove_temp::<HashMap<KeyIdentity, (Shortcut, ShortcutAction)>>(id))
        .unwrap_or_default();
    let actions = ctx.input_mut(|input| {
        if blocked || !focused(input) {
            repeating.clear();
            return Vec::new();
        }
        if input
            .events
            .iter()
            .any(|event| matches!(event, Event::WindowFocused(_)))
        {
            repeating.clear();
        }
        let mut actions = Vec::new();
        input.events.retain(|event| {
            let Event::Key {
                key,
                physical_key,
                modifiers,
                pressed,
                repeat,
            } = *event
            else {
                return true;
            };
            let identity = KeyIdentity::new(key, physical_key);
            let shortcut = Shortcut::from_key(key, physical_key, modifiers);
            if !pressed {
                repeating.remove(&identity);
                return true;
            }
            // egui's focused controls can use arrows even when a modifier is present.
            if widget_focused && is_arrow(shortcut.key) {
                repeating.remove(&identity);
                return true;
            }
            let Some(action) = bindings.action_for(shortcut, physical_key.is_some()) else {
                repeating.remove(&identity);
                return true;
            };
            if !repeat {
                if action.allows_repeat() {
                    repeating.insert(identity, (shortcut, action));
                }
                actions.push(action);
            } else if repeating.get(&identity) == Some(&(shortcut, action)) {
                actions.push(action);
            }
            false
        });
        actions
    });
    if !repeating.is_empty() {
        ctx.data_mut(|data| data.insert_temp(id, repeating));
    }
    actions
}

#[cfg(test)]
mod tests;
