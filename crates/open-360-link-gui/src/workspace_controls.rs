use egui::{
    Color32, Painter, Rect, Response, Role, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, WidgetInfo,
};

#[derive(Clone, Copy)]
pub(crate) enum Icon {
    Camera,
    Gimbal,
    Settings,
    Compact,
    Pause,
    #[cfg(target_os = "macos")]
    Lock {
        closed: bool,
        background: Color32,
    },
    Play,
    Shutter,
    Record,
    #[cfg(not(target_arch = "wasm32"))]
    Stop,
    Offline,
    Framing,
    Board,
    Overhead,
    Desk,
}

impl Icon {
    /// Vector artwork in a 24-point grid; the same paths work at any display scale.
    pub(crate) fn paint(self, painter: &Painter, rect: Rect, color: Color32) {
        let scale = rect.width().min(rect.height()) / 24.0;
        let origin = rect.center() - Vec2::splat(12.0 * scale);
        let p = |x: f32, y: f32| origin + Vec2::new(x, y) * scale;
        let stroke = Stroke::new(1.7 * scale, color);
        let path = |coords: &[(f32, f32)]| {
            painter.add(Shape::line(
                coords.iter().map(|&(x, y)| p(x, y)).collect(),
                stroke,
            ));
        };
        match self {
            Self::Camera | Self::Offline => {
                painter.rect_stroke(
                    Rect::from_min_max(p(3., 4.), p(21., 16.)),
                    4. * scale,
                    stroke,
                    StrokeKind::Middle,
                );
                painter.circle_stroke(p(12., 10.), 3. * scale, stroke);
                path(&[(12., 16.), (12., 20.)]);
                path(&[(7., 20.), (17., 20.)]);
                if matches!(self, Self::Offline) {
                    path(&[(3., 2.), (22., 22.)]);
                }
            }
            Self::Gimbal => {
                painter.rect_stroke(
                    Rect::from_min_max(p(3., 2.), p(16., 13.)),
                    3. * scale,
                    stroke,
                    StrokeKind::Middle,
                );
                painter.circle_stroke(p(9.5, 7.5), 2.8 * scale, stroke);
                path(&[
                    (16., 7.),
                    (19., 7.),
                    (19., 13.),
                    (15., 16.),
                    (10., 16.),
                    (10., 18.),
                ]);
                painter.rect_stroke(
                    Rect::from_min_max(p(5., 18.), p(20., 22.)),
                    1.5 * scale,
                    stroke,
                    StrokeKind::Middle,
                );
            }
            Self::Settings => {
                let teeth: Vec<_> = (0..32)
                    .map(|i| {
                        let a = std::f32::consts::TAU * (i as f32 - 0.5) / 32.;
                        let radius = if i % 4 < 2 { 9.0 } else { 7.3 };
                        p(12. + a.cos() * radius, 12. + a.sin() * radius)
                    })
                    .collect();
                painter.add(Shape::closed_line(teeth, stroke));
                painter.circle_stroke(p(12., 12.), 3.0 * scale, stroke);
            }
            Self::Compact => {
                painter.rect_stroke(
                    Rect::from_min_max(p(2., 4.), p(22., 20.)),
                    3. * scale,
                    stroke,
                    StrokeKind::Middle,
                );
                painter.rect_filled(
                    Rect::from_min_max(p(11., 12.), p(19., 17.)),
                    1. * scale,
                    color,
                );
            }
            Self::Pause => {
                for x in [7., 14.] {
                    painter.rect_filled(Rect::from_min_max(p(x, 5.), p(x + 3., 19.)), scale, color);
                }
            }
            #[cfg(target_os = "macos")]
            Self::Lock { closed, background } => {
                // Lift the open shackle and leave the last 45° clear of the body.
                let (arc_y, last_step) = if closed { (7., 12) } else { (6.25, 9) };
                let mut shackle = vec![p(7.5, 10.)];
                for i in 0..=last_step {
                    let angle = std::f32::consts::PI * i as f32 / 12.;
                    shackle.push(p(12. - 4.5 * angle.cos(), arc_y - 4.5 * angle.sin()));
                }
                if closed {
                    shackle.push(p(16.5, 10.));
                }
                painter.add(Shape::line(shackle, stroke));

                let (body, keyhole) = if closed {
                    (color, background)
                } else {
                    (Color32::TRANSPARENT, color)
                };
                painter.rect(
                    Rect::from_min_max(p(4., 10.), p(20., 22.)),
                    2.5 * scale,
                    body,
                    stroke,
                    StrokeKind::Middle,
                );
                painter.circle_filled(p(12., 15.), 1.5 * scale, keyhole);
                painter.line_segment(
                    [p(12., 15.), p(12., 18.)],
                    Stroke::new(stroke.width, keyhole),
                );
            }
            Self::Play => {
                painter.add(Shape::convex_polygon(
                    vec![p(7., 4.), p(20., 12.), p(7., 20.)],
                    color,
                    Stroke::NONE,
                ));
            }
            Self::Shutter => {
                path(&[
                    (3., 8.),
                    (7., 8.),
                    (9., 5.),
                    (15., 5.),
                    (17., 8.),
                    (21., 8.),
                    (21., 19.),
                    (3., 19.),
                    (3., 8.),
                ]);
                painter.circle_stroke(p(12., 13.), 3.2 * scale, stroke);
            }
            Self::Record => {
                painter.circle_stroke(p(12., 12.), 8. * scale, stroke);
                painter.circle_filled(p(12., 12.), 3.5 * scale, color);
            }
            #[cfg(not(target_arch = "wasm32"))]
            Self::Stop => {
                painter.rect_filled(
                    Rect::from_min_max(p(5., 5.), p(19., 19.)),
                    2. * scale,
                    color,
                );
            }
            Self::Board => {
                painter.rect_stroke(
                    Rect::from_min_max(p(3., 4.), p(21., 16.)),
                    2. * scale,
                    stroke,
                    StrokeKind::Middle,
                );
                path(&[(12., 16.), (12., 20.)]);
                path(&[(8., 20.), (16., 20.)]);
                path(&[(7., 12.), (10., 9.), (13., 11.), (17., 7.)]);
            }
            Self::Overhead => {
                path(&[(3., 19.), (21., 19.)]);
                path(&[(6., 14.), (6., 4.), (16., 4.), (16., 8.)]);
                painter.rect_stroke(
                    Rect::from_min_max(p(12., 8.), p(20., 13.)),
                    2. * scale,
                    stroke,
                    StrokeKind::Middle,
                );
                path(&[(16., 14.), (16., 16.)]);
            }
            Self::Desk => {
                path(&[(3., 18.), (21., 18.)]);
                path(&[(5., 18.), (5., 21.)]);
                path(&[(19., 18.), (19., 21.)]);
                path(&[(5., 13.), (5., 5.), (11., 5.), (13., 7.)]);
                path(&[(12., 9.), (15., 6.), (19., 10.), (16., 13.), (12., 9.)]);
            }
            Self::Framing => {
                path(&[(3., 9.), (3., 4.), (8., 4.)]);
                path(&[(16., 4.), (21., 4.), (21., 9.)]);
                path(&[(21., 15.), (21., 20.), (16., 20.)]);
                path(&[(8., 20.), (3., 20.), (3., 15.)]);
                painter.circle_stroke(p(12., 12.), 3. * scale, stroke);
            }
        }
    }
}

