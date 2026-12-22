use super::*;
use crate::{
    presets::PresetAvailability, state::CameraAppState, theme::InsTheme, transport::GuiTransport,
};
use egui::{vec2, Context, Event, FullOutput, Key, Modifiers, Pos2, RawInput, Rect, Theme};
use open_360_link_protocol::{Insta360CameraController, MockCameraTransport};

struct Workspace {
    app: Insta360App,
    ctx: Context,
    light: bool,
    changes: usize,
    size: egui::Vec2,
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
            (736, 1280),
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
            size: vec2(760., 500.),
        }
    }

    fn frame(&mut self, events: Vec<Event>) -> FullOutput {
        let before = self.app.state.format_preset;
        self.app.video_engine.set_capture_format(
            before.width as usize,
            before.height as usize,
            before.fps,
        );
        let mut result = self.ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
                events,
                ..Default::default()
            },
            |ui| self.app.render_workspace(ui, &InsTheme::new(self.light)),
        );
        result.textures_delta.clear();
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
                    self.ctx.content_rect().contains_rect(rect),
                    "{label} outside window"
                );
                Some(rect)
            }
            _ => None,
        })
    }

    fn click(&mut self, label: &str) -> FullOutput {
        self.frame(Vec::new());
        let target = self
            .bounds(label)
            .unwrap_or_else(|| panic!("missing {label}"));
        self.click_at(target.center())
    }

    fn click_at(&mut self, pos: Pos2) -> FullOutput {
        let mut pointer_frame = |pressed| {
            self.frame(vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ])
        };
        pointer_frame(true);
        pointer_frame(false)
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

// Inspect the paint output itself: bounds() advances a frame and can miss the flash.
fn assert_popup_above_button(view: &mut Workspace, first: FullOutput, footer: &str, opener: &str) {
    let mut first_gap = None;
    for (frame_number, out) in std::iter::once(first)
        .chain((0..8).map(|_| view.frame(Vec::new())))
        .enumerate()
    {
        let painted = |label: &str| {
            out.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == label => Some(t.visual_bounding_rect()),
                _ => None,
            })
        };
        if let Some(menu_text) = painted(footer) {
            let button_text = painted(opener).expect("format opener is still visible");
            let gap = button_text.top() - menu_text.bottom();
            assert!(
                gap >= 0.0,
                "frame {frame_number}: {footer} at {menu_text:?} overlaps or falls below {opener} at {button_text:?}",
            );
            let initial = *first_gap.get_or_insert(gap);
            assert!(
                (gap - initial).abs() <= 1.0,
                "frame {frame_number}: picker gap jumped from {initial} to {gap}"
            );
        }
    }
    assert!(first_gap.is_some(), "picker never showed {footer}");
}

#[test]
fn picker_paints_above_the_button_from_its_first_visible_frame_and_when_its_height_changes() {
    for (size, passes) in [
        (vec2(760., 500.), 1),
        (vec2(760., 500.), 2),
        (vec2(1280., 800.), 2),
    ] {
        let mut view = Workspace::new(false);
        view.size = size;
        view.ctx
            .options_mut(|o| o.max_passes = passes.try_into().unwrap());
        let full = view.app.video_engine.format_catalog().unwrap().clone();
        view.app
            .video_engine
            .with_format_catalog_fixture(FormatCatalog::new(Vec::new()));

        let opened = view.click("1080p 60fps");
        assert_popup_above_button(
            &mut view,
            opened,
            "No formats available for the current camera settings.",
            "1080p 60fps",
        );
        // A late catalog replaces a single line with a full choice list.
        view.app.video_engine.with_format_catalog_fixture(full);
        let growing = view.frame(Vec::new());
        assert_popup_above_button(&mut view, growing, "1920 × 1080 · 60 fps", "1080p 60fps");

        // Different resolutions expose different numbers of frame rates.
        view.click("4K");
        let shrinking = view.frame(Vec::new());
        assert_popup_above_button(&mut view, shrinking, "3840 × 2160 · 30 fps", "4K 30fps");
        view.click("1080p");
        let changing_resolution = view.frame(Vec::new());
        assert_popup_above_button(
            &mut view,
            changing_resolution,
            "1920 × 1080 · 30 fps",
            "1080p 30fps",
        );
    }
}

