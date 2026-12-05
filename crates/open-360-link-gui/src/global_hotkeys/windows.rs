use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

use ::windows::Win32::UI::{
    Input::KeyboardAndMouse::{
        GetAsyncKeyState, GetKeyboardLayout, MapVirtualKeyExW, RegisterHotKey, UnregisterHotKey,
        HKL, HOT_KEY_MODIFIERS, MAPVK_VSC_TO_VK_EX, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT,
        MOD_WIN, VK_ADD, VK_CONTROL, VK_DIVIDE, VK_F1, VK_LWIN, VK_MENU, VK_NUMPAD0, VK_RWIN,
        VK_SHIFT, VK_SUBTRACT,
    },
    WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId, MSG, WM_HOTKEY},
};
use winit::platform::windows::EventLoopBuilderExtWindows;

use super::*;

const REPEAT: Duration = Duration::from_millis(100);

#[derive(Default)]
struct Messages {
    ctx: Option<Context>,
    pending: Vec<i32>,
}

pub(crate) fn with_windows_hook(
    mut options: eframe::NativeOptions,
) -> (
    eframe::NativeOptions,
    impl FnOnce(&mut GlobalHotkeys, &Context),
) {
    let messages = Rc::new(RefCell::new(Messages::default()));
    let queue = messages.clone();
    options.event_loop_builder = Some(Box::new(move |builder| {
        builder.with_msg_hook(move |message| {
            // winit supplies a valid MSG for this call on the application thread.
            let message = unsafe { &*message.cast::<MSG>() };
            if message.message != WM_HOTKEY || !message.hwnd.0.is_null() {
                return false;
            }
            let mut queue = queue.borrow_mut();
            let id = message.wParam.0 as i32;
            if !queue.pending.contains(&id) {
                queue.pending.push(id);
            }
            if let Some(ctx) = &queue.ctx {
                ctx.request_repaint();
            }
            true
        });
    }));
    (options, move |hotkeys, ctx| {
        messages.borrow_mut().ctx = Some(ctx.clone());
        hotkeys.messages = messages;
    })
}

#[derive(Default)]
pub(crate) struct GlobalHotkeys {
    bindings: Vec<Binding>,
    background: bool,
    layout: Option<HKL>,
    messages: Rc<RefCell<Messages>>,
    registered: Vec<Registration>,
    issues: Vec<RegistrationIssue>,
    next_id: i32,
}

struct Registration {
    id: i32,
    action: ShortcutAction,
    code: u32,
    modifiers: HOT_KEY_MODIFIERS,
    repeat_at: Option<Instant>,
}

impl Drop for Registration {
    fn drop(&mut self) {
        // Registrations belong to the same GUI thread that owns and drops this object.
        if let Err(error) = unsafe { UnregisterHotKey(None, self.id) } {
            tracing::warn!(%error, "Windows could not unregister a keyboard shortcut");
        }
    }
}

impl GlobalHotkeys {
    pub(crate) fn update(
        &mut self,
        ctx: &Context,
        enabled: bool,
        focused: bool,
        suspended: bool,
        bindings: impl IntoIterator<Item = Binding>,
    ) {
        let bindings: Vec<_> = if enabled && self.messages.borrow().ctx.is_some() {
            bindings.into_iter().collect()
        } else {
            Vec::new()
        };
        let (foreground, layout) = foreground_layout();
        let background = !bindings.is_empty() && !focused && !foreground && !suspended;
        if background {
            // Switching between other applications can also change the physical-to-virtual mapping.
            ctx.request_repaint_after(Duration::from_secs(1));
        }
        let changed = self.bindings != bindings || self.layout != Some(layout);
        if !changed && self.background == background {
            return;
        }
        self.registered.clear();
        self.messages.borrow_mut().pending.clear();
        self.bindings = bindings;
        self.background = background;
        self.layout = Some(layout);
        if changed || background {
            self.issues.clear();
            for index in 0..self.bindings.len() {
                let (action, modifiers, key) = self.bindings[index];
                self.register(action, key, modifiers, layout);
            }
            // Foreground probes report unavailable keys without stealing focused-window input.
            if !background {
                self.registered.clear();
            }
            ctx.request_repaint();
        }
    }

    fn register(&mut self, action: ShortcutAction, key: Key, modifiers: Modifiers, layout: HKL) {
        let code = windows_modifiers(modifiers);
        let reason = if (code & (MOD_ALT | MOD_CONTROL | MOD_WIN)).0 == 0
            && !(Key::F1..=Key::F24).contains(&key)
        {
            Some("Add Ctrl or Alt to use this shortcut in the background.".into())
        } else {
            let keys = virtual_keys(key, layout);
            if keys.is_empty() {
                Some(format!(
                    "{} is unavailable as a Windows background shortcut.",
                    key.name()
                ))
            } else {
                let mut errors = Vec::new();
                for (key_name, virtual_key) in keys {
                    self.next_id = (self.next_id + 1) % 0xc000;
                    let id = self.next_id;
                    // A thread-level registration reports WM_HOTKEY to the winit message hook.
                    match unsafe { RegisterHotKey(None, id, code | MOD_NOREPEAT, virtual_key) } {
                        Ok(()) => self.registered.push(Registration {
                            id,
                            action,
                            code: virtual_key,
                            modifiers: code,
                            repeat_at: None,
                        }),
                        Err(error) => errors.push(format!(
                            "{key_name} could not be registered in Windows ({error})."
                        )),
                    }
                }
                (!errors.is_empty()).then(|| errors.join(" "))
            }
        };
        if let Some(reason) = reason {
            self.issues.push(RegistrationIssue { action, reason });
        }
    }

