use egui::{
    pos2, vec2, Align, Align2, Button, Color32, Context, FontId, Frame, Id, Layout, Rect, RichText,
    ScrollArea, Sense, Stroke, Ui, UiBuilder, Vec2, WidgetInfo, WidgetType,
};
use serde::{Deserialize, Serialize};

use crate::{
    app_icon::AppIcon,
    preference_file::LocalPreference,
    shortcut_actions::ShortcutAction,
    shortcuts::{self, ShortcutBindings},
    state::{CameraAppState, PreferenceTab},
    theme::InsTheme,
};

#[derive(Debug, Default, PartialEq, Eq, Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}

impl LocalPreference for Appearance {
    const FILE_NAME: &'static str = "appearance.json";
}

impl Appearance {
    pub fn palette(self, ctx: &Context) -> InsTheme {
        let (preference, window_theme) = match self {
            Self::System => (
                egui::ThemePreference::System,
                egui::SystemTheme::SystemDefault,
            ),
            Self::Light => (egui::ThemePreference::Light, egui::SystemTheme::Light),
            Self::Dark => (egui::ThemePreference::Dark, egui::SystemTheme::Dark),
        };
        if ctx.options(|options| options.theme_preference != preference) {
            ctx.set_theme(preference);
            ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(window_theme));
        }
        InsTheme::new(ctx.theme() == egui::Theme::Light)
    }
}

const TABS: [(PreferenceTab, &str); 4] = [
    (PreferenceTab::General, "General"),
    (PreferenceTab::Hotkeys, "Controls"),
    (PreferenceTab::GetLog, "Camera logs"),
    (PreferenceTab::About, "About"),
];

#[derive(Clone)]
struct SettingsNotice {
    action: Option<ShortcutAction>,
    message: String,
}

pub fn set_notice(ctx: &Context, message: String) {
    set_control_notice(ctx, None, message);
}

fn set_control_notice(ctx: &Context, action: Option<ShortcutAction>, message: String) {
    ctx.data_mut(|data| {
        data.insert_temp(
            Id::new("settings-notice"),
            SettingsNotice { action, message },
        );
    });
}

fn clear_notice(ctx: &Context) {
    ctx.data_mut(|data| data.remove::<SettingsNotice>(Id::new("settings-notice")));
}

fn notice(ui: &mut Ui, action: Option<ShortcutAction>) {
    let notice = ui
        .ctx()
        .data(|data| data.get_temp::<SettingsNotice>(Id::new("settings-notice")));
    if let Some(notice) = notice.filter(|notice| notice.action == action) {
        ui.label(notice.message);
    }
}

fn sheet(screen: Rect) -> Rect {
    let margin = if screen.width() < 600.0 || screen.height() < 460.0 {
        8.0
    } else {
        32.0
    };
    let available = (screen.size() - Vec2::splat(2.0 * margin)).max(Vec2::splat(1.0));
    Rect::from_center_size(screen.center(), available.min(vec2(780.0, 570.0)))
}

fn choice(ui: &mut Ui, label: &str, active: bool, width: f32, theme: &InsTheme) -> bool {
    let button = Button::new(RichText::new(label).color(if active {
        theme.brand_text
    } else {
        theme.text01
    }))
    .selected(active)
    .fill(if active {
        theme.brand_light
    } else {
        theme.bg02
    })
    .stroke(Stroke::new(
        1.0_f32,
        if active {
            theme.brand_text
        } else {
            theme.border02
        },
    ))
    .rounding(7.0)
    .min_size(vec2(width, 34.0));
    ui.add(button).clicked()
}

fn navigation_row(ui: &mut Ui, label: &str, active: bool, compact: bool, theme: &InsTheme) -> bool {
    let color = if active {
        theme.brand_text
    } else {
        theme.text01
    };
    let text = ui
        .painter()
        .layout_no_wrap(label.to_owned(), FontId::proportional(14.0), color);
    let width = if compact {
        text.size().x + 20.0
    } else {
        ui.available_width()
    };
    let (rect, response) = ui.allocate_exact_size(vec2(width, 34.0), Sense::click());
    response.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, active, label));
    if active || response.hovered() {
        let fill = if active {
            theme.brand_light
        } else {
            theme.bg03
        };
        ui.painter().rect_filled(rect, 6.0, fill);
    }
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect.shrink(1.0),
            6.0,
            Stroke::new(1.5_f32, theme.brand_text),
        );
    }
    let position = pos2(
        rect.left() + if compact { 10.0 } else { 12.0 },
        rect.center().y - text.size().y / 2.0,
    );
    ui.painter().galley(position, text, color);
    response.clicked()
}

