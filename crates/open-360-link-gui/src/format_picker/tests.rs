use super::*;
use crate::{presets::PresetAvailability, state::CameraAppState, theme::InsTheme};
use egui::{vec2, Context, Event, FullOutput, Key, Modifiers, Pos2, RawInput, Rect, Theme};

struct Workspace {
    app: Insta360App,
    ctx: Context,
    light: bool,
    changes: usize,
}

impl Workspace {
    fn new(light: bool) -> Self {
        let ctx = Context::default();
        crate::theme::configure(&ctx);
        ctx.set_theme(if light { Theme::Light } else { Theme::Dark });
        let mut state = CameraAppState::default();
        state.ptz_presets.availability = PresetAvailability::Ready;
        state.format_preset = CaptureFormat::new(1920, 1080, 60);
        let mut app = Insta360App::disconnected(state);
        let mut formats = vec![CaptureFormat::new(1088, 1920, 50)];
        for (w, h) in [
            (3840, 2160),
            (1920, 1080),
            (1280, 720),
            (1080, 1920),
            (1280, 960),
        ] {
            for fps in [24, 25, 30, 50, 60] {
                if w != 3840 || fps <= 30 {
                    formats.push(CaptureFormat::new(w, h, fps));
                }
            }
        }
        app.video_engine
            .with_format_catalog_fixture(FormatCatalog::new(formats));
        Self {
            app,
            ctx,
            light,
            changes: 0,
        }
    }

    fn frame(&mut self, events: Vec<Event>) -> FullOutput {
        let before = self.app.state.format_preset;
        self.app.video_engine.set_capture_format(
            before.width as usize,
            before.height as usize,
            before.fps,
        );
        let result = self.ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(760., 500.))),
                events,
                ..Default::default()
            },
            |ctx| self.app.render_workspace(ctx, &InsTheme::new(self.light)),
        );
        self.changes += usize::from(before != self.app.state.format_preset);
        result
    }

    fn bounds(&mut self, label: &str) -> Option<Rect> {
        let out = self.frame(Vec::new());
        out.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == label => {
                let rect = t.visual_bounding_rect();
                assert!(
                    s.clip_rect.expand(0.5).contains_rect(rect),
                    "clipped {label}: {rect:?} in {:?}",
                    s.clip_rect
                );
                assert!(
                    self.ctx.screen_rect().contains_rect(rect),
                    "{label} outside window"
                );
                Some(rect)
            }
            _ => None,
        })
    }

    fn click(&mut self, label: &str) {
        self.frame(Vec::new());
        let target = self
            .bounds(label)
            .unwrap_or_else(|| panic!("missing {label}"));
        self.click_at(target.center());
    }

    fn click_at(&mut self, pos: Pos2) {
        for pressed in [true, false] {
            self.frame(vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]);
        }
    }

    fn tab_to(&mut self, label: &str) {
        for _ in 0..40 {
            let item = self.bounds(label).unwrap();
            let focused = self
                .ctx
                .memory(|m| m.focused())
                .and_then(|id| self.ctx.read_response(id));
            if focused.is_some_and(|widget| {
                // The popup itself can receive focus as Tab wraps around.
                // Match the label's control, excluding a container enclosing the whole list.
                widget.rect.contains(item.center())
                    && widget.rect.height() <= item.height() * 3.
                    && Some(widget.layer_id) == self.ctx.layer_id_at(item.center())
            }) {
                return;
            }
            self.key(Key::Tab);
        }
        panic!("Keyboard focus did not reach {label}");
    }

    fn key(&mut self, key: Key) {
        for pressed in [true, false] {
            self.frame(vec![Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Modifiers::NONE,
            }]);
        }
    }
}

