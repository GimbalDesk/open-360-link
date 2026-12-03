use super::*;
use crate::{presets::PresetAvailability, state::CameraAppState, theme::InsTheme};
use egui::{Context, Event, FullOutput, Pos2, RawInput, Rect, Theme};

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
            if focused.is_some_and(|widget| widget.rect.contains(item.center())) {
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
fn compact_format_picker_stages_filters_and_commits_one_request() {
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
            "Apply",
        ] {
            assert!(view.bounds(label).is_some(), "missing {label}");
        }
        view.click("4K");
        assert!(view.bounds("60").is_none());
        assert!(view.bounds("50").is_none());
        assert!(view.bounds("3840 × 2160 · 30 fps").is_some());
        view.click("9:16");
        assert_eq!(view.changes, 0);
        view.key(Key::Escape);
        assert!(view.bounds("Resolution").is_none());
        view.click("1080p 60fps");
        assert!(view.bounds("1920 × 1080 · 60 fps").is_some());
        view.click("9:16");
        view.click("24");
        assert_eq!(
            view.app.state.format_preset,
            CaptureFormat::new(1080, 1920, 24)
        );
        assert_eq!(view.changes, 1);
        view.click("1080p 24fps");
        view.click("16:9");
        view.click("4K");
        view.click("Apply");
        assert_eq!(
            view.app.state.format_preset,
            CaptureFormat::new(3840, 2160, 24)
        );
        assert_eq!(view.changes, 2);
    }
}

#[test]
fn closing_picker_discards_changes_and_recording_locks_the_control() {
    let mut view = Workspace::new(false);
    view.click("1080p 60fps");
    view.click("4K");
    view.click_at(egui::pos2(10., 10.));
    assert!(view.bounds("Frame rate").is_none());
    view.click("1080p 60fps");
    view.click("60");
    assert_eq!(view.changes, 0);
    view.click("1080p 60fps");
    view.click("4:3");
    view.key(Key::Enter);
    assert_eq!(
        view.app.state.format_preset,
        CaptureFormat::new(1280, 960, 60)
    );
    view.click("960p 60fps");
    view.click("16:9");
    view.app.state.is_recording = true;
    view.frame(Vec::new());
    view.key(Key::Enter);
    assert!(view.bounds("Frame rate").is_none());
    assert_eq!(view.changes, 1);
}

#[test]
fn keyboard_stages_resolution_and_commits_the_last_rate_with_space() {
    let mut view = Workspace::new(false);
    view.tab_to("1080p 60fps");
    view.key(Key::Enter);
    view.tab_to("4K");
    view.key(Key::Space);
    assert_eq!(view.changes, 0);
    assert!(view.bounds("3840 × 2160 · 30 fps").is_some());
    view.tab_to("24");
    view.key(Key::Space);
    assert_eq!(
        view.app.state.format_preset,
        CaptureFormat::new(3840, 2160, 24)
    );
    assert_eq!(view.changes, 1);
    view.key(Key::Enter);
    view.click("1080p");
    view.tab_to("Apply");
    view.key(Key::Enter);
    assert_eq!(
        view.app.state.format_preset,
        CaptureFormat::new(1920, 1080, 24)
    );
    assert_eq!(view.changes, 2);
}

#[test]
fn stale_catalog_cannot_commit_and_fallback_shows_what_is_live() {
    let mut view = Workspace::new(true);
    view.click("1080p 60fps");
    view.click("4K");
    view.app.video_engine.invalidate_format_catalog();
    view.key(Key::Enter);
    assert_eq!(view.changes, 0);
    assert!(view.bounds("Frame rate").is_none());

    let (engine, _) =
        crate::video_engine::VideoPreviewEngine::live_fixture(view.app.controller.camera_info());
    view.app.video_engine = engine;
    view.click("8p 30fps");
    assert!(view.bounds("Live · 16 × 8 at 30 fps").is_some());
    assert!(view.bounds("Requested · 1080p 60fps").is_some());
    assert!(view
        .bounds("Standard choices · camera format list unavailable")
        .is_some());
}
