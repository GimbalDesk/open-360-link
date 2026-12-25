mod controls;

use crate::locale::{tr, tr_format};
use egui::{
    pos2, vec2, Align, Button, Color32, Context, FontId, Frame, Id, Layout, Rect, RichText,
    Role, ScrollArea, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, WidgetInfo,
};
#[cfg(not(target_arch = "wasm32"))]
use egui::Align2;
use serde::{Deserialize, Serialize};

use crate::{
    preference_file::LocalPreference,
    shortcut_actions::ShortcutAction,
    shortcuts::{self, ShortcutBindings},
    state::{CameraAppState, PreferenceTab},
    theme::InsTheme,
};

#[cfg(not(target_arch = "wasm32"))]
use crate::{
    app_icon::AppIcon,
    state::MicrophoneSource,
    video_engine::{RecordingAvailability, MicrophoneDevice, RecordingCodec},
};

#[cfg(not(target_arch = "wasm32"))]
type RecordingOptions = (RecordingAvailability, Option<Vec<MicrophoneDevice>>);
#[cfg(target_arch = "wasm32")]
type RecordingOptions = ();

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

#[cfg(target_os = "macos")]
#[derive(Debug, Default, PartialEq, Eq, Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum FormatLockPlacement {
    #[default]
    Toolbar,
    Menu,
}

#[cfg(target_os = "macos")]
impl LocalPreference for FormatLockPlacement {
    const FILE_NAME: &'static str = "format-lock-placement.json";
}

#[cfg(not(target_arch = "wasm32"))]
impl LocalPreference for RecordingCodec {
    const FILE_NAME: &'static str = "recording-codec.json";
}

impl Appearance {
    pub fn palette(self, ctx: &Context) -> InsTheme {
        #[cfg(not(target_arch = "wasm32"))]
        let system = egui::ThemePreference::System;
        // The website supplies the ambient appearance for the embedded workspace.
        #[cfg(target_arch = "wasm32")]
        let system = if crate::browser::site_is_light() {
            egui::ThemePreference::Light
        } else {
            egui::ThemePreference::Dark
        };
        let preference = match self {
            Self::System => system,
            Self::Light => egui::ThemePreference::Light,
            Self::Dark => egui::ThemePreference::Dark,
        };
        ctx.set_theme(preference);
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
            Id::unique("settings-notice"),
            SettingsNotice { action, message },
        );
    });
}

fn clear_notice(ctx: &Context) {
    ctx.data_mut(|data| data.remove::<SettingsNotice>(Id::unique("settings-notice")));
}

fn notice(ui: &mut Ui, action: Option<ShortcutAction>) {
    let notice = ui
        .ctx()
        .data(|data| data.get_temp::<SettingsNotice>(Id::unique("settings-notice")));
    if let Some(notice) = notice.filter(|notice| notice.action == action) {
        ui.label(notice.message);
    }
}

fn sheet(screen: Rect, tab: PreferenceTab) -> Rect {
    let margin = if screen.width() < 600.0 || screen.height() < 460.0 {
        8.0
    } else {
        32.0
    };
    let available = (screen.size() - Vec2::splat(2.0 * margin)).max(Vec2::splat(1.0));
    let height = if tab == PreferenceTab::Hotkeys {
        available.y
    } else if cfg!(target_os = "macos") && tab == PreferenceTab::General {
        // Leave room for the format lock preference above the recording options.
        available.y.min(660.0)
    } else {
        available.y.min(570.0)
    };
    Rect::from_center_size(screen.center(), vec2(available.x.min(780.0), height))
}

const APPEARANCE_CHOICES_WIDTH: f32 = 316.0;
const CHOICE_HEIGHT: f32 = 34.0;
#[cfg(not(target_arch = "wasm32"))]
const ICON_CHOICE_HEIGHT: f32 = 88.0;

fn choice(label: &str, active: bool, width: f32, theme: &InsTheme) -> Button<'static> {
    Button::new(RichText::new(label).color(if active {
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
    .corner_radius(7.0)
    .min_size(vec2(width, CHOICE_HEIGHT))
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
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, active, label));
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
            StrokeKind::Middle,
        );
    }
    let position = pos2(
        rect.left() + if compact { 10.0 } else { 12.0 },
        rect.center().y - text.size().y / 2.0,
    );
    ui.painter().galley(position, text, color);
    response.clicked()
}