#[test]
fn a_click_started_during_popup_measurement_cannot_select_an_invisible_format() {
    let mut view = Workspace::new(false);
    view.ctx
        .options_mut(|o| o.max_passes = 1.try_into().unwrap());
    let full = view.app.video_engine.format_catalog().unwrap().clone();
    view.app
        .video_engine
        .with_format_catalog_fixture(FormatCatalog::new(Vec::new()));
    view.click("1080p 60fps");
    assert!(view
        .bounds("No formats available for the current camera settings.")
        .is_some());

    view.app.video_engine.with_format_catalog_fixture(full);
    let measuring = view.frame(Vec::new());
    assert!(!measuring
        .shapes
        .iter()
        .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == "4K")));
    let first_ratio = view
        .ctx
        .memory(|m| m.focused())
        .and_then(|id| view.ctx.read_response(id))
        .unwrap();
    // The first resolution is in the next column, on the same row as 16:9.
    let hidden_resolution = first_ratio.rect.center() + vec2(first_ratio.rect.width() + 8., 0.);
    view.click_at(hidden_resolution);
    assert_eq!(
        view.changes, 0,
        "hidden choice at {hidden_resolution:?} accepted the click"
    );
    view.click("4K");
    assert_eq!(
        view.app.state.format_preset,
        CaptureFormat::new(3840, 2160, 30)
    );
}

#[test]
fn picker_applies_supported_formats_and_respects_original_link_hdr() {
    let mut view = Workspace::new(false);
    view.click("1080p 60fps");
    view.click("4K");
    assert_eq!(
        view.app.state.format_preset,
        CaptureFormat::new(3840, 2160, 30)
    );
    assert!(view.bounds("60").is_none());
    view.click("25");
    view.click("9:16");
    assert!(view.bounds("736×1280").is_some());
    assert!(view.bounds("4K").is_none());
    assert_eq!(
        view.app.state.format_preset,
        CaptureFormat::new(1080, 1920, 25)
    );
    view.click("1088×1920");
    assert!(view.bounds("60").is_none());
    assert_eq!(
        view.app.state.format_preset,
        CaptureFormat::new(1088, 1920, 50)
    );
    view.click("50");
    view.key(Key::Escape);
    assert_eq!(view.changes, 4);
    assert!(view.bounds("Frame rate").is_none());

    view.app.controller = Insta360CameraController::new(GuiTransport::Mock(
        MockCameraTransport::new(CameraModel::Link),
    ));
    view.app.state.hdr_enabled = true;
    view.app.state.format_preset = CaptureFormat::new(1920, 1080, 60);
    view.click("1080p 60fps");
    assert!(view
        .bounds("HDR limits resolution and frame rate.")
        .is_some());
    assert!(view.bounds("4K").is_none());
    assert!(view.bounds("60").is_none());
    view.click("30");
    assert_eq!(view.app.state.format_preset, CaptureFormat::default());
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
    assert!(view.bounds("Requested · 1080p 30fps").is_none());
    assert!(view.bounds("1920 × 1080 · 30 fps").is_some());
    assert!(view
        .bounds("Standard choices · camera format list unavailable")
        .is_some());
    view.click("30");
    view.key(Key::Escape);
    assert!(view.app.video_engine.has_live_physical_frame());
    assert_eq!(view.changes, 0);
}

#[test]
fn shared_preview_shows_portrait_dimensions_and_keeps_the_landscape_request() {
    let mut view = Workspace::new(false);
    let requested = view.app.state.format_preset;
    for (width, height, fps) in [(736, 1280, 30), (1080, 1920, 60)] {
        view.app
            .video_engine
            .publish_fixture_frame(width, height, fps);
        let label = format!("{width}×{height} {fps}fps");
        let bounds = view
            .bounds(&label)
            .expect("live portrait size on the format button");
        assert!(bounds.width() <= 92., "text overlaps the arrow: {bounds:?}");
        view.click(&label);
        assert!(view
            .bounds(&format!("Live · {width} × {height} at {fps} fps"))
            .is_some());
        assert!(view.bounds("Requested · 1080p 60fps").is_none());
        assert!(view.bounds("1920 × 1080 · 60 fps").is_some());
        view.key(Key::Escape);
        view.app.video_engine.publish_fixture_frame(1920, 1080, 60);
        assert!(view.bounds("1080p 60fps").is_some());
        assert_eq!(view.app.state.format_preset, requested);
    }
}

