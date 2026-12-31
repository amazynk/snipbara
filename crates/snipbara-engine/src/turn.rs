//! Turn a picture by quarters and flip it. Nothing gets lost, so every way
//! leads back.
use crate::{
    frame::{Area, Frame},
    markup::Point,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Pixels in a side of the parts it moves at a time. A column of a large
/// picture lies in as many places of the memory as it has rows.
const PART: usize = 64;

/// Flipped first, and then turned.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Turn {
    /// Left and right change places.
    mirrored: bool,
    /// To the right.
    quarters: u8,
}

impl Turn {
    pub const RIGHT: Self = Self::new(false, 1);
    pub const LEFT: Self = Self::new(false, 3);
    /// Left and right change places.
    pub const ACROSS: Self = Self::new(true, 0);
    /// Top and bottom change places.
    pub const DOWN: Self = Self::new(true, 2);

    const fn new(mirrored: bool, quarters: u8) -> Self {
        Self { mirrored, quarters }
    }

    pub const fn valid(self) -> bool {
        self.quarters < 4
    }

    /// As it was captured. The size of this is what serde asks for.
    #[allow(clippy::trivially_copy_pass_by_ref, reason = "serde wants it so")]
    pub const fn none(&self) -> bool {
        !self.mirrored && self.quarters == 0
    }

    /// Width and height change places.
    pub const fn tips(self) -> bool {
        self.quarters % 2 == 1
    }

    /// First this one and then the other.
    pub const fn then(self, by: Self) -> Self {
        let quarters = if by.mirrored {
            // In a mirror it turns the other way.
            4 - self.quarters
        } else {
            self.quarters
        };
        Self::new(self.mirrored != by.mirrored, (quarters + by.quarters) % 4)
    }

    /// What takes this back.
    pub const fn back(self) -> Self {
        if self.mirrored {
            self
        } else {
            Self::new(false, (4 - self.quarters) % 4)
        }
    }

    /// The size of a picture after it.
    pub const fn size(self, (w, h): (u32, u32)) -> (u32, u32) {
        if self.tips() { (h, w) } else { (w, h) }
    }

    /// Where a point of a picture with this size goes.
    pub(crate) fn point(self, (mut x, y): Point, (w, h): (u32, u32)) -> Point {
        let (w, h) = (w as f32, h as f32);
        if self.mirrored {
            x = w - x;
        }
        match self.quarters {
            0 => (x, y),
            1 => (h - y, x),
            2 => (w - x, h - y),
            _ => (y, w - x),
        }
    }

    pub fn area(self, area: Area, (w, h): (u32, u32)) -> Area {
        let x = if self.mirrored {
            w - area.x - area.w
        } else {
            area.x
        };
        let (right, below) = (w - x - area.w, h - area.y - area.h);
        let (x, y) = match self.quarters {
            0 => (x, area.y),
            1 => (below, x),
            2 => (right, below),
            _ => (area.y, right),
        };
        let (w, h) = self.size((area.w, area.h));
        Area { x, y, w, h }
    }