fn icon_choice(
    ui: &mut Ui,
    icon: AppIcon,
    name: &str,
    active: bool,
    width: f32,
    theme: &InsTheme,
) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(width, 88.0), Sense::click());
    response.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, active, name));
    let hovered = response.hovered() || response.has_focus();
    let fill = if active {
        theme.brand_light
    } else if hovered {
        theme.bg03
    } else {
        theme.bg02
    };
    let border = if active || hovered {
        theme.brand_text
    } else {
        theme.border02
    };
    ui.painter().rect(
        rect,
        9.0,
        fill,
        Stroke::new(
            if response.has_focus() {
                2.0_f32
            } else {
                1.0_f32
            },
            border,
        ),
    );
    let texture = icon.thumbnail(ui.ctx());
    let icon_rect =
        Rect::from_center_size(pos2(rect.center().x, rect.top() + 29.0), Vec2::splat(40.0));
    ui.painter().image(
        texture.id(),
        icon_rect,
        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
        Color32::WHITE,
    );
    ui.painter().text(
        pos2(rect.center().x, rect.bottom() - 19.0),
        Align2::CENTER_CENTER,
        name,
        FontId::proportional(14.0),
        if active {
            theme.brand_text
        } else {
            theme.text01
        },
    );
    if active {
        let center = rect.right_top() + vec2(-13.0, 13.0);
        ui.painter().circle_filled(center, 6.0, theme.brand_text);
        ui.painter().add(egui::Shape::line(
            vec![
                center + vec2(-3.0, 0.0),
                center + vec2(-0.7, 2.1),
                center + vec2(3.0, -2.0),
            ],
            Stroke::new(1.4_f32, theme.bg02),
        ));
    }
    response.clicked()
}

fn heading(ui: &mut Ui, title: &str, theme: &InsTheme) {
    ui.label(RichText::new(title).size(18.0).strong().color(theme.text01));
    ui.add_space(4.0);
}

fn open_capture_folder(path: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(path)?;
    let path = std::path::absolute(path)?;
    #[cfg(target_os = "macos")]
    let opener = "open";
    #[cfg(target_os = "windows")]
    let opener = "explorer.exe";
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let opener = "xdg-open";
    let status = std::process::Command::new(opener).arg(path).status()?;
    // Explorer also returns a nonzero exit code when it opens a folder successfully.
    if !cfg!(target_os = "windows") && !status.success() {
        return Err(std::io::Error::other(format!("{opener} returned {status}")));
    }
    Ok(())
}

