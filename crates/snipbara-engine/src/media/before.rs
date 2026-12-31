//! An earlier picture of the same place: what is different since then, and
//! both of them next to each other.
use super::{Clip, Edit, combine};
use crate::{
    Changes, Original, Turn, changes,
    frame::{Area, Frame},
    jobs::Work,
    markup::{Kind, Markup},
};
use anyhow::{Context, Result};
use std::sync::Arc;

/// Dark, so it reads on any backdrop.
const LABEL: u32 = 0x1e1f22ff;

pub struct Before {
    /// Cut and covered the way it was last edited. Nothing else is drawn on
    /// it, because an arrow is no difference.
    picture: Frame,
    /// How the newer one was turned.
    turn: Turn,
    pub changes: Changes,
}

impl Edit {
    /// Compare with an earlier picture. Nothing if that shows another place.
    pub fn since(&self, source: &Original, older: &Clip, work: &Work) -> Result<Option<Before>> {
        let mut edit = older.current_edit()?;
        let crop = edit.crop;
        let (source, then) = (self.face(source), edit.face(older.poster()));
        let Some(changes) = changes::between((&source, self.crop), (&then, crop), work)? else {
            return Ok(None);
        };
        let marks = edit.marks().iter().filter(|m| m.kind().hides());
        edit.set_marks(marks.cloned().collect());
        Ok(Some(Before {
            picture: edit.render(&then, 0)?,
            turn: self.turn(),
            changes,
        }))
    }

    /// A picture with both of them, the earlier one first, and this edit moved
    /// to match. What is different has a box on either one.
    pub fn with_before(
        &self,
        source: &Original,
        before: &Before,
        (color, size): (u32, f32),
    ) -> Result<(Original, Self)> {
        let changes = &before.changes;
        // Only what both of them show.
        let (then, now) = before.shared(self.crop).context("They show other places")?;
        let mut labels = ["Before", "After"].map(|text| {
            let mut mark = Markup::new(Kind::Text, (0., 0.), LABEL, size);
            mark.set_text(text);
            mark
        });
        let [_, top, _, bottom] = labels[0].outline();
        let head = (bottom - top + size * 3.).ceil() as u32;
        let sheet = combine::Sheet::new((now.w, now.h), (now.w, now.h), head)?;
        let source = self.face(source);
        let mut edit = self.clone();
        edit.settle_turn();
        let old = before.picture.crop(then)?;
        let picture = sheet.lay((&old, old.rect()), (source.uncovered(), now));
        edit.crop = picture.rect();
        // From a pixel in one of the pictures to the sheet.
        let way =
            |to: (u32, u32), from: Area| (to.0 as f32 - from.x as f32, to.1 as f32 - from.y as f32);
        let after = way(sheet.second, now);
        let mut marks = vec![];
        for mark in self.marks() {
            let mut mark = mark.clone();
            mark.shift(after.0, after.1);
            marks.push(mark);
        }
        let mut outline = |areas: &[Area], part: Area, way: (f32, f32)| {
            for area in areas {
                let mut mark = around(*area, part, color, size);
                mark.shift(way.0, way.1);
                add(&mut marks, mark);
            }
        };
        outline(&changes.then, then, way(sheet.first, then));
        outline(&changes.now, now, after);
        outline(&changes.gone, now, after);
        for (label, at) in labels.iter_mut().zip([sheet.first, sheet.second]) {
            let [x, y, ..] = label.outline();
            let up = at.1 as f32 - head as f32;
            label.shift((at.0 as f32 - x).round(), (up - y).round());
        }
        marks.extend(labels);
        edit.set_marks(marks);
        Ok((picture.into(), edit))
    }
}

impl Before {
    /// The part that both show, in the pixels of the earlier picture and of
    /// the newer one.
    fn shared(&self, crop: Area) -> Option<(Area, Area)> {
        let (x, y) = self.changes.at;
        let side = |at: i32, long: u32, from: u32, wide: u32| {
            let start = at.max(from as i32);
            let end = (at + long as i32).min((from + wide) as i32);
            (start < end).then(|| (start as u32, (end - start) as u32))
        };
        let (left, w) = side(x, self.picture.w, crop.x, crop.w)?;
        let (top, h) = side(y, self.picture.h, crop.y, crop.h)?;
        let now = Area {
            x: left,
            y: top,
            w,
            h,
        };
        let then = Area {
            x: (left as i32 - x) as u32,
            y: (top as i32 - y) as u32,
            ..now
        };
        Some((then, now))
    }