    pub(crate) fn take_actions(&mut self) -> Vec<ShortcutAction> {
        let mut messages = self.messages.borrow_mut();
        let pending = std::mem::take(&mut messages.pending);
        let (foreground, layout) = foreground_layout();
        if !self.background || foreground || self.layout != Some(layout) {
            return Vec::new();
        }
        let now = Instant::now();
        let mut actions = Vec::new();
        for registration in &mut self.registered {
            if pending.contains(&registration.id) {
                if !actions.contains(&registration.action) {
                    actions.push(registration.action);
                }
                registration.repeat_at =
                    registration.action.allows_repeat().then_some(now + REPEAT);
            }
            let Some(repeat_at) = &mut registration.repeat_at else {
                continue;
            };
            if !is_held(registration.code, registration.modifiers) {
                registration.repeat_at = None;
                continue;
            }
            if now >= *repeat_at {
                if !actions.contains(&registration.action) {
                    actions.push(registration.action);
                }
                *repeat_at = now + REPEAT;
            }
            if let Some(ctx) = &messages.ctx {
                ctx.request_repaint_after(*repeat_at - now);
            }
        }
        actions
    }

    pub(crate) fn issues(&self) -> &[RegistrationIssue] {
        &self.issues
    }
}

fn foreground_layout() -> (bool, HKL) {
    let mut process_id = 0;
    // Use the foreground application's keyboard layout. A null window falls back to this thread.
    let (thread, layout) = unsafe {
        let thread = GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut process_id));
        (thread, GetKeyboardLayout(thread))
    };
    (thread != 0 && process_id == std::process::id(), layout)
}

fn windows_modifiers(modifiers: Modifiers) -> HOT_KEY_MODIFIERS {
    HOT_KEY_MODIFIERS(
        u32::from(modifiers.alt) * MOD_ALT.0
            | u32::from(modifiers.ctrl) * MOD_CONTROL.0
            | u32::from(modifiers.shift) * MOD_SHIFT.0
            | u32::from(modifiers.mac_cmd) * MOD_WIN.0,
    )
}

fn is_held(key: u32, modifiers: HOT_KEY_MODIFIERS) -> bool {
    // Check only registered motion chords while repeating, including exact modifier state.
    let down = |key| unsafe { GetAsyncKeyState(key) } < 0;
    down(key as i32)
        && down(VK_CONTROL.0.into()) == modifiers.contains(MOD_CONTROL)
        && down(VK_MENU.0.into()) == modifiers.contains(MOD_ALT)
        && down(VK_SHIFT.0.into()) == modifiers.contains(MOD_SHIFT)
        && (down(VK_LWIN.0.into()) || down(VK_RWIN.0.into())) == modifiers.contains(MOD_WIN)
}

fn virtual_keys(key: Key, layout: HKL) -> Vec<(String, u32)> {
    // Use physical Set 1 scan codes for layout-dependent keys, and virtual codes for keypad aliases.
    const LETTERS: [u32; 26] = [
        0x1e, 0x30, 0x2e, 0x20, 0x12, 0x21, 0x22, 0x23, 0x17, 0x24, 0x25, 0x26, 0x32, 0x31, 0x18,
        0x19, 0x10, 0x13, 0x1f, 0x14, 0x16, 0x2f, 0x11, 0x2d, 0x15, 0x2c,
    ];
    let scan = |code| unsafe { MapVirtualKeyExW(code, MAPVK_VSC_TO_VK_EX, Some(layout)) };
    let named = |code| vec![(key.name().into(), code)];
    let keys = match key {
        key if (Key::A..=Key::Z).contains(&key) => {
            named(scan(LETTERS[key as usize - Key::A as usize]))
        }
        key if (Key::Num0..=Key::Num9).contains(&key) => {
            let offset = (key as usize - Key::Num0 as usize) as u32;
            let row = if offset == 0 { 0x0b } else { 0x01 + offset };
            vec![
                (format!("Number row {}", key.name()), scan(row)),
                (
                    format!("Keypad {}", key.name()),
                    u32::from(VK_NUMPAD0.0) + offset,
                ),
            ]
        }
        key if (Key::F1..=Key::F24).contains(&key) => {
            named(u32::from(VK_F1.0) + (key as u32 - Key::F1 as u32))
        }
        Key::Plus => vec![
            ("Equals key".into(), scan(0x0d)),
            ("Keypad Add".into(), VK_ADD.0.into()),
        ],
        Key::Minus => vec![
            ("Minus key".into(), scan(0x0c)),
            ("Keypad Subtract".into(), VK_SUBTRACT.0.into()),
        ],
        Key::Slash => vec![
            ("Slash key".into(), scan(0x35)),
            ("Keypad Divide".into(), VK_DIVIDE.0.into()),
        ],
        key => {
            let code = match key {
                Key::Equals => 0x0d,
                Key::Comma => 0x33,
                Key::Period => 0x34,
                Key::Backslash => 0x2b,
                Key::Backtick => 0x29,
                Key::OpenBracket => 0x1a,
                Key::CloseBracket => 0x1b,
                Key::Semicolon => 0x27,
                Key::Quote => 0x28,
                Key::Backspace => 0x0e,
                Key::ArrowUp => 0xe048,
                Key::ArrowDown => 0xe050,
                Key::ArrowLeft => 0xe04b,
                Key::ArrowRight => 0xe04d,
                Key::Insert => 0xe052,
                Key::Delete => 0xe053,
                Key::Home => 0xe047,
                Key::End => 0xe04f,
                Key::PageUp => 0xe049,
                Key::PageDown => 0xe051,
                _ => return Vec::new(),
            };
            named(scan(code))
        }
    };
    keys.into_iter().filter(|(_, key)| *key != 0).collect()
}
