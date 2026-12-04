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
                ..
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
