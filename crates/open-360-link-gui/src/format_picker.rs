use crate::locale::{tr, tr_format};
use egui::{vec2, Key, Popup, PopupCloseBehavior, RectAlign, Response, RichText, StrokeKind, Ui};
use open_360_link_protocol::CameraModel;

use crate::formats::{CaptureFormat, FormatCatalog};
use crate::video_engine::CaptureStatus;
use crate::Insta360App;

impl Insta360App {
    #[cfg(target_os = "macos")]
    pub(crate) fn format_lock_label(&self, status: &CaptureStatus) -> &'static str {
        use crate::video_engine::FormatLock;
        match status {
            CaptureStatus::Idle | CaptureStatus::Failed(_) => tr("Lock inactive"),
            CaptureStatus::Starting => tr("Lock pending"),
            CaptureStatus::Live { width, height, fps } => match self.video_engine.format_lock() {
                FormatLock::Unavailable => tr("Lock unavailable"),
                FormatLock::Held
                    if self.state.format_preset
                        == CaptureFormat::new(*width as u32, *height as u32, *fps) =>
                {
                    tr("Format locked")
                }
                // The lock can be held for several seconds before the first
                // matching frame arrives from a physically rotating Link.
                _ => tr("Lock pending"),
            },
        }
    }

    pub(crate) fn format_picker(&mut self, ui: &mut Ui, status: &CaptureStatus) {
        let live = match *status {
            CaptureStatus::Live { width, height, fps } => {
                Some(CaptureFormat::new(width as u32, height as u32, fps))
            }
            _ => None,
        };
        let requested = self.state.format_preset;
        let id = ui.make_persistent_id("preview.format");
        let was_open = Popup::is_id_open(ui.ctx(), id);
        let button = format_button(ui, live.unwrap_or(requested), was_open);
        if button.clicked() {
            Popup::toggle_id(ui.ctx(), id);
        } else if was_open && !ui.is_enabled() {
            Popup::close_id(ui.ctx(), id);
        }
        if !Popup::is_id_open(ui.ctx(), id) {
            return;
        }

        let opening = !was_open;
        self.prepare_format_picker(ui.ctx(), opening);
        let source = self.video_engine.format_catalog_generation();
        let hdr = self.controller.model() == CameraModel::Link && self.state.hdr_enabled;
        let session_id = id.with("session");
        let mut session = if opening {
            PickerSession {
                source,
                hdr,
                focus_first_choice: true,
                ignore_hidden_press: false,
            }
        } else {
            let session = ui.data(|d| d.get_temp::<PickerSession>(session_id));
            match session {
                Some(session) if session.source == source && session.hdr == hdr => session,
                _ => {
                    Popup::close_id(ui.ctx(), id);
                    button.request_focus();
                    return;
                }
            }
        };
        let popup_height = || ui.memory(|m| m.area_rect(id).map(|rect| rect.height()));
        let previous_height = popup_height();
        #[cfg(target_os = "macos")]
        let mut lock_format = self.state.lock_video_format;
        let selected = Popup::from_response(&button)
            .id(id)
            .open_memory(None)
            .align(RectAlign::TOP_START)
            .align_alternatives(&[])
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_width(320.);
                // Give a newly loaded catalog room to measure its rows in one pass.
                let space_above = button.rect.top() - ui.ctx().content_rect().top();
                ui.set_max_height(space_above);
                let top = ui.cursor().top();
                #[cfg(target_os = "macos")]
                if matches!(self.selected_device, crate::DeviceSelection::Usb(_)) {
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut lock_format, tr("Lock video format"))
                            .on_hover_text(tr("Keep the selected resolution and frame rate. Some apps may need you to turn this off."));
                        if lock_format {
                            ui.label(
                                RichText::new(self.format_lock_label(status))
                                    .small()
                                    .strong(),
                            );
                        }
                    });
                    ui.label(
                        RichText::new(tr("Only while preview runs. Pause or quit to release."))
                            .small(),
                    );
                    ui.separator();
                }
                if self.video_engine.format_catalog_pending() {
                    ui.label(tr("Reading camera formats…"));
                    return None;
                }
                let height = (space_above - (ui.cursor().top() - top) - 150.).clamp(0., 250.);
                show_choices(
                    ui,
                    self.video_engine.format_catalog(),
                    requested,
                    live,
                    height,
                    &mut session,
                )
            })
            .and_then(|response| response.inner);

        // A press that began while the popup was hidden still has an egui widget ID.
        // Ignore its release even if the row has appeared in the meantime.
        let hidden_click = session.ignore_hidden_press && ui.input(|i| i.pointer.primary_clicked());
        session.ignore_hidden_press &= ui.input(|i| i.pointer.primary_down());

        // egui anchors above the button using the previous pass's popup height.
        // Present only the layout that uses the newly measured height.
        if popup_height() != previous_height {
            let ctx = ui.ctx();
            ctx.request_discard("Anchor resized preview format picker above its button");
            if !ctx.will_discard() {
                let layer = egui::LayerId::new(egui::Order::Foreground, id);
                ctx.graphics_mut(|graphics| *graphics.entry(layer) = Default::default());
                session.ignore_hidden_press = true;
                ctx.request_repaint();
            }
        }

        #[cfg(target_os = "macos")]
        if !hidden_click && self.state.lock_video_format != lock_format {
            self.state.lock_video_format = lock_format;
            self.video_engine.set_format_lock(lock_format);
            self.commit_preview_format(requested);
            ui.ctx().request_repaint();
        }
        if let Some(selected) = selected.filter(|format| *format != requested && !hidden_click) {
            self.commit_preview_format(selected);
            ui.ctx().request_repaint();
        }
        if ui.input(|i| i.key_pressed(Key::Escape)) {
            button.request_focus();
        }
        ui.data_mut(|d| d.insert_temp(session_id, session));
    }
}

