use super::*;
use egui::{Event, Key, Modifiers, PointerButton, Pos2, RawInput};

struct PaintedLabel {
    text: String,
    bounds: Rect,
    clip: Rect,
    font_size: f32,
}

struct ControlsPage {
    ctx: Context,
    screen: Rect,
    state: CameraAppState,
    labels: Vec<PaintedLabel>,
}

impl ControlsPage {
    fn new(size: Vec2) -> Self {
        let ctx = Context::default();
        crate::theme::configure(&ctx);
        let mut page = Self {
            ctx,
            screen: Rect::from_min_size(Pos2::ZERO, size),
            state: CameraAppState {
                show_preferences: true,
                preference_tab: PreferenceTab::Hotkeys,
                ..Default::default()
            },
            labels: Vec::new(),
        };
        page.frame(Vec::new());
        page.frame(Vec::new());
        page
    }

    fn frame(&mut self, events: Vec<Event>) {
        let mut output = self.ctx.run_pass(
            RawInput {
                screen_rect: Some(self.screen),
                events,
                ..Default::default()
            },
            |ctx| {
                shortcuts::track_key_presses(ctx);
                let palette = self.state.appearance.palette(ctx);
                show(ctx, &mut self.state, false, &palette, || {
                    (RecordingAvailability::Checking, None)
                });
            },
        );
        output.textures_delta.clear();
        self.labels = output
            .shapes
            .into_iter()
            .filter_map(|s| match s.shape {
                egui::Shape::Text(t) => Some(PaintedLabel {
                    text: t.galley.text().to_owned(),
                    bounds: t.visual_bounding_rect(),
                    clip: s.clip_rect,
                    font_size: t.galley.job.sections[0].format.font_id.size,
                }),
                _ => None,
            })
            .collect();
    }

    fn visible(&self, label: &str) -> Option<Rect> {
        self.painted(label).map(|item| item.bounds)
    }

    fn painted(&self, label: &str) -> Option<&PaintedLabel> {
        self.labels
            .iter()
            .find(|item| item.text == label && item.clip.expand(1.0).contains_rect(item.bounds))
    }

    fn label(&self, label: &str) -> Rect {
        self.visible(label)
            .unwrap_or_else(|| panic!("missing or clipped {label:?} at {:?}", self.screen.size()))
    }

    fn click(&mut self, label: &str) {
        let pos = self.label(label).center();
        let button = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        self.frame(vec![Event::PointerMoved(pos), button(true)]);
        self.frame(vec![button(false)]);
        self.frame(Vec::new());
    }

    fn scroll(&mut self, at: Pos2, delta_y: f32) {
        self.frame(vec![
            Event::PointerMoved(at),
            Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(0.0, delta_y),
                source: egui::MouseWheelSource::Unknown,
                phase: egui::TouchPhase::Move,
                modifiers: Modifiers::NONE,
            },
        ]);
    }

    fn key(&mut self, key: Key) {
        let event = |pressed| Event::Key {
            key,
            physical_key: Some(key),
            modifiers: Modifiers::NONE,
            pressed,
            repeat: false,
        };
        self.frame(vec![event(true), event(false)]);
        self.frame(Vec::new());
    }

    fn focused_rect(&self) -> Option<Rect> {
        self.ctx
            .memory(|m| m.focused())
            .and_then(|id| self.ctx.read_response(id))
            .map(|r| r.rect)
    }

    fn tab_to(&mut self, label: &str) -> Rect {
        for _ in 0..60 {
            if let (Some(target), Some(text)) = (self.focused_rect(), self.visible(label)) {
                if target.contains(text.center()) && target.height() <= text.height() + 40.0 {
                    return target;
                }
            }
            self.key(Key::Tab);
            // Let the scroll area reveal this focus target before the next key press.
            for _ in 0..15 {
                self.frame(Vec::new());
            }
        }
        panic!("keyboard could not reach {label}");
    }

    fn open_pan_controls(&mut self) {
        self.click("Camera & window modes");
        self.click("Pan, tilt & zoom");
    }
}

#[test]
fn shortcuts_are_readable_in_a_column_close_to_the_actions() {
    for size in [vec2(1160.0, 720.0), vec2(440.0, 650.0)] {
        let mut page = ControlsPage::new(size);
        for actions in [
            [
                ShortcutAction::Tracking,
                ShortcutAction::Whiteboard,
                ShortcutAction::DeskView,
            ],
            [
                ShortcutAction::GimbalLeft,
                ShortcutAction::GimbalRight,
                ShortcutAction::GimbalReset,
            ],
        ] {
            let mut first_key_x = None;
            let mut smallest_gap = f32::INFINITY;
            for action in actions {
                let name = page.label(action.label());
                let binding = page
                    .state
                    .shortcut_bindings
                    .get(action)
                    .unwrap()
                    .to_string();
                let key = page
                    .painted(&binding)
                    .unwrap_or_else(|| panic!("clipped or missing {binding}"));
                assert!(
                    key.font_size >= egui::TextStyle::Body.resolve(&page.ctx.global_style()).size
                );
                let gap = key.bounds.left() - name.right();
                assert!(gap >= 8.0, "{name:?} too close to {binding} at {size}");
                assert!((name.center().y - key.bounds.center().y).abs() < 3.0);
                assert!(
                    (key.bounds.left() - *first_key_x.get_or_insert(key.bounds.left())).abs() < 3.0,
                    "inconsistent key column for {action:?} at {size}"
                );
                smallest_gap = smallest_gap.min(gap);
            }
            // The column should track each group's longest label as the window grows.
            assert!(
                smallest_gap < 72.0,
                "binding column too distant at {size}: {smallest_gap}"
            );
            assert!(page.visible("Clear").is_none());
            if actions[0] == ShortcutAction::Tracking {
                page.open_pan_controls();
            }
        }
    }
}

