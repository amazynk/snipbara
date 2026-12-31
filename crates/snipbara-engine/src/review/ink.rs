use super::{Area, Mark, Point};
use crate::Original;
use crate::{markup::Markup, media::Edit};
use anyhow::Result;
use std::sync::Arc;

/// A white rim keeps the red visible on any background.
const LAYERS: [(f32, u32); 2] = [(0.75, 0xffffffff), (0., 0xf42d51ff)];

impl Mark {
    pub fn has_ink(&self) -> bool {
        !self.strokes.is_empty()
    }

    pub fn undo(&mut self) {
        Arc::make_mut(&mut self.strokes).pop();
        self.rebuild_bounds();
    }

    pub fn begin_stroke(&mut self, point: Point) {
        Arc::make_mut(&mut self.strokes).push(vec![point]);
        include(&mut self.bounds, point);
    }

    pub fn extend_stroke(&mut self, point: Point) -> bool {
        let Some(stroke) = Arc::make_mut(&mut self.strokes).last_mut() else {
            return false;
        };
        if stroke
            .last()
            .is_some_and(|p| (point.0 - p.0).hypot(point.1 - p.1) < 0.75)
        {
            return false;
        }
        stroke.push(point);
        include(&mut self.bounds, point);
        true
    }

    pub(super) fn rebuild_bounds(&mut self) {
        self.bounds = None;
        for &p in self.strokes.iter().flatten() {
            include(&mut self.bounds, p);
        }
    }

    // Use the cached bounds for the common full-frame case. For a partial
    // crop, clip individual paths so gaps between strokes never become ink.
    pub(super) fn target(&self, crop: Area) -> Option<Area> {
        let a = self.bounds?;
        let right = crop.x + crop.w;
        let bottom = crop.y + crop.h;
        if a.x >= right || a.y >= bottom || a.x + a.w <= crop.x || a.y + a.h <= crop.y {
            return None;
        }
        let mut bounds = None;
        if a.x >= crop.x && a.y >= crop.y && a.x + a.w <= right && a.y + a.h <= bottom {
            bounds = Some(a);
        } else {
            for stroke in self.strokes.iter() {
                if let &[p] = stroke.as_slice()
                    && clip(p, p, crop).is_some()
                {
                    include(&mut bounds, p);
                }
                for line in stroke.windows(2) {
                    if let Some((start, end)) = clip(line[0], line[1], crop) {
                        include(&mut bounds, start);
                        include(&mut bounds, end);
                    }
                }
            }
        }
        bounds.map(|b| Area {
            x: b.x - crop.x,
            y: b.y - crop.y,
            ..b
        })
    }

    // Preview and export share source-pixel geometry, including single-click pins.
    pub fn ink(&self, size: Area, mut draw: impl FnMut(Point, Point, f32, u32)) {
        let width = Self::width(size);
        for (extra, color) in LAYERS {
            for stroke in self.strokes.iter() {
                if let [p] = stroke.as_slice() {
                    draw(*p, *p, width * (3.5 + extra), color);
                }
                for line in stroke.windows(2) {
                    draw(line[0], line[1], width * (1. + extra), color);
                }
            }
        }
    }

    /// Exported ink uses the painter of the editor, with the same widths as
    /// the live preview above.
    pub(super) fn render(&self, frame: Original) -> Result<Original> {
        let mut pens = vec![];
        for (extra, color) in LAYERS {
            for stroke in self.strokes.iter() {
                let factor = if stroke.len() == 1 { 3.5 } else { 1. };
                let width = Self::width(frame.rect()) * (factor + extra);
                pens.push(Markup::ink(stroke, color, width));
            }
        }
        let mut edit = Edit::new(frame.rect(), 1);
        edit.set_marks(pens);
        // The edit of the recording comes after the ink.
        edit.render_owned(frame, 0).map(Original::from)
    }

    fn width(size: Area) -> f32 {
        (size.w.max(size.h) as f32 / 280.).clamp(3., 18.)
    }
}

fn include(bounds: &mut Option<Area>, (x, y): Point) {
    let (x, y) = (x as u32, y as u32);
    let b = bounds.get_or_insert(Area { x, y, w: 1, h: 1 });
    let right = (b.x + b.w).max(x + 1);
    let bottom = (b.y + b.h).max(y + 1);
    b.x = b.x.min(x);
    b.y = b.y.min(y);
    b.w = right - b.x;
    b.h = bottom - b.y;
}

// Intersect the segment parameter with each axis of a half-open pixel
// rectangle. A long stroke can cross the crop with both endpoints outside.
fn clip(a: Point, b: Point, crop: Area) -> Option<(Point, Point)> {
    let (mut lo, mut hi) = (0.0_f64, 1.0_f64);
    let left = crop.x as f32;
    let top = crop.y as f32;
    let right = ((crop.x + crop.w) as f32).next_down();
    let bottom = ((crop.y + crop.h) as f32).next_down();
    for (start, end, min, max) in [(a.0, b.0, left, right), (a.1, b.1, top, bottom)] {
        if start == end {
            if !(min..=max).contains(&start) {
                return None;
            }
            continue;
        }
        let from = f64::from(start);
        let delta = f64::from(end) - from;
        let u = (f64::from(min) - from) / delta;
        let v = (f64::from(max) - from) / delta;
        lo = lo.max(u.min(v));
        hi = hi.min(u.max(v));
        if lo > hi {
            return None;
        }
    }
    let at = |t: f64| {
        (
            (a.0 + (b.0 - a.0) * t as f32).clamp(left, right),
            (a.1 + (b.1 - a.1) * t as f32).clamp(top, bottom),
        )
    };
    Some((at(lo), at(hi)))
}
