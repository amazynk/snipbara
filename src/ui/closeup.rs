//! The frame of a close-up on the picture.
use super::*;
use crate::editor::Layout;

impl Controls {
    /// The part of the picture that the selected close-up shows.
    pub(super) fn closeup_frame(c: &mut Canvas, ed: &Editor, layout: Layout) {
        let crop = ed.selection(layout.image);
        let Some(r) = ed.closeup_frame(layout.image) else {
            return;
        };
        for shade in [
            rect(crop.x, crop.y, crop.w, r.y - crop.y),
            rect(crop.x, r.bottom(), crop.w, crop.bottom() - r.bottom()),
            rect(crop.x, r.y, r.x - crop.x, r.h),
            rect(r.right(), r.y, crop.right() - r.right(), r.h),
        ] {
            c.fill(shade, 0., SHADE);
        }
        c.border(r.inset(-1.5), 1., 1.5, MINT);
        review::brackets(c, r, 13f32.min(r.w / 2.).min(r.h / 2.), 3.5, WHITE);
    }
}
