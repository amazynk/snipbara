//! How the webcam of a recording looks.
use super::*;
use crate::editor::{Layout, camera::Cam as C};
use snipbara_engine::camera::Shape;

impl Controls {
    pub(super) fn camera(
        &mut self,
        c: &mut Canvas,
        v: &Review<'_>,
        (x, y): Point,
        wide: f32,
    ) -> f32 {
        let ed = v.editor;
        let mut y = Self::heading(c, (x, y), "Camera");
        let shown = ed.edit.face.is_some();
        let label = ("Show camera", "");
        y = self.switch(c, rect(x, y, wide, 26.), Film(C::Shown), label, shown) + 4.;
        if !shown {
            return y;
        }
        let face = ed.face();
        let parts = [
            (Shape::Circle, "Round"),
            (Shape::Square, "Square"),
            (Shape::Wide, "Wide"),
        ]
        .map(|(shape, name)| (Film(C::Shape(shape)), name, None, face.shape == shape));
        self.segments(c, rect(x, y, wide, 24.), 6., &parts);
        y = self.slider(c, ed, (x, y + 34.), wide, (Slider::Camera, "Size"));
        let label = ("Mirror", "Text in your camera reads backwards");
        self.switch(
            c,
            rect(x, y, wide, 26.),
            Film(C::Mirror),
            label,
            face.mirrored,
        )
    }

    pub(super) fn camera_frame(c: &mut Canvas, ed: &Editor, layout: Layout) {
        let Some(r) = ed.face_rect(layout) else {
            return;
        };
        c.border(r.inset(-1.5), 3., 3., 0x0a0c0f66);
        c.border(r.inset(-0.75), 2.5, 1.5, MINT);
        for x in [r.x, r.right()] {
            for y in [r.y, r.bottom()] {
                let knob = rect(x - 5.5, y - 5.5, 11., 11.);
                c.shadow(knob, 5.5, 3., 1., 0x00000099);
                c.fill(knob, 5.5, WHITE);
                c.fill(knob.inset(2.25), 3.25, c.theme.accent);
            }
        }
    }
}
