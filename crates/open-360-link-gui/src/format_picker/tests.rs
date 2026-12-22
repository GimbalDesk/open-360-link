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
            |ui| {
                let theme = InsTheme::new(self.light);
                self.app.render_workspace(ui, &theme);
                #[cfg(target_os = "macos")]
                if self.app.state.show_preferences {
                    crate::settings::show(ui.ctx(), &mut self.app.state, false, &theme, || {
                        (crate::video_engine::RecordingAvailability::Checking, None)
                    });
                }
            },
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
    assert!(view.bounds("Restore 1920 × 1080 at 30 fps").is_none());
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
        assert!(view.bounds("Restore 1920 × 1080 at 60 fps").is_some());
        view.key(Key::Escape);
        view.app.video_engine.publish_fixture_frame(1920, 1080, 60);
        assert!(view.bounds("1080p 60fps").is_some());
        assert_eq!(view.app.state.format_preset, requested);
    }
}

#[test]
fn restore_reopens_a_supported_saved_format_only_while_the_live_feed_differs() {
    let mut view = Workspace::new(false);
    let saved = CaptureFormat::default();
    view.app.state.format_preset = saved;
    let (mut preview, _) =
        crate::video_engine::VideoPreviewEngine::live_fixture(view.app.controller.camera_info());
    preview.with_format_catalog_fixture(FormatCatalog::new(vec![saved]));
    preview.publish_fixture_frame(1920, 1080, 30);
    view.app.video_engine = preview;

    let action = "Restore 1920 × 1080 at 30 fps";
    view.click("1080p 30fps");
    assert!(view.bounds(action).is_none());
    view.app.video_engine.publish_fixture_frame(1920, 1080, 25);
    view.tab_to(action);
    view.app.state.preparing_recording = true;
    view.key(Key::Enter);
    assert!(view.bounds(action).is_none());
    assert!(view.app.video_engine.has_live_physical_frame());
    view.app.state.preparing_recording = false;

    view.app
        .video_engine
        .with_format_catalog_fixture(FormatCatalog::new(vec![CaptureFormat::new(1920, 1080, 25)]));
    view.click("1080p 25fps");
    assert!(view.bounds(action).is_none());
    view.key(Key::Escape);

    view.app
        .video_engine
        .with_format_catalog_fixture(FormatCatalog::new(vec![saved]));
    view.click("1080p 25fps");
    view.click(action);
    // The fixture uses a non-openable camera ID. A real reopen drops the old frame.
    assert!(!view.app.video_engine.has_live_physical_frame());
    assert!(view.bounds("Frame rate").is_none());
    assert_eq!(view.app.state.format_preset, saved);
    assert_eq!(view.changes, 0);
}

#[cfg(target_os = "macos")]
impl Workspace {
    fn control(&mut self, label: &str) -> Rect {
        let tree = self
            .frame(Vec::new())
            .platform_output
            .accesskit_update
            .unwrap();
        let bounds = tree
            .nodes
            .iter()
            .find(|(_, node)| node.label() == Some(label))
            .unwrap_or_else(|| panic!("missing control: {label}"))
            .1
            .bounds()
            .unwrap();
        Rect::from_min_max(
            egui::pos2(bounds.x0 as f32, bounds.y0 as f32),
            egui::pos2(bounds.x1 as f32, bounds.y1 as f32),
        )
    }

    fn hover(&mut self, pos: Pos2, expected: &[&str]) {
        // egui suppresses tooltips until the pointer moves 100 ms after a click.
        self.frame(vec![Event::PointerMoved(Pos2::ZERO)]);
        while self.ctx.input(|i| i.pointer.time_since_last_click()) < 0.11 {
            self.frame(vec![]);
        }
        self.frame(vec![Event::PointerMoved(pos)]);
        for _ in 0..16 {
            let frame = self.frame(vec![]);
            if expected.iter().all(|text| {
                frame.shapes.iter().any(|entry| {
                    matches!(&entry.shape, egui::Shape::Text(t) if t.galley.text().contains(text))
                })
            }) {
                return;
            }
        }
        panic!("missing tooltip: {expected:?} at {pos:?}");
    }
}