#[test]
fn pan_left_edit_controls_stay_spaced_and_keyboard_accessible() {
    for size in [vec2(1160.0, 720.0), vec2(440.0, 650.0)] {
        let mut page = ControlsPage::new(size);
        let action = ShortcutAction::GimbalLeft;
        let long_binding = serde_json::from_str::<shortcuts::Shortcut>(
            r#"{"modifiers":{"ctrl":true,"alt":true,"shift":true,"cmd":true},"key":"PageDown"}"#,
        )
        .unwrap();
        page.state
            .shortcut_bindings
            .assign(action, long_binding)
            .unwrap();
        page.open_pan_controls();
        let name = page.label(action.label());
        let custom = long_binding.to_string();
        let key = page.label(&custom);
        assert!(key.left() > name.right() || key.top() > name.bottom());
        page.click(&custom);
        assert_eq!(page.state.shortcut_capture, Some(action));
        let row_id = page.ctx.memory(|m| m.focused()).unwrap();
        let [clear, reset, cancel] = ["Clear", "Reset", "Cancel"].map(|label| {
            let button = page.tab_to(label);
            // Scrolling can move both targets when Tab reveals the next button.
            let row = page.ctx.read_response(row_id).unwrap().rect;
            button.translate(-row.left_bottom().to_vec2())
        });
        for button in [clear, reset, cancel] {
            assert!(
                button.width() >= 48.0 && button.height() >= 30.0,
                "small target: {button:?}"
            );
            assert!(button.top() >= 6.0, "{button:?} crowds the binding row");
        }
        for (a, b) in [(clear, reset), (reset, cancel)] {
            assert!(
                b.left() - a.right() >= 8.0 || b.top() - a.bottom() >= 8.0,
                "crowded buttons at {size}: {a:?}, {b:?}"
            );
        }
        page.key(Key::Enter);
        assert!(page.state.shortcut_capture.is_none());
        assert_eq!(page.state.shortcut_bindings.get(action), Some(long_binding));
        assert!(page.state.show_preferences);
        assert!(page.visible("Clear").is_none());

        page.state.shortcut_bindings.unassign(action);
        page.frame(Vec::new());
        page.click("Unassigned");
        page.label("Reset");
        assert!(page.visible("Clear").is_none());
    }
}

#[test]
fn repeated_actions_stay_hidden_until_their_group_is_opened() {
    let mut page = ControlsPage::new(vec2(1160.0, 720.0));
    let action = ShortcutAction::PresetPosition10;
    page.label("Saved positions");
    assert!(page
        .visible(ShortcutAction::PresetPosition1.label())
        .is_none());
    page.click("Saved positions");
    let pos = page.label("Saved positions").center();
    for _ in 0..15 {
        if page.visible(action.label()).is_some() {
            break;
        }
        page.scroll(pos, -160.0);
    }
    page.click(action.label());
    assert_eq!(page.state.shortcut_capture, Some(action));
}

#[test]
fn keyboard_only_navigation_reaches_and_reveals_the_last_saved_position() {
    let mut page = ControlsPage::new(vec2(1160.0, 720.0));
    let action = ShortcutAction::PresetPosition10;
    page.tab_to("Saved positions");
    page.key(Key::Enter);
    assert!(page.visible(action.label()).is_none());
    page.tab_to(action.label());
    page.key(Key::Space);
    assert_eq!(page.state.shortcut_capture, Some(action));
}

#[test]
fn resizing_controls_reveals_more_shortcuts_and_keeps_the_edited_row_in_view() {
    let short = vec2(1000.0, 600.0);
    let mut page = ControlsPage::new(short);
    page.click("Pan, tilt & zoom");
    let header_width =
        |page: &ControlsPage| page.label("Done").right() - page.label("Settings").left();
    let original_width = header_width(&page);
    let last = ShortcutAction::ZoomOut;
    assert!(page.visible(last.label()).is_none());

    let resize = |page: &mut ControlsPage, size| {
        page.screen = Rect::from_min_size(Pos2::ZERO, size);
        page.frame(Vec::new());
        page.frame(Vec::new());
    };
    resize(&mut page, vec2(1212.0, 986.0));
    assert!((header_width(&page) - original_width).abs() < 2.0);
    page.label(ShortcutAction::Tracking.label());
    page.label("App controls");
    let binding = page.state.shortcut_bindings.get(last).unwrap().to_string();
    page.label(&binding);

    page.click(last.label());
    resize(&mut page, short);
    assert_eq!(page.state.shortcut_capture, Some(last));
    page.label(last.label());
    let pointer = page.label("Cancel").center();
    // The automatic reveal must still let the user scroll away and back.
    for delta in [600.0, -600.0] {
        for _ in 0..4 {
            page.scroll(pointer, delta);
        }
        assert_eq!(page.visible("Cancel").is_some(), delta < 0.0);
        assert_eq!(page.state.shortcut_capture, Some(last));
    }
    page.click("Cancel");
    assert!(page.state.shortcut_capture.is_none());
    assert!(page.state.show_preferences);
}