#[derive(Clone, Copy)]
struct PickerSession {
    source: u64,
    hdr: bool,
    focus_first_choice: bool,
    ignore_hidden_press: bool,
}

fn format_button(ui: &mut Ui, current: CaptureFormat, open: bool) -> Response {
    // The original Link also advertises padded portrait sizes such as
    // 736×1280. A short-edge label alone hides which way the gimbal turned.
    let compact = if current.is_vertical() {
        format!("{}×{}", current.width, current.height)
    } else if current.is_4k() {
        "4K".into()
    } else {
        format!("{}p", current.width.min(current.height))
    };
    let label = format!("{compact} {}fps", current.fps);
    let (rect, response) = ui.allocate_exact_size(vec2(118., 30.), egui::Sense::click());
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, ui.is_enabled(), &label));
    let visuals = ui.style().interact(&response);
    let ink = visuals.fg_stroke.color;
    let border = if open || response.has_focus() {
        ui.visuals().selection.stroke
    } else {
        visuals.bg_stroke
    };
    ui.painter()
        .rect(rect, 6., visuals.weak_bg_fill, border, StrokeKind::Middle);
    ui.painter().text(
        rect.left_center() + vec2(8., 0.),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(if current.is_vertical() { 11. } else { 13. }),
        ink,
    );
    let center = rect.right_center() - vec2(12., 0.);
    ui.painter().add(egui::Shape::convex_polygon(
        vec![
            center + vec2(-4., 2.),
            center + vec2(4., 2.),
            center + vec2(0., -3.),
        ],
        ink,
        egui::Stroke::NONE,
    ));
    response.on_hover_text(tr_format!(
        "Choose preview format · {} × {} at {} fps",
        "Формат предпросмотра · {} × {}, {} кадр/с",
        current.width,
        current.height,
        current.fps
    ))
}

fn show_choices(
    ui: &mut Ui,
    advertised: Option<&FormatCatalog>,
    requested: CaptureFormat,
    live: Option<CaptureFormat>,
    height: f32,
    session: &mut PickerSession,
) -> Option<CaptureFormat> {
    use std::borrow::Cow;
    let catalog = advertised.map_or_else(
        || Cow::Owned(FormatCatalog::fallback(requested)),
        Cow::Borrowed,
    );
    let catalog = if session.hdr {
        Cow::Owned(catalog.for_original_link_hdr())
    } else {
        catalog
    };
    let Some(current) = catalog.nearest(requested) else {
        ui.label(tr("No formats available for the current camera settings."));
        return None;
    };
    if let Some(actual) = live.filter(|actual| *actual != requested) {
        ui.label(
            RichText::new(tr_format!(
                "Live · {} × {} at {} fps",
                "Предпросмотр · {} × {}, {} кадр/с",
                actual.width,
                actual.height,
                actual.fps
            ))
            .strong(),
        );
        ui.separator();
    }
    let focus = std::mem::take(&mut session.focus_first_choice);
    let selected = egui::ScrollArea::vertical()
        .max_height(height)
        .show(ui, |ui| columns(ui, &catalog, requested, current, focus))
        .inner;
    if advertised.is_none() {
        ui.label(RichText::new(tr("Standard choices · camera format list unavailable")).small());
    }
    if session.hdr {
        ui.label(RichText::new(tr("HDR limits resolution and frame rate.")).small());
    }
    ui.separator();
    let format = selected.unwrap_or(requested);
    ui.label(tr_format!(
        "{} × {} · {} fps",
        "{} × {} · {} кадр/с",
        format.width,
        format.height,
        format.fps
    ));
    selected
}

fn columns(
    ui: &mut Ui,
    catalog: &FormatCatalog,
    requested: CaptureFormat,
    current: CaptureFormat,
    focus_first_choice: bool,
) -> Option<CaptureFormat> {
    ui.spacing_mut().item_spacing.y = 3.;
    let mut selected = None;
    ui.columns(3, |cols| {
        for (ui, heading) in cols
            .iter_mut()
            .zip([tr("Ratio"), tr("Resolution"), tr("Frame rate")])
        {
            ui.vertical_centered(|ui| {
                ui.label(
                    RichText::new(heading)
                        .small()
                        .color(ui.visuals().widgets.inactive.fg_stroke.color),
                )
            });
        }
        for ratio in catalog.ratios() {
            let active = requested.ratio() == ratio;
            let response = choice(&mut cols[0], active, ratio.label());
            if current.ratio() == ratio && focus_first_choice {
                response.request_focus();
            }
            if response.clicked() && !active {
                selected = catalog.select_ratio(requested, ratio);
            }
        }
        for dimensions in catalog.resolutions(current.ratio()) {
            let mode = CaptureFormat::new(dimensions.0, dimensions.1, current.fps);
            let active = requested.dimensions() == dimensions;
            if choice(&mut cols[1], active, mode.resolution_label()).clicked() && !active {
                selected = catalog.select_resolution(requested, dimensions);
            }
        }
        for fps in catalog.rates(current.dimensions()) {
            let active = requested.fps == fps;
            if choice(&mut cols[2], active, fps.to_string()).clicked() && !active {
                selected = Some(CaptureFormat { fps, ..current });
            }
        }
    });
    selected
}

fn choice<'a>(ui: &mut Ui, selected: bool, label: impl egui::IntoAtoms<'a>) -> Response {
    let response = ui.add_sized(
        vec2(ui.available_width(), 27.),
        egui::Button::selectable(selected, label),
    );
    if response.clicked() {
        response.request_focus();
    }
    response
}

#[cfg(test)]
mod tests;