    pub(crate) fn frame(self, frame: &Frame) -> Frame {
        if self.none() {
            return frame.clone();
        }
        let (w, h) = self.size((frame.w, frame.h));
        // Where a pixel of the result comes from.
        let from = |x: u32, y: u32| {
            let one = Area { x, y, w: 1, h: 1 };
            let at = self.back().area(one, (w, h));
            i64::from(at.y) * i64::from(frame.w) + i64::from(at.x)
        };
        let start = from(0, 0);
        let across = if w > 1 { from(1, 0) - start } else { 0 };
        let down = if h > 1 { from(0, 1) - start } else { 0 };
        let old = frame.pixels.as_chunks::<4>().0;
        let mut pixels = vec![0; frame.pixels.len()];
        let new = pixels.as_chunks_mut::<4>().0;
        let (w, h) = (w as usize, h as usize);
        for top in (0..h).step_by(PART) {
            for left in (0..w).step_by(PART) {
                for y in top..(top + PART).min(h) {
                    let end = (left + PART).min(w);
                    let row = &mut new[y * w + left..y * w + end];
                    let mut at = start + y as i64 * down + left as i64 * across;
                    for pixel in row {
                        *pixel = old[at as usize];
                        at += across;
                    }
                }
            }
        }
        Frame {
            w: w as u32,
            h: h as u32,
            translucent: frame.translucent,
            pixels: Arc::new(pixels),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Original,
        jobs::Work,
        markup::{Inset, Markup},
        media::{Clip, Edit, Place},
    };

    /// Every pixel is another one.
    fn picture() -> Frame {
        let (w, h) = (90u32, 70u32);
        let pixels = (0..w * h).flat_map(|i| [i as u8, (i >> 8) as u8, 77, 255]);
        Frame::from_bgra(w, h, pixels.collect()).unwrap()
    }

    fn all() -> impl Iterator<Item = Turn> {
        let both = [false, true].into_iter();
        both.flat_map(|mirrored| (0..4).map(move |n| Turn::new(mirrored, n)))
    }

    #[test]
    fn every_turn_has_a_way_back() {
        let picture = picture();
        for one in all() {
            assert!(one.then(one.back()).none(), "{one:?}");
            for two in all() {
                let (once, twice) = (one.then(two), two.frame(&one.frame(&picture)));
                assert_eq!(once.frame(&picture).pixels, twice.pixels, "{one:?} {two:?}");
            }
        }
        let right = Turn::RIGHT.frame(&picture);
        assert_eq!((right.w, right.h), (70, 90));
        // The lower left corner is the upper left one now.
        assert_eq!(right.color((0, 0)), picture.color((0, 69)));
        let down = Turn::DOWN.frame(&picture);
        assert_eq!(down.color((3, 0)), picture.color((3, 69)));
    }

    /// A box that stays where it was would uncover what is under it.
    #[test]
    fn everything_on_a_picture_turns_with_it() {
        let source: Original = picture().into();
        let mut edit = Edit::new(source.rect(), 1);
        edit.crop = Area {
            x: 11,
            y: 6,
            w: 60,
            h: 50,
        };
        let secret = Area {
            x: 20,
            y: 15,
            w: 13,
            h: 7,
        };
        edit.redact(secret).unwrap();
        // The lower half of it is another color.
        let mut laid = [40, 90, 200, 255].repeat(48);
        laid.extend([200, 30, 60, 255].repeat(48));
        let laid = Frame::from_bgra(12, 8, laid).unwrap();
        let inset = Markup::inset(Inset::new(&laid), edit.crop, 3.);
        let [left, _, right, bottom] = inset.outline();
        let low = ((left + right) / 2., bottom - 2.);
        let covered = edit.clone();
        edit.set_marks([edit.marks(), &[inset]].concat());
        let plain = covered.render(&source, 0).unwrap();
        let drawn = edit.render(&source, 0).unwrap();
        for by in all() {
            let mut turned = covered.clone();
            turned.turn_by(by, source.rect());
            let full = turned.full(source.rect());
            assert_eq!((full.w, full.h), by.size((90, 70)));
            let seen = turned.render(&source, 0).unwrap();
            let wanted = by.frame(&plain);
            assert_eq!((seen.w, seen.h), (wanted.w, wanted.h));
            assert_eq!(seen.pixels, wanted.pixels, "{by:?}");

            let mut turned = edit.clone();
            turned.turn_by(by, source.rect());
            let to = by.point(low, (90, 70));
            let to = (to.0 as u32 - turned.crop.x, to.1 as u32 - turned.crop.y);
            let seen = turned.render(&source, 0).unwrap();
            assert_eq!(seen.color(to), 0x3c1ec8, "{by:?}");
            // And back again.
            turned.turn_by(by.back(), source.rect());
            assert_eq!(turned.render(&source, 0).unwrap().pixels, drawn.pixels);
        }
    }

    /// What someone gets back tomorrow is what they left.
    #[test]
    fn a_turned_picture_stays_turned_with_its_file() {
        let folder = tempfile::tempdir().unwrap();
        let (place, work) = (folder.path().join("a.png"), Work::headless());
        let clip = Clip::png(picture(), Place::Kept(place), &work).unwrap();
        let untouched = serde_json::to_string(&clip.original()).unwrap();
        assert!(!untouched.contains("turn"), "{untouched}");
        let mut edit = clip.original();
        edit.turn_by(Turn::RIGHT, clip.poster().rect());
        // Below the end of the capture, before it was turned.
        edit.crop = Area {
            x: 5,
            y: 60,
            w: 40,
            h: 30,
        };
        clip.store_edit(&edit).unwrap();
        assert_eq!(clip.stored_edit().unwrap(), Some(edit.clone()));
        let wanted = Turn::RIGHT.frame(&picture()).crop(edit.crop).unwrap();
        assert_eq!(clip.beginning(&edit, &work).unwrap().pixels, wanted.pixels);
        let small = edit.miniature(clip.poster(), 0, clip.poster().rect());
        assert_eq!((small.as_ref().unwrap().w, small.unwrap().h), (70, 90));
    }
}
