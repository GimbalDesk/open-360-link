use std::fmt;

use egui::{Context, Key, Modifiers};

use crate::shortcut_actions::ShortcutAction;

type Binding = (ShortcutAction, Modifiers, Key);

pub(crate) struct RegistrationIssue {
    pub(crate) action: ShortcutAction,
    reason: String,
}

impl fmt::Display for RegistrationIssue {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.reason)
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
#[derive(Default)]
pub(crate) struct GlobalHotkeys;

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
impl GlobalHotkeys {
    pub(crate) fn update(
        &mut self,
        _: &Context,
        _: bool,
        _: bool,
        _: bool,
        _: impl IntoIterator<Item = Binding>,
    ) {
    }

    pub(crate) fn take_actions(&mut self) -> Vec<ShortcutAction> {
        Vec::new()
    }

    pub(crate) fn issues(&self) -> &[RegistrationIssue] {
        &[]
    }
}

#[cfg(target_os = "linux")]
mod x11;
#[cfg(target_os = "linux")]
pub(crate) use x11::{supports_background, GlobalHotkeys};

#[cfg(not(target_os = "linux"))]
pub(crate) fn supports_background(_: &Context) -> bool {
    cfg!(any(target_os = "macos", target_os = "windows"))
}

#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
pub(crate) use windows::{with_windows_hook, GlobalHotkeys};

#[cfg(target_os = "macos")]
pub(crate) use macos::GlobalHotkeys;

#[cfg(target_os = "macos")]
mod macos {
    use std::cell::RefCell;
    use std::ffi::{c_ulong, c_void};
    use std::panic::{catch_unwind, AssertUnwindSafe};
    use std::ptr;
    use std::time::{Duration, Instant};

    use objc2::rc::Retained;
    use objc2::{define_class, msg_send, sel, DefinedClass, MainThreadOnly};
    use objc2_app_kit::{NSApplication, NSApplicationWillBecomeActiveNotification};
    use objc2_foundation::{MainThreadMarker, NSNotification, NSNotificationCenter, NSObject};

    use super::*;

    const KEYBOARD: u32 = u32::from_be_bytes(*b"keyb");
    const HOT_KEY_PRESSED: u32 = 5;
    const HOT_KEY_RELEASED: u32 = 6;
    const DIRECT_OBJECT: u32 = u32::from_be_bytes(*b"----");
    const HOT_KEY_ID: u32 = u32::from_be_bytes(*b"hkid");
    const SIGNATURE: u32 = u32::from_be_bytes(*b"O360");
    const EXCLUSIVE: u32 = 1;
    const NOT_HANDLED: i32 = -9874;
    const HOT_KEY_EXISTS: i32 = -9878;

    const COMMAND: u32 = 1 << 8;
    const SHIFT: u32 = 1 << 9;
    const OPTION: u32 = 1 << 11;
    const CONTROL: u32 = 1 << 12;
    const ZOOM_REPEAT: Duration = Duration::from_millis(100);

    #[repr(C)]
    struct EventType {
        class: u32,
        kind: u32,
    }

    #[repr(C)]
    #[derive(Default)]
    struct HotKeyId {
        signature: u32,
        id: u32,
    }

