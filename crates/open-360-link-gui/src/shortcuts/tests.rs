use super::*;
use egui::{RawInput, TextEdit};
use ShortcutAction::*;

fn key_event(key: Key, physical_key: Option<Key>, modifiers: Modifiers, pressed: bool) -> Event {
    Event::Key {
        key,
        physical_key,
        pressed,
        repeat: false,
        modifiers,
    }
}

fn run_input(ctx: &Context, input: RawInput, mut check: impl FnMut(&Context)) {
    ctx.run_pass(input, |ctx| {
        track_key_presses(ctx);
        check(ctx);
    })
    .drop_without_applying_deltas();
}

#[test]
fn factory_matching_uses_physical_keys_and_exact_modifiers() {
    let bindings = ShortcutBindings::default();
    assert_eq!(bindings.iter().count(), 26);
    assert!(!bindings.background_enabled());
    let alt = Modifiers::ALT;
    let ctrl_alt = (ShortcutModifiers {
        ctrl: true,
        ..ShortcutModifiers::ALT
    })
    .to_egui();
    for (case, key, physical_key, modifiers, expected) in [
        (
            "Option-modified glyph",
            Key::OpenBracket,
            Some(Key::T),
            alt,
            Some(Tracking),
        ),
        (
            "main Plus position",
            Key::Equals,
            Some(Key::Equals),
            alt,
            Some(ZoomIn),
        ),
        ("keypad Plus", Key::Plus, Some(Key::Plus), alt, Some(ZoomIn)),
        (
            "keypad Equals without a physical key",
            Key::Equals,
            None,
            alt,
            if cfg!(target_os = "macos") {
                None
            } else {
                Some(ZoomIn)
            },
        ),
        (
            "extra Shift on Plus",
            Key::Plus,
            Some(Key::Equals),
            alt | Modifiers::SHIFT,
            None,
        ),
        ("missing Option", Key::T, None, Modifiers::NONE, None),
        ("extra Ctrl", Key::T, None, ctrl_alt, None),
        ("modified preset", Key::Num1, None, ctrl_alt, Some(Device1)),
        ("plain preset", Key::Num1, None, alt, Some(PresetPosition1)),
    ] {
        let ctx = Context::default();
        run_input(
            &ctx,
            RawInput {
                events: vec![key_event(key, physical_key, modifiers, true)],
                ..Default::default()
            },
            |ctx| {
                assert_eq!(
                    take_actions(ctx, &bindings, false),
                    expected.into_iter().collect::<Vec<_>>(),
                    "{case}"
                )
            },
        );
    }
    #[cfg(target_os = "macos")]
    assert_eq!(
        bindings.action_for(
            Shortcut::from_key(
                Key::Num1,
                Some(Key::Num1),
                alt | Modifiers::MAC_CMD | Modifiers::COMMAND
            ),
            true,
        ),
        None
    );
}

#[test]
fn logical_equals_can_still_be_assigned_explicitly() {
    let mut bindings = ShortcutBindings::default();
    bindings.unassign(ZoomIn);
    let event = |pressed| key_event(Key::Equals, None, Modifiers::ALT, pressed);
    let ctx = Context::default();
    run_input(
        &ctx,
        RawInput {
            events: vec![event(true), event(false)],
            ..Default::default()
        },
        |ctx| {
            let captured = take_captured_key(ctx).unwrap().unwrap();
            bindings.assign(Tracking, captured).unwrap();
        },
    );
    run_input(
        &ctx,
        RawInput {
            events: vec![event(true)],
            ..Default::default()
        },
        |ctx| assert_eq!(take_actions(ctx, &bindings, false), [Tracking]),
    );
}

#[cfg(target_os = "macos")]
#[test]
fn keypad_equals_does_not_change_the_ansi_equals_press_or_repeat() {
    let ctx = Context::default();
    let bindings = ShortcutBindings::default();
    let keypad = |pressed| key_event(Key::Equals, None, Modifiers::ALT, pressed);
    let ansi = key_event(Key::Equals, Some(Key::Equals), Modifiers::ALT, true);
    for events in [vec![keypad(true), ansi.clone()], vec![keypad(false), ansi]] {
        run_input(
            &ctx,
            RawInput {
                events,
                ..Default::default()
            },
            |ctx| assert_eq!(take_actions(ctx, &bindings, false), [ZoomIn]),
        );
    }
}