// A fixed hit target alone still lets the body and keyhole jump sideways.
#[cfg(target_os = "macos")]
fn padlock_geometry(frame: FullOutput, button: Rect, closed: bool) -> (Rect, Pos2) {
    let (mut body, mut keyhole, mut tip) = (None, None, None);
    for entry in &frame.shapes {
        if !button
            .shrink(1.)
            .contains_rect(entry.shape.visual_bounding_rect())
        {
            continue;
        }
        match &entry.shape {
            egui::Shape::Rect(r) => body = Some(r),
            egui::Shape::Circle(c) => keyhole = Some(c),
            egui::Shape::Path(p) => tip = p.points.last(),
            _ => {}
        }
    }
    let body = body.expect("padlock body");
    let keyhole = keyhole.expect("keyhole");
    let tip = tip.expect("shackle");
    assert!((body.rect.center().x - button.center().x).abs() < 0.01);
    assert!((keyhole.center.x - button.center().x).abs() < 0.01);
    assert_ne!(keyhole.fill, body.fill);
    if closed {
        assert_eq!(body.fill, body.stroke.color);
        assert_eq!(tip.y, body.rect.top());
    } else {
        assert_eq!(body.fill, egui::Color32::TRANSPARENT);
        assert!(body.rect.top() - tip.y >= 5., "open gap too small");
    }
    (body.rect, keyhole.center)
}

#[cfg(target_os = "macos")]
#[test]
fn toolbar_lock_reports_ownership_and_keeps_the_preference_across_pause() {
    let mut view = Workspace::new(true);
    view.size = vec2(1280., 800.);
    view.ctx.enable_accesskit();
    view.ctx
        .all_styles_mut(|s| s.interaction.tooltip_delay = 0.);
    view.app.selected_device =
        crate::DeviceSelection::Usb(view.app.controller.camera_info().clone());
    view.app.state.stream_initialized = true;
    view.app.video_engine.publish_fixture_frame(1920, 1080, 60);
    let picker = view.control("1080p 60fps");
    let lock = view.control("Lock video format");
    let manual = view.bounds("Manual").unwrap();
    let shutter = view.control("Save a screenshot");
    assert!(picker.right() < lock.left() && lock.right() < manual.left());
    assert!(manual.right() < shutter.left());
    assert_eq!(lock.size(), vec2(38., 38.));
    let open = padlock_geometry(view.frame(vec![]), lock, false);
    let hint = "Drag to pan · Scroll to zoom";
    assert!(view.bounds(hint).is_some());
    view.hover(
        picker.center(),
        &["Format unlocked", "1920 × 1080 at 60 fps"],
    );
    view.hover(
        lock.center(),
        &["Format unlocked", "Click to lock 1920 × 1080 at 60 fps"],
    );
    assert_eq!(
        padlock_geometry(view.click_at(lock.center()), lock, true),
        open
    );
    assert!(view.bounds("Frame rate").is_none());
    assert!(view.bounds(hint).is_some());
    view.hover(
        lock.center(),
        &["Waiting for camera", "Click to turn off locking"],
    );
    let encoded = serde_json::to_string(&view.app.state.to_persisted()).unwrap();
    let mut reopened = CameraAppState::default();
    reopened.apply_persisted(&serde_json::from_str(&encoded).unwrap());
    assert!(reopened.lock_video_format);
    view.app.video_engine.report_format_lock_fixture(false);
    view.hover(
        lock.center(),
        &["Lock unavailable", "Click to turn off locking"],
    );
    view.hover(picker.center(), &["Lock unavailable"]);
    view.app.video_engine.publish_fixture_frame(736, 1280, 30);
    view.app.video_engine.report_format_lock_fixture(true);
    let portrait = view.control("736×1280 30fps");
    view.hover(
        portrait.center(),
        &["Waiting for camera", "736 × 1280 at 30 fps"],
    );
    view.app.video_engine.publish_fixture_frame(1920, 1080, 60);
    assert_eq!(padlock_geometry(view.frame(vec![]), lock, true), open);
    view.hover(picker.center(), &["Format locked", "1920 × 1080 at 60 fps"]);
    view.hover(
        lock.center(),
        &["Format locked", "Click to unlock", "Pausing preview"],
    );
    view.frame(vec![Event::PointerMoved(Pos2::ZERO)]);
    assert!(view.bounds(hint).is_some());
    assert!(view.bounds("Format locked").is_none());
    view.click_at(picker.center());
    assert!(view.bounds("Frame rate").is_some());
    assert!(view.bounds("Lock video format").is_none());
    view.key(Key::Escape);
    let pause = view.control("Pause preview and release camera");
    view.click_at(pause.center());
    view.hover(
        lock.center(),
        &["Lock inactive", "Click to turn off locking"],
    );
    view.hover(picker.center(), &["Lock inactive"]);
    assert_eq!(
        padlock_geometry(view.click_at(lock.center()), lock, false),
        open
    );
    assert!(!view.app.state.lock_video_format);
    view.hover(lock.center(), &["Format unlocked", "when preview starts"]);
}

