//! Crop by hand or to a shape. The shape holds until someone picks another.
use super::{Area, Editor, Layout, Tool};
use crate::shape::{Span, grow, stretch};
use snipbara_engine::Turn;

pub const SHAPES: [((u32, u32), &str); 4] = [
    ((1, 1), "1:1"),
    ((4, 3), "4:3"),
    ((16, 9), "16:9"),
    ((9, 16), "9:16"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fit {
    /// Start to crop, or be done with it.
    Open,
    Free,
    Shape(u32, u32),
    /// Take the crop away.
    Whole,
    /// Turn the picture or flip it.
    Turn(Turn),
    /// The part with the same plain space on every side.
    Even(Area),
}

fn matches(area: Area, (across, down): (u32, u32)) -> bool {
    let ratio = f64::from(across) / f64::from(down);
    (f64::from(area.w) - f64::from(area.h) * ratio).abs() <= ratio.max(1.)
}

/// Whole pixels. A side that didn't move keeps its place.
fn area([x, y, w, h]: Span, all: Area) -> Area {
    let (left, top) = (x.round(), y.round());
    let w = ((x + w).round() - left).max(1.) as u32;
    let h = ((y + h).round() - top).max(1.) as u32;
    Area {
        x: (left as u32).min(all.w - w),
        y: (top as u32).min(all.h - h),
        w,
        h,
    }
}

impl Editor {
    /// The chosen shape, unless the crop has another one by now.
    pub fn shape(&self) -> Option<(u32, u32)> {
        self.shape.filter(|&s| matches(self.edit.crop, s))
    }

    /// Leave without cropping or turning. The history goes back as well, if
    /// that was all that happened.
    pub fn uncrop(&mut self) {
        if let Some(was) = self.uncut.take() {
            if was.alone {
                self.edit = was.edit;
                (self.undo, self.redo) = (was.undo, was.redo);
            } else {
                let before = self.edit.clone();
                let back = self.edit.turn().back().then(was.edit.turn());
                self.edit.turn_by(back, self.source.crop);
                self.edit.crop = was.edit.crop;
                self.remember(before);
            }
            self.shape = was.shape;
            self.lie();
        }
        self.clear_tools();
        self.snap();
    }

    pub fn fit(&mut self, fit: Fit, layout: Layout) {
        self.finish_typing();
        let before = self.edit.clone();
        match fit {
            Fit::Open => {
                let open = self.tool == Tool::Shape;
                self.clear_tools();
                if !open {
                    self.tool = Tool::Shape;
                    self.uncut = Some(super::Uncut {
                        edit: self.edit.clone(),
                        alone: true,
                        shape: self.shape,
                        undo: self.undo.clone(),
                        redo: self.redo.clone(),
                    });
                }
                return;
            }
            Fit::Free => self.shape = None,
            Fit::Whole => {
                self.shape = None;
                self.edit.crop = self.full();
            }
            Fit::Turn(_) if self.fps > 0 => return,
            Fit::Turn(by) => {
                self.edit.turn_by(by, self.source.crop);
                self.shape = self.shape.map(|sides| by.size(sides));
                self.lie();
            }
            Fit::Even(part) => {
                self.shape = None;
                self.edit.crop = part;
            }
            Fit::Shape(across, down) => {
                self.shape = Some((across, down));
                let (all, old) = (self.full(), self.edit.crop);
                let ratio = f64::from(across) / f64::from(down);
                let most = f64::from(all.w).min(f64::from(all.h) * ratio);
                // About as large as before, or as large as possible if the
                // crop reached from side to side.
                let same = (f64::from(old.w) * f64::from(old.h) * ratio).sqrt();
                let full = old.w == all.w || old.h == all.h;
                let wide = if full { most } else { same.min(most) };
                let round = |n: f64, all: u32| n.round().clamp(1., f64::from(all));
                let (w, h) = (round(wide, all.w), round(wide / ratio, all.h));
                let middle = |at: u32, len: u32| f64::from(at) + f64::from(len) / 2.;
                let mut mid = (middle(old.x, old.w), middle(old.y, old.h));
                if self.document && old == all {
                    // Only a part of a long page is in view.
                    let seen = self.to_source(layout.image, layout.view.mid());
                    mid = (f64::from(seen.0), f64::from(seen.1));
                }
                let start = |mid: f64, size: f64, all: u32| {
                    (mid - size / 2.).round().clamp(0., f64::from(all) - size) as u32
                };
                self.edit.crop = Area {
                    x: start(mid.0, w, all.w),
                    y: start(mid.1, h, all.h),
                    w: w as u32,
                    h: h as u32,
                };
            }
        }
        self.remember(before);
        self.snap();
    }

    /// See how the picture lies now. A long page is a wide strip once it is
    /// turned.
    pub fn lie(&mut self) {
        let full = self.full();
        self.document = self.fps == 0 && self.tools && super::long(full.w, full.h);
        self.offset = 0.;
    }

    /// The crop while one of its sides moves, or a new one from `start`.
    pub(super) fn reframe(
        &self,
        old: Area,
        edge: Option<(i8, i8)>,
        (start, to): (super::Point, super::Point),
        regular: bool,
        center: bool,
    ) -> Area {
        let whole = self.full();
        let all = (f64::from(whole.w), f64::from(whole.h));
        let inside = |p: super::Point| {
            (
                f64::from(p.0.round()).clamp(0., all.0),
                f64::from(p.1.round()).clamp(0., all.1),
            )
        };
        let shape = self.shape.map(|(w, h)| f64::from(w) / f64::from(h));
        let Some(edge) = edge else {
            let ratio = shape.or(regular.then_some(1.));
            let drawn = grow(inside(start), inside(to), all, ratio, center);
            return area(drawn, whole);
        };
        let held = self.shape.is_some_and(|s| matches(old, s));
        let ratio = shape
            .filter(|_| held)
            .or_else(|| regular.then(|| f64::from(old.w) / f64::from(old.h)));
        let old = [old.x, old.y, old.w, old.h].map(f64::from);
        area(stretch(old, edge, inside(to), all, ratio, center), whole)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use snipbara_engine::{AudioSources, media::Edit};

    const ALL: Area = Area {
        x: 0,
        y: 0,
        w: 400,
        h: 100,
    };

    fn editor() -> (Editor, Layout) {
        let ed = Editor::new(Edit::new(ALL, 1), 0, AudioSources::default());
        let mut ed = ed.marking(super::super::Style::default(), false);
        ed.lie();
        let layout = ed.layout((900., 600.));
        (ed, layout)
    }

    #[test]
    fn esc_takes_back_a_turn_along_with_the_crop() {
        let (mut ed, layout) = editor();
        ed.fit(Fit::Open, layout);
        ed.fit(Fit::Shape(1, 1), layout);
        ed.fit(Fit::Turn(Turn::RIGHT), layout);
        assert_eq!((ed.full().w, ed.full().h), (100, 400));
        ed.uncrop();
        assert_eq!(ed.edit, Edit::new(ALL, 1));
        assert!(!ed.can_undo());
        // What happened in between stays.
        ed.fit(Fit::Open, layout);
        ed.fit(Fit::Turn(Turn::RIGHT), layout);
        ed.look(super::super::backdrop::Look::Colors(0));
        ed.uncrop();
        assert!(ed.edit.turn().none() && ed.edit.backdrop.is_some());
        assert_eq!(ed.edit.crop, ALL);
    }

    #[test]
    fn undo_turns_back() {
        let (mut ed, layout) = editor();
        assert!(ed.document);
        ed.fit(Fit::Turn(Turn::LEFT), layout);
        ed.fit(Fit::Turn(Turn::ACROSS), layout);
        assert_eq!(ed.edit.crop, ed.full());
        ed.undo(false);
        ed.undo(false);
        assert_eq!((ed.full(), ed.edit.crop), (ALL, ALL));
        assert!(ed.edit.turn().none());
    }
}
