use egui::{
    pos2, vec2, Align, Button, FontId, Frame, Layout, Rect, Response, RichText, Sense, Stroke, Ui,
    WidgetInfo, WidgetType,
};

use super::{clear_notice, notice, save_shortcuts, set_control_notice};
use crate::{shortcut_actions::ShortcutAction, shortcuts, state::CameraAppState, theme::InsTheme};

use ShortcutAction::*;

const GROUPS: &[(&str, &[ShortcutAction])] = &[
    (
        "Camera & window modes",
        &[Tracking, Whiteboard, Overhead, DeskView, SwitchUiMode],
    ),
    (
        "Pan, tilt & zoom",
        &[
            GimbalUp,
            GimbalDown,
            GimbalLeft,
            GimbalRight,
            GimbalReset,
            ZoomIn,
            ZoomOut,
        ],
    ),
    (
        "Saved positions",
        &[
            PresetPosition1,
            PresetPosition2,
            PresetPosition3,
            PresetPosition4,
            PresetPosition5,
            PresetPosition6,
            PresetPosition7,
            PresetPosition8,
            PresetPosition9,
            PresetPosition10,
        ],
    ),
    ("Camera selection", &[Device1, Device2, Device3, Device4]),
];

pub(super) fn show(ui: &mut Ui, state: &mut CameraAppState, theme: &InsTheme) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Camera shortcuts")
                .size(18.0)
                .strong()
                .color(theme.text01),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let customized = ShortcutAction::ALL
                .iter()
                .any(|&a| state.shortcut_bindings.is_custom(a));
            let reset = ui.add_enabled(customized, Button::new("Reset all").frame(false));
            if reset
                .on_hover_text("Restore every camera shortcut to its default")
                .clicked()
            {
                let mut bindings = state.shortcut_bindings.clone();
                bindings.reset();
                state.shortcut_capture = None;
                save_shortcuts(ui.ctx(), state, bindings, None);
            }
        });
    });
    ui.add_space(4.0);
    #[cfg(target_os = "macos")]
    {
        let mut enabled = state.shortcut_bindings.background_enabled();
        if ui
            .checkbox(&mut enabled, "Allow shortcuts in the background")
            .on_hover_text("Use camera shortcuts while another app is active.")
            .changed()
        {
            let mut bindings = state.shortcut_bindings.clone();
            bindings.set_background_enabled(enabled);
            save_shortcuts(ui.ctx(), state, bindings, None);
        }
    }
    #[cfg(not(target_os = "macos"))]
    ui.label(RichText::new("Shortcuts work while Open 360 Link is focused.").color(theme.text02));
    notice(ui, None);
    ui.add_space(10.0);

    Frame::none()
        .fill(theme.bg02)
        .stroke(Stroke::new(1.0_f32, theme.border02))
        .rounding(8.0)
        .inner_margin(2.0)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (index, &(label, actions)) in GROUPS.iter().enumerate() {
                if index > 0 {
                    divider(ui, theme);
                }
                let issues = state
                    .global_hotkeys
                    .issues()
                    .iter()
                    .filter(|issue| {
                        state.shortcut_bindings.background_enabled()
                            && actions.contains(&issue.action)
                    })
                    .count();
                if disclosure(ui, label, index == 0, issues, theme) {
                    for &action in actions {
                        ui.push_id(action, |ui| binding_row(ui, state, action, theme));
                    }
                    ui.add_space(4.0);
                } else if state
                    .shortcut_capture
                    .is_some_and(|action| actions.contains(&action))
                {
                    state.shortcut_capture = None;
                    clear_notice(ui.ctx());
                }
            }
            divider(ui, theme);
            if disclosure(ui, "App controls", false, 0, theme) {
                app_controls(ui, theme);
            }
        });
}

fn divider(ui: &Ui, theme: &InsTheme) {
    let rect = ui.available_rect_before_wrap().shrink2(vec2(8.0, 0.0));
    ui.painter().hline(
        rect.x_range(),
        rect.top(),
        Stroke::new(1.0_f32, theme.border01),
    );
}

fn disclosure(
    ui: &mut Ui,
    label: &str,
    default_open: bool,
    issues: usize,
    theme: &InsTheme,
) -> bool {
    let id = ui.make_persistent_id(label);
    let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(
        ui.ctx(),
        id,
        default_open,
    );
    let warning = (issues > 0).then(|| {
        let suffix = if issues == 1 { "issue" } else { "issues" };
        ui.painter().layout_no_wrap(
            format!("{issues} {suffix}"),
            FontId::proportional(12.0),
            theme.text02,
        )
    });
    let warning_width = warning.as_ref().map_or(0.0, |text| text.size().x + 8.0);
    let width = ui.available_width();
    let title =
        egui::WidgetText::from(RichText::new(label).size(14.0).strong().color(theme.text01))
            .into_galley(
                ui,
                Some(egui::TextWrapMode::Wrap),
                (width - 36.0 - warning_width).max(1.0),
                egui::TextStyle::Button,
            );
    let (_, rect) = ui.allocate_space(vec2(width, (title.size().y + 8.0).max(35.0)));
    let response = ui.interact(rect, id, Sense::click());
    if response.clicked() {
        state.toggle(ui);
        state.store(ui.ctx());
    }
    let open = state.is_open();
    response.widget_info(|| {
        let name = match &warning {
            Some(text) => format!("{label}, {}", text.text()),
            None => label.to_owned(),
        };
        WidgetInfo::selected(WidgetType::CollapsingHeader, true, open, name)
    });
    row_background(ui, &response, theme);
    let center = pos2(rect.left() + 13.0, rect.center().y);
    let chevron = if open {
        [vec2(-3.5, -1.5), vec2(0.0, 2.0), vec2(3.5, -1.5)]
    } else {
        [vec2(-1.5, -3.5), vec2(2.0, 0.0), vec2(-1.5, 3.5)]
    };
    ui.painter().add(egui::Shape::line(
        chevron.map(|offset| center + offset).to_vec(),
        Stroke::new(1.5_f32, theme.text03),
    ));
    ui.painter().galley(
        pos2(rect.left() + 26.0, rect.center().y - title.size().y / 2.0),
        title,
        theme.text01,
    );
    if let Some(text) = warning {
        ui.painter().galley(
            pos2(
                rect.right() - 10.0 - text.size().x,
                rect.center().y - text.size().y / 2.0,
            ),
            text,
            theme.text02,
        );
    }
    open
}