#[cfg(not(target_arch = "wasm32"))]
fn icon_choice(
    ui: &mut Ui,
    icon: AppIcon,
    name: &str,
    active: bool,
    width: f32,
    theme: &InsTheme,
) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(width, ICON_CHOICE_HEIGHT), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, active, name));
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
        StrokeKind::Middle,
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

#[cfg(not(target_arch = "wasm32"))]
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

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn take_encoder_retry(ctx: &Context) -> bool {
    ctx.data_mut(|data| data.remove_temp::<bool>(egui::Id::unique("settings-retry-encoder")))
        .unwrap_or(false)
}

fn appearance_row(ui: &mut Ui, label: &str, height: f32, controls: impl FnOnce(&mut Ui)) {
    // Stack the label when the full set of choices would no longer fit beside it.
    const LABEL_WIDTH: f32 = 96.0;
    if ui.available_width() < LABEL_WIDTH + ui.spacing().item_spacing.x + APPEARANCE_CHOICES_WIDTH {
        ui.label(label);
        controls(ui);
        return;
    }
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(
            vec2(LABEL_WIDTH, height),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.set_min_width(LABEL_WIDTH);
                ui.label(label);
            },
        );
        ui.vertical(controls);
    });
}

fn theme_choices(ui: &mut Ui, state: &mut CameraAppState, theme: &InsTheme) {
    let width = (ui.available_width().min(APPEARANCE_CHOICES_WIDTH)
        - 2.0 * ui.spacing().item_spacing.x)
        / 3.0;
    ui.horizontal_wrapped(|ui| {
        for (value, label) in [
            (Appearance::System, tr("System")),
            (Appearance::Light, tr("Light")),
            (Appearance::Dark, tr("Dark")),
        ] {
            if ui
                .add(choice(label, value == state.appearance, width, theme))
                .clicked()
                && value != state.appearance
            {
                match value.save() {
                    Ok(()) => {
                        state.appearance = value;
                        value.palette(ui.ctx());
                        ui.ctx().request_repaint();
                    }
                    Err(error) => set_notice(
                        ui.ctx(),
                        tr_format!(
                            "Could not save appearance: {error}",
                            "Не удалось сохранить оформление: {error}"
                        ),
                    ),
                }
            }
        }
    });
}

#[cfg(not(target_arch = "wasm32"))]
fn icon_choices(ui: &mut Ui, state: &mut CameraAppState, theme: &InsTheme) {
    let width =
        (ui.available_width().min(APPEARANCE_CHOICES_WIDTH) - ui.spacing().item_spacing.x) / 2.0;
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
        RichText::new(tr("Dock and Command-Tab only. Finder uses Orbit Lens."))
            .small()
            .color(theme.text02),
    );
}

