use crate::locale::{tr, tr_format};
use egui::{vec2, Key, Popup, PopupCloseBehavior, RectAlign, Response, RichText, StrokeKind, Ui};
use open_360_link_protocol::CameraModel;

use crate::formats::{CaptureFormat, FormatCatalog};
#[cfg(target_os = "macos")]
use crate::settings::FormatLockPlacement;
use crate::video_engine::CaptureStatus;
use crate::Insta360App;

#[cfg(target_os = "macos")]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum LockStatus {
    Off,
    Inactive,
    Pending,
    Unavailable,
    Locked,
}

#[cfg(target_os = "macos")]
impl LockStatus {
    pub(super) fn from_capture(
        state: &crate::state::CameraAppState,
        status: &CaptureStatus,
        lock: crate::video_engine::FormatLock,
    ) -> Self {
        use crate::video_engine::FormatLock;
        if !state.lock_video_format {
            return LockStatus::Off;
        }
        if !state.preview_open {
            return LockStatus::Inactive;
        }
        match status {
            CaptureStatus::Idle | CaptureStatus::Failed(_) => LockStatus::Inactive,
            CaptureStatus::Starting => LockStatus::Pending,
            CaptureStatus::Live { width, height, fps } => match lock {
                FormatLock::Unavailable => LockStatus::Unavailable,
                FormatLock::Held
                    if state.format_preset
                        == CaptureFormat::new(*width as u32, *height as u32, *fps) =>
                {
                    LockStatus::Locked
                }
                // During rotation the lock can precede the first matching frame.
                _ => LockStatus::Pending,
            },
        }
    }

    pub(super) fn label(self) -> &'static str {
        tr(match self {
            Self::Off => "Format unlocked",
            Self::Inactive => "Lock inactive",
            Self::Pending => "Waiting for camera",
            Self::Unavailable => "Lock unavailable",
            Self::Locked => "Format locked",
        })
    }

    // Keep only the tint through a brief restart. Never carry confirmation into
    // the tooltip, a different camera, a fresh lock request or an actual refusal.
    fn highlighted(self, ui: &Ui, id: egui::Id) -> bool {
        let now = ui.input(|input| input.time);
        ui.data_mut(|data| match self {
            Self::Locked => {
                data.insert_temp(id, now);
                true
            }
            Self::Pending => data
                .get_temp::<f64>(id)
                .is_some_and(|last| now - last < 0.5),
            _ => {
                data.remove::<f64>(id);
                false
            }
        })
    }

    fn tooltip(self, ui: &mut Ui, format: CaptureFormat, preview_open: bool) {
        let title = if self == Self::Locked {
            format!("{} · {}", self.label(), format_description(format))
        } else {
            self.label().to_owned()
        };
        let color = match self {
            Self::Locked => ui.visuals().strong_text_color(),
            Self::Unavailable => ui.visuals().warn_fg_color,
            _ => ui.visuals().text_color(),
        };
        ui.label(RichText::new(title).strong().color(color));
        let action = match self {
            Self::Off if preview_open => tr_format!(
                "Click to lock {} during preview.",
                "Нажмите, чтобы закрепить {} на время предпросмотра.",
                format_description(format)
            ),
            Self::Off => tr_format!(
                "Click to lock {} when preview starts.",
                "Нажмите, чтобы закрепить {} при запуске предпросмотра.",
                format_description(format)
            ),
            Self::Locked => tr("Click to unlock and let other apps change the format.").to_owned(),
            _ => tr("Click to turn off locking.").to_owned(),
        };
        ui.label(action);
        ui.small(tr(match self {
            Self::Off => "Other apps can change the resolution and frame rate.",
            Self::Inactive => "Locking is on and will resume with preview.",
            Self::Pending => "Locking is on. Waiting for the selected format.",
            Self::Unavailable => "Locking is on, but other apps can still change the format.",
            Self::Locked => "Pausing preview or quitting releases the lock.",
        }));
    }
}

fn format_description(format: CaptureFormat) -> String {
    tr_format!(
        "{} × {} at {} fps",
        "{} × {}, {} кадр/с",
        format.width,
        format.height,
        format.fps
    )
}

impl Insta360App {
    #[cfg(target_os = "macos")]
    fn format_lock_status(&self, status: &CaptureStatus) -> LockStatus {
        LockStatus::from_capture(&self.state, status, self.video_engine.format_lock())
    }

    #[cfg(target_os = "macos")]
    fn set_format_lock(&mut self, ctx: &egui::Context, enabled: bool) {
        self.state.lock_video_format = enabled;
        self.video_engine.set_format_lock(enabled);
        self.commit_preview_format(self.state.format_preset);
        ctx.request_repaint();
    }