// Run real Settings writes and startup loads with an isolated config directory.
fn in_temporary_profile(test: &str) -> bool {
    let profile = std::env::var_os("LINK_TEST_PREVIEW_PROFILE");
    if profile.is_some() && profile == std::env::var_os("XDG_CONFIG_HOME") {
        return true;
    }
    let profile = tempfile::tempdir().unwrap();
    let result = std::process::Command::new(std::env::current_exe().unwrap())
        .arg(format!("format_picker::tests::{test}"))
        .arg("--exact")
        .env("XDG_CONFIG_HOME", profile.path())
        .env("LINK_TEST_PREVIEW_PROFILE", profile.path())
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(profile.path().join("open-360-link").is_dir());
    false
}

fn load_camera(id: &str) -> CameraAppState {
    let mut state = CameraAppState::load();
    state.select_preview_camera(Some(id.to_owned()));
    state
}

#[test]
fn cameras_keep_separate_formats_after_switch_and_restart() {
    if !in_temporary_profile("cameras_keep_separate_formats_after_switch_and_restart") {
        return;
    }
    let legacy = CameraAppState {
        format_preset: CaptureFormat::new(1920, 1080, 60),
        #[cfg(target_os = "macos")]
        lock_video_format: true,
        ..Default::default()
    };
    legacy.to_persisted().save();
    let mut view = Workspace::new(false);
    view.app.state = CameraAppState::load();
    view.app.selected_device =
        crate::DeviceSelection::Usb(view.app.controller.camera_info().clone());
    view.app.state.select_preview_camera(None);
    view.click("1080p 30fps");
    view.click("4K");
    view.key(Key::Escape);

    view.app.state = CameraAppState::load();
    view.app.state.select_preview_camera(Some("first".into()));
    assert_eq!(view.app.state.format_preset, legacy.format_preset);
    #[cfg(target_os = "macos")]
    assert!(view.app.state.lock_video_format);
    view.app.state = load_camera("second");
    #[cfg(target_os = "macos")]
    assert!(!view.app.state.lock_video_format);
    view.app.state.preview_open = false;
    view.click("1080p 30fps");
    view.click("720p");
    view.key(Key::Escape);
    view.app.state.select_preview_camera(Some("first".into()));
    assert_eq!(view.app.state.format_preset, legacy.format_preset);
    view.app.state.preview_open = true;
    view.app.state.stream_initialized = true;
    view.click("1080p 60fps");
    view.click("9:16");
    view.key(Key::Escape);

    let first = load_camera("first");
    let second = load_camera("second");
    assert_eq!(first.format_preset, CaptureFormat::new(1080, 1920, 60));
    assert_eq!(second.format_preset, CaptureFormat::new(1280, 720, 30));
    #[cfg(target_os = "macos")]
    assert!(first.lock_video_format && !second.lock_video_format);
    view.app.state.select_preview_camera(None);
    assert_eq!(view.app.state.format_preset, CaptureFormat::default());
    #[cfg(target_os = "macos")]
    assert!(!view.app.state.lock_video_format);

    // A read error must not trigger migration again and erase other cameras.
    let file = crate::state::PersistedAppSettings::config_path()
        .with_file_name("camera-formats.json");
    let truncated = br#"{"first":{"format_preset":"#;
    std::fs::write(&file, truncated).unwrap();
    view.app.state = load_camera("second");
    assert_eq!(std::fs::read(&file).unwrap(), truncated);
    #[cfg(target_os = "macos")]
    assert!(!view.app.state.lock_video_format);
    view.click("1080p 30fps");
    view.click("720p");
    assert_eq!(std::fs::read(&file).unwrap(), truncated);
}

