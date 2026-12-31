//! Put another picture next to a still and keep its marks editable.
use super::Edit;
use crate::{
    Original,
    frame::{Area, Frame},
    markup::tie,
};
use anyhow::{Context, Result, ensure};
use std::sync::Arc;

const LIMIT: u32 = 16384;

/// Two pictures beside or below each other, with a see-through space between
/// them and the same above each one for its name.
pub(super) struct Sheet {
    w: u32,
    h: u32,
    pub first: (u32, u32),
    pub second: (u32, u32),
}

impl Sheet {
    pub fn new(old: (u32, u32), added: (u32, u32), head: u32) -> Result<Self> {
        let gap = ((old.0 + added.0) / 60).clamp(12, 60);
        let (old_h, added_h) = (old.1 + head, added.1 + head);
        let beside = (old.0 + gap + added.0, old_h.max(added_h));
        let below = (old.0.max(added.0), old_h + gap + added_h);
        // Prefer the arrangement that is closest to a common screen shape.
        let odd = |(w, h): (u32, u32)| (w as f32 / h as f32 / 1.4).ln().abs();
        let (w, h) = if odd(beside) <= odd(below) {
            beside
        } else {
            below
        };
        ensure!(
            w <= LIMIT && h <= 4 * LIMIT,
            "Together these pictures are too large"
        );
        let (first, second) = if (w, h) == beside {
            (
                (0, (h - old_h) / 2 + head),
                (old.0 + gap, (h - added_h) / 2 + head),
            )
        } else {
            (
                ((w - old.0) / 2, head),
                ((w - added.0) / 2, old_h + gap + head),
            )
        };
        Ok(Self {
            w,
            h,
            first,
            second,
        })
    }

    /// Both pictures in their places.
    pub fn lay(&self, first: (&Frame, Area), second: (&Frame, Area)) -> Frame {
        let mut pixels = vec![0; self.w as usize * self.h as usize * 4];
        blit(&mut pixels, self.w, first.0, first.1, self.first);
        blit(&mut pixels, self.w, second.0, second.1, self.second);
        Frame {
            w: self.w,
            h: self.h,
            translucent: true,
            pixels: Arc::new(pixels),
        }
    }
}

impl Edit {
    /// The cropped picture with the one at `index` of the marks beside or
    /// below it instead of on it, and this edit moved to match. The space
    /// between them is transparent. Nothing gets covered for good, so the
    /// result is an original too.
    pub fn beside(&self, source: &Original, index: usize) -> Result<(Original, Self)> {
        let source = self.face(source);
        let source = source.uncovered();
        let mark = self.marks().get(index);
        let picture = mark.and_then(|m| m.picture()).context("No picture")?;
        let added = picture.frame();
        let old = self.crop.checked(source.w, source.h)?;
        let sheet = Sheet::new((old.w, old.h), (added.w, added.h), 0)?;
        let (first, second) = (sheet.first, sheet.second);
        let frame = sheet.lay((source, old), (added, added.rect()));
        let mut edit = self.clone();
        edit.settle_turn();
        edit.crop = frame.rect();
        let (dx, dy) = (first.0 as f32 - old.x as f32, first.1 as f32 - old.y as f32);
        // What hides something on the picture has to go with it.
        let mut to = self.marks()[index].clone();
        to.fit(Area {
            x: second.0,
            y: second.1,
            ..added.rect()
        });
        to.shift(-dx, -dy);
        let mut marks = tie::carry(self.marks(), index, to, 0);
        marks.remove(index);
        for i in 0..marks.len() {
            marks[i].shift(dx, dy);
            tie::tie(&mut marks, i, 0);
        }
        edit.set_marks(marks);
        Ok((frame.into(), edit))
    }
}

pub(super) fn blit(out: &mut [u8], width: u32, from: &Frame, area: Area, (x, y): (u32, u32)) {
    for row in 0..area.h {
        let start = ((area.y + row) * from.w + area.x) as usize * 4;
        let line = &from.pixels[start..start + area.w as usize * 4];
        let start = ((y + row) as usize * width as usize + x as usize) * 4;
        let to = &mut out[start..start + line.len()];
        to.copy_from_slice(line);
        if !from.translucent {
            for px in to.as_chunks_mut::<4>().0 {
                px[3] = 255;
            }
        }
    }
}