#[test]
fn first_press_after_returning_to_the_window_can_toggle_again() {
    let ctx = Context::default();
    let bindings = ShortcutBindings::default();
    let press = || key_event(Key::T, Some(Key::T), Modifiers::ALT, true);
    for (focused, events, expected) in [
        (true, vec![press(), press()], Some(Tracking)),
        (false, vec![Event::WindowFocused(false)], None),
        (
            true,
            vec![Event::WindowFocused(true), press()],
            Some(Tracking),
        ),
    ] {
        run_input(
            &ctx,
            RawInput {
                focused,
                events,
                ..Default::default()
            },
            |ctx| {
                assert_eq!(
                    take_actions(ctx, &bindings, false),
                    expected.into_iter().collect::<Vec<_>>(),
                )
            },
        );
    }
}

#[test]
fn releasing_a_preset_key_after_option_uses_its_physical_identity() {
    let ctx = Context::default();
    let bindings = ShortcutBindings::default();
    let physical = Some(Key::Num5);
    let press = key_event(Key::OpenBracket, physical, Modifiers::ALT, true);
    let release = key_event(Key::Num5, physical, Modifiers::NONE, false);
    for (event, expected) in [
        (press.clone(), Some(PresetPosition5)),
        (press.clone(), None),
        (release, None),
        (press, Some(PresetPosition5)),
    ] {
        run_input(
            &ctx,
            RawInput {
                events: vec![event],
                ..Default::default()
            },
            |ctx| {
                assert_eq!(
                    take_actions(ctx, &bindings, false),
                    expected.into_iter().collect::<Vec<_>>(),
                )
            },
        );
    }
}

#[test]
fn a_key_held_in_the_editor_needs_a_new_press_after_closing_it() {
    let ctx = Context::default();
    let bindings = ShortcutBindings::default();
    let physical = Some(Key::Num5);
    let plain_press = key_event(Key::Num5, physical, Modifiers::NONE, true);
    let option_press = key_event(Key::OpenBracket, physical, Modifiers::ALT, true);
    let release = key_event(Key::Num5, physical, Modifiers::NONE, false);
    for (event, blocked, expected) in [
        (plain_press, true, None),
        (option_press.clone(), false, None),
        (release, false, None),
        (option_press, false, Some(PresetPosition5)),
    ] {
        run_input(
            &ctx,
            RawInput {
                events: vec![event],
                ..Default::default()
            },
            |ctx| {
                if blocked {
                    assert!(take_captured_key(ctx).unwrap().is_ok());
                }
                assert_eq!(
                    take_actions(ctx, &bindings, blocked),
                    expected.into_iter().collect::<Vec<_>>(),
                );
            },
        );
    }
}

#[test]
fn only_a_motion_press_accepted_in_the_focused_workspace_can_repeat() {
    let ctx = Context::default();
    let bindings = ShortcutBindings::default();
    let run = |key, pressed, focused, blocked, expected: &[ShortcutAction]| {
        run_input(
            &ctx,
            RawInput {
                focused,
                events: vec![key_event(key, None, Modifiers::ALT, pressed)],
                ..Default::default()
            },
            |ctx| {
                assert_eq!(take_actions(ctx, &bindings, blocked), expected);
                if blocked || !focused {
                    assert_eq!(ctx.input(|input| input.events.len()), 1);
                }
            },
        );
    };
    run(Key::T, true, true, false, &[Tracking]);
    run(Key::T, true, true, false, &[]);
    run(Key::ArrowUp, true, true, false, &[GimbalUp]);
    run(Key::ArrowUp, true, true, false, &[GimbalUp]);
    run(Key::ArrowUp, true, true, true, &[]);
    run(Key::ArrowUp, true, true, false, &[]);
    run(Key::ArrowUp, false, true, false, &[]);
    run(Key::ArrowUp, true, false, false, &[]);
    run(Key::ArrowUp, true, true, false, &[GimbalUp]);
}

#[test]
fn keyboard_focused_widgets_keep_their_keys() {
    let bindings = ShortcutBindings::default();
    for (key, text_edit) in [(Key::ArrowUp, false), (Key::T, true)] {
        let ctx = Context::default();
        crate::theme::configure(&ctx);
        let mut text = String::new();
        run_input(
            &ctx,
            RawInput {
                events: vec![key_event(key, None, Modifiers::ALT, true)],
                ..Default::default()
            },
            |ctx| {
                ctx.root_ui(|ui| {
                    let response = if text_edit {
                        ui.add(TextEdit::singleline(&mut text))
                    } else {
                        ui.button("Camera control")
                    };
                    response.request_focus();
                });
                assert!(take_actions(ctx, &bindings, false).is_empty());
                assert_eq!(ctx.input(|input| input.events.len()), 1);
            },
        );
    }
}

