//! The picture on its background.
use super::*;
use crate::editor::Layout;

impl Controls {
    /// The picture on its background, as it will be saved.
    pub(super) fn staged(c: &mut Canvas, v: &Review<'_>, layout: Layout) {
        let ed = v.editor;
        let (Some(look), Some(stage), Some(poster)) = (ed.edit.backdrop, layout.stage, v.poster)
        else {
            return;
        };
        let radius = look.radius(ed.edit.crop, poster.translucent());
        let crop = layout.crop;
        c.stage(&ed.edit, poster, stage, layout.view);
        let points = crop.w / ed.edit.crop.w as f32;
        c.piece(layout.image, crop, radius * points);
    }
}
