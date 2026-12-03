use egui::{
    popup::{popup_above_or_below_widget, PopupCloseBehavior},
    vec2, AboveOrBelow, Button, Key, Layout, Modifiers, Response, RichText, Ui,
};
use open_360_link_protocol::CameraModel;

use crate::formats::{CaptureFormat, FormatCatalog};
use crate::video_engine::CaptureStatus;
use crate::Insta360App;

impl Insta360App {
    pub(crate) fn format_picker(&mut self, ui: &mut Ui, status: &CaptureStatus) {
        let live = match *status {
            CaptureStatus::Live { width, height, fps } => {
                Some(CaptureFormat::new(width as u32, height as u32, fps))
            }
            _ => None,
        };
        let requested = self.state.format_preset;
        let id = ui.make_persistent_id("preview.format");
        let was_open = ui.memory(|m| m.is_popup_open(id));
        // Enter commits an already-open draft. When closed it activates the focused opener.
        let enter = was_open && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
        let button = format_button(ui, live.unwrap_or(requested), was_open);
        if button.clicked() {
            ui.memory_mut(|m| m.toggle_popup(id));
        } else if was_open && !ui.is_enabled() {
            ui.memory_mut(|m| m.close_popup());
        }
        if !ui.memory(|m| m.is_popup_open(id)) {
            return;
        }

        let opening = !was_open;
        self.prepare_format_picker(ui.ctx(), opening);
        let source = self.video_engine.format_catalog_generation();
        let hdr = self.controller.model() == CameraModel::Link && self.state.hdr_enabled;
        let draft_id = id.with("draft");
        let mut draft = if opening {
            Draft {
                source,
                original: requested,
                hdr,
                selection: None,
            }
        } else {
            let Some(draft) = ui.data(|d| d.get_temp::<Draft>(draft_id)) else {
                return;
            };
            if draft.source != source || draft.original != requested || draft.hdr != hdr {
                ui.memory_mut(|m| m.close_popup());
                return;
            }
            draft
        };
        let commit = popup_above_or_below_widget(
            ui,
            id,
            &button,
            AboveOrBelow::Above,
            PopupCloseBehavior::CloseOnClickOutside,
            |ui| {
                ui.set_width(320.);
                if self.video_engine.format_catalog_pending() {
                    ui.label("Reading camera formats…");
                    return false;
                }
                let height = (button.rect.top() - 150.).clamp(90., 250.);
                show_choices(
                    ui,
                    self.video_engine.format_catalog(),
                    &mut draft,
                    live,
                    height,
                ) || enter
            },
        ) == Some(true);

        if commit {
            if let Some(selected) = draft.selection.filter(|mode| *mode != requested) {
                self.commit_preview_format(selected);
            }
            ui.memory_mut(|m| m.close_popup());
            button.request_focus();
        } else if ui.input(|i| i.key_pressed(Key::Escape)) {
            button.request_focus();
        }
        ui.data_mut(|d| d.insert_temp(draft_id, draft));
    }
}

#[derive(Clone, Copy)]
struct Draft {
    source: u64,
    original: CaptureFormat,
    hdr: bool,
    selection: Option<CaptureFormat>,
}

fn format_button(ui: &mut Ui, current: CaptureFormat, open: bool) -> Response {
    let compact = if current.is_4k() {
        "4K".into()
    } else {
        format!("{}p", current.width.min(current.height))
    };
    let label = format!("{compact} {}fps", current.fps);
    let (rect, response) = ui.allocate_exact_size(vec2(118., 30.), egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, ui.is_enabled(), &label)
    });
    let visuals = ui.style().interact(&response);
    let ink = visuals.fg_stroke.color;
    let border = if open || response.has_focus() {
        ui.visuals().selection.stroke
    } else {
        visuals.bg_stroke
    };
    ui.painter().rect(rect, 6., visuals.weak_bg_fill, border);
    ui.painter().text(
        rect.left_center() + vec2(8., 0.),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(13.),
        ink,
    );
    let center = rect.right_center() - vec2(12., 0.);
    let direction = if open { -1. } else { 1. };
    ui.painter().add(egui::Shape::convex_polygon(
        vec![
            center + vec2(-4., -2. * direction),
            center + vec2(4., -2. * direction),
            center + vec2(0., 3. * direction),
        ],
        ink,
        egui::Stroke::NONE,
    ));
    response.on_hover_text(format!(
        "Choose preview format · {} × {} at {} fps",
        current.width, current.height, current.fps
    ))
}