fn row_background(ui: &Ui, response: &Response, theme: &InsTheme) {
    if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(response.rect, 5.0, theme.bg03);
    }
    if response.has_focus() {
        ui.painter().rect_stroke(
            response.rect.shrink(1.0),
            5.0,
            Stroke::new(1.5_f32, theme.brand_text),
        );
    }
}

fn binding_row(ui: &mut Ui, state: &mut CameraAppState, action: ShortcutAction, theme: &InsTheme) {
    let active = state.shortcut_capture == Some(action);
    let binding = state.shortcut_bindings.get(action);
    let value = if active {
        "Press a shortcut…".to_owned()
    } else {
        binding.map_or_else(|| "Unassigned".to_owned(), |key| key.to_string())
    };
    let width = ui.available_width();
    let key_color = if active {
        theme.brand_text
    } else {
        theme.text02
    };
    let key = ui.painter().layout(
        value.clone(),
        FontId::proportional(12.0),
        key_color,
        (width * 0.48 - 18.0).max(1.0),
    );
    let chip = key.size() + vec2(14.0, 5.0);
    let label = ui.painter().layout(
        action.label().into(),
        FontId::proportional(14.0),
        theme.text02,
        (width - chip.x - 42.0).max(1.0),
    );
    let (rect, response) = ui.allocate_exact_size(
        vec2(width, (label.size().y + 8.0).max(chip.y + 8.0).max(30.0)),
        Sense::click(),
    );
    let title = format!("Change shortcut for {}", action.label());
    response
        .widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, format!("{title}, {value}")));
    row_background(ui, &response, theme);
    let chip = Rect::from_center_size(
        pos2(rect.right() - 10.0 - chip.x / 2.0, rect.center().y),
        chip,
    );
    let fill = if active {
        theme.brand_light
    } else {
        theme.bg01
    };
    let border = if active {
        theme.brand_text
    } else {
        theme.border01
    };
    ui.painter()
        .rect(chip, 4.0, fill, Stroke::new(1.0_f32, border));
    ui.painter()
        .galley(chip.center() - key.size() / 2.0, key, key_color);
    ui.painter().galley(
        pos2(rect.left() + 24.0, rect.center().y - label.size().y / 2.0),
        label,
        theme.text02,
    );
    let response = response.on_hover_text(title);
    if response.clicked() && !active {
        clear_notice(ui.ctx());
        state.shortcut_capture = Some(action);
        response.request_focus();
    }
    if active {
        ui.horizontal_wrapped(|ui| {
            ui.add_space(20.0);
            if binding.is_some() && ui.button("Clear").clicked() {
                let mut next = state.shortcut_bindings.clone();
                next.unassign(action);
                if save_shortcuts(ui.ctx(), state, next, Some(action)) {
                    state.shortcut_capture = None;
                }
            }
            if state.shortcut_bindings.is_custom(action) && ui.button("Reset").clicked() {
                let mut next = state.shortcut_bindings.clone();
                match next.reset_action(action) {
                    Ok(()) => {
                        if save_shortcuts(ui.ctx(), state, next, Some(action)) {
                            state.shortcut_capture = None;
                        }
                    }
                    Err(message) => set_control_notice(ui.ctx(), Some(action), message),
                }
            }
            if ui.button("Cancel").clicked() {
                state.shortcut_capture = None;
                clear_notice(ui.ctx());
            }
        });
        if state.shortcut_capture.is_none() {
            response.request_focus();
        }
        ui.add_space(3.0);
    }
    notice(ui, Some(action));
    if let Some(issue) = state
        .global_hotkeys
        .issues()
        .iter()
        .find(|issue| state.shortcut_bindings.background_enabled() && issue.action == action)
    {
        ui.label(RichText::new(issue.to_string()).small().color(theme.text02));
    }
}

fn app_controls(ui: &mut Ui, theme: &InsTheme) {
    let settings = shortcuts::open_settings_label();
    for (label, value) in [
        ("Pan and tilt", "Drag the preview"),
        ("Zoom", "Scroll over the preview"),
        ("Open Settings", &settings),
        ("Close Settings", "Esc"),
        ("Move keyboard focus", "Tab / Shift + Tab"),
        ("Activate a focused control", "Enter or Space"),
    ] {
        ui.horizontal(|ui| {
            ui.add_space(16.0);
            ui.columns(2, |cols| {
                cols[0].label(RichText::new(label).color(theme.text02));
                cols[1].with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add_space(4.0);
                    ui.add(egui::Label::new(RichText::new(value).color(theme.text02)).wrap());
                });
            });
        });
        ui.add_space(4.0);
    }
}
