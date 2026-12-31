//! Shapes to crop to.
use super::*;
use crate::editor::shape::{Fit as F, SHAPES};
use snipbara_engine::Turn;

impl Controls {
    pub(super) fn shape_options(&mut self, c: &mut Canvas, v: &Review<'_>) {
        let ed = v.editor;
        let (x, y) = self.pen;
        let shape = ed.shape();
        let mut parts = vec![(Fit(F::Free), "Free", None, shape.is_none())];
        parts.extend(SHAPES.map(|(sides, label)| {
            let action = Fit(F::Shape(sides.0, sides.1));
            (action, label, None, shape == Some(sides))
        }));
        let wide = 46. * parts.len() as f32;
        self.segments(c, rect(x, y - 14., wide, 28.), 14., &parts);
        let r = rect(x + wide + 6., y - 14., 62., 28.);
        let even = Fit(v.even.map_or(F::Free, F::Even));
        self.button(c, r, even, (None, "Even"), Tone::Bare, v.even.is_some());
        self.last(|i| i.about = "The same space on every side".into());
        let mut end = r.right();
        // Only a picture can be turned.
        if ed.fps == 0 {
            let turns = [
                (
                    Turn::RIGHT,
                    Icon::Turn,
                    "Rotate Right",
                    keys!("⌘R", "Ctrl+R"),
                ),
                (Turn::ACROSS, Icon::Flip, "Flip Horizontal", ""),
            ];
            for (by, icon, name, keys) in turns {
                let r = rect(end + 4., y - 14., 28., 28.);
                self.icon(c, r, Fit(F::Turn(by)), icon, (name, keys), (true, false));
                end = r.right();
            }
        }
        let cropped = ed.edit.crop != ed.full() || shape.is_some();
        let r = rect(end + 6., y - 14., 62., 28.);
        let reset = (None, "Reset");
        self.button(c, r, Fit(F::Whole), reset, Tone::Bare, cropped);
        let r = rect(r.right() + 6., y - 14., 62., 28.);
        self.button(c, r, Fit(F::Open), (None, "Done"), Tone::Main, true);
        // The pill is as round as its last button.
        self.pen.0 = r.right() - 6.;
    }
}