#[cfg(target_os = "macos")]
#[test]
fn hiding_the_button_moves_the_lock_to_the_menu_without_unlocking() {
    if !in_temporary_profile("hiding_the_button_moves_the_lock_to_the_menu_without_unlocking") {
        return;
    }

    let mut view = Workspace::new(false);
    view.size = vec2(1160., 720.);
    view.ctx.enable_accesskit();
    view.ctx
        .all_styles_mut(|s| s.interaction.tooltip_delay = 0.);
    view.app.state = load_camera("link");
    view.app.state.format_preset = CaptureFormat::new(1920, 1080, 60);
    view.app.selected_device =
        crate::DeviceSelection::Usb(view.app.controller.camera_info().clone());
    let lock = view.control("Lock video format");
    assert!(!view.app.state.lock_video_format);
    view.click_at(lock.center());
    assert!(view.app.state.lock_video_format);

    let setting = "Show format lock button";
    view.app.state.show_preferences = true;
    view.click(setting);
    view.key(Key::Escape);
    view.app.state = load_camera("link");
    assert!(view.app.state.lock_video_format);
    view.app.video_engine.publish_fixture_frame(1920, 1080, 60);
    view.app.video_engine.report_format_lock_fixture(true);
    view.size = vec2(760., 500.);
    view.frame(vec![]);
    let tree = view.frame(vec![]).platform_output.accesskit_update.unwrap();
    assert!(!tree
        .nodes
        .iter()
        .any(|(_, node)| node.label() == Some("Lock video format")));
    let picker = view.control("1080p 60fps");
    view.hover(picker.center(), &["Format locked"]);
    let opened = view.click_at(picker.center());
    assert_popup_above_button(&mut view, opened, "1920 × 1080 · 60 fps", "1080p 60fps");
    let checkbox = view.bounds("Lock video format").unwrap();
    view.hover(checkbox.center(), &["Format locked"]);
    view.click("Lock video format");
    view.hover(checkbox.center(), &["Format unlocked"]);
    assert!(!load_camera("link").lock_video_format);
    view.key(Key::Escape);
    view.app.state.show_preferences = true;
    view.click(setting);
    view.key(Key::Escape);
    view.app.state = load_camera("link");
    view.control("Lock video format");
    view.click("1080p 60fps");
    assert!(view.bounds("Lock video format").is_none());
}