fn general(ui: &mut Ui, state: &mut CameraAppState, theme: &InsTheme) {
    heading(ui, "Appearance", theme);
    let width = ((ui.available_width() - 16.0) / 3.0).min(100.0);
    ui.horizontal_wrapped(|ui| {
        for (value, label) in [
            (Appearance::System, "System"),
            (Appearance::Light, "Light"),
            (Appearance::Dark, "Dark"),
        ] {
            if choice(ui, label, value == state.appearance, width, theme)
                && value != state.appearance
            {
                match value.save() {
                    Ok(()) => {
                        state.appearance = value;
                        value.palette(ui.ctx());
                        ui.ctx().request_repaint();
                    }
                    Err(error) => {
                        set_notice(ui.ctx(), format!("Could not save appearance: {error}"))
                    }
                }
            }
        }
    });
    ui.add_space(14.0);
    heading(ui, "App icon", theme);
    let width = ((ui.available_width() - 8.0) / 2.0).min(148.0);
    ui.horizontal_wrapped(|ui| {
        for (icon, label) in [
            (AppIcon::OrbitLens, "Orbit Lens"),
            (AppIcon::GreenWebcam, "Green Webcam"),
        ] {
            if icon_choice(ui, icon, label, icon == state.app_icon, width, theme)
                && icon != state.app_icon
            {
                match icon.save() {
                    Ok(()) => {
                        state.app_icon = icon;
                        icon.apply(ui.ctx());
                    }
                    Err(error) => set_notice(ui.ctx(), format!("Could not save app icon: {error}")),
                }
            }
        }
    });
    #[cfg(target_os = "macos")]
    ui.label(
        RichText::new("Shown in the Dock while the app is running.")
            .small()
            .color(theme.text02),
    );
    ui.add_space(12.0);
    ui.separator();
    ui.add_space(8.0);
    heading(ui, "Capture folders", theme);
    for (name, path) in [
        ("Screenshots", &state.screenshot_dir),
        ("Recordings", &state.recording_dir),
    ] {
        ui.horizontal(|ui| {
            ui.label(RichText::new(name).color(theme.text01));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .button("Open folder")
                    .on_hover_text(path.display().to_string())
                    .clicked()
                {
                    let ctx = ui.ctx().clone();
                    let folder = path.to_owned();
                    std::thread::spawn(move || {
                        if let Err(error) = open_capture_folder(&folder) {
                            set_notice(
                                &ctx,
                                format!("Could not open {}: {error}", folder.display()),
                            );
                            ctx.request_repaint();
                        }
                    });
                }
            });
        });
        ui.add(
            egui::Label::new(RichText::new(path.display().to_string()).color(theme.text02))
                .wrap()
                .selectable(true),
        );
        ui.add_space(4.0);
    }
}

fn save_shortcuts(
    ctx: &Context,
    state: &mut CameraAppState,
    bindings: ShortcutBindings,
    action: Option<ShortcutAction>,
) -> bool {
    match bindings.save() {
        Ok(()) => {
            state.shortcut_bindings = bindings;
            clear_notice(ctx);
            true
        }
        Err(error) => {
            set_control_notice(
                ctx,
                action,
                format!("Could not save keyboard shortcuts: {error}"),
            );
            false
        }
    }
}

fn controls(ui: &mut Ui, state: &mut CameraAppState, theme: &InsTheme) {
    heading(ui, "Camera shortcuts", theme);
    #[cfg(target_os = "macos")]
    {
        let mut enabled = state.shortcut_bindings.background_enabled();
        if ui
            .checkbox(&mut enabled, "Allow shortcuts in the background")
            .changed()
        {
            let mut bindings = state.shortcut_bindings.clone();
            bindings.set_background_enabled(enabled);
            save_shortcuts(ui.ctx(), state, bindings, None);
        }
    }
    if !cfg!(target_os = "macos") || !state.shortcut_bindings.background_enabled() {
        ui.label(
            RichText::new("Shortcuts work while Open 360 Link is focused.").color(theme.text02),
        );
    } else if !state.global_hotkeys.issues().is_empty() {
        ui.label(
            RichText::new("Registration failures fall back to focused-window input.")
                .color(theme.text02),
        );
    }
    if ui.button("Reset shortcuts to defaults").clicked() {
        let mut bindings = state.shortcut_bindings.clone();
        bindings.reset();
        state.shortcut_capture = None;
        save_shortcuts(ui.ctx(), state, bindings, None);
    }
    notice(ui, None);
    ui.add_space(6.0);
    for action in ShortcutAction::ALL.iter().copied() {
        let active = state.shortcut_capture == Some(action);
        let shortcut = state.shortcut_bindings.get(action);
        ui.push_id(action, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(action.label());
                if active {
                    ui.label(RichText::new("Press a shortcut…").strong());
                    if ui.button("Cancel").clicked() {
                        state.shortcut_capture = None;
                        clear_notice(ui.ctx());
                    }
                } else {
                    let value =
                        shortcut.map_or_else(|| "Unassigned".to_owned(), |key| key.to_string());
                    let title = format!("Change shortcut for {}", action.label());
                    if ui.button(&value).on_hover_text(title).clicked() {
                        clear_notice(ui.ctx());
                        state.shortcut_capture = Some(action);
                    }
                    if shortcut.is_some() && ui.button("Clear").clicked() {
                        let mut bindings = state.shortcut_bindings.clone();
                        bindings.unassign(action);
                        state.shortcut_capture = None;
                        save_shortcuts(ui.ctx(), state, bindings, Some(action));
                    }
                    if state.shortcut_bindings.is_custom(action) && ui.button("Reset").clicked() {
                        let mut bindings = state.shortcut_bindings.clone();
                        state.shortcut_capture = None;
                        match bindings.reset_action(action) {
                            Ok(()) => {
                                save_shortcuts(ui.ctx(), state, bindings, Some(action));
                            }
                            Err(message) => set_control_notice(ui.ctx(), Some(action), message),
                        }
                    }
                }
            });
            notice(ui, Some(action));
            if let Some(issue) = state.global_hotkeys.issues().iter().find(|issue| {
                state.shortcut_bindings.background_enabled() && issue.action == action
            }) {
                ui.label(RichText::new(issue.to_string()).small().color(theme.text02));
            }
        });
    }
    ui.add_space(10.0);
    ui.separator();
    heading(ui, "App controls", theme);
    let settings = shortcuts::open_settings_label();
    for (action, gesture) in [
        ("Pan and tilt", "Drag the preview"),
        ("Zoom", "Scroll over the preview"),
        ("Open Settings", &settings),
        ("Close Settings", "Esc"),
        ("Move keyboard focus", "Tab / Shift + Tab"),
        ("Activate a focused control", "Enter or Space"),
    ] {
        ui.label(RichText::new(action).strong());
        ui.label(RichText::new(gesture).color(theme.text02));
        ui.add_space(5.0);
    }
}