#[test]
#[cfg(target_os = "macos")]
fn lock_preference_survives_pause_but_never_claims_ownership_from_settings() {
    let mut view = Workspace::new(false);
    view.app.selected_device =
        crate::DeviceSelection::Usb(view.app.controller.camera_info().clone());
    view.app.state.stream_initialized = true;
    view.app.video_engine.publish_fixture_frame(1920, 1080, 60);
    view.click("1080p 60fps");
    assert!(view.bounds("Lock pending").is_none());
    assert!(view
        .bounds("Only while preview runs. Pause or quit to release.")
        .is_some());
    view.click("Lock video format");
    assert!(view.bounds("Lock pending").is_some());
    assert!(view.bounds("Format locked").is_none());
    let encoded = serde_json::to_string(&view.app.state.to_persisted()).unwrap();
    let mut reopened = CameraAppState::default();
    reopened.apply_persisted(&serde_json::from_str(&encoded).unwrap());
    assert!(reopened.lock_video_format);
    view.key(Key::Escape);
    view.app.video_engine.report_format_lock_fixture(false);
    assert!(view.bounds("Lock unavailable").is_some());
    view.app.video_engine.publish_fixture_frame(736, 1280, 30);
    view.app.video_engine.report_format_lock_fixture(true);
    assert!(view.bounds("Lock pending").is_some());
    view.app.video_engine.publish_fixture_frame(1920, 1080, 60);
    assert!(view.bounds("Format locked").is_some());
    view.app.state.preview_open = false;
    view.app.video_engine.stop_physical_capture();
    assert!(view.bounds("Lock inactive").is_some());
    view.click("1080p 60fps");
    view.click("Lock video format");
    assert!(!view.app.state.lock_video_format);
    assert!(view.bounds("Lock inactive").is_none());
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

#[test]
fn live_preview_fits_the_frame_and_applies_wheel_zoom_to_the_camera() {
    use egui::{epaint::Primitive, MouseWheelUnit, TextureId};

    let mut view = Workspace::new(false);
    view.app.state.format_preset = CaptureFormat::default();
    view.app.video_engine =
        crate::video_engine::VideoPreviewEngine::live_fixture(view.app.controller.camera_info()).0;
    let output = view.frame(Vec::new());
    let preview = view
        .ctx
        .tessellate(output.shapes, output.pixels_per_point)
        .into_iter()
        .find_map(|primitive| match primitive.primitive {
            Primitive::Mesh(mesh) if mesh.texture_id != TextureId::default() => {
                let bounds = mesh.calc_bounds();
                assert!(primitive.clip_rect.contains_rect(bounds));
                Some(bounds)
            }
            _ => None,
        })
        .expect("live preview should be painted");
    assert!((preview.aspect_ratio() - 2.).abs() < 0.01);

    let zoom = |view: &Workspace| view.app.controller.get_zoom().unwrap();
    let scroll = |unit, distance| Event::MouseWheel {
        unit,
        delta: vec2(0., distance),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers: Modifiers::NONE,
    };
    view.frame(vec![Event::PointerMoved(preview.center())]);
    view.frame(vec![scroll(MouseWheelUnit::Point, 12.)]);
    assert_eq!(zoom(&view), 100);
    view.frame(vec![scroll(MouseWheelUnit::Point, 28.)]);
    assert_eq!(zoom(&view), 110);
    view.frame(vec![scroll(MouseWheelUnit::Line, 2.)]);
    assert_eq!(zoom(&view), 130);

    view.frame(vec![scroll(MouseWheelUnit::Point, 36.)]);
    view.frame(vec![Event::PointerMoved(egui::pos2(1., 1.))]);
    view.frame(vec![Event::PointerMoved(preview.center())]);
    view.frame(vec![scroll(MouseWheelUnit::Point, 4.)]);
    assert_eq!(zoom(&view), 130);
}
