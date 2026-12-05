use std::{
    collections::{HashMap, HashSet},
    os::unix::net::UnixStream,
    sync::mpsc::{self, Receiver, SyncSender},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use rustix::event::{poll, PollFd, PollFlags};
use x11rb::{
    connection::Connection,
    protocol::{
        xkb::{BoolCtrl, ConnectionExt as _, KeyName, NameDetail, PerClientFlag, ID},
        xproto::{ConnectionExt as _, GrabMode, ModMask},
        Event,
    },
    rust_connection::RustConnection,
};

use super::*;

pub(crate) fn supports_background(ctx: &Context) -> bool {
    // XWayland grabs cannot reach other native Wayland apps.
    crate::app_icon::x11_window(ctx).is_some()
        && std::env::var("XDG_SESSION_TYPE").as_deref() != Ok("wayland")
}

#[derive(Default)]
pub(crate) struct GlobalHotkeys {
    bindings: Vec<Binding>,
    background: bool,
    session: Option<Session>,
    issues: Vec<RegistrationIssue>,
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
        let bindings: Vec<_> = if enabled && supports_background(ctx) {
            bindings.into_iter().collect()
        } else {
            Vec::new()
        };
        let background = !bindings.is_empty() && !focused && !suspended;
        let changed = self.bindings != bindings;
        let stopped = self
            .session
            .as_ref()
            .is_some_and(|session| session.worker.as_ref().is_some_and(JoinHandle::is_finished));
        if !changed && self.background == background && !stopped {
            return;
        }
        self.session = None;
        self.bindings = bindings;
        self.background = background;
        if changed || background {
            match Session::register(ctx, &self.bindings, background) {
                Ok((session, issues)) => {
                    self.session = session;
                    self.issues = issues;
                }
                Err(error) => {
                    self.issues = self
                        .bindings
                        .iter()
                        .map(|(action, _, _)| RegistrationIssue {
                            action: *action,
                            reason: format!("X11 could not register shortcuts: {error}"),
                        })
                        .collect();
                }
            }
            ctx.request_repaint();
        }
    }

    pub(crate) fn take_actions(&mut self) -> Vec<ShortcutAction> {
        self.session
            .as_ref()
            .map_or_else(Vec::new, |session| session.actions.try_iter().collect())
    }

    pub(crate) fn issues(&self) -> &[RegistrationIssue] {
        &self.issues
    }
}

struct Session {
    wake: Option<UnixStream>,
    worker: Option<JoinHandle<()>>,
    actions: Receiver<ShortcutAction>,
}

type Chords = HashMap<(u8, u16), ShortcutAction>;
type SessionError = Box<dyn std::error::Error>;

