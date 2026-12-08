use crate::locale::{tr, tr_format};
use egui::{
    pos2, vec2, Align, Button, FontId, Frame, Layout, Rect, Response, RichText, Role, Sense,
    Stroke, Ui, WidgetInfo,
};

use super::{clear_notice, notice, save_shortcuts, set_control_notice};
use crate::{shortcut_actions::ShortcutAction, shortcuts, state::CameraAppState, theme::InsTheme};

use ShortcutAction::*;

const LABEL_INSET: f32 = 24.0;
const END_INSET: f32 = 12.0;
const COLUMN_GAP: f32 = 16.0;
const LABEL_SIZE: f32 = 15.0;
const EDIT_BUTTON_WIDTH: f32 = 64.0;
const EDIT_BUTTON_HEIGHT: f32 = 34.0;
const EDIT_BUTTON_GAP: f32 = 12.0;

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
    let window_size = ui.ctx().content_rect().size();
    let size_id = ui.make_persistent_id("previous-window-size");
    let previous_size = ui.data_mut(|data| {
        std::mem::replace(data.get_temp_mut_or(size_id, window_size), window_size)
    });
    let window_shrank = window_size.y < previous_size.y || window_size.x < previous_size.x;
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(tr("Camera shortcuts"))
                .size(18.0)
                .strong()
                .color(theme.text01),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let customized = ShortcutAction::ALL
                .iter()
                .any(|&a| state.shortcut_bindings.is_custom(a));
            let reset = Button::new(tr("Reset all"))
                .min_size(vec2(64.0, 32.0))
                .frame(false)
                // Keep the disabled reset action out of keyboard navigation.
                .sense(if customized {
                    Sense::click()
                } else {
                    Sense::hover()
                });
            let reset = ui.add_enabled(customized, reset);
            reveal_focus(&reset);
            if reset
                .on_hover_text(tr("Restore every camera shortcut to its default"))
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
    if crate::global_hotkeys::supports_background(ui.ctx()) {
        let mut enabled = state.shortcut_bindings.background_enabled();
        let changed = ui
            .scope(|ui| {
                ui.spacing_mut().interact_size.y = 32.0;
                let toggle = ui.checkbox(&mut enabled, tr("Allow shortcuts in the background"));
                reveal_focus(&toggle);
                toggle
                    .on_hover_text(tr("Use camera shortcuts while another app is active."))
                    .changed()
            })
            .inner;
        if changed {
            let mut bindings = state.shortcut_bindings.clone();
            bindings.set_background_enabled(enabled);
            save_shortcuts(ui.ctx(), state, bindings, None);
        }
    } else {
        ui.label(
            RichText::new(tr(
                "Shortcuts work while Open 360 Link is focused on this desktop.",
            ))
            .color(theme.text02),
        );
    }
    notice(ui, None);
    ui.add_space(10.0);

    Frame::NONE
        .fill(theme.bg02)
        .stroke(Stroke::new(1.0_f32, theme.border02))
        .corner_radius(8.0)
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
                if disclosure(ui, tr(label), index == 0, issues, theme) {
                    let column = label_column(ui, actions.iter().map(|action| action.label()));
                    for &action in actions {
                        let row =
                            ui.push_id(action, |ui| binding_row(ui, state, action, column, theme));
                        if window_shrank && state.shortcut_capture == Some(action) {
                            row.response.scroll_to_me(None);
                        }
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
            if disclosure(ui, tr("App controls"), false, 0, theme) {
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
    let title = egui::WidgetText::from(
        RichText::new(label)
            .size(LABEL_SIZE)
            .strong()
            .color(theme.text01),
    )
    .into_galley(
        ui,
        Some(egui::TextWrapMode::Wrap),
        (width - 36.0 - warning_width).max(1.0),
        egui::TextStyle::Button,
    );
    let (_, rect) = ui.allocate_space(vec2(width, (title.size().y + 10.0).max(38.0)));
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
        WidgetInfo::selected(Role::DisclosureTriangle, true, open, name)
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
    reveal_focus(response);
    if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(response.rect, 5.0, theme.bg03);
    }
    if response.has_focus() {
        ui.painter().rect_stroke(
            response.rect.shrink(1.0),
            5.0,
            Stroke::new(1.5_f32, theme.brand_text),
            egui::StrokeKind::Middle,
        );
    }
}

fn reveal_focus(response: &Response) {
    if response.gained_focus()
        && !response
            .ctx
            .input(|input| input.pointer.any_down() || input.pointer.any_released())
    {
        response.scroll_to_me(None);
    }
}

fn label_column<'a>(ui: &Ui, labels: impl Iterator<Item = &'a str>) -> f32 {
    let column_space = (ui.available_width() - LABEL_INSET - END_INSET - COLUMN_GAP).max(2.0);
    labels
        .map(|label| {
            ui.painter()
                .layout_no_wrap(
                    label.to_owned(),
                    FontId::proportional(LABEL_SIZE),
                    ui.visuals().text_color(),
                )
                .size()
                .x
        })
        .fold(0.0, f32::max)
        .ceil()
        // Reserve room for common bindings and wrap longer chords on compact screens.
        .min((column_space - 108.0).max(column_space * 0.45))
}