pub(crate) fn focus_name(ui: &Ui, id: egui::Id, name: &str) {
    ui.memory_mut(|memory| memory.request_focus(id));
    let mut edit = egui::text_edit::TextEditState::default();
    edit.cursor.set_char_range(Some(egui::text::CCursorRange::two(
        egui::text::CCursor::new(0),
        egui::text::CCursor::new(name.chars().count()),
    )));
    edit.store(ui.ctx(), id);
}

pub(crate) fn icon_button(ui: &mut Ui, icon: Icon, label: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(38.), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), label));
    let visuals = ui.style().interact(&response);
    let border = if response.has_focus() {
        ui.visuals().selection.stroke
    } else {
        visuals.bg_stroke
    };
    ui.painter()
        .rect(rect, 9., visuals.weak_bg_fill, border, StrokeKind::Middle);
    let color = visuals.fg_stroke.color;
    #[cfg(not(target_arch = "wasm32"))]
    let color = if matches!(icon, Icon::Stop) { ui.visuals().error_fg_color } else { color };
    icon.paint(
        ui.painter(),
        Rect::from_center_size(rect.center(), Vec2::splat(20.)),
        color,
    );
    response.on_hover_text(label)
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn paint_microphone(
    painter: &Painter,
    rect: Rect,
    color: Color32,
    level: f32,
    slash_background: Option<Color32>,
) {
    let scale = rect.width() / 24.;
    let p = |x: f32, y: f32| rect.min + Vec2::new(x, y) * scale;
    let body = Rect::from_min_max(p(8., 2.), p(16., 14.));
    let stroke = Stroke::new(1.7 * scale, color);
    if level > 0. {
        let fill = Rect::from_min_max(
            egui::pos2(body.left(), body.bottom() - level * body.height()),
            body.max,
        );
        painter
            .with_clip_rect(fill)
            .rect_filled(body, 4. * scale, color);
    }
    painter.rect_stroke(body, 4. * scale, stroke, StrokeKind::Middle);
    painter.add(Shape::line(
        [
            (5., 10.),
            (5., 13.),
            (6., 16.),
            (8., 18.),
            (12., 19.),
            (16., 18.),
            (18., 16.),
            (19., 13.),
            (19., 10.),
        ]
        .map(|(x, y)| p(x, y))
        .to_vec(),
        stroke,
    ));
    painter.line_segment([p(12., 19.), p(12., 22.)], stroke);
    painter.line_segment([p(8., 22.), p(16., 22.)], stroke);
    if let Some(background) = slash_background {
        let slash = [p(3., 3.), p(21., 21.)];
        painter.line_segment(slash, Stroke::new(4.2 * scale, background));
        painter.line_segment(slash, stroke);
    }
}