fn appearance_settings(ui: &mut Ui, state: &mut CameraAppState, theme: &InsTheme) {
    heading(ui, tr("Appearance"), theme);
    appearance_row(ui, tr("Theme"), CHOICE_HEIGHT, |ui| {
        theme_choices(ui, state, theme)
    });

    #[cfg(not(target_arch = "wasm32"))]
    {
        ui.add_space(8.0);
        #[cfg(target_os = "macos")]
        let label = tr("Dock icon");
        #[cfg(not(target_os = "macos"))]
        let label = tr("App icon");
        if crate::app_icon::supports_window_chrome(ui.ctx()) {
            appearance_row(ui, label, ICON_CHOICE_HEIGHT, |ui| {
                icon_choices(ui, state, theme)
            });
        } else {
            let height = ui.text_style_height(&egui::TextStyle::Small);
            appearance_row(ui, label, height, |ui| {
                ui.label(
                    RichText::new("Your Wayland desktop manages the app icon.")
                        .small()
                        .color(theme.text02),
                );
            });
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn section_divider(ui: &mut Ui) {
    ui.add_space(8.0);
    ui.separator();
    ui.add_space(6.0);
}

#[cfg(not(target_arch = "wasm32"))]
fn next_section(ui: &mut Ui, title: &str, theme: &InsTheme) {
    section_divider(ui);
    heading(ui, title, theme);
}

#[cfg(target_os = "macos")]
fn preview_toolbar(ui: &mut Ui, state: &mut CameraAppState, theme: &InsTheme) {
    next_section(ui, tr("Preview toolbar"), theme);
    let mut visible = state.format_lock_placement == FormatLockPlacement::Toolbar;
    if ui
        .checkbox(&mut visible, tr("Show format lock button"))
        .changed()
    {
        let placement = if visible {
            FormatLockPlacement::Toolbar
        } else {
            FormatLockPlacement::Menu
        };
        match placement.save() {
            Ok(()) => {
                state.format_lock_placement = placement;
                clear_notice(ui.ctx());
                ui.ctx().request_repaint();
            }
            Err(error) => set_notice(
                ui.ctx(),
                tr_format!(
                    "Could not save toolbar settings. {error}",
                    "Не удалось сохранить настройки панели. {error}"
                ),
            ),
        }
    }
    let inset = ui.spacing().icon_width + ui.spacing().icon_spacing;
    ui.horizontal(|ui| {
        ui.add_space(inset);
        ui.add(
            egui::Label::new(
                RichText::new(tr(
                    "Hiding the button moves it to the format menu without changing the lock.",
                ))
                .small()
                .color(theme.text02),
            )
            .wrap(),
        );
    });
}

fn general(ui: &mut Ui, state: &mut CameraAppState, theme: &InsTheme, options: RecordingOptions) {
    appearance_settings(ui, state, theme);
    #[cfg(target_os = "macos")]
    preview_toolbar(ui, state, theme);
    #[cfg(target_arch = "wasm32")]
    let _ = options;
    #[cfg(not(target_arch = "wasm32"))]
    {
        let (hevc, microphone_devices) = options;
        next_section(ui, tr("Capture folders"), theme);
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

        ui.add_space(8.0);
        heading(ui, "Recording codec", theme);
        let selected = state.recording_codec();
        ui.horizontal_wrapped(|ui| {
            for (codec, label) in [
                (RecordingCodec::H264, "H.264"),
                (RecordingCodec::Hevc, "H.265 (HEVC)"),
            ] {
                let enabled =
                    codec == RecordingCodec::H264 || matches!(hevc, RecordingAvailability::Available);
                let clicked = ui
                    .add_enabled(enabled, choice(label, codec == selected, 84.0, theme))
                    .clicked();
                if clicked && codec != selected {
                    match codec.save() {
                        Ok(()) => {
                            state.recording_codec = Some(codec);
                            state.preparing_recording = false;
                            clear_notice(ui.ctx());
                        }
                        Err(error) => {
                            set_notice(ui.ctx(), format!("Could not save recording codec: {error}"));
                        }
                    }
                }
            }
            let explanation = match &hevc {
                RecordingAvailability::Checking => "Checking H.265 support…",
                RecordingAvailability::Unavailable(reason) => reason.message(),
                RecordingAvailability::Available => return,
            };
            ui.label(RichText::new(explanation).small().color(theme.text02));
            if matches!(hevc, RecordingAvailability::Unavailable(_)) && ui.button("Check again").clicked() {
                ui.ctx().data_mut(|data| data.insert_temp(egui::Id::unique("settings-retry-encoder"), true));
                ui.ctx().request_repaint();
            }
        });

        if matches!(
            hevc,
            RecordingAvailability::Unavailable(crate::video_engine::RecordingError::MissingFfmpeg)
        ) {
            crate::recording_setup::install_instructions(ui);
        }

        ui.add_space(8.0);
        let mut microphone = state.recording_microphone;
        if ui
            .checkbox(&mut microphone, "Use microphone for new recordings")
            .changed()
        {
            state.preparing_recording = false;
            match state.set_recording_microphone(microphone) {
                Ok(()) => clear_notice(ui.ctx()),
                Err(error) => set_notice(
                    ui.ctx(),
                    format!("Could not save microphone setting. {error}"),
                ),
            }
        }
        microphone_input(ui, state, microphone_devices.as_deref(), theme);
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn microphone_input(
    ui: &mut Ui,
    state: &mut CameraAppState,
    devices: Option<&[MicrophoneDevice]>,
    theme: &InsTheme,
) {
    const CAMERA: &str = "Camera microphone";
    const SYSTEM_DEFAULT: &str = "System default microphone";

    let selected = &state.microphone_source;
    let current = match selected {
        MicrophoneSource::Camera => tr(CAMERA),
        MicrophoneSource::SystemDefault => tr(SYSTEM_DEFAULT),
        MicrophoneSource::Manual(uid) => match devices {
            None => "Finding selected microphone…",
            Some(devices) => devices
                .iter()
                .find(|device| device.uid == *uid)
                .map_or("Selected microphone unavailable", |device| {
                    device.name.as_str()
                }),
        },
    };

    ui.add_space(4.0);
    let label = ui.label(RichText::new("Microphone input").color(theme.text01));
    let mut next = None;
    egui::ComboBox::from_id_salt("microphone.input")
        .width(ui.available_width().min(280.0))
        .truncate()
        .selected_text(current)
        .show_ui(ui, |ui| {
            for (source, label) in [
                (MicrophoneSource::Camera, tr(CAMERA)),
                (MicrophoneSource::SystemDefault, tr(SYSTEM_DEFAULT)),
            ] {
                if ui.selectable_label(*selected == source, label).clicked() {
                    next = Some(source);
                }
            }
            ui.separator();
            ui.label(
                RichText::new("Select a microphone manually")
                    .small()
                    .color(theme.text02),
            );
            match devices {
                None => {
                    ui.label("Finding microphones…");
                }
                Some([]) => {
                    ui.label("No microphones found");
                }
                Some(devices) => {
                    for device in devices {
                        let is_selected =
                            matches!(selected, MicrophoneSource::Manual(uid) if *uid == device.uid);
                        if ui.selectable_label(is_selected, &device.name).clicked() {
                            next = Some(MicrophoneSource::Manual(device.uid.clone()));
                        }
                    }
                }
            }
        })
        .response
        .labelled_by(label.id);

    if let Some(source) = next.filter(|source| source != selected) {
        match state.set_microphone_source(source) {
            Ok(()) => {
                state.preparing_recording = false;
                clear_notice(ui.ctx());
            }
            Err(error) => set_notice(
                ui.ctx(),
                format!("Could not save microphone input. {error}"),
            ),
        }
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
                tr_format!(
                    "Could not save keyboard shortcuts: {error}",
                    "Не удалось сохранить сочетания клавиш: {error}"
                ),
            );
            false
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn preview_diagnostics(ui: &mut Ui, state: &CameraAppState, theme: &InsTheme) {
    use crate::video_engine::CaptureStatus;
    let Some(info) = &state.preview_diagnostics else { return };
    let format = match info.status {
        _ if !state.preview_open => tr("Preview paused").to_owned(),
        CaptureStatus::Idle | CaptureStatus::Failed(_) => tr("Preview unavailable").to_owned(),
        CaptureStatus::Starting => tr("Connecting").to_owned(),
        CaptureStatus::Live { width, height, fps } => tr_format!(
            "{width} × {height} · {fps} fps",
            "{width} × {height} · {fps} кадр/с"
        ),
    };
    let incoming = match info.incoming_fps {
        _ if !state.preview_open => "—".to_owned(),
        Some(rate) => tr_format!("{rate:.1} fps", "{rate:.1} кадр/с"),
        None if matches!(info.status, CaptureStatus::Live { .. }) => tr("Measuring…").to_owned(),
        None => "—".to_owned(),
    };
    heading(ui, tr("Preview diagnostics"), theme);
    egui::Grid::new("preview-diagnostics")
        .spacing(vec2(24., 4.))
        .show(ui, |ui| {
            let mut row = |label: &str, value: &str| {
                let title = ui.label(RichText::new(label).color(theme.text02));
                let value = ui.label(value);
                ui.end_row();
                title.union(value)
            };
            row(tr("Nominal format"), &format);
            row(tr("Incoming frame rate"), &incoming);
            row(tr("Automatic retries"), &info.retries.to_string())
                .on_hover_text(tr("Automatic attempts to reopen the camera since preview started."));
            row(tr("Frames skipped by preview"), &info.skipped.to_string())
                .on_hover_text(tr("Frames replaced by a newer frame between preview draws."));
            #[cfg(target_os = "macos")]
            row(
                tr("Format lock"),
                crate::format_picker::LockStatus::from_capture(state, &info.status, info.lock).label(),
            );
        });
    section_divider(ui);
}

fn section(
    ui: &mut Ui,
    state: &mut CameraAppState,
    connected: bool,
    theme: &InsTheme,
    recording_options: impl FnOnce() -> RecordingOptions,
) -> bool {
    match state.preference_tab {
        PreferenceTab::General => {
            general(ui, state, theme, recording_options());
        }
        PreferenceTab::Hotkeys => controls::show(ui, state, theme),
        PreferenceTab::GetLog => {
            #[cfg(not(target_arch = "wasm32"))]
            preview_diagnostics(ui, state, theme);
            heading(ui, tr("Camera logs"), theme);
            ui.label(tr("The camera restarts as a read-only USB drive. Copy the Log folder from the drive, then reconnect the camera to resume video."));
            ui.add_space(8.0);
            if ui
                .add_enabled(
                    connected && !state.recording_busy(),
                    Button::new(tr("Restart camera in USB log mode")),
                )
                .clicked()
            {
                return true;
            }
            if state.recording_busy() {
                ui.label(tr("Stop recording before restarting the camera."));
            } else if !connected {
                ui.label(
                    RichText::new(tr("Connect a Link camera to access its logs."))
                        .color(theme.text02),
                );
            }
        }
        PreferenceTab::About => {
            let installed = |ui: &mut Ui| {
                heading(ui, "Open 360 Link", theme);
                ui.label(tr_format!(
                    "Version {}",
                    "Версия {}",
                    env!("CARGO_PKG_VERSION")
                ));
            };
            #[cfg(not(target_arch = "wasm32"))]
            if let Some(updates) = &mut state.updates {
                updates.about(ui, theme, installed);
            } else {
                installed(ui);
            }
            #[cfg(target_arch = "wasm32")]
            installed(ui);
            ui.add_space(16.0);
            heading(ui, tr("Camera"), theme);
            if connected {
                for (title, value) in [
                    (tr("Model"), &state.device_info.device_name),
                    (tr("Firmware"), &state.device_info.firmware_version),
                    (tr("Serial number"), &state.device_info.serial_number),
                    (tr("Gimbal firmware"), &state.ptz_info.version),
                ] {
                    if !value.is_empty() {
                        ui.label(RichText::new(title).small().color(theme.text02));
                        ui.label(value);
                        ui.add_space(3.0);
                    }
                }
            } else {
                ui.label(tr("No camera connected"));
            }
        }
    }
    if state.preference_tab != PreferenceTab::Hotkeys {
        ui.add_space(8.0);
        notice(ui, None);
    }
    false
}

#[derive(Clone, Copy)]
struct ScrollPosition {
    offset: f32,
    max: f32,
}

fn take_vertical_scroll(input: &mut egui::InputState) -> f32 {
    use egui::{
        Event,
        MouseWheelSource::{Momentum, Trackpad},
        MouseWheelUnit, TouchPhase,
    };

    // Keep egui's interpolation for wheel notches. Trackpad deltas already
    // include OS acceleration and momentum, even when a Start event is missing.
    let smooth = std::mem::take(&mut input.smooth_scroll_delta.y);
    let mut precise = matches!(input.scroll_source(), Some(Trackpad | Momentum));
    let mut points = 0.;
    for event in &input.events {
        match event {
            Event::MouseWheel {
                unit: MouseWheelUnit::Point,
                source: Trackpad | Momentum,
                delta,
                modifiers,
                phase,
            } if !modifiers.any() && input.zoom_delta() == 1. => {
                precise = true;
                if *phase != TouchPhase::Cancel {
                    points += delta.y;
                }
            }
            Event::MouseWheel { .. } => return smooth,
            _ => {}
        }
    }
    // Ignore any leftover smoothing on frames without new trackpad input.
    if precise {
        points
    } else {
        smooth
    }
}

fn scroll_settings(ui: &mut Ui, tab: PreferenceTab, contents: impl FnOnce(&mut Ui)) {
    let salt = ("settings-content", tab as u8);
    let id = ui.make_persistent_id(salt);
    let mut area = ScrollArea::vertical()
        .id_salt(salt)
        .auto_shrink([false, false])
        .animated(tab != PreferenceTab::Hotkeys);

    // ScrollArea normally consumes wheel input after laying out its children.
    // Apply it once before layout so the text and thumb move on the same frame.
    if ui.rect_contains_pointer(ui.max_rect()) && !egui::Popup::is_any_open(ui.ctx()) {
        if let Some(last) = ui.data(|data| data.get_temp::<ScrollPosition>(id)) {
            let delta = ui.input_mut(take_vertical_scroll);
            if delta != 0. {
                area = area.vertical_scroll_offset((last.offset - delta).clamp(0., last.max));
            }
        }
    }
    let output = area.show_viewport(ui, |ui, viewport| {
        contents(ui);
        viewport.top()
    });
    // The thumb's travel depends on the current content height. Only a pointer
    // drag needs another pass to align the content with the new thumb position.
    if ui.input(|input| input.pointer.primary_down())
        && (output.inner - output.state.unclamped_offset().y).abs() >= 0.5
    {
        ui.ctx().request_discard("Follow the settings scrollbar");
    }
    let position = ScrollPosition {
        offset: output.state.clamped_offset().y,
        max: (output.content_size.y - output.inner_rect.height()).max(0.),
    };
    ui.data_mut(|data| data.insert_temp(id, position));
}

/// Returns true only for the explicit camera log action.
pub fn show(
    ctx: &Context,
    state: &mut CameraAppState,
    connected: bool,
    theme: &InsTheme,
    recording_options: impl FnOnce() -> RecordingOptions,
) -> bool {
    let screen = ctx.content_rect();
    let card = sheet(screen, state.preference_tab);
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
    egui::Area::new(Id::unique("settings-sheet"))
        .fixed_pos(screen.min)
        .order(egui::Order::Foreground)
        .movable(false)
        .sense(Sense::CLICK)
        .constrain(false)
        .default_size(screen.size())
        .show(ctx, |ui| {
            ui.set_min_size(screen.size());
            let backdrop = ui.interact(
                screen,
                ui.scope_id().with("backdrop"),
                Sense::CLICK | Sense::DRAG,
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
            ui.painter().rect(
                card,
                14.0,
                theme.bg02,
                Stroke::new(1.0_f32, theme.border02),
                StrokeKind::Middle,
            );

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
                RichText::new(tr("Settings"))
                    .size(23.0)
                    .strong()
                    .color(theme.text01),
            );
            head.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add(
                        Button::new(tr("Done"))
                            .min_size(vec2(60.0, 32.0))
                            .corner_radius(8.0),
                    )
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
                    if navigation_row(ui, tr(label), state.preference_tab == tab, compact, theme) {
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
            scroll_settings(&mut content, state.preference_tab, |ui| {
                Frame::NONE
                    .inner_margin(egui::Margin {
                        left: 2,
                        right: 4,
                        top: 2,
                        bottom: 12,
                    })
                    .show(ui, |ui| {
                        logs = section(ui, state, connected, theme, recording_options);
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
    fn recording_codec_defaults_to_h264_and_restores_explicit_choices() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join(RecordingCodec::FILE_NAME);
        assert_eq!(RecordingCodec::load_from(&file), RecordingCodec::H264);
        for codec in [RecordingCodec::Hevc, RecordingCodec::H264] {
            codec.save_to(&file).unwrap();
            assert_eq!(RecordingCodec::load_from(&file), codec);
        }
    }

    #[test]
    fn microphone_source_defaults_to_camera_and_restores_a_pinned_input() {
        use crate::state::PersistedAppSettings;

        let mut state = CameraAppState::default();
        let mut legacy = serde_json::to_value(state.to_persisted()).unwrap();
        legacy.as_object_mut().unwrap().remove("microphone_source");
        state.apply_persisted(&serde_json::from_value(legacy).unwrap());
        assert_eq!(state.microphone_source, MicrophoneSource::Camera);

        for source in [
            MicrophoneSource::SystemDefault,
            MicrophoneSource::Manual("usb-microphone-uid".into()),
        ] {
            state.microphone_source = source.clone();
            let json = serde_json::to_string(&state.to_persisted()).unwrap();
            let saved = serde_json::from_str::<PersistedAppSettings>(&json).unwrap();
            let mut reloaded = CameraAppState::default();
            reloaded.apply_persisted(&saved);
            assert_eq!(reloaded.microphone_source, source);
        }
    }

    #[test]
    fn saved_appearance_and_system_theme_changes_keep_the_preview_visible() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join(Appearance::FILE_NAME);
        let ctx = Context::default();
        crate::theme::configure(&ctx);
        let texture = ctx.load_texture(
            "camera",
            egui::ColorImage::filled([2, 1], Color32::BLUE),
            Default::default(),
        );
        let id = texture.id();
        use egui::SystemTheme;
        for (os, save, expected, window_command) in [
            (
                Theme::Dark,
                None,
                Theme::Dark,
                Some(SystemTheme::SystemDefault),
            ),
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
            let mut frame = ctx.run_ui(
                RawInput {
                    system_theme: Some(os),
                    ..Default::default()
                },
                |root_ui| {
                    let ctx = root_ui.ctx();
                    Appearance::load_from(&file).palette(ctx);
                    assert_eq!(ctx.theme(), expected);
                    egui::CentralPanel::default().show(root_ui, |ui| {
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
            let preview_was_freed = frame.textures_delta.free.contains(&id);
            frame.textures_delta.clear();
            assert_eq!(commands.as_slice(), window_command.as_slice());
            assert!(!preview_was_freed);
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
            let mut output = ctx.run_pass(
                RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    shortcuts::track_key_presses(ctx);
                    let theme = state.appearance.palette(ctx);
                    show(ctx, state, false, &theme, || {
                        panic!("Recording options are only checked in General")
                    });
                },
            );
            output.textures_delta.clear();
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
            recording_codec: Some(RecordingCodec::H264),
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
                    events: vec![Event::ModifiersChanged(direction), key(true), key(false)],
                    ..Default::default()
                };
                ctx.run_ui(input, |root_ui| {
                    let ctx = root_ui.ctx();
                    let theme = state.appearance.palette(ctx);
                    egui::CentralPanel::default().show(root_ui, |ui| {
                        if state.show_preferences {
                            ui.disable();
                        }
                        let _ = ui.button("Camera control");
                    });
                    show(root_ui.ctx(), &mut state, false, &theme, || {
                        (RecordingAvailability::Checking, None)
                    });
                    if let Some(id) = root_ui.memory(|memory| memory.focused()) {
                        let response = root_ui.ctx().read_response(id).unwrap();
                        assert_eq!(response.layer_id.id, Id::unique("settings-sheet"));
                        visited.insert(id);
                    }
                })
                .drop_without_applying_deltas();
            }
        }
        assert!(visited.len() >= TABS.len() + 1);
    }

    #[test]
    fn settings_scroll_follows_each_trackpad_update_and_scrollbar_drag() {
        use egui::{
            MouseWheelSource::{Momentum, Trackpad, Wheel},
            MouseWheelUnit::{Line, Point},
            TouchPhase::{End, Move, Start},
        };
        let ctx = Context::default();
        crate::theme::configure(&ctx);
        let mut state = CameraAppState {
            show_preferences: true,
            ..Default::default()
        };
        let mut frame = |events: Vec<Event>| {
            let mut out = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1100., 560.))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let theme = state.appearance.palette(ui.ctx());
                    show(ui.ctx(), &mut state, false, &theme, || {
                        (RecordingAvailability::Checking, None)
                    });
                },
            );
            out.textures_delta.clear();
            let mut label = None;
            let mut thumb = None;
            for entry in &out.shapes {
                match &entry.shape {
                    egui::Shape::Text(t) if t.galley.text() == "Capture folders" => {
                        label = Some(t.visual_bounding_rect().center().y);
                    }
                    // The handle is painted on top of the full-height track.
                    egui::Shape::Rect(r) if r.rect.width() == 6. && r.rect.height() > 10. => {
                        thumb = Some(r.rect.center());
                    }
                    _ => {}
                }
            }
            (label, thumb, out.platform_output.num_completed_passes)
        };
        let wheel = |source, phase, dy| Event::MouseWheel {
            unit: if source == Wheel { Line } else { Point },
            delta: vec2(0., dy),
            source,
            phase,
            modifiers: Modifiers::NONE,
        };
        let pan = |dy| wheel(Trackpad, Move, dy);
        let content = pos2(640., 300.);
        frame(vec![Event::PointerMoved(content)]);
        let top = frame(vec![]).0.unwrap();

        // Start mid-gesture, reverse direction, pause, then follow OS momentum.
        // Multiple events may arrive together, including the final move and end.
        for (events, offset) in [
            (vec![pan(-12.)], 12.),
            (vec![pan(-30.), pan(-24.)], 66.),
            (vec![pan(14.)], 52.),
            (vec![], 52.),
            (vec![wheel(Trackpad, End, 0.)], 52.),
            (vec![wheel(Trackpad, Start, 2.), pan(8.)], 42.),
            (vec![pan(6.), wheel(Trackpad, End, 0.)], 36.),
            (vec![wheel(Momentum, Start, 8.)], 28.),
            (vec![wheel(Momentum, Move, 4.)], 24.),
            (vec![wheel(Momentum, End, 0.)], 24.),
            (vec![wheel(Trackpad, Start, 0.), pan(500.)], 0.),
            (vec![wheel(Trackpad, End, 0.)], 0.),
            (vec![Event::PointerMoved(pos2(220., 220.)), pan(-5.)], 0.),
            (vec![], 0.),
        ] {
            let (y, _, passes) = frame(events);
            let actual = top - y.unwrap();
            assert!(
                (actual - offset).abs() <= 1.,
                "expected {offset} points, got {actual}"
            );
            assert_eq!(passes, 1, "scrolling should not rerun the workspace");
        }

        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let pos = frame(vec![]).1.unwrap();
        frame(vec![Event::PointerMoved(pos), button(pos, true)]);
        let drag = pos + vec2(0., 20.);
        let (y, thumb, _) = frame(vec![Event::PointerMoved(drag)]);
        assert!((thumb.unwrap().y - drag.y).abs() <= 1.);
        assert!(
            y.unwrap() < top - 15.,
            "content lagged behind its scrollbar"
        );
        assert_eq!(frame(vec![button(drag, false)]).0, y);

        // Physical wheel notches should still be interpolated.
        let notch = frame(vec![Event::PointerMoved(content), wheel(Wheel, Move, -1.)]);
        assert!(notch.0.unwrap() < y.unwrap());
        assert!(frame(vec![]).0.unwrap() < notch.0.unwrap());
    }

    #[test]
    fn sheet_resizes_navigates_and_intercepts_clicks_before_camera_controls() {
        const HEVC_UNAVAILABLE: &str = "FFmpeg has no usable H.265 encoder.";
        for size in [vec2(440.0, 390.0), vec2(1160.0, 720.0)] {
            let ctx = Context::default();
            crate::theme::configure(&ctx);
            let mut state = CameraAppState {
                show_preferences: true,
                recording_codec: Some(RecordingCodec::H264),
                ..Default::default()
            };
            let screen = Rect::from_min_size(Pos2::ZERO, size);
            let panel = sheet(screen, state.preference_tab);
            assert!(screen.contains_rect(panel));
            let outside = pos2(3.0, 3.0);
            let mut clicked_behind = false;
            let mut frame = |state: &mut CameraAppState, events: Vec<Event>| {
                let mut output = ctx.run_ui(
                    RawInput {
                        screen_rect: Some(screen),
                        events,
                        ..Default::default()
                    },
                    |root_ui| {
                        let ctx = root_ui.ctx();
                        let theme = state.appearance.palette(ctx);
                        egui::CentralPanel::default().show(root_ui, |ui| {
                            clicked_behind |= ui
                                .interact(screen, Id::unique("camera-controls"), Sense::click())
                                .clicked();
                        });
                        assert!(!show(root_ui.ctx(), state, false, &theme, || {
                            (
                                RecordingAvailability::Unavailable(HEVC_UNAVAILABLE.into()),
                                Some(Vec::new()),
                            )
                        }));
                    },
                );
                output.textures_delta.clear();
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
            let position = |label: &str| {
                labels
                    .iter()
                    .find(|(text, _)| text == label)
                    .unwrap_or_else(|| panic!("missing {label} at {size:?}"))
                    .1
            };
            let icon = if cfg!(target_os = "macos") {
                "Dock icon"
            } else {
                "App icon"
            };
            assert!(position("Appearance").y < position("Theme").y);
            assert!(position("System").y < position(icon).y);
            if size.x > 640.0 {
                assert!(position("Theme").x < position("System").x);
                assert!(position(icon).x < position("Orbit Lens").x);
                #[cfg(target_os = "macos")]
                {
                    let toolbar = position("Preview toolbar");
                    let button = position("Show format lock button");
                    assert!(position("Orbit Lens").y < toolbar.y);
                    assert!(toolbar.y < button.y && button.y < position("Capture folders").y);
                }
                for label in ["Recording codec", "H.264", "H.265 (HEVC)", HEVC_UNAVAILABLE] {
                    assert!(labels.iter().any(|(text, _)| text == label));
                }
                let scroll_from = position("Recording codec");
                frame(
                    &mut state,
                    vec![
                        Event::PointerMoved(scroll_from),
                        Event::MouseWheel {
                            unit: egui::MouseWheelUnit::Point,
                            delta: vec2(0.0, -300.0),
                            source: egui::MouseWheelSource::Unknown,
                            phase: egui::TouchPhase::Move,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                );
                let visible = frame(&mut state, vec![]);
                for label in ["Microphone input", "Camera microphone"] {
                    assert!(
                        visible.iter().any(|(text, _)| text == label),
                        "missing setting: {label}"
                    );
                }
            } else {
                assert!(position("Theme").y < position("System").y);
            }
            let target = position("Controls");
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

#[cfg(test)]
mod shortcut_layout_tests;