fn binding_row(
    ui: &mut Ui,
    state: &mut CameraAppState,
    action: ShortcutAction,
    column: f32,
    theme: &InsTheme,
) {
    let active = state.shortcut_capture == Some(action);
    let binding = state.shortcut_bindings.get(action);
    let value = if active {
        tr("Press a shortcut…").to_owned()
    } else {
        binding.map_or_else(|| tr("Unassigned").to_owned(), |key| key.to_string())
    };
    let width = ui.available_width();
    let key_inset = LABEL_INSET + column + COLUMN_GAP;
    let key_color = if active {
        theme.brand_text
    } else {
        theme.text02
    };
    let key = ui.painter().layout(
        value.clone(),
        FontId::proportional(14.0),
        key_color,
        (width - key_inset - END_INSET - 18.0).max(1.0),
    );
    let chip = key.size() + vec2(18.0, 8.0);
    let label = ui.painter().layout(
        action.label().into(),
        FontId::proportional(LABEL_SIZE),
        theme.text02,
        column,
    );
    let (rect, response) = ui.allocate_exact_size(
        vec2(width, (label.size().y + 12.0).max(chip.y + 10.0).max(40.0)),
        Sense::click(),
    );
    let title = tr_format!(
        "Change shortcut for {}",
        "Изменить сочетание клавиш для «{}»",
        action.label()
    );
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{title}, {value}")));
    row_background(ui, &response, theme);
    let chip = Rect::from_min_size(
        pos2(rect.left() + key_inset, rect.center().y - chip.y / 2.0),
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
    ui.painter().rect(
        chip,
        4.0,
        fill,
        Stroke::new(1.0_f32, border),
        egui::StrokeKind::Middle,
    );
    ui.painter()
        .galley(chip.center() - key.size() / 2.0, key, key_color);
    ui.painter().galley(
        pos2(
            rect.left() + LABEL_INSET,
            rect.center().y - label.size().y / 2.0,
        ),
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
        let custom = state.shortcut_bindings.is_custom(action);
        let button_count = 1 + usize::from(binding.is_some()) + usize::from(custom);
        let buttons_width =
            button_count as f32 * EDIT_BUTTON_WIDTH + (button_count - 1) as f32 * EDIT_BUTTON_GAP;
        let indent = if width - key_inset - END_INSET >= buttons_width {
            key_inset
        } else {
            LABEL_INSET
        };
        ui.add_space(8.0);
        let mut buttons = ui.available_rect_before_wrap();
        buttons.min.x += indent;
        buttons.max.x -= END_INSET;
        ui.scope_builder(egui::UiBuilder::new().max_rect(buttons), |ui| {
            ui.spacing_mut().item_spacing = vec2(EDIT_BUTTON_GAP, EDIT_BUTTON_GAP);
            ui.spacing_mut().interact_size.y = EDIT_BUTTON_HEIGHT;
            ui.horizontal_wrapped(|ui| {
                let button = |ui: &mut Ui, label| {
                    let response = ui.add(
                        Button::new(RichText::new(label).size(14.0))
                            .min_size(vec2(EDIT_BUTTON_WIDTH, EDIT_BUTTON_HEIGHT)),
                    );
                    reveal_focus(&response);
                    response.clicked()
                };
                if binding.is_some()
                    && button(
                        ui,
                        if crate::locale::is_russian() {
                            "Очистить"
                        } else {
                            "Clear"
                        },
                    )
                {
                    let mut next = state.shortcut_bindings.clone();
                    next.unassign(action);
                    if save_shortcuts(ui.ctx(), state, next, Some(action)) {
                        state.shortcut_capture = None;
                    }
                }
                if custom && button(ui, tr("Reset")) {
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
                if button(ui, tr("Cancel")) {
                    state.shortcut_capture = None;
                    clear_notice(ui.ctx());
                }
            });
        });
        ui.add_space(12.0);
        if state.shortcut_capture.is_none() {
            response.request_focus();
        }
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
    let controls = [
        (tr("Pan and tilt"), tr("Drag the preview")),
        (tr("Zoom"), tr("Scroll over the preview")),
        (tr("Open Settings"), &settings),
        (tr("Close Settings"), "Esc"),
        (tr("Move keyboard focus"), "Tab / Shift + Tab"),
        (tr("Activate a focused control"), tr("Enter or Space")),
    ];
    let column = label_column(ui, controls.iter().map(|(label, _)| *label));
    for (label, value) in controls {
        Frame::NONE
            .inner_margin(egui::Margin {
                left: LABEL_INSET as i8,
                right: END_INSET as i8,
                top: 7,
                bottom: 7,
            })
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.x = COLUMN_GAP;
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(column);
                        ui.add(
                            egui::Label::new(
                                RichText::new(label).size(LABEL_SIZE).color(theme.text02),
                            )
                            .wrap(),
                        );
                    });
                    ui.add(egui::Label::new(RichText::new(value).color(theme.text02)).wrap());
                });
            });
    }
}