#[test]
fn fixed_settings_shortcut_uses_the_exact_platform_modifier() {
    let ctx = Context::default();
    let primary = ShortcutModifiers::PRIMARY.to_egui();
    for (modifiers, pressed, expected) in [
        (primary | Modifiers::SHIFT, true, false),
        (primary | Modifiers::SHIFT, false, false),
        (primary, true, true),
        (primary, true, false),
    ] {
        run_input(
            &ctx,
            RawInput {
                events: vec![key_event(Key::Comma, None, modifiers, pressed)],
                ..Default::default()
            },
            |ctx| assert_eq!(take_open_settings(ctx), expected),
        );
    }
}

#[test]
fn capture_rejects_a_logical_settings_chord_on_another_physical_key() {
    let primary = ShortcutModifiers::PRIMARY;
    let physical = Shortcut::new(primary, Key::W);
    let input = || RawInput {
        events: vec![key_event(
            Key::Comma,
            Some(physical.key),
            primary.to_egui(),
            true,
        )],
        ..Default::default()
    };
    run_input(&Context::default(), input(), |ctx| {
        assert!(take_open_settings(ctx));
    });
    run_input(&Context::default(), input(), |ctx| {
        let error = take_captured_key(ctx).unwrap().unwrap_err();
        assert!(error.contains(&physical.to_string()));
        assert!(error.contains(&open_settings_label()));
        assert!(error.contains("reserved for App settings"));
    });
}

#[test]
fn customized_and_unassigned_shortcuts_round_trip_without_camera_preferences() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join(ShortcutBindings::FILE_NAME);
    let mut bindings = ShortcutBindings::load_from(&path);
    let input = || RawInput {
        events: vec![key_event(Key::F6, Some(Key::F6), Modifiers::ALT, true)],
        ..Default::default()
    };
    let mut custom = None;
    run_input(&Context::default(), input(), |ctx| {
        custom = Some(take_captured_key(ctx).unwrap().unwrap());
    });
    let custom = custom.unwrap();
    let factory_zoom_alias = Shortcut::new(ShortcutModifiers::ALT, Key::Equals);
    assert!(bindings.assign(Tracking, factory_zoom_alias).is_err());
    assert!(bindings.assign(Tracking, OPEN_SETTINGS).is_err());
    assert!(bindings
        .assign(
            Tracking,
            Shortcut::new(ShortcutModifiers::default(), Key::Tab)
        )
        .is_err());
    bindings.assign(Tracking, custom).unwrap();
    bindings.unassign(ZoomIn);
    bindings.assign(ZoomOut, factory_zoom_alias).unwrap();
    assert!(bindings.reset_action(ZoomIn).is_err());
    #[cfg(target_os = "macos")]
    bindings.set_background_enabled(true);
    bindings.save_to(&path).unwrap();

    assert!(!directory.path().join("settings.json").exists());
    let mut loaded = ShortcutBindings::load_from(&path);
    assert_eq!(loaded, bindings);
    assert_eq!(loaded.get(ZoomIn), None);
    assert_eq!(loaded.get(Tracking), Some(custom));
    assert_eq!(loaded.get(Whiteboard), Some(factory(Whiteboard)));
    run_input(&Context::default(), input(), |ctx| {
        assert_eq!(take_actions(ctx, &loaded, false), vec![Tracking]);
    });
    loaded.reset_action(Tracking).unwrap();
    assert_eq!(loaded.get(Tracking), Some(factory(Tracking)));
    loaded.reset();
    assert_eq!(
        loaded.iter().collect::<Vec<_>>(),
        ShortcutBindings::default().iter().collect::<Vec<_>>()
    );
    assert_eq!(loaded.background_enabled(), cfg!(target_os = "macos"));
    loaded.save_to(&path).unwrap();
    assert_eq!(ShortcutBindings::load_from(&path), loaded);

    // Old preferences stay usable even if a manually edited shortcut preference is invalid.
    bindings.overrides.insert(Tracking, Some(OPEN_SETTINGS));
    bindings.save_to(&path).unwrap();
    assert_eq!(
        ShortcutBindings::load_from(&path),
        ShortcutBindings::default()
    );
}