impl Session {
    fn register(
        ctx: &Context,
        bindings: &[Binding],
        background: bool,
    ) -> Result<(Option<Self>, Vec<RegistrationIssue>), SessionError> {
        if bindings.is_empty() {
            return Ok((None, Vec::new()));
        }
        let window =
            crate::app_icon::x11_window(ctx).ok_or("The X11 app window is unavailable.")?;
        let (connection, screen) = x11rb::connect(None)?;
        if connection.query_extension(b"XWAYLAND")?.reply()?.present {
            return Err("The Wayland desktop manages system shortcuts.".into());
        }
        let root = connection.setup().roots[screen].root;
        if !connection.xkb_use_extension(1, 0)?.reply()?.supported {
            return Err("The server does not support XKB.".into());
        }
        let device = ID::USE_CORE_KBD.into();
        let repeat = PerClientFlag::DETECTABLE_AUTO_REPEAT;
        let none = BoolCtrl::from(0u32);
        if u32::from(
            connection
                .xkb_per_client_flags(device, repeat, repeat, none, none, none)?
                .reply()?
                .value
                & repeat,
        ) == 0
        {
            return Err("The server does not distinguish repeat from a fresh key press.".into());
        }
        let names = connection
            .xkb_get_names(device, NameDetail::KEY_NAMES)?
            .reply()?;
        let keyboard = names
            .value_list
            .key_names
            .as_deref()
            .ok_or("The XKB keyboard has no key names.")?;
        let keycode = |name: &str| keycode(keyboard, names.first_key, name);
        let mapping = connection.get_modifier_mapping()?.reply()?;
        let modifier = |name| {
            keycode(name).map_or(0, |code| {
                let size = usize::from(mapping.keycodes_per_modifier());
                mapping.keycodes.chunks(size.max(1)).enumerate().fold(
                    0u16,
                    |mask, (index, group)| {
                        mask | if group.contains(&code) { 1 << index } else { 0 }
                    },
                )
            })
        };
        let alt = modifier("LALT");
        let super_key = modifier("LWIN");
        let mut locks = vec![0];
        for lock in [u16::from(ModMask::LOCK), modifier("NMLK"), modifier("SCLK")] {
            for index in 0..locks.len() {
                let with_lock = locks[index] | lock;
                if !locks.contains(&with_lock) {
                    locks.push(with_lock);
                }
            }
        }
        let mut issues = Vec::new();
        let mut requests = Vec::new();
        let mut seen = HashSet::new();
        for &(action, modifiers, key) in bindings {
            if !(modifiers.alt || modifiers.ctrl || modifiers.mac_cmd)
                && !(Key::F1..=Key::F35).contains(&key)
            {
                issues.push(RegistrationIssue {
                    action,
                    reason: "Add Ctrl or Alt to use this shortcut in the background.".into(),
                });
                continue;
            }
            if (modifiers.alt && alt == 0) || (modifiers.mac_cmd && super_key == 0) {
                issues.push(RegistrationIssue {
                    action,
                    reason: "A shortcut modifier is unavailable on this X11 keyboard.".into(),
                });
                continue;
            }
            let modifiers = u16::from(modifiers.alt) * alt
                | u16::from(modifiers.ctrl) * u16::from(ModMask::CONTROL)
                | u16::from(modifiers.shift) * u16::from(ModMask::SHIFT)
                | u16::from(modifiers.mac_cmd) * super_key;
            let mut mapped = false;
            for name in key_names(key) {
                let Some(code) = keycode(&name) else { continue };
                mapped = true;
                for lock in &locks {
                    let mask = modifiers | lock;
                    if seen.insert((code, mask)) {
                        let cookie = connection.grab_key(
                            false,
                            root,
                            ModMask::from(mask),
                            code,
                            GrabMode::ASYNC,
                            GrabMode::ASYNC,
                        )?;
                        requests.push((action, key, code, mask, cookie));
                    } else if !issues.iter().any(|issue| issue.action == action) {
                        issues.push(RegistrationIssue {
                            action,
                            reason: format!("{} overlaps another X11 shortcut.", key.name()),
                        });
                    }
                }
            }
            if !mapped {
                issues.push(RegistrationIssue {
                    action,
                    reason: format!("{} is unavailable on this X11 keyboard.", key.name()),
                });
            }
        }
        // Flush the batch and collect individual conflicts from the same round trip.
        connection.get_input_focus()?.reply()?;
        let mut chords = Chords::new();
        for (action, key, code, mask, cookie) in requests {
            match cookie.check() {
                Ok(()) => {
                    chords.insert((code, mask), action);
                }
                Err(error) if !issues.iter().any(|issue| issue.action == action) => {
                    issues.push(RegistrationIssue {
                        action,
                        reason: format!("{} could not be registered on X11 ({error}).", key.name()),
                    });
                }
                Err(_) => {}
            }
        }
        if !background || chords.is_empty() {
            return Ok((None, issues));
        }
        let (wake, stop) = UnixStream::pair()?;
        let (send, actions) = mpsc::sync_channel(32);
        let ctx = ctx.clone();
        let worker = thread::Builder::new()
            .name("x11-hotkeys".into())
            .spawn(move || {
                if let Err(error) = listen(&connection, window, &stop, &ctx, &send, chords) {
                    tracing::warn!(%error, "X11 keyboard shortcut listener stopped");
                }
                ctx.request_repaint();
            })?;
        Ok((
            Some(Self {
                wake: Some(wake),
                worker: Some(worker),
                actions,
            }),
            issues,
        ))
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // Closing this socket wakes the listener. Closing its X connection releases every grab.
        drop(self.wake.take());
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn listen(
    connection: &RustConnection,
    window: u32,
    stop: &UnixStream,
    ctx: &Context,
    send: &SyncSender<ShortcutAction>,
    chords: Chords,
) -> Result<(), SessionError> {
    let mut held = HashMap::new();
    let mut poll_fds = [
        PollFd::new(connection.stream(), PollFlags::IN),
        PollFd::new(stop, PollFlags::IN),
    ];
    loop {
        // The socket may be empty while x11rb still has events queued from processing replies.
        let mut more = true;
        for _ in 0..64 {
            let Some(event) = connection.poll_for_event()? else {
                more = false;
                break;
            };
            match event {
                Event::KeyPress(event) if event.response_type & 0x80 == 0 => {
                    let chord = (event.detail, u16::from(event.state) & 0xff);
                    if let Some(&action) = chords.get(&chord) {
                        let now = Instant::now();
                        let repeat = held.get(&event.detail).is_some_and(|last: &Instant| {
                            !action.allows_repeat()
                                || now.duration_since(*last) < Duration::from_millis(100)
                        });
                        // Focus can change before egui receives its next focus event.
                        if !repeat && connection.get_input_focus()?.reply()?.focus != window {
                            held.insert(event.detail, now);
                            if send.try_send(action).is_ok() {
                                ctx.request_repaint();
                            }
                        }
                    }
                }
                Event::KeyRelease(event) if event.response_type & 0x80 == 0 => {
                    held.remove(&event.detail);
                }
                Event::MappingNotify(_) => return Ok(()),
                _ => {}
            }
        }
        let immediate = rustix::event::Timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        match poll(&mut poll_fds, more.then_some(&immediate)) {
            Err(rustix::io::Errno::INTR) => continue,
            result => {
                result?;
            }
        }
        if !poll_fds[1].revents().is_empty()
            || poll_fds[0]
                .revents()
                .intersects(PollFlags::HUP | PollFlags::ERR)
        {
            return Ok(());
        }
    }
}

fn keycode(names: &[KeyName], first: u8, name: &str) -> Option<u8> {
    names
        .iter()
        .position(|key| {
            let end = key
                .name
                .iter()
                .position(|&byte| byte == 0)
                .unwrap_or(key.name.len());
            key.name[..end] == *name.as_bytes()
        })
        .and_then(|offset| first.checked_add(offset as u8))
}

fn key_names(key: Key) -> Vec<String> {
    const LETTERS: [&str; 26] = [
        "AC01", "AB05", "AB03", "AC03", "AD03", "AC04", "AC05", "AC06", "AD08", "AC07", "AC08",
        "AC09", "AB07", "AB06", "AD09", "AD10", "AD01", "AD04", "AC02", "AD05", "AD07", "AB04",
        "AD02", "AB02", "AD06", "AB01",
    ];
    let names = match key {
        key if (Key::A..=Key::Z).contains(&key) => vec![LETTERS[key as usize - Key::A as usize]],
        key if (Key::Num0..=Key::Num9).contains(&key) => {
            let digit = key as usize - Key::Num0 as usize;
            let position = if digit == 0 { 10 } else { digit };
            return vec![format!("AE{position:02}"), format!("KP{digit}")];
        }
        key if (Key::F1..=Key::F35).contains(&key) => {
            return vec![format!("FK{:02}", key as usize - Key::F1 as usize + 1)]
        }
        Key::Plus => vec!["AE12", "KPAD"],
        Key::Minus => vec!["AE11", "KPSU"],
        Key::Slash => vec!["AB10", "KPDV"],
        key => vec![match key {
            Key::Equals => "AE12",
            Key::Comma => "AB08",
            Key::Period => "AB09",
            Key::Backslash => "BKSL",
            Key::Backtick => "TLDE",
            Key::OpenBracket => "AD11",
            Key::CloseBracket => "AD12",
            Key::Semicolon => "AC10",
            Key::Quote => "AC11",
            Key::Backspace => "BKSP",
            Key::ArrowUp => "UP",
            Key::ArrowDown => "DOWN",
            Key::ArrowLeft => "LEFT",
            Key::ArrowRight => "RGHT",
            Key::Insert => "INS",
            Key::Delete => "DELE",
            Key::Home => "HOME",
            Key::End => "END",
            Key::PageUp => "PGUP",
            Key::PageDown => "PGDN",
            _ => return Vec::new(),
        }],
    };
    names.into_iter().map(str::to_owned).collect()
}
