use egui::{Event, MouseWheelUnit};

/// Accumulate trackpad distance between repaints. One mouse wheel line is one zoom step.
#[derive(Debug, Default)]
pub(crate) struct ZoomWheel {
    remainder: f32,
}

impl ZoomWheel {
    pub fn reset(&mut self) {
        self.remainder = 0.0;
    }

    pub fn steps(&mut self, events: &[Event]) -> i32 {
        for event in events {
            if let Event::MouseWheel {
                unit,
                delta,
                modifiers,
            } = event
            {
                if modifiers.any() {
                    continue;
                }
                self.remainder += match unit {
                    MouseWheelUnit::Point => delta.y / 40.0,
                    MouseWheelUnit::Line | MouseWheelUnit::Page => delta.y,
                };
            }
        }
        let steps = self.remainder.trunc();
        self.remainder -= steps;
        steps as i32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scroll(unit: MouseWheelUnit, amount: f32) -> Event {
        Event::MouseWheel {
            unit,
            delta: egui::vec2(0., amount),
            modifiers: Default::default(),
        }
    }

    #[test]
    fn zoom_distance_is_independent_of_repaint_frequency() {
        use MouseWheelUnit::{Line, Point};
        let mut wheel = ZoomWheel::default();
        assert_eq!(wheel.steps(&[scroll(Line, 2.), scroll(Line, 1.)]), 3);
        assert_eq!(wheel.steps(&[scroll(Point, 12.)]), 0);
        assert_eq!(wheel.steps(&[scroll(Point, 28.)]), 1);
        assert_eq!(wheel.steps(&[scroll(Point, -80.)]), -2);
        assert_eq!(wheel.steps(&[scroll(Point, 36.)]), 0);
        wheel.reset();
        assert_eq!(wheel.steps(&[scroll(Point, 4.)]), 0);
    }
}