pub(crate) fn mode_button(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    active: bool,
    theme: &crate::theme::InsTheme,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(72., 56.), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::Button, ui.is_enabled(), active, label));
    let center = egui::pos2(rect.center().x, rect.top() + 18.);
    let fill = if active {
        theme.brand_light
    } else if response.hovered() {
        theme.bg04
    } else {
        theme.bg02
    };
    let ink = if active {
        theme.brand_text
    } else if ui.is_enabled() {
        theme.text02
    } else {
        theme.text04
    };
    ui.painter().circle(
        center,
        18.,
        fill,
        Stroke::new(
            1.0_f32,
            if response.has_focus() {
                theme.brand_text
            } else {
                theme.border01
            },
        ),
    );
    icon.paint(
        ui.painter(),
        Rect::from_center_size(center, Vec2::splat(21.)),
        ink,
    );
    ui.painter().text(
        rect.center_bottom(),
        egui::Align2::CENTER_BOTTOM,
        label,
        egui::FontId::proportional(12.),
        ink,
    );
    response.on_hover_text(label)
}

/// Lay out the actions from the trailing edge so translated headings can't cover them.
pub(crate) fn sidebar_heading<R>(
    ui: &mut Ui,
    title: egui::RichText,
    actions: impl FnOnce(&mut Ui) -> R,
) -> R {
    ui.allocate_ui_with_layout(
        Vec2::new(ui.available_width(), 32.0),
        egui::Layout::right_to_left(egui::Align::Center),
        |ui| {
            let result = ui.scope(actions).inner;
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.add(egui::Label::new(title).wrap());
            });
            result
        },
    )
    .inner
}

pub(crate) fn fit_frame(bounds: Rect, aspect: f32) -> Rect {
    let width = bounds.width().min(bounds.height() * aspect).max(0.);
    Rect::from_center_size(bounds.center(), Vec2::new(width, width / aspect))
}