fn section(ui: &mut Ui, state: &mut CameraAppState, connected: bool, theme: &InsTheme) -> bool {
    match state.preference_tab {
        PreferenceTab::General => general(ui, state, theme),
        PreferenceTab::Hotkeys => controls(ui, state, theme),
        PreferenceTab::GetLog => {
            heading(ui, "Camera logs", theme);
            ui.label("The camera restarts as a read-only USB drive. Copy the Log folder from the drive, then reconnect the camera to resume video.");
            ui.add_space(8.0);
            if ui
                .add_enabled(connected, Button::new("Restart camera in USB log mode"))
                .clicked()
            {
                return true;
            }
            if !connected {
                ui.label(
                    RichText::new("Connect a Link camera to access its logs.").color(theme.text02),
                );
            }
        }
        PreferenceTab::About => {
            heading(ui, "Open 360 Link", theme);
            ui.label(format!("Version {}", env!("CARGO_PKG_VERSION")));
            ui.add_space(16.0);
            heading(ui, "Camera", theme);
            if connected {
                for (title, value) in [
                    ("Model", &state.device_info.device_name),
                    ("Firmware", &state.device_info.firmware_version),
                    ("Serial number", &state.device_info.serial_number),
                    ("Gimbal firmware", &state.ptz_info.version),
                ] {
                    if !value.is_empty() {
                        ui.label(RichText::new(title).small().color(theme.text02));
                        ui.label(value);
                        ui.add_space(3.0);
                    }
                }
            } else {
                ui.label("No camera connected");
            }
        }
    }
    if state.preference_tab != PreferenceTab::Hotkeys {
        ui.add_space(8.0);
        notice(ui, None);
    }
    false
}