fn show_choices(
    ui: &mut Ui,
    advertised: Option<&FormatCatalog>,
    draft: &mut Draft,
    live: Option<CaptureFormat>,
    height: f32,
) -> bool {
    use std::borrow::Cow;
    let catalog = advertised.map_or_else(
        || Cow::Owned(FormatCatalog::fallback(draft.original)),
        Cow::Borrowed,
    );
    let catalog = if draft.hdr {
        Cow::Owned(catalog.for_original_link_hdr())
    } else {
        catalog
    };
    let Some(mut candidate) = catalog.nearest(draft.selection.unwrap_or(draft.original)) else {
        ui.label("No formats available for the current camera settings.");
        return false;
    };
    if let Some(actual) = live.filter(|actual| *actual != draft.original) {
        ui.label(
            RichText::new(format!(
                "Live · {} × {} at {} fps",
                actual.width, actual.height, actual.fps
            ))
            .strong(),
        );
        ui.label(format!("Requested · {}", draft.original.label()));
        ui.separator();
    }
    // A long driver-provided list can scroll independently of the Apply action.
    let mut commit = egui::ScrollArea::vertical()
        .max_height(height)
        .show(ui, |ui| {
            columns(ui, &catalog, &mut candidate, draft.selection.is_none())
        })
        .inner;
    if advertised.is_none() {
        ui.label(RichText::new("Standard choices · camera format list unavailable").small());
    }
    if draft.hdr {
        ui.label(RichText::new("HDR limits resolution and frame rate.").small());
    }
    ui.separator();
    ui.horizontal(|ui| {
        ui.label(format!(
            "{} × {} · {} fps",
            candidate.width, candidate.height, candidate.fps
        ));
        ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
            commit |= ui
                .add_enabled(candidate != draft.original, Button::new("Apply"))
                .clicked();
        });
    });
    draft.selection = Some(candidate);
    commit
}

fn columns(ui: &mut Ui, catalog: &FormatCatalog, draft: &mut CaptureFormat, opening: bool) -> bool {
    ui.spacing_mut().item_spacing.y = 3.;
    let mut commit = false;
    ui.columns(3, |cols| {
        for (ui, heading) in cols.iter_mut().zip(["Ratio", "Resolution", "Frame rate"]) {
            ui.vertical_centered(|ui| {
                ui.label(
                    RichText::new(heading)
                        .small()
                        .color(ui.visuals().widgets.inactive.fg_stroke.color),
                )
            });
        }
        for ratio in catalog.ratios() {
            let selected = draft.ratio() == ratio;
            let response = choice(&mut cols[0], selected, ratio.label());
            if selected && opening {
                response.request_focus();
            }
            if response.clicked() {
                if let Some(format) = catalog.select_ratio(*draft, ratio) {
                    *draft = format;
                }
            }
        }
        for (width, height) in catalog.resolutions(draft.ratio()) {
            let mode = CaptureFormat::new(width, height, draft.fps);
            if choice(
                &mut cols[1],
                draft.dimensions() == (width, height),
                mode.resolution_label(),
            )
            .clicked()
            {
                if let Some(format) = catalog.select_resolution(*draft, (width, height)) {
                    *draft = format;
                }
            }
        }
        for fps in catalog.rates(draft.dimensions()) {
            if choice(&mut cols[2], draft.fps == fps, fps.to_string()).clicked() {
                draft.fps = fps;
                commit = true;
            }
        }
    });
    commit
}

fn choice(ui: &mut Ui, selected: bool, label: impl Into<egui::WidgetText>) -> Response {
    let response = ui.add_sized(
        vec2(ui.available_width(), 27.),
        egui::SelectableLabel::new(selected, label),
    );
    if response.clicked() {
        response.request_focus();
    }
    response
}

#[cfg(test)]
mod tests;