    /// The earlier picture where it belongs in one that is this large, to show
    /// it in its place. The rest is see-through.
    pub fn laid(&self, full: Area) -> Original {
        let mut pixels = vec![0; full.w as usize * full.h as usize * 4];
        if let Some((then, now)) = self.shared(full) {
            combine::blit(&mut pixels, full.w, &self.picture, then, (now.x, now.y));
        }
        let frame = Frame {
            w: full.w,
            h: full.h,
            translucent: true,
            pixels: Arc::new(pixels),
        };
        Original::turned(frame, self.turn)
    }

    /// A box around everything that is different, and a line where something
    /// is missing.
    pub fn outlines(&self, crop: Area, color: u32, size: f32) -> Vec<Markup> {
        let all = self.changes.now.iter().chain(&self.changes.gone);
        all.map(|area| around(*area, crop, color, size)).collect()
    }
}

/// Someone may have outlined it before.
fn add(marks: &mut Vec<Markup>, mark: Markup) {
    if !marks.contains(&mark) {
        marks.push(mark);
    }
}

/// With a little space around it, as far as the picture goes.
fn around(area: Area, whole: Area, color: u32, size: f32) -> Markup {
    let (space, half) = (size * 1.5 + 2., size / 2.);
    let side = |at: u32, long: u32, from: u32, wide: u32| {
        let (from, to) = (from as f32 + half, (from + wide) as f32 - half);
        let (start, end) = (at as f32 - space, (at + long) as f32 + space);
        (start.clamp(from, to), end.clamp(from, to))
    };
    let (left, right) = side(area.x, area.w, whole.x, whole.w);
    let (top, bottom) = side(area.y, area.h, whole.y, whole.h);
    let (kind, ends) = if area.h == 0 {
        let y = (area.y as f32).clamp(whole.y as f32 + half, (whole.y + whole.h) as f32 - half);
        (Kind::Line, [(left, y), (right, y)])
    } else {
        (Kind::Rectangle, [(left, top), (right, bottom)])
    };
    Markup::between(kind, ends, color, size)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::Place;

    fn area(x: u32, y: u32, w: u32, h: u32) -> Area {
        Area { x, y, w, h }
    }

    /// Noise that is different everywhere, with a plain box on it.
    fn shot(plain: Area, color: u8) -> Frame {
        let (w, h) = (320u32, 200u32);
        let mut seed = 7u32;
        let mut bytes = vec![];
        for y in 0..h {
            for x in 0..w {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                let inside = (plain.x..plain.x + plain.w).contains(&x)
                    && (plain.y..plain.y + plain.h).contains(&y);
                let level = if inside { color } else { (seed >> 24) as u8 };
                bytes.extend([level, level, level, 255]);
            }
        }
        Frame::from_bgra(w, h, bytes).unwrap()
    }

    /// The earlier picture must not show here what someone covered or cut off
    /// there.
    #[test]
    fn what_was_covered_before_stays_covered_beside_it() {
        let folder = tempfile::tempdir().unwrap();
        let work = Work::headless();
        let changed = area(200, 100, 40, 24);
        let place = Place::Kept(folder.path().join("a.png"));
        let older = Clip::png(shot(changed, 200), place, &work).unwrap();
        let mut edit = older.original();
        let secret = area(40, 60, 60, 20);
        edit.crop = area(16, 0, 304, 200);
        edit.redact(secret).unwrap();
        older.store_edit(&edit).unwrap();

        let new: Original = shot(changed, 90).into();
        let now = Edit::new(new.rect(), 1);
        let before = now.since(&new, &older, &work).unwrap().unwrap();
        assert_eq!(before.changes.at, (16, 0));
        assert_eq!(before.changes.now, [changed]);
        let laid = before.laid(new.rect());
        let laid = laid.uncovered();
        // Covered, and cut off.
        assert_eq!(laid.color((70, 70)), 0);
        assert_eq!(laid.pixels[4 * 320 * 70 + 3], 0);
        assert_eq!(laid.color((210, 110)), 0xc8c8c8);

        let look = (0xff3b30ff, 3.);
        let (sheet, edit) = now.with_before(&new, &before, look).unwrap();
        let shown = edit.render(&sheet, 0).unwrap();
        let boxes = |m: &&Markup| m.kind() == Kind::Rectangle;
        let boxes: Vec<_> = edit.marks().iter().filter(boxes).collect();
        assert_eq!(boxes.len(), 2);
        // The same place in both of them.
        let [left, top, right, bottom] = boxes[0].outline();
        let middle = (((left + right) / 2.) as u32, ((top + bottom) / 2.) as u32);
        assert_eq!(shown.color(middle), 0xc8c8c8);
        let hidden = (middle.0 + 70 - 220, middle.1 + 70 - 112);
        assert_eq!(shown.color(hidden), 0);
    }
}