#[cfg(target_os = "macos")]
#[test]
fn switching_frame_rate_keeps_the_lock_steady_and_cancellable() {
    for placement in [FormatLockPlacement::Toolbar, FormatLockPlacement::Menu] {
        let mut view = Workspace::new(false);
        view.ctx.enable_accesskit();
        view.ctx
            .all_styles_mut(|s| s.interaction.tooltip_delay = 0.);
        view.app.selected_device =
            crate::DeviceSelection::Usb(view.app.controller.camera_info().clone());
        view.app.state.stream_initialized = true;
        view.app.state.format_lock_placement = placement;
        view.app.state.lock_video_format = true;
        view.app.video_engine.set_format_lock(true);
        view.app.video_engine.publish_fixture_frame(1920, 1080, 60);
        view.app.video_engine.report_format_lock_fixture(true);
        view.click("1080p 60fps");
        let lock = view.control("Lock video format");
        let paint = |out: FullOutput| {
            out.shapes
                .into_iter()
                .map(|s| s.shape)
                .filter(|s| lock.expand(1.).contains_rect(s.visual_bounding_rect()))
                .collect::<Vec<_>>()
        };
        let before = paint(view.frame(vec![]));
        assert!(!before.is_empty());
        view.click("30");
        assert_eq!(view.app.state.format_preset.fps, 30);
        // The new frames can arrive before AVFoundation confirms the lock.
        view.app.video_engine.set_format_lock(false);
        view.app.video_engine.set_format_lock(true);
        view.app.video_engine.publish_fixture_frame(1920, 1080, 30);
        for _ in 0..10 {
            let frame = view.frame(vec![]);
            assert!(!frame.shapes.iter().any(|entry| {
                matches!(&entry.shape, egui::Shape::Text(t)
                    if matches!(t.galley.text(), "Lock pending" | "Waiting for camera" | "Format locked"))
            }));
            assert_eq!(paint(frame), before, "lock flashed in {placement:?}");
        }
        view.app.video_engine.report_format_lock_fixture(true);
        assert_eq!(paint(view.frame(vec![])), before);
        // A refusal must be visible even immediately after a confirmed frame.
        view.app.video_engine.report_format_lock_fixture(false);
        if placement == FormatLockPlacement::Toolbar {
            assert_ne!(paint(view.frame(vec![])), before);
        } else {
            assert!(view.bounds("Lock unavailable").is_some());
        }
        view.app.video_engine.report_format_lock_fixture(true);
        view.click("60");
        view.app.video_engine.set_format_lock(false);
        view.app.video_engine.set_format_lock(true);
        view.app.video_engine.publish_fixture_frame(1920, 1080, 60);
        // A slow lock loses the highlight, but the menu stays checked.
        for _ in 0..36 {
            view.frame(vec![]);
        }
        if placement == FormatLockPlacement::Toolbar {
            assert_ne!(paint(view.frame(vec![])), before);
            view.key(Key::Escape);
        } else {
            assert_eq!(paint(view.frame(vec![])), before);
        }
        view.hover(
            lock.center(),
            &["Waiting for camera", "Click to turn off locking"],
        );
        view.click_at(lock.center());
        assert!(!view.app.state.lock_video_format);
    }
}

#[cfg(target_os = "macos")]
#[test]
fn keyboard_toolbar_lock_stays_clear_of_framing_controls_and_respects_recording() {
    let mut view = Workspace::new(false);
    view.ctx.enable_accesskit();
    view.ctx
        .all_styles_mut(|s| s.interaction.tooltip_delay = 0.);
    view.app.selected_device =
        crate::DeviceSelection::Usb(view.app.controller.camera_info().clone());
    view.app.state.stream_initialized = true;
    for size in [
        vec2(760., 500.),
        vec2(1100., 760.),
        vec2(1150., 760.),
        vec2(1280., 800.),
    ] {
        view.size = size;
        view.frame(vec![]);
        let lock = view.control("Lock video format");
        let manual = view.bounds("Manual").unwrap();
        assert!(manual.left() > lock.right(), "overlap at {size:?}");
    }
    view.tab_to("1080p 60fps");
    view.key(Key::Tab);
    view.key(Key::Space);
    assert!(view.app.state.lock_video_format);
    let lock = view.control("Lock video format");
    view.app.state.is_recording = true;
    view.hover(
        lock.center(),
        &["Stop recording to change the format lock."],
    );
    view.click_at(lock.center());
    assert!(view.app.state.lock_video_format);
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
