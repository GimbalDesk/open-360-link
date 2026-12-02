use egui::{
    Color32, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, Ui, Vec2, WidgetInfo, WidgetType,
};

#[derive(Clone, Copy)]
pub(crate) enum Icon {
    Camera,
    Settings,
    Compact,
    Pause,
    Play,
    Shutter,
    Record,
    Stop,
    Offline,
    Framing,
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
                );
                painter.circle_stroke(p(12., 10.), 3. * scale, stroke);
                path(&[(12., 16.), (12., 20.)]);
                path(&[(7., 20.), (17., 20.)]);
                if matches!(self, Self::Offline) {
                    path(&[(3., 2.), (22., 22.)]);
                }
            }
            Self::Settings => {
                for (y, x) in [(5., 8.), (12., 16.), (19., 10.)] {
                    path(&[(3., y), (x - 2.5, y)]);
                    path(&[(x + 2.5, y), (21., y)]);
                    painter.circle_stroke(p(x, y), 2.5 * scale, stroke);
                }
            }
            Self::Compact => {
                painter.rect_stroke(
                    Rect::from_min_max(p(2., 4.), p(22., 20.)),
                    3. * scale,
                    stroke,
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
            Self::Stop => {
                painter.rect_filled(
                    Rect::from_min_max(p(5., 5.), p(19., 19.)),
                    2. * scale,
                    color,
                );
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

pub(crate) fn icon_button(ui: &mut Ui, icon: Icon, label: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(34.), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), label));
    let visuals = ui.style().interact(&response);
    if response.hovered() || response.has_focus() || response.is_pointer_button_down_on() {
        ui.painter()
            .rect(rect, 7., visuals.weak_bg_fill, visuals.bg_stroke);
    }
    icon.paint(
        ui.painter(),
        Rect::from_center_size(rect.center(), Vec2::splat(20.)),
        visuals.fg_stroke.color,
    );
    response.on_hover_text(label)
}

pub(crate) fn fit_frame(bounds: Rect, aspect: f32) -> Rect {
    let width = bounds.width().min(bounds.height() * aspect).max(0.);
    Rect::from_center_size(bounds.center(), Vec2::new(width, width / aspect))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_preserves_the_frame_and_fits_both_dimensions() {
        for size in [Vec2::new(920., 330.), Vec2::new(510., 740.)] {
            let bounds = Rect::from_min_size(Pos2::new(20., 30.), size);
            for aspect in [16. / 9., 9. / 16., 4. / 3.] {
                let fit = fit_frame(bounds, aspect);
                assert!(bounds.expand(0.01).contains_rect(fit));
                assert_eq!(fit.center(), bounds.center());
                assert!((fit.aspect_ratio() - aspect).abs() < 0.001);
                assert!(
                    (fit.width() - bounds.width()).abs() < 0.01
                        || (fit.height() - bounds.height()).abs() < 0.01
                );
            }
        }
    }
}