#[test]
fn compact_picker_applies_each_column_immediately_and_keeps_all_choices_reachable() {
    for light in [true, false] {
        let mut view = Workspace::new(light);
        view.click("1080p 60fps");
        view.frame(Vec::new());
        for label in [
            "Ratio",
            "Resolution",
            "Frame rate",
            "16:9",
            "9:16",
            "4:3",
            "Other",
            "4K",
            "1080p",
            "720p",
            "60",
            "50",
            "30",
            "25",
            "24",
        ] {
            assert!(view.bounds(label).is_some(), "missing {label}");
        }

        view.click("4K");
        assert_eq!(
            view.app.state.format_preset,
            CaptureFormat::new(3840, 2160, 30)
        );
        assert_eq!(view.changes, 1);
        assert!(view.bounds("60").is_none());
        assert!(view.bounds("50").is_none());
        view.click("25");
        assert_eq!(
            view.app.state.format_preset,
            CaptureFormat::new(3840, 2160, 25)
        );
        assert_eq!(view.changes, 2);
        view.click("9:16");
        assert_eq!(
            view.app.state.format_preset,
            CaptureFormat::new(1080, 1920, 25)
        );
        assert_eq!(view.changes, 3);

        for selected in ["9:16", "1080p", "25"] {
            view.click(selected);
            assert_eq!(view.changes, 3, "repeated selection {selected}");
        }
        assert!(view.bounds("Apply").is_none());
        view.key(Key::Escape);
        assert!(view.bounds("Frame rate").is_none());
        assert_eq!(
            view.app.state.format_preset,
            CaptureFormat::new(1080, 1920, 25)
        );
        assert_eq!(view.changes, 3);
    }
}

#[test]
fn clicking_outside_keeps_applied_format_and_recording_locks_the_picker() {
    let mut view = Workspace::new(false);
    view.click("1080p 60fps");
    view.click("4:3");
    view.click_at(egui::pos2(10., 10.));
    assert!(view.bounds("Frame rate").is_none());
    assert_eq!(
        view.app.state.format_preset,
        CaptureFormat::new(1280, 960, 60)
    );
    assert_eq!(view.changes, 1);
    view.click("960p 60fps");
    view.tab_to("24");
    view.app.state.is_recording = true;
    view.key(Key::Enter);
    assert!(view.bounds("Frame rate").is_none());
    view.click("960p 60fps");
    assert!(view.bounds("Frame rate").is_none());
    assert_eq!(view.changes, 1);
}

#[test]
fn keyboard_applies_the_focused_choice_with_space_or_enter() {
    let mut view = Workspace::new(false);
    view.tab_to("1080p 60fps");
    view.key(Key::Enter);
    view.tab_to("4K");
    view.key(Key::Enter);
    assert_eq!(
        view.app.state.format_preset,
        CaptureFormat::new(3840, 2160, 30)
    );
    view.tab_to("24");
    view.key(Key::Space);
    assert_eq!(
        view.app.state.format_preset,
        CaptureFormat::new(3840, 2160, 24)
    );
    view.tab_to("9:16");
    view.key(Key::Enter);
    assert_eq!(
        view.app.state.format_preset,
        CaptureFormat::new(1080, 1920, 24)
    );
    assert!(view.bounds("Frame rate").is_some());
    view.key(Key::Escape);
    assert_eq!(view.changes, 3);
}

#[test]
fn stale_catalog_cannot_commit_and_fallback_shows_what_is_live() {
    let mut view = Workspace::new(true);
    view.click("1080p 60fps");
    view.tab_to("4K");
    view.app.video_engine.invalidate_format_catalog();
    view.key(Key::Enter);
    assert_eq!(view.changes, 0);
    assert!(view.bounds("Frame rate").is_none());

    let (engine, _) =
        crate::video_engine::VideoPreviewEngine::live_fixture(view.app.controller.camera_info());
    view.app.video_engine = engine;
    view.app.state.format_preset = CaptureFormat::default();
    view.click("8p 30fps");
    assert!(view.bounds("Live · 16 × 8 at 30 fps").is_some());
    assert!(view.bounds("Requested · 1080p 30fps").is_some());
    assert!(view
        .bounds("Standard choices · camera format list unavailable")
        .is_some());
    view.click("30");
    view.key(Key::Escape);
    assert!(view.app.video_engine.has_live_physical_frame());
    assert_eq!(view.changes, 0);
}

#[test]
fn opening_a_picker_with_an_unavailable_request_preserves_that_request() {
    let mut view = Workspace::new(false);
    let unavailable = CaptureFormat::new(3840, 2160, 60);
    view.app.state.format_preset = unavailable;
    view.click("4K 60fps");
    assert!(view.bounds("30").is_some());
    assert!(view.bounds("60").is_none());
    assert_eq!(view.changes, 0);
    view.click("4K");
    view.key(Key::Escape);
    assert_eq!(view.app.state.format_preset, unavailable);
    view.click("4K 60fps");
    view.click("30");
    assert_eq!(
        view.app.state.format_preset,
        CaptureFormat::new(3840, 2160, 30)
    );
    assert_eq!(view.changes, 1);
}
