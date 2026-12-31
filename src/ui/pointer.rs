//! How the pointer of a recording looks.
use super::*;
use crate::editor::pointer::Show as S;

impl Controls {
    pub(super) fn pointer(
        &mut self,
        c: &mut Canvas,
        v: &Review<'_>,
        (x, y): Point,
        wide: f32,
    ) -> f32 {
        let ed = v.editor;
        let look = ed.pointer();
        let mut y = Self::heading(c, (x, y), "Pointer");
        let row = |y: f32| rect(x, y, wide, 26.);
        if ed.has_pointer() {
            let label = ("Show pointer", "");
            y = self.switch(c, row(y), Pointer(S::Shown), label, look.size > 0) + 2.;
            if look.size > 0 {
                y = self.slider(c, ed, (x, y), wide, (Slider::Pointer, "Size"));
                let label = ("Smooth movement", "Evens out quick turns");
                y = self.switch(c, row(y), Pointer(S::Smooth), label, look.smooth) + 2.;
                if ed.has_clicks() {
                    let label = ("Ring on clicks", "Shows where the mouse was clicked");
                    y = self.switch(c, row(y), Pointer(S::Clicks), label, look.clicks) + 2.;
                }
            }
        } else {
            let text = "The pointer is part of this picture, so it stays the way it is.";
            y = Self::note(c, (x, y), wide, text, c.theme.sub) + 4.;
        }
        if ed.has_keys() {
            let label = ("Show shortcuts", "The ones that were pressed");
            y = self.switch(c, row(y), Pointer(S::Keys), label, ed.edit.keys);
        }
        y
    }
}