    #[cfg(target_os = "macos")]
    fn format_lock_button(
        &mut self,
        ui: &mut Ui,
        status: &CaptureStatus,
        tint_id: egui::Id,
    ) -> LockStatus {
        use crate::workspace_controls::Icon;

        let (rect, mut response) =
            ui.allocate_exact_size(egui::Vec2::splat(38.), egui::Sense::click());
        if response.clicked() {
            self.set_format_lock(ui.ctx(), !self.state.lock_video_format);
            response.mark_changed();
        }
        let enabled = self.state.lock_video_format;
        response.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::Role::CheckBox,
                response.enabled(),
                enabled,
                tr("Lock video format"),
            )
        });
        let lock = self.format_lock_status(status);
        let highlighted = lock.highlighted(ui, tint_id);
        let visuals = ui.style().interact(&response);
        let selected = ui.visuals().selection;
        let (fill, ink) = if highlighted {
            (selected.bg_fill, selected.stroke.color)
        } else {
            (visuals.weak_bg_fill, visuals.fg_stroke.color)
        };
        let border = if response.has_focus() || highlighted {
            selected.stroke
        } else {
            visuals.bg_stroke
        };
        ui.painter()
            .rect(rect, 9., fill, border, StrokeKind::Middle);
        Icon::Lock {
            closed: matches!(lock, LockStatus::Locked | LockStatus::Pending),
            background: fill,
        }
        .paint(
            ui.painter(),
            egui::Rect::from_center_size(rect.center(), egui::Vec2::splat(20.)),
            ink,
        );
        if matches!(lock, LockStatus::Unavailable | LockStatus::Inactive) {
            let color = if lock == LockStatus::Unavailable {
                ui.visuals().warn_fg_color
            } else {
                ink
            };
            ui.painter()
                .circle_filled(rect.right_top() + vec2(-7., 7.), 2.5, color);
        }
        response
            .on_hover_ui(|ui| lock.tooltip(ui, self.state.format_preset, self.state.preview_open))
            .on_disabled_hover_ui(|ui| {
                ui.strong(lock.label());
                ui.label(tr("Stop recording to change the format lock."));
            });
        lock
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
        let current = live.unwrap_or(requested);
        let button = format_button(ui, current, was_open);
        #[cfg(target_os = "macos")]
        let lock = if let crate::DeviceSelection::Usb(camera) = &self.selected_device {
            match self.state.format_lock_placement {
                FormatLockPlacement::Toolbar => {
                    Some(self.format_lock_button(ui, status, id.with(&camera.unique_id)))
                }
                FormatLockPlacement::Menu => Some(self.format_lock_status(status)),
            }
        } else {
            None
        };
        #[cfg(target_os = "macos")]
        let menu_lock =
            lock.filter(|_| self.state.format_lock_placement == FormatLockPlacement::Menu);
        let summary = |ui: &mut Ui| {
            ui.strong(format_description(current));
            #[cfg(target_os = "macos")]
            if let Some(lock) = lock {
                ui.label(lock.label());
            }
        };
        let button = button
            .on_hover_ui(|ui| {
                summary(ui);
                #[cfg(target_os = "macos")]
                if menu_lock.is_some() {
                    ui.label(tr("Click to change the format or lock setting."));
                    return;
                }
                ui.label(tr("Click to choose a format."));
            })
            .on_disabled_hover_ui(summary);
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
            .gap(5.)
            .align_alternatives(&[])
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_width(320.);
                // Give a newly loaded catalog room to measure its rows in one pass.
                let space_above = button.rect.top() - ui.ctx().content_rect().top();
                ui.set_max_height(space_above);
                let top = ui.cursor().top();
                #[cfg(target_os = "macos")]
                if let Some(lock) = menu_lock {
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut lock_format, tr("Lock video format"))
                            .on_hover_ui(|ui| lock.tooltip(ui, requested, self.state.preview_open));
                        // The checkmark already shows the saved choice. Only
                        // persistent exceptions need a second label in the menu.
                        if lock_format
                            && matches!(lock, LockStatus::Unavailable | LockStatus::Inactive)
                        {
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.small(lock.label());
                                },
                            );
                        }
                    });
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
            self.set_format_lock(ui.ctx(), lock_format);
        }
        if let Some(action) = selected.filter(|_| !hidden_click) {
            match action {
                PickerAction::Select(format) => self.commit_preview_format(format),
                #[cfg(not(target_arch = "wasm32"))]
                PickerAction::Restore => {
                    // Reopen the current input without changing the saved format or lock.
                    self.video_engine.retry_capture();
                    Popup::close_id(ui.ctx(), id);
                    button.request_focus();
                }
            }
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
    let (rect, response) = ui.allocate_exact_size(vec2(118., 38.), egui::Sense::click());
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
        .rect(rect, 9., visuals.weak_bg_fill, border, StrokeKind::Middle);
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
    response
}

enum PickerAction {
    Select(CaptureFormat),
    #[cfg(not(target_arch = "wasm32"))]
    Restore,
}

fn show_choices(
    ui: &mut Ui,
    advertised: Option<&FormatCatalog>,
    requested: CaptureFormat,
    live: Option<CaptureFormat>,
    height: f32,
    session: &mut PickerSession,
) -> Option<PickerAction> {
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
    let mismatch = live.filter(|actual| *actual != requested);
    if let Some(actual) = mismatch {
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
    // The fallback catalog always includes the preference, even if the
    // connected camera cannot use it. Only offer a verified, exact mode.
    #[cfg(not(target_arch = "wasm32"))]
    if mismatch.is_some() && advertised.is_some() && current == requested && selected.is_none() {
        let label = tr_format!("Restore {}", "Вернуть {}", format_description(requested));
        return ui
            .add_sized(vec2(ui.available_width(), 27.), egui::Button::new(label))
            .clicked()
            .then_some(PickerAction::Restore);
    }
    let format = selected.unwrap_or(requested);
    ui.label(tr_format!(
        "{} × {} · {} fps",
        "{} × {} · {} кадр/с",
        format.width,
        format.height,
        format.fps
    ));
    selected.map(PickerAction::Select)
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