    #[link(name = "Carbon", kind = "framework")]
    extern "C" {
        fn GetApplicationEventTarget() -> *mut c_void;
        fn InstallEventHandler(
            target: *mut c_void,
            callback: unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void) -> i32,
            count: c_ulong,
            events: *const EventType,
            user_data: *mut c_void,
            handler: *mut *mut c_void,
        ) -> i32;
        fn RemoveEventHandler(handler: *mut c_void) -> i32;
        fn RegisterEventHotKey(
            key_code: u32,
            modifiers: u32,
            id: HotKeyId,
            target: *mut c_void,
            options: u32,
            hotkey: *mut *mut c_void,
        ) -> i32;
        fn UnregisterEventHotKey(hotkey: *mut c_void) -> i32;
        fn GetEventKind(event: *mut c_void) -> u32;
        fn GetEventParameter(
            event: *mut c_void,
            name: u32,
            value_type: u32,
            actual_type: *mut u32,
            buffer_size: c_ulong,
            actual_size: *mut c_ulong,
            data: *mut c_void,
        ) -> i32;
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGEventSourceKeyState(source: i32, key: u16) -> bool;
        fn CGEventSourceFlagsState(source: i32) -> u64;
    }

    #[derive(Default)]
    pub(crate) struct GlobalHotkeys {
        bindings: Vec<Binding>,
        background: bool,
        listener: Option<Listener>,
        issues: Vec<RegistrationIssue>,
        next_id: u32,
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
            let bindings: Vec<Binding> = if enabled {
                bindings.into_iter().collect()
            } else {
                Vec::new()
            };

            let background = !bindings.is_empty()
                && !focused
                && !suspended
                && !MainThreadMarker::new()
                    .is_some_and(|mtm| NSApplication::sharedApplication(mtm).isActive());
            let changed = self.bindings != bindings;
            let retired = self
                .listener
                .as_ref()
                .is_some_and(|listener| listener.callback().input.borrow().retired);
            if !changed && self.background == background && !retired {
                return;
            }

            // Remove stale registrations and pending presses before installing their replacements.
            self.listener = None;
            self.background = background;
            self.bindings = bindings;
            if changed || background {
                self.issues.clear();
                if !self.bindings.is_empty() {
                    self.register(ctx, background);
                }
                ctx.request_repaint();
            }
        }

        fn register(&mut self, ctx: &Context, background: bool) {
            let mut listener = None;
            for &(action, modifiers, key) in &self.bindings {
                let modifiers = carbon_modifiers(modifiers);
                let codes = key_codes(key);
                let issue = if codes.is_empty() {
                    Some(format!(
                        "{} is unavailable as a macOS background shortcut.",
                        key.name()
                    ))
                } else if modifiers & (CONTROL | OPTION | COMMAND) == 0
                    && !(Key::F1..=Key::F20).contains(&key)
                {
                    Some(
                        "Add Control, Option, or Command to use this shortcut in the background."
                            .into(),
                    )
                } else {
                    match listener.get_or_insert_with(|| Listener::new(ctx, background)) {
                        Ok(listener) => registration_issue(key, codes, |code| {
                            // Carbon can still deliver a queued old ID after unregistration.
                            self.next_id = self.next_id.wrapping_add(1);
                            listener.register(code, modifiers, self.next_id, action)
                        }),
                        Err(reason) => Some(reason.clone()),
                    }
                };
                if let Some(reason) = issue {
                    self.issues.push(RegistrationIssue { action, reason });
                }
            }

            // Foreground edits probe registrations synchronously for Settings feedback.
            if background {
                self.listener = listener.and_then(Result::ok);
            }
        }

        pub(crate) fn take_actions(&mut self) -> Vec<ShortcutAction> {
            self.listener.as_ref().map_or_else(Vec::new, |listener| {
                let callback = listener.callback();
                let (actions, next) = callback
                    .input
                    .borrow_mut()
                    .take_actions(Instant::now(), chord_is_held);
                if let Some(wait) = next {
                    callback.ctx.request_repaint_after(wait);
                }
                actions
            })
        }

        pub(crate) fn issues(&self) -> &[RegistrationIssue] {
            &self.issues
        }
    }

    struct Listener {
        target: *mut c_void,
        handler: *mut c_void,
        callback: *mut Callback,
        activation_observer: Option<Retained<ActivationObserver>>,
    }

    struct Callback {
        ctx: Context,
        input: RefCell<HotKeyInput>,
    }

    #[derive(Default)]
    struct HotKeyInput {
        registered: Vec<Registration>,
        pending: Vec<ShortcutAction>,
        retired: bool,
    }

    struct Registration {
        id: u32,
        action: ShortcutAction,
        handle: *mut c_void,
        code: u32,
        modifiers: u32,
        down: bool,
        repeat_at: Option<Instant>,
    }

    define_class!(
        #[unsafe(super = NSObject)]
        #[name = "Open360LinkHotKeyActivationObserver"]
        #[thread_kind = MainThreadOnly]
        #[ivars = *mut Callback]
        struct ActivationObserver;

        impl ActivationObserver {
            #[unsafe(method(applicationWillBecomeActive:))]
            fn application_will_become_active(&self, _: &NSNotification) {
                let _ = catch_unwind(AssertUnwindSafe(|| {
                    // Listener removes the observer before freeing the callback.
                    let callback = unsafe { &**self.ivars() };
                    callback.retire();
                    callback.ctx.request_repaint();
                }));
            }
        }
    );

    impl Listener {
        fn new(ctx: &Context, background: bool) -> Result<Self, String> {
            let Some(mtm) = MainThreadMarker::new() else {
                return Err(
                    "macOS background shortcuts need the main application event loop.".into(),
                );
            };
            let callback = Box::into_raw(Box::new(Callback {
                ctx: ctx.clone(),
                input: RefCell::default(),
            }));
            let events = [
                EventType {
                    class: KEYBOARD,
                    kind: HOT_KEY_PRESSED,
                },
                EventType {
                    class: KEYBOARD,
                    kind: HOT_KEY_RELEASED,
                },
            ];
            let mut handler = ptr::null_mut();
            // The application target is serviced by AppKit and is valid until the app exits.
            let (target, status) = unsafe {
                let target = GetApplicationEventTarget();
                let status = InstallEventHandler(
                    target,
                    handle_hotkey,
                    events.len() as c_ulong,
                    events.as_ptr(),
                    callback.cast(),
                    &mut handler,
                );
                (target, status)
            };
            if status != 0 {
                // A failed installation does not retain the user-data pointer.
                unsafe { drop(Box::from_raw(callback)) };
                return Err(format!(
                    "macOS could not start the shortcut listener (OSStatus {status})."
                ));
            }
            let activation_observer = background.then(|| unsafe {
                // Release the system registrations before the first foreground key event.
                let observer: Retained<ActivationObserver> = msg_send![
                    super(ActivationObserver::alloc(mtm).set_ivars(callback)),
                    init
                ];
                NSNotificationCenter::defaultCenter().addObserver_selector_name_object(
                    &observer,
                    sel!(applicationWillBecomeActive:),
                    Some(NSApplicationWillBecomeActiveNotification),
                    Some(&NSApplication::sharedApplication(mtm)),
                );
                observer
            });
            Ok(Self {
                target,
                handler,
                callback,
                activation_observer,
            })
        }

        fn callback(&self) -> &Callback {
            // The context remains allocated until the handler has been removed.
            unsafe { &*self.callback }
        }

        fn register(
            &self,
            code: u32,
            modifiers: u32,
            id: u32,
            action: ShortcutAction,
        ) -> Result<(), i32> {
            let mut handle = ptr::null_mut();
            // The handler and its context remain live throughout this registration.
            let status = unsafe {
                RegisterEventHotKey(
                    code,
                    modifiers,
                    HotKeyId {
                        signature: SIGNATURE,
                        id,
                    },
                    self.target,
                    EXCLUSIVE,
                    &mut handle,
                )
            };
            if status != 0 {
                return Err(status);
            }
            self.callback()
                .input
                .borrow_mut()
                .registered
                .push(Registration {
                    id,
                    action,
                    handle,
                    code,
                    modifiers,
                    down: false,
                    repeat_at: None,
                });
            Ok(())
        }
    }

    impl Drop for Listener {
        fn drop(&mut self) {
            if let Some(observer) = &self.activation_observer {
                unsafe { NSNotificationCenter::defaultCenter().removeObserver(observer) };
            }
            self.callback().retire();
            let status = unsafe { RemoveEventHandler(self.handler) };
            if status == 0 {
                unsafe { drop(Box::from_raw(self.callback)) };
            } else {
                tracing::warn!(
                    status,
                    "macOS could not remove the keyboard shortcut listener"
                );
                // Carbon might still hold the context pointer. The empty callback now ignores events.
            }
        }
    }

    impl Callback {
        fn retire(&self) {
            // Drain the callback's registrations before making further calls into Carbon.
            let registered = self.input.borrow_mut().retire();
            for registration in registered {
                let status = unsafe { UnregisterEventHotKey(registration.handle) };
                if status != 0 {
                    tracing::warn!(status, "macOS could not unregister a keyboard shortcut");
                }
            }
        }
    }

    impl HotKeyInput {
        fn retire(&mut self) -> Vec<Registration> {
            self.retired = true;
            self.pending.clear();
            std::mem::take(&mut self.registered)
        }

        fn event(&mut self, id: u32, kind: u32, now: Instant) -> Option<bool> {
            let registration = self
                .registered
                .iter_mut()
                .find(|registration| registration.id == id)?;
            match kind {
                HOT_KEY_PRESSED => {
                    let zoom = matches!(
                        registration.action,
                        ShortcutAction::ZoomIn | ShortcutAction::ZoomOut
                    );
                    let dispatch =
                        !registration.down || (registration.action.allows_repeat() && !zoom);
                    if zoom && !registration.down {
                        registration.repeat_at = Some(now + ZOOM_REPEAT);
                    }
                    registration.down = true;
                    if dispatch {
                        self.pending.push(registration.action);
                    }
                    Some(dispatch)
                }
                HOT_KEY_RELEASED => {
                    registration.down = false;
                    registration.repeat_at = None;
                    Some(false)
                }
                _ => None,
            }
        }

        fn take_actions(
            &mut self,
            now: Instant,
            mut still_held: impl FnMut(u32, u32) -> bool,
        ) -> (Vec<ShortcutAction>, Option<Duration>) {
            let mut actions = std::mem::take(&mut self.pending);
            let mut next: Option<Duration> = None;
            for registration in &mut self.registered {
                let Some(repeat_at) = &mut registration.repeat_at else {
                    continue;
                };
                if !still_held(registration.code, registration.modifiers) {
                    registration.repeat_at = None;
                    continue;
                }
                if actions.contains(&registration.action) {
                    *repeat_at = now + ZOOM_REPEAT;
                } else if now >= *repeat_at {
                    actions.push(registration.action);
                    *repeat_at = now + ZOOM_REPEAT;
                }
                let wait = *repeat_at - now;
                next = Some(next.map_or(wait, |next| next.min(wait)));
            }
            (actions, next)
        }
    }

    unsafe extern "C" fn handle_hotkey(
        _: *mut c_void,
        event: *mut c_void,
        user: *mut c_void,
    ) -> i32 {
        // Keep Rust panics from crossing Carbon's callback ABI.
        catch_unwind(AssertUnwindSafe(|| {
            let mut id = HotKeyId::default();
            let status = unsafe {
                GetEventParameter(
                    event,
                    DIRECT_OBJECT,
                    HOT_KEY_ID,
                    ptr::null_mut(),
                    size_of::<HotKeyId>() as c_ulong,
                    ptr::null_mut(),
                    ptr::from_mut(&mut id).cast(),
                )
            };
            if status != 0 || id.signature != SIGNATURE {
                return NOT_HANDLED;
            }
            // Carbon invokes this on the application thread while Listener owns the context.
            let callback = unsafe { &*user.cast::<Callback>() };
            let dispatch = callback.input.borrow_mut().event(
                id.id,
                unsafe { GetEventKind(event) },
                Instant::now(),
            );
            if dispatch == Some(true) {
                callback.ctx.request_repaint();
            }
            if dispatch.is_some() {
                0
            } else {
                NOT_HANDLED
            }
        }))
        .unwrap_or(NOT_HANDLED)
    }

    fn chord_is_held(code: u32, modifiers: u32) -> bool {
        const SESSION: i32 = 0;
        const QUARTZ_SHIFT: u64 = 1 << 17;
        const QUARTZ_CONTROL: u64 = 1 << 18;
        const QUARTZ_OPTION: u64 = 1 << 19;
        const QUARTZ_COMMAND: u64 = 1 << 20;
        const MASK: u64 = QUARTZ_SHIFT | QUARTZ_CONTROL | QUARTZ_OPTION | QUARTZ_COMMAND;
        let expected = u64::from(modifiers & SHIFT != 0) * QUARTZ_SHIFT
            | u64::from(modifiers & CONTROL != 0) * QUARTZ_CONTROL
            | u64::from(modifiers & OPTION != 0) * QUARTZ_OPTION
            | u64::from(modifiers & COMMAND != 0) * QUARTZ_COMMAND;
        // A release can be waiting in the event queue after a stalled UI frame.
        unsafe {
            CGEventSourceKeyState(SESSION, code as u16)
                && CGEventSourceFlagsState(SESSION) & MASK == expected
        }
    }

    fn registration_issue(
        key: Key,
        codes: &[u32],
        mut register: impl FnMut(u32) -> Result<(), i32>,
    ) -> Option<String> {
        let reasons: Vec<_> = codes
            .iter()
            .filter_map(|&code| {
                let status = register(code).err()?;
                let name = match code {
                    0x18 => "ANSI Equal".into(),
                    0x45 => "Keypad Add".into(),
                    0x1b => "ANSI Minus".into(),
                    0x4e => "Keypad Subtract".into(),
                    0x2c => "ANSI Slash".into(),
                    0x4b => "Keypad Divide".into(),
                    _ if (Key::Num0..=Key::Num9).contains(&key) => {
                        let row = if code >= 0x52 { "Keypad" } else { "Number row" };
                        format!("{row} {}", key.name())
                    }
                    _ => key.name().into(),
                };
                Some(if status == HOT_KEY_EXISTS {
                    format!("{name} is already registered in macOS (OSStatus {status}).")
                } else {
                    format!("{name} could not be registered in macOS (OSStatus {status}).")
                })
            })
            .collect();
        (!reasons.is_empty()).then(|| reasons.join(" "))
    }

    fn carbon_modifiers(modifiers: Modifiers) -> u32 {
        // egui's command is a platform alias, not a separate physical modifier.
        u32::from(modifiers.mac_cmd) * COMMAND
            | u32::from(modifiers.shift) * SHIFT
            | u32::from(modifiers.alt) * OPTION
            | u32::from(modifiers.ctrl) * CONTROL
    }

    fn key_codes(key: Key) -> &'static [u32] {
        // HIToolbox virtual key codes, matching egui/winit's physical key interpretation.
        match key {
            Key::A => &[0x00],
            Key::B => &[0x0b],
            Key::C => &[0x08],
            Key::D => &[0x02],
            Key::E => &[0x0e],
            Key::F => &[0x03],
            Key::G => &[0x05],
            Key::H => &[0x04],
            Key::I => &[0x22],
            Key::J => &[0x26],
            Key::K => &[0x28],
            Key::L => &[0x25],
            Key::M => &[0x2e],
            Key::N => &[0x2d],
            Key::O => &[0x1f],
            Key::P => &[0x23],
            Key::Q => &[0x0c],
            Key::R => &[0x0f],
            Key::S => &[0x01],
            Key::T => &[0x11],
            Key::U => &[0x20],
            Key::V => &[0x09],
            Key::W => &[0x0d],
            Key::X => &[0x07],
            Key::Y => &[0x10],
            Key::Z => &[0x06],
            Key::Num0 => &[0x1d, 0x52],
            Key::Num1 => &[0x12, 0x53],
            Key::Num2 => &[0x13, 0x54],
            Key::Num3 => &[0x14, 0x55],
            Key::Num4 => &[0x15, 0x56],
            Key::Num5 => &[0x17, 0x57],
            Key::Num6 => &[0x16, 0x58],
            Key::Num7 => &[0x1a, 0x59],
            Key::Num8 => &[0x1c, 0x5b],
            Key::Num9 => &[0x19, 0x5c],
            Key::Minus => &[0x1b, 0x4e],
            // The vendor's Plus shortcut also accepts the ANSI Equals position.
            Key::Plus => &[0x45, 0x18],
            Key::Equals => &[0x18],
            Key::Comma => &[0x2b],
            Key::Period => &[0x2f],
            Key::Slash => &[0x2c, 0x4b],
            Key::Backslash => &[0x2a],
            Key::Backtick => &[0x32],
            Key::OpenBracket => &[0x21],
            Key::CloseBracket => &[0x1e],
            Key::Semicolon => &[0x29],
            Key::Quote => &[0x27],
            Key::ArrowUp => &[0x7e],
            Key::ArrowDown => &[0x7d],
            Key::ArrowLeft => &[0x7b],
            Key::ArrowRight => &[0x7c],
            Key::Backspace => &[0x33],
            Key::Insert => &[0x72],
            Key::Delete => &[0x75],
            Key::Home => &[0x73],
            Key::End => &[0x77],
            Key::PageUp => &[0x74],
            Key::PageDown => &[0x79],
            Key::F1 => &[0x7a],
            Key::F2 => &[0x78],
            Key::F3 => &[0x63],
            Key::F4 => &[0x76],
            Key::F5 => &[0x60],
            Key::F6 => &[0x61],
            Key::F7 => &[0x62],
            Key::F8 => &[0x64],
            Key::F9 => &[0x65],
            Key::F10 => &[0x6d],
            Key::F11 => &[0x67],
            Key::F12 => &[0x6f],
            Key::F13 => &[0x69],
            Key::F14 => &[0x6b],
            Key::F15 => &[0x71],
            Key::F16 => &[0x6a],
            Key::F17 => &[0x40],
            Key::F18 => &[0x4f],
            Key::F19 => &[0x50],
            Key::F20 => &[0x5a],
            _ => &[],
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn translates_physical_keys_and_ignores_eguis_command_alias() {
            for (key, codes) in [
                (Key::T, &[0x11][..]),
                (Key::Num1, &[0x12, 0x53]),
                (Key::ArrowUp, &[0x7e]),
                (Key::Equals, &[0x18]),
                (Key::Plus, &[0x45, 0x18]),
                (Key::Minus, &[0x1b, 0x4e]),
                (Key::F20, &[0x5a]),
                (Key::F21, &[]),
            ] {
                assert_eq!(key_codes(key), codes, "{key:?}");
            }
            assert_eq!(
                carbon_modifiers(Modifiers {
                    ctrl: true,
                    alt: true,
                    ..Modifiers::COMMAND
                }),
                CONTROL | OPTION
            );
            assert_eq!(
                carbon_modifiers(Modifiers {
                    mac_cmd: true,
                    shift: true,
                    ..Modifiers::NONE
                }),
                COMMAND | SHIFT
            );
        }

        fn registration(id: u32, action: ShortcutAction) -> Registration {
            Registration {
                id,
                action,
                handle: ptr::null_mut(),
                code: id,
                modifiers: OPTION,
                down: false,
                repeat_at: None,
            }
        }

        #[test]
        fn preserves_distinct_presses_and_existing_directional_repeat() {
            use ShortcutAction::{GimbalUp, Tracking};

            let now = Instant::now();
            let mut input = HotKeyInput {
                registered: vec![registration(2, Tracking), registration(3, GimbalUp)],
                ..Default::default()
            };

            assert_eq!(input.event(1, HOT_KEY_PRESSED, now), None);
            assert_eq!(input.event(2, HOT_KEY_PRESSED, now), Some(true));
            assert_eq!(input.event(2, HOT_KEY_PRESSED, now), Some(false));
            assert_eq!(input.event(2, HOT_KEY_RELEASED, now), Some(false));
            assert_eq!(input.event(2, HOT_KEY_PRESSED, now), Some(true));
            assert_eq!(input.event(3, HOT_KEY_PRESSED, now), Some(true));
            assert_eq!(input.event(3, HOT_KEY_PRESSED, now), Some(true));
            assert_eq!(
                input.take_actions(now, |_, _| true),
                (vec![Tracking, Tracking, GimbalUp, GimbalUp], None)
            );
        }

        #[test]
        fn held_zoom_uses_one_tick_per_interval_and_skips_missed_ticks() {
            use ShortcutAction::ZoomIn;

            let start = Instant::now();
            let mut input = HotKeyInput {
                registered: vec![registration(2, ZoomIn), registration(3, ZoomIn)],
                ..Default::default()
            };
            input.event(2, HOT_KEY_PRESSED, start);
            input.event(3, HOT_KEY_PRESSED, start);

            let first_frame = start + Duration::from_secs(2);
            assert_eq!(
                input.take_actions(first_frame, |_, _| true),
                (vec![ZoomIn, ZoomIn], Some(ZOOM_REPEAT))
            );
            let before_tick = first_frame + Duration::from_millis(99);
            assert_eq!(input.event(2, HOT_KEY_PRESSED, before_tick), Some(false));
            assert_eq!(
                input.take_actions(before_tick, |_, _| true),
                (vec![], Some(Duration::from_millis(1)))
            );
            let tick = first_frame + ZOOM_REPEAT;
            assert_eq!(
                input.take_actions(tick, |_, _| true),
                (vec![ZoomIn], Some(ZOOM_REPEAT))
            );
            let after_stall = tick + Duration::from_secs(3);
            assert_eq!(
                input.take_actions(after_stall, |_, _| true),
                (vec![ZoomIn], Some(ZOOM_REPEAT))
            );
            input.event(2, HOT_KEY_RELEASED, after_stall);
            // The other release can still be queued when the stalled UI wakes up.
            assert_eq!(
                input.take_actions(after_stall + ZOOM_REPEAT, |_, _| false),
                (vec![], None)
            );
            assert_eq!(
                input.take_actions(after_stall + 2 * ZOOM_REPEAT, |_, _| true),
                (vec![], None)
            );
        }

        #[test]
        fn retiring_native_input_clears_queued_presses_and_held_zoom() {
            let at = Instant::now();
            let mut input = HotKeyInput {
                registered: vec![registration(2, ShortcutAction::ZoomOut)],
                ..Default::default()
            };
            input.event(2, HOT_KEY_PRESSED, at);
            assert_eq!(input.retire().len(), 1);
            assert_eq!(input.event(2, HOT_KEY_PRESSED, at), None);
            assert_eq!(
                input.take_actions(at + ZOOM_REPEAT, |_, _| true),
                (vec![], None)
            );
        }

        #[test]
        fn partial_registration_reports_the_failed_physical_alias() {
            for (key, failed, name) in [
                (Key::Num1, 0x12, "Number row 1"),
                (Key::Num1, 0x53, "Keypad 1"),
                (Key::Plus, 0x18, "ANSI Equal"),
                (Key::Plus, 0x45, "Keypad Add"),
            ] {
                let mut registered = Vec::new();
                let issue = registration_issue(key, key_codes(key), |code| {
                    if code == failed {
                        Err(HOT_KEY_EXISTS)
                    } else {
                        registered.push(code);
                        Ok(())
                    }
                });
                assert_eq!(
                    registered,
                    key_codes(key)
                        .iter()
                        .copied()
                        .filter(|&code| code != failed)
                        .collect::<Vec<_>>()
                );
                assert_eq!(
                    issue.unwrap(),
                    format!("{name} is already registered in macOS (OSStatus -9878).")
                );
            }
            assert_eq!(
                registration_issue(Key::Num1, key_codes(Key::Num1), |code| {
                    Err(if code == 0x12 { HOT_KEY_EXISTS } else { -1 })
                }).unwrap(),
                "Number row 1 is already registered in macOS (OSStatus -9878). Keypad 1 could not be registered in macOS (OSStatus -1)."
            );
        }

        #[test]
        fn unavailable_shortcuts_stay_local_and_disable_clears_issues() {
            let ctx = Context::default();
            let mut hotkeys = GlobalHotkeys::default();
            let bindings = [
                (ShortcutAction::Tracking, Modifiers::ALT, Key::F21),
                (ShortcutAction::GimbalUp, Modifiers::SHIFT, Key::A),
            ];
            hotkeys.update(&ctx, true, true, false, bindings);
            assert!(hotkeys.listener.is_none());
            assert!(hotkeys.issues()[0].reason.contains("F21"));
            assert!(hotkeys.issues()[1].reason.contains("Add Control"));

            hotkeys.update(&ctx, true, false, true, bindings);
            assert_eq!(hotkeys.issues().len(), 2);
            hotkeys.update(&ctx, false, false, true, bindings);
            assert!(hotkeys.issues().is_empty());
            assert!(hotkeys.take_actions().is_empty());
        }
    }
}