/// Returns true only for the explicit camera log action. Appearance has no capture or USB handle.
pub fn show(ctx: &Context, state: &mut CameraAppState, connected: bool, theme: &InsTheme) -> bool {
    let screen = ctx.screen_rect();
    let card = sheet(screen);
    let compact = card.width() < 640.0;
    let padding = if compact { 16.0 } else { 24.0 };
    if !shortcuts::window_focused(ctx) && state.shortcut_capture.take().is_some() {
        clear_notice(ctx);
    }
    let mut close = shortcuts::take_escape(ctx);
    if let Some(action) = state.shortcut_capture {
        if close {
            state.shortcut_capture = None;
            clear_notice(ctx);
            close = false;
        } else if let Some(captured) = shortcuts::take_captured_key(ctx) {
            let mut bindings = state.shortcut_bindings.clone();
            match captured.and_then(|shortcut| bindings.assign(action, shortcut)) {
                Ok(()) => {
                    if save_shortcuts(ctx, state, bindings, Some(action)) {
                        state.shortcut_capture = None;
                    }
                }
                Err(message) => set_control_notice(ctx, Some(action), message),
            }
        }
    }
    let mut logs = false;
    egui::Area::new(Id::new("settings-sheet"))
        .fixed_pos(screen.min)
        .order(egui::Order::Foreground)
        .movable(false)
        .constrain(false)
        .default_size(screen.size())
        .show(ctx, |ui| {
            ui.set_min_size(screen.size());
            let backdrop = ui.interact(
                screen,
                ui.id().with("backdrop"),
                Sense {
                    focusable: false,
                    ..Sense::click_and_drag()
                },
            );
            if backdrop.clicked()
                && backdrop
                    .interact_pointer_pos()
                    .is_some_and(|p| !card.contains(p))
            {
                close = true;
            }
            ui.painter()
                .rect_filled(screen, 0.0, Color32::from_black_alpha(94));
            ui.painter().rect_filled(
                card.translate(vec2(0.0, 3.0)),
                14.0,
                Color32::from_black_alpha(32),
            );
            ui.painter()
                .rect(card, 14.0, theme.bg02, Stroke::new(1.0_f32, theme.border02));

            let header_bottom = card.top() + 62.0;
            let header = Rect::from_min_max(
                card.min + vec2(padding, 0.0),
                pos2(card.right() - padding, header_bottom),
            );
            let mut head = ui.new_child(
                UiBuilder::new()
                    .max_rect(header)
                    .layout(Layout::left_to_right(Align::Center)),
            );
            head.label(
                RichText::new("Settings")
                    .size(23.0)
                    .strong()
                    .color(theme.text01),
            );
            head.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add(Button::new("Done").min_size(vec2(60.0, 32.0)).rounding(8.0))
                    .clicked()
                {
                    close = true;
                }
            });
            ui.painter().hline(
                card.x_range(),
                header_bottom,
                Stroke::new(1.0_f32, theme.border01),
            );

            let body = Rect::from_min_max(
                pos2(card.left() + padding, header_bottom + 16.0),
                card.max - vec2(padding, 16.0),
            );
            let (nav_rect, content_rect) = if compact {
                let split = body.top() + if body.width() < 340.0 { 84.0 } else { 46.0 };
                (
                    Rect::from_min_max(body.min, pos2(body.right(), split)),
                    Rect::from_min_max(pos2(body.left(), split), body.max),
                )
            } else {
                let split = body.left() + 150.0;
                ui.painter()
                    .vline(split, body.y_range(), Stroke::new(1.0_f32, theme.border01));
                (
                    Rect::from_min_max(body.min, pos2(split - 16.0, body.bottom())),
                    Rect::from_min_max(pos2(split + 24.0, body.top()), body.max),
                )
            };
            let mut nav = ui.new_child(UiBuilder::new().max_rect(nav_rect));
            let mut tabs = |ui: &mut Ui| {
                for (tab, label) in TABS {
                    if navigation_row(ui, label, state.preference_tab == tab, compact, theme) {
                        state.preference_tab = tab;
                        state.shortcut_capture = None;
                        clear_notice(ctx);
                    }
                }
            };
            if compact {
                nav.horizontal_wrapped(tabs);
            } else {
                tabs(&mut nav);
            }
            let mut content = ui.new_child(UiBuilder::new().max_rect(content_rect));
            content.set_clip_rect(content_rect);
            content.spacing_mut().scroll = egui::style::ScrollStyle {
                bar_width: 6.0,
                bar_inner_margin: 8.0,
                foreground_color: true,
                ..egui::style::ScrollStyle::solid()
            };
            ScrollArea::vertical()
                .id_salt(("settings-content", state.preference_tab as u8))
                .auto_shrink([false, false])
                .show(&mut content, |ui| {
                    Frame::none()
                        .inner_margin(egui::Margin {
                            left: 2.0,
                            right: 4.0,
                            top: 2.0,
                            bottom: 12.0,
                        })
                        .show(ui, |ui| {
                            logs = section(ui, state, connected, theme);
                        });
                });
        });
    if close {
        state.show_preferences = false;
        state.shortcut_capture = None;
        clear_notice(ctx);
    }
    logs
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Key, Modifiers, PointerButton, Pos2, RawInput, Theme};

    #[test]
    fn saved_appearance_and_system_theme_changes_keep_the_preview_visible() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join(Appearance::FILE_NAME);
        let ctx = Context::default();
        crate::theme::configure(&ctx);
        let texture = ctx.load_texture(
            "camera",
            egui::ColorImage::new([2, 1], Color32::BLUE),
            Default::default(),
        );
        let id = texture.id();
        use egui::SystemTheme;
        for (os, save, expected, window_command) in [
            (Theme::Dark, None, Theme::Dark, None),
            (Theme::Light, None, Theme::Light, None),
            (
                Theme::Dark,
                Some(Appearance::Light),
                Theme::Light,
                Some(SystemTheme::Light),
            ),
            (Theme::Dark, None, Theme::Light, None),
            (
                Theme::Light,
                Some(Appearance::Dark),
                Theme::Dark,
                Some(SystemTheme::Dark),
            ),
            (
                Theme::Light,
                Some(Appearance::System),
                Theme::Light,
                Some(SystemTheme::SystemDefault),
            ),
            (Theme::Dark, None, Theme::Dark, None),
        ] {
            if let Some(choice) = save {
                choice.save_to(&file).unwrap();
            }
            let frame = ctx.run(
                RawInput {
                    system_theme: Some(os),
                    ..Default::default()
                },
                |ctx| {
                    Appearance::load_from(&file).palette(ctx);
                    assert_eq!(ctx.theme(), expected);
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.image((id, vec2(200.0, 100.0)));
                    });
                },
            );
            let commands: Vec<_> = frame.viewport_output[&egui::ViewportId::ROOT]
                .commands
                .iter()
                .filter_map(|command| match command {
                    egui::ViewportCommand::SetTheme(theme) => Some(*theme),
                    _ => None,
                })
                .collect();
            assert_eq!(commands.as_slice(), window_command.as_slice());
            assert!(!frame.textures_delta.free.contains(&id));
            assert!(ctx.tessellate(frame.shapes, frame.pixels_per_point).iter().any(|primitive|
                matches!(&primitive.primitive, egui::epaint::Primitive::Mesh(mesh) if mesh.texture_id == id)
            ));
        }
        assert!(!directory.path().join("settings.json").exists());
    }

    fn key_event(key: Key) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }
    }

    #[test]
    fn controls_show_assignments_and_capture_conflicts_without_closing_settings() {
        let ctx = Context::default();
        crate::theme::configure(&ctx);
        let mut state = CameraAppState {
            show_preferences: true,
            preference_tab: PreferenceTab::Hotkeys,
            ..Default::default()
        };
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1160.0, 720.0));
        let frame = |state: &mut CameraAppState, events: Vec<Event>| {
            ctx.run(
                RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    shortcuts::track_key_presses(ctx);
                    let theme = state.appearance.palette(ctx);
                    show(ctx, state, false, &theme);
                },
            )
            .shapes
            .into_iter()
            .filter_map(|s| match s.shape {
                egui::Shape::Text(t) => Some((
                    t.galley.text().to_owned(),
                    t.visual_bounding_rect().center(),
                )),
                _ => None,
            })
            .collect::<Vec<_>>()
        };
        frame(&mut state, vec![]);
        let action = ShortcutAction::Tracking;
        let factory = state.shortcut_bindings.get(action).unwrap().to_string();
        let labels = frame(&mut state, vec![]);
        let target = labels.iter().find(|(text, _)| text == &factory).unwrap().1;
        let click = |pressed| Event::PointerButton {
            pos: target,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        frame(&mut state, vec![Event::PointerMoved(target), click(true)]);
        frame(&mut state, vec![click(false)]);
        assert_eq!(state.shortcut_capture, Some(action));
        let labels = frame(
            &mut state,
            vec![Event::Key {
                key: Key::W,
                physical_key: Some(Key::W),
                pressed: true,
                repeat: false,
                modifiers: Modifiers::ALT,
            }],
        );
        assert!(labels
            .iter()
            .any(|(text, _)| text.contains("assigned to Whiteboard")));
        assert_eq!(
            state.shortcut_bindings.get(action).unwrap().to_string(),
            factory
        );
        assert_eq!(state.shortcut_capture, Some(action));

        let labels = frame(
            &mut state,
            vec![
                Event::Key {
                    key: Key::W,
                    physical_key: Some(Key::W),
                    pressed: false,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                },
                Event::Key {
                    key: Key::Comma,
                    physical_key: Some(Key::W),
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::COMMAND,
                },
            ],
        );
        assert!(labels.iter().any(|(text, _)| {
            text.contains(" + W")
                && text.contains(&shortcuts::open_settings_label())
                && text.contains("reserved for App settings")
        }));
        assert_eq!(
            state.shortcut_bindings.get(action).unwrap().to_string(),
            factory
        );
        assert_eq!(state.shortcut_capture, Some(action));

        frame(&mut state, vec![key_event(Key::Escape)]);
        assert!(state.show_preferences);
        assert!(state.shortcut_capture.is_none());
    }

    #[test]
    fn tab_navigation_stays_in_the_open_sheet() {
        let ctx = Context::default();
        crate::theme::configure(&ctx);
        let mut state = CameraAppState {
            show_preferences: true,
            ..Default::default()
        };
        let mut visited = std::collections::HashSet::new();
        for direction in [Modifiers::NONE, Modifiers::SHIFT] {
            for _ in 0..18 {
                let key = |pressed| Event::Key {
                    key: Key::Tab,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: direction,
                };
                let input = RawInput {
                    modifiers: direction,
                    events: vec![key(true), key(false)],
                    ..Default::default()
                };
                let _ = ctx.run(input, |ctx| {
                    let theme = state.appearance.palette(ctx);
                    egui::CentralPanel::default().show(ctx, |ui| {
                        if state.show_preferences {
                            ui.disable();
                        }
                        let _ = ui.button("Camera control");
                    });
                    show(ctx, &mut state, false, &theme);
                    if let Some(id) = ctx.memory(|memory| memory.focused()) {
                        let response = ctx.read_response(id).unwrap();
                        assert_eq!(response.layer_id.id, Id::new("settings-sheet"));
                        visited.insert(id);
                    }
                });
            }
        }
        assert!(visited.len() >= TABS.len() + 1);
    }

    #[test]
    fn sheet_resizes_navigates_and_intercepts_clicks_before_camera_controls() {
        for size in [vec2(440.0, 390.0), vec2(1160.0, 720.0)] {
            let ctx = Context::default();
            crate::theme::configure(&ctx);
            let mut state = CameraAppState {
                show_preferences: true,
                ..Default::default()
            };
            let screen = Rect::from_min_size(Pos2::ZERO, size);
            let panel = sheet(screen);
            assert!(screen.contains_rect(panel));
            let outside = pos2(3.0, 3.0);
            let mut clicked_behind = false;
            let mut frame = |state: &mut CameraAppState, events: Vec<Event>| {
                let output = ctx.run(
                    RawInput {
                        screen_rect: Some(screen),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        let theme = state.appearance.palette(ctx);
                        egui::CentralPanel::default().show(ctx, |ui| {
                            clicked_behind |= ui
                                .interact(screen, Id::new("camera-controls"), Sense::click())
                                .clicked();
                        });
                        assert!(!show(ctx, state, false, &theme));
                    },
                );
                output
                    .shapes
                    .into_iter()
                    .filter_map(|s| match s.shape {
                        egui::Shape::Text(t) => Some((
                            t.galley.text().to_owned(),
                            t.visual_bounding_rect().center(),
                        )),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
            };
            frame(&mut state, vec![]);
            let labels = frame(&mut state, vec![]);
            let target = labels
                .iter()
                .find(|(label, _)| label == "Controls")
                .unwrap()
                .1;
            assert!(panel.contains(target));
            let click = |p, pressed| Event::PointerButton {
                pos: p,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            frame(
                &mut state,
                vec![Event::PointerMoved(target), click(target, true)],
            );
            frame(&mut state, vec![click(target, false)]);
            assert_eq!(state.preference_tab, PreferenceTab::Hotkeys);
            frame(&mut state, vec![key_event(Key::Escape)]);
            assert!(!state.show_preferences);
            state.show_preferences = true;
            frame(&mut state, vec![]);
            frame(
                &mut state,
                vec![Event::PointerMoved(outside), click(outside, true)],
            );
            frame(&mut state, vec![click(outside, false)]);
            assert!(!state.show_preferences);
            assert!(!clicked_behind);
        }
    }
}
