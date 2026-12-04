use super::*;
use egui::{Event, Key, Modifiers, PointerButton, Pos2, RawInput};

struct ControlsPage {
    ctx: Context,
    screen: Rect,
    state: CameraAppState,
    labels: Vec<(String, Rect, Rect)>,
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
        let output = self.ctx.run(
            RawInput {
                screen_rect: Some(self.screen),
                events,
                ..Default::default()
            },
            |ctx| {
                shortcuts::track_key_presses(ctx);
                let palette = self.state.appearance.palette(ctx);
                show(ctx, &mut self.state, false, &palette);
            },
        );
        self.labels = output
            .shapes
            .into_iter()
            .filter_map(|s| match s.shape {
                egui::Shape::Text(t) => Some((
                    t.galley.text().to_owned(),
                    t.visual_bounding_rect(),
                    s.clip_rect,
                )),
                _ => None,
            })
            .collect();
    }

    fn visible(&self, label: &str) -> Option<Rect> {
        self.labels.iter().find_map(|(text, bounds, clip)| {
            (text == label && clip.expand(1.0).contains_rect(*bounds)).then_some(*bounds)
        })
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

    fn focused(&self, label: &str) -> bool {
        self.ctx
            .memory(|m| m.focused())
            .and_then(|id| self.ctx.read_response(id))
            .is_some_and(|r| r.rect.contains(self.label(label).center()))
    }
}

#[test]
fn shortcut_bindings_align_and_fit_in_wide_and_compact_settings() {
    for size in [vec2(1160.0, 720.0), vec2(440.0, 650.0)] {
        let page = ControlsPage::new(size);
        let mut right_edges = Vec::new();
        for action in [
            ShortcutAction::Tracking,
            ShortcutAction::Whiteboard,
            ShortcutAction::DeskView,
        ] {
            let action_label = page.label(action.label());
            let binding = page
                .state
                .shortcut_bindings
                .get(action)
                .unwrap()
                .to_string();
            let key = page.label(&binding);
            assert!(
                action_label.right() < key.left(),
                "{action:?} overlaps its key at {size}"
            );
            assert!((action_label.center().y - key.center().y).abs() < 3.0);
            right_edges.push(key.right());
        }
        assert!(
            right_edges
                .iter()
                .all(|edge| (edge - right_edges[0]).abs() < 3.0),
            "ragged key column at {size}: {right_edges:?}"
        );
        assert!(page.visible("Clear").is_none());
    }
}

#[test]
fn keyboard_can_reach_row_actions_after_editing_a_binding() {
    let mut page = ControlsPage::new(vec2(1160.0, 720.0));
    let action = ShortcutAction::Tracking;
    page.click(action.label());
    assert_eq!(page.state.shortcut_capture, Some(action));
    page.label("Clear");
    page.label("Cancel");
    let mut reached_clear = false;
    let mut reached_cancel = false;
    for _ in 0..30 {
        reached_clear |= page.focused("Clear");
        reached_cancel = page.focused("Cancel");
        if reached_clear && reached_cancel {
            break;
        }
        page.key(Key::Tab);
    }
    assert!(
        reached_clear && reached_cancel,
        "row actions must be reachable during capture"
    );
    page.key(Key::Enter);
    assert!(page.state.shortcut_capture.is_none());
    assert!(page.state.show_preferences);
    assert!(page.visible("Clear").is_none());

    page.state.shortcut_bindings.unassign(action);
    page.frame(Vec::new());
    page.click("Unassigned");
    page.label("Reset");
    assert!(page.visible("Clear").is_none());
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
        page.frame(vec![
            Event::PointerMoved(pos),
            Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(0.0, -160.0),
                modifiers: Modifiers::NONE,
            },
        ]);
    }
    page.click(action.label());
    assert_eq!(page.state.shortcut_capture, Some(action));
}
