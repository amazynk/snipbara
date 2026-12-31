//! Arrows, labels and other drawings on a capture. The preview and every
//! export call the same painter, so a saved file matches the screen exactly.
//! Points are in source pixels and times in source ticks.
mod field;
mod paint;
mod text;
pub mod tie;

use crate::{
    Turn,
    frame::{Area, Frame},
    kept::Kept,
};
use field::{Bounds, Field};
pub(crate) use paint::{Scene, damage};
use serde::{Deserialize, Serialize};
use std::{
    ops::Range,
    sync::{Arc, OnceLock},
};
use text::Typeset;

pub type Point = (f32, f32);

/// Another picture that lies on the capture.
pub type Inset = Kept<2560, true>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    /// Solid black. Painted before anything else reads the picture.
    Redact,
    Arrow,
    /// A thin line with an open head.
    Thin,
    /// A head at each end.
    Span,
    Line,
    Rectangle,
    Ellipse,
    Pen,
    Highlight,
    Spotlight,
    /// Softens detail. A redaction is the safe choice for private text.
    Blur,
    Pixelate,
    /// A round glass over the middle of what it shows larger.
    Magnify,
    /// The same with corners, for a line of text or a whole button. A kind of
    /// its own, so an older version doesn't draw a round one instead.
    Enlarge,
    /// Another picture. It lies right on the capture, so whatever hides or
    /// marks something works on it too.
    Picture,
    Step,
    Text,
}
use Kind::*;

impl Kind {
    /// Defined by two opposite corners.
    pub const fn boxed(self) -> bool {
        matches!(
            self,
            Redact
                | Rectangle
                | Ellipse
                | Spotlight
                | Blur
                | Pixelate
                | Magnify
                | Enlarge
                | Picture
        )
    }
    /// Shows what is under it larger.
    pub const fn magnifies(self) -> bool {
        matches!(self, Magnify | Enlarge)
    }
    /// Defined by its two ends, and by a bend for some.
    pub const fn straight(self) -> bool {
        matches!(self, Arrow | Thin | Span | Line | Highlight)
    }
    /// Can curve through a third point.
    pub const fn bends(self) -> bool {
        matches!(self, Arrow | Thin | Span | Line)
    }
    pub const fn colored(self) -> bool {
        !matches!(
            self,
            Redact | Spotlight | Blur | Pixelate | Magnify | Enlarge | Picture
        )
    }
    /// Has a line width or another size to choose.
    pub const fn weighted(self) -> bool {
        !matches!(self, Redact | Magnify | Enlarge | Picture)
    }
    /// Keeps something from being read.
    pub const fn hides(self) -> bool {
        matches!(self, Redact | Blur | Pixelate)
    }
    pub const fn fillable(self) -> bool {
        matches!(self, Rectangle | Ellipse | Text)
    }
}

/// From this tick on a mark sits this far from where it was drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Step {
    pub tick: u64,
    pub dx: i32,
    pub dy: i32,
}

// An older version must refuse a file with a field it would not draw.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Markup {
    kind: Kind,
    points: Arc<[Point]>,
    color: u32,
    size: f32,
    filled: bool,
    text: Arc<str>,
    /// Where text continues in another row, in source pixels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    wide: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    picture: Option<Inset>,
    /// The number of a picture, and of what belongs to it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tie: Option<u32>,
    /// Source ticks while it shows. Nothing means the whole recording.
    span: Option<Range<u64>>,
    /// Where it goes to stay on moving content.
    path: Arc<[Step]>,
    #[serde(skip)]
    label: Arc<OnceLock<Typeset>>,
    /// The picture at the size it has here.
    #[serde(skip)]
    fitted: Arc<OnceLock<Frame>>,
}

impl PartialEq for Markup {
    fn eq(&self, other: &Self) -> bool {
        self.kind == other.kind
            && self.color == other.color
            && self.size == other.size
            && self.filled == other.filled
            && self.span == other.span
            && self.text == other.text
            && self.wide == other.wide
            && self.picture == other.picture
            && self.tie == other.tie
            && self.points == other.points
            && self.path == other.path
    }
}

/// A line width that suits a capture of this size.
pub fn unit(source: Area) -> f32 {
    // A long page is read at its width, whatever its height.
    let span = source.w.max(source.h.min(source.w * 8 / 5));
    (span as f32 / 320.).clamp(3., 14.)
}

fn luma(b: u8, g: u8, r: u8) -> f32 {
    (0.114 * f32::from(b) + 0.587 * f32::from(g) + 0.299 * f32::from(r)) / 255.
}

/// Black or white, whichever reads better on `color`.
fn contrast(color: u32) -> u32 {
    let [r, g, b, _] = color.to_be_bytes();
    if luma(b, g, r) > 0.62 {
        0x14202aff
    } else {
        0xffffffff
    }
}

impl Markup {
    pub fn new(kind: Kind, at: Point, color: u32, size: f32) -> Self {
        let points: &[Point] = if kind.boxed() || kind.straight() {
            &[at, at]
        } else {
            &[at]
        };
        Self {
            kind,
            points: points.into(),
            color,
            size,
            filled: kind == Text,
            text: "".into(),
            wide: None,
            picture: None,
            tie: None,
            span: None,
            path: Arc::default(),
            label: Arc::default(),
            fitted: Arc::default(),
        }
    }

    /// Lay a picture on this part of the capture, a third as wide and near
    /// its upper right corner. `tie::number` has a number for it.
    pub fn inset(picture: Inset, on: Area, size: f32) -> Self {
        let (w, h) = (on.w as f32, on.h as f32);
        let frame = picture.frame();
        let ratio = frame.w as f32 / frame.h as f32;
        let wide = (w * 0.34).min(h * 0.84 * ratio);
        let at = (on.x as f32 + w * 0.94 - wide, on.y as f32 + h * 0.08);
        Self {
            points: [at, (at.0 + wide, at.1 + wide / ratio)].into(),
            picture: Some(picture),
            ..Self::new(Picture, at, 0x000000ff, size)
        }
    }

    pub fn set_tie(&mut self, number: Option<u32>) {
        self.tie = number;
    }

    /// Lay a picture on exactly this area.
    pub(crate) fn fit(&mut self, area: Area) {
        *self = Self {
            points: Self::covering(self.kind, area, 1.).points,
            fitted: Arc::default(),
            ..self.clone()
        };
    }

    pub fn picture(&self) -> Option<&Inset> {
        self.picture.as_ref()
    }

    /// Whole pixels keep a picture sharp. Left, top, width and height.
    fn seat(&self) -> (f32, f32, f32, f32) {
        let ((x, y), half) = self.corners();
        let side = |half: f32| (half * 2.).round().max(1.);
        let (left, top) = ((x - half.0).round(), (y - half.1).round());
        (left, top, side(half.0), side(half.1))
    }

    fn fitted(&self) -> Option<&Frame> {
        let frame = self.picture.as_ref()?.frame();
        Some(self.fitted.get_or_init(|| {
            let (.., w, h) = self.seat();
            let (w, h) = (w as u32, h as u32);
            if w <= frame.w && h <= frame.h {
                frame.resize(w, h)
            } else {
                let whole = [0., 0., f64::from(frame.w), f64::from(frame.h)];
                frame.sample(whole, w, h)
            }
        }))
    }

    /// A box or a line between these two points.
    pub(crate) fn between(kind: Kind, ends: [Point; 2], color: u32, size: f32) -> Self {
        Self {
            points: ends.into(),
            ..Self::new(kind, ends[0], color, size)
        }
    }

    /// Cover these pixels.
    pub fn redaction(area: Area) -> Self {
        Self::covering(Redact, area, 4.)
    }

    /// A box of this kind around these pixels.
    pub fn covering(kind: Kind, area: Area, size: f32) -> Self {
        let (x, y) = (area.x as f32, area.y as f32);
        let ends = [(x, y), (x + area.w as f32, y + area.h as f32)];
        Self::between(kind, ends, 0x000000ff, size)
    }

    /// A dark label centered at the bottom of this part of the picture. Long
    /// text continues in another row.
    pub(crate) fn caption(text: &str, [x, y, w, h]: [f64; 4]) -> Self {
        let size = unit(Area::full(w as u32, h as u32)) * 1.25;
        let mut mark = Self::new(Text, (0., 0.), 0x1e1f22ff, size);
        mark.set_text(text);
        let limit = w as f32 * 0.86;
        if mark.typeset().size.0 > limit {
            let rows = mark.typeset().wrap(text, limit);
            mark.set_text(&rows);
            let label = Typeset::new(&rows, size * 6.5, contrast(mark.color)).centered();
            mark.label = Arc::new(label.into());
        }
        let (wide, tall) = mark.typeset().size;
        let left = (x + w / 2.) as f32 - wide / 2.;
        let top = (y + h) as f32 - tall - size * 8.;
        // Whole pixels keep the letters sharp.
        mark.points = [(left.round(), top.round())].into();
        mark
    }

    /// A finished freehand stroke.
    pub fn ink(points: &[Point], color: u32, size: f32) -> Self {
        Self {
            points: points.into(),
            ..Self::new(Pen, (0., 0.), color, size)
        }
    }

    pub fn kind(&self) -> Kind {
        self.kind
    }
    pub(crate) fn points(&self) -> &[Point] {
        &self.points
    }
    pub fn color(&self) -> u32 {
        self.color
    }
    pub fn size(&self) -> f32 {
        self.size
    }
    pub fn filled(&self) -> bool {
        self.filled
    }
    pub fn text(&self) -> &str {
        &self.text
    }
    pub fn span(&self) -> Option<&Range<u64>> {
        self.span.as_ref()
    }
    pub fn follows(&self) -> bool {
        !self.path.is_empty()
    }
    pub fn set_path(&mut self, path: Vec<Step>) {
        self.path = path.into();
    }

    /// How far it has moved from where it was drawn.
    pub fn offset(&self, tick: u64) -> Point {
        let next = self.path.partition_point(|s| s.tick <= tick);
        self.path
            .get(next.saturating_sub(1))
            .map_or((0., 0.), |s| (s.dx as f32, s.dy as f32))
    }

    /// The mark in its place at a moment.
    pub fn at(&self, tick: u64) -> Self {
        let mut mark = self.clone();
        if self.follows() {
            let (dx, dy) = self.offset(tick);
            mark.shift(dx, dy);
            mark.path = Arc::default();
        }
        mark
    }

    /// Ticks at which its picture changes.
    pub(crate) fn changes(&self) -> impl Iterator<Item = u64> + '_ {
        self.span
            .iter()
            .flat_map(|s| [s.start, s.end])
            .chain(self.path.iter().map(|s| s.tick))
    }

    /// Pixels it covers at a moment, without its shadow.
    pub(crate) fn cover(&self, tick: u64, full: Area) -> Option<Area> {
        pixels(self.at(tick).outline(), full)
    }

    pub fn active(&self, tick: u64) -> bool {
        self.span.as_ref().is_none_or(|s| s.contains(&tick))
    }

    pub fn set_kind(&mut self, kind: Kind) {
        self.kind = kind;
        if kind == Magnify {
            let ((x, y), half) = self.corners();
            let r = half.0.min(half.1);
            self.points = [(x - r, y - r), (x + r, y + r)].into();
        }
    }
    pub fn set_color(&mut self, color: u32) {
        self.color = color;
        self.label = Arc::default();
    }
    pub fn set_size(&mut self, size: f32) {
        self.size = size;
        self.label = Arc::default();
    }
    pub fn set_filled(&mut self, filled: bool) {
        self.filled = filled;
        self.label = Arc::default();
    }
    pub fn set_text(&mut self, text: &str) {
        self.text = text.into();
        self.label = Arc::default();
    }
    /// Continue in another row where the text gets wider than this.
    pub fn set_wide(&mut self, wide: Option<f32>) {
        self.wide = wide;
        self.label = Arc::default();
    }
    pub fn wide(&self) -> Option<f32> {
        self.wide
    }
    /// The limit follows the longest row. Without any break there is none.
    pub fn settle(&mut self) {
        if self.wide.is_some() {
            let rows = |t: &Typeset| t.stops.last().map_or(0, |s| s.row);
            let breaks = self.text.matches('\n').count();
            let set = self.typeset();
            let wide = (rows(set) > breaks).then_some(set.size.0);
            self.set_wide(wide);
        }
    }
    pub fn set_span(&mut self, span: Option<Range<u64>>) {
        self.span = span;
    }

    pub fn shift(&mut self, dx: f32, dy: f32) {
        self.points = self.points.iter().map(|p| (p.0 + dx, p.1 + dy)).collect();
    }

    /// The same mark after the picture under it was turned. Words stay
    /// readable, around the same middle.
    pub(crate) fn turned(&self, by: Turn, size: (u32, u32)) -> Self {
        let mut mark = self.clone();
        if self.kind == Text {
            let [l, t, r, b] = self.outline();
            let middle = ((l + r) / 2., (t + b) / 2.);
            let to = by.point(middle, size);
            mark.shift(to.0 - middle.0, to.1 - middle.1);
            return mark;
        }
        let points = self.points.iter().map(|p| by.point(*p, size));
        mark.points = points.collect();
        if let [a, b] = mark.points[..]
            && self.kind.boxed()
        {
            let least = (a.0.min(b.0), a.1.min(b.1));
            mark.points = [least, (a.0.max(b.0), a.1.max(b.1))].into();
        }
        if let Some(picture) = &self.picture {
            // What hides something on it lies in the same place then.
            mark.picture = Some(Inset::new(&by.frame(picture.frame())));
            mark.fitted = Arc::default();
        }
        mark
    }

    /// Safe to draw after reading it from a file.
    pub(crate) fn valid(&self, frames: u64) -> bool {
        let count = self.points.len();
        let shape = if self.kind.boxed() || self.kind.straight() {
            count == 2 || count == 3 && self.kind.bends()
        } else if self.kind == Pen {
            (1..=100_000).contains(&count)
        } else {
            count == 1
        };
        shape
            && self.picture.is_some() == (self.kind == Picture)
            && (0.1..=500.).contains(&self.size)
            && self.text.chars().count() <= 1000
            && self.wide.is_none_or(|w| (1. ..100_000.).contains(&w))
            && self
                .points
                .iter()
                .all(|p| p.0.abs() < 100_000. && p.1.abs() < 100_000.)
            && self
                .span
                .as_ref()
                .is_none_or(|s| s.start < s.end && s.end <= frames)
            && self.path.is_sorted_by(|a, b| a.tick < b.tick)
            && self
                .path
                .iter()
                .all(|s| s.dx.abs() < 100_000 && s.dy.abs() < 100_000)
    }

    /// For a smaller copy of the picture, shown at every moment.
    pub(crate) fn scaled(&self, (x, y): (f32, f32)) -> Self {
        let mut points = self.points.to_vec();
        if self.kind == Redact {
            // Each pixel of the small picture is a mix of several. The ones at
            // the edge must not let anything through.
            let [l, t, r, b] = self.outline();
            points = vec![(l.floor(), t.floor()), (r.ceil(), b.ceil())];
        }
        Self {
            points: points.iter().map(|p| (p.0 * x, p.1 * y)).collect(),
            size: self.size * x,
            wide: self.wide.map(|w| w * x),
            span: None,
            path: Arc::default(),
            label: Arc::default(),
            fitted: Arc::default(),
            ..self.clone()
        }
    }

    /// Continue a freehand stroke. Reports whether it changed.
    pub fn extend(&mut self, p: Point) -> bool {
        let last = self.points[self.points.len() - 1];
        if (p.0 - last.0).hypot(p.1 - last.1) < (self.size * 0.6).max(1.5) {
            return false;
        }
        self.points = self.points.iter().copied().chain([p]).collect();
        true
    }

    /// Points that can be dragged, in source pixels.
    pub fn handles(&self) -> Vec<Point> {
        match self.points[..] {
            [a, b] if self.kind.boxed() => vec![a, (b.0, a.1), b, (a.0, b.1)],
            [a, b] if self.kind.bends() => vec![a, b, ((a.0 + b.0) / 2., (a.1 + b.1) / 2.)],
            [a, bend, b] if self.kind.bends() => vec![a, b, bend],
            [a, b] if self.kind.straight() => vec![a, b],
            // The corners change the size, the sides where it breaks.
            [_] if self.kind == Text => {
                let [l, t, r, b] = self.outline();
                let mid = (t + b) / 2.;
                vec![(l, t), (r, t), (r, b), (l, b), (r, mid), (l, mid)]
            }
            _ => vec![],
        }
    }

    pub fn bent(&self) -> bool {
        self.kind.bends() && self.points.len() == 3
    }

    /// Curve through this point, or go straight if it is nearly on the line.
    /// `even` keeps both halves alike.
    fn bend(&mut self, (a, b): (Point, Point), mut to: Point, even: bool) {
        let mid = ((a.0 + b.0) / 2., (a.1 + b.1) / 2.);
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let length = dx.hypot(dy).max(0.01);
        let (ux, uy) = (-dy / length, dx / length);
        let away = (to.0 - mid.0) * ux + (to.1 - mid.1) * uy;
        if even {
            to = (mid.0 + ux * away, mid.1 + uy * away);
        }
        self.points = if away.abs() < self.size.max(2.) {
            [a, b].into()
        } else {
            [a, to, b].into()
        };
    }

    /// `regular` snaps lines to 45° and boxes to squares.
    pub fn drag(&mut self, handle: usize, to: Point, regular: bool) {
        if self.kind == Text {
            return self.drag_text(handle, to);
        }
        let (mut a, bend, mut b) = match self.points[..] {
            [a, b] => (a, None, b),
            [a, bend, b] if self.kind.bends() => (a, Some(bend), b),
            _ => return,
        };
        if self.kind.bends() && handle == 2 {
            return self.bend((a, b), to, regular);
        }
        let before = (a, b);
        if self.kind.boxed() {
            let fixed = [b, (a.0, b.1), a, (b.0, a.1)][handle];
            let (mut dx, mut dy) = (to.0 - fixed.0, to.1 - fixed.1);
            if regular || self.kind == Magnify {
                let side = dx.abs().max(dy.abs());
                (dx, dy) = (side.copysign(dx), side.copysign(dy));
            }
            if let Some(picture) = &self.picture {
                let frame = picture.frame();
                let ratio = frame.w as f32 / frame.h as f32;
                let wide = dx.abs().max(dy.abs() * ratio).max(8.);
                (dx, dy) = (wide.copysign(dx), (wide / ratio).copysign(dy));
                self.fitted = Arc::default();
            }
            let to = (fixed.0 + dx, fixed.1 + dy);
            match handle {
                0 => a = to,
                1 => (b.0, a.1) = to,
                2 => b = to,
                _ => (a.0, b.1) = to,
            }
        } else {
            let fixed = if handle == 0 { b } else { a };
            let (dx, dy) = (to.0 - fixed.0, to.1 - fixed.1);
            let to = if regular {
                let step = std::f32::consts::FRAC_PI_4;
                let (sin, cos) = ((dy.atan2(dx) / step).round() * step).sin_cos();
                let length = dx * cos + dy * sin;
                (fixed.0 + cos * length, fixed.1 + sin * length)
            } else if self.kind == Highlight && dy.abs() < dx.abs() * 0.15 {
                // Text is nearly always level.
                (to.0, fixed.1)
            } else {
                to
            };
            if handle == 0 {
                a = to;
            } else {
                b = to;
            }
        }
        self.points = [a, b].into();
        if let Some(p) = bend {
            // Turn and stretch the curve along with its ends.
            let from = (before.1.0 - before.0.0, before.1.1 - before.0.1);
            let to = (b.0 - a.0, b.1 - a.1);
            let square = (from.0 * from.0 + from.1 * from.1).max(0.01);
            let turn = (
                (to.0 * from.0 + to.1 * from.1) / square,
                (to.1 * from.0 - to.0 * from.1) / square,
            );
            let (x, y) = (p.0 - before.0.0, p.1 - before.0.1);
            let p = (a.0 + x * turn.0 - y * turn.1, a.1 + x * turn.1 + y * turn.0);
            self.points = [a, p, b].into();
        }
    }

    /// The opposite corner or side stays where it is.
    fn drag_text(&mut self, handle: usize, to: Point) {
        let Some(&at) = self.handles().get(handle) else {
            return;
        };
        let [l, t, r, b] = self.outline();
        let (w, h) = (r - l, b - t);
        let (dx, dy) = (to.0 - at.0, to.1 - at.1);
        let (left, top) = (matches!(handle, 0 | 3 | 5), matches!(handle, 0 | 1));
        if handle < 4 {
            let (dx, dy) = (if left { -dx } else { dx }, if top { -dy } else { dy });
            let by = 1. + (dx * w + dy * h) / (w * w + h * h);
            let size = (self.size * by).clamp(1.2, 90.);
            self.wide = self.wide.map(|wide| wide * size / self.size);
            self.set_size(size);
        } else {
            let wide = self.typeset().size.0 + if left { -dx } else { dx };
            self.set_wide(Some(wide.max(self.size * 10.)));
        }
        let [l2, t2, r2, b2] = self.outline();
        self.shift(
            if left { r - r2 } else { l - l2 },
            if top { b - b2 } else { t - t2 },
        );
    }

    /// Too small to be meant as a drawing.
    pub fn trivial(&self) -> bool {
        match self.points[..] {
            [a, b] if self.kind.boxed() => {
                (a.0 - b.0).abs() < self.size.max(3.) || (a.1 - b.1).abs() < self.size.max(3.)
            }
            [a, b] if self.kind.straight() => {
                (a.0 - b.0).hypot(a.1 - b.1) < (self.size * 2.).max(6.)
            }
            _ => self.kind == Text && self.text.trim().is_empty(),
        }
    }

    fn typeset(&self) -> &Typeset {
        self.label.get_or_init(|| {
            if self.kind == Step {
                let shrink = [1.3, 1.3, 1.05, 0.8][self.text.len().min(3)];
                Typeset::new(&self.text, self.radius() * shrink, contrast(self.color))
            } else {
                let color = if self.filled {
                    contrast(self.color)
                } else {
                    self.color
                };
                let mut text = Typeset::new(&self.text, self.size * 6.5, color);
                if let Some(wide) = self.wide.filter(|w| *w < text.size.0) {
                    let rows = text.flow(&self.text, wide);
                    text = Typeset::new(&rows, self.size * 6.5, color);
                }
                if !self.filled {
                    paint::shade(&mut text, self.size, contrast(self.color));
                }
                text
            }
        })
    }

    fn radius(&self) -> f32 {
        self.size * 3.4
    }

    fn corners(&self) -> (Point, Point) {
        let a = self.points[0];
        let b = self.points[self.points.len() - 1];
        let half = ((a.0 - b.0).abs() / 2., (a.1 - b.1).abs() / 2.);
        (((a.0 + b.0) / 2., (a.1 + b.1) / 2.), half)
    }

    /// Straight, or a curve through the bend.
    fn line(&self) -> Vec<Point> {
        match self.points[..] {
            [a, bend, b] => field::curve(a, bend, b),
            _ => self.points.to_vec(),
        }
    }

    fn field(&self) -> Field {
        let (a, b) = (self.points[0], self.points[self.points.len() - 1]);
        let w = self.size;
        match self.kind {
            Arrow => field::arrow(&self.line(), w * 1.6),
            Thin => field::thin(&self.line(), w * 1.6),
            Span => field::span(&self.line(), w * 1.6),
            Line => Field::Path {
                points: self.line(),
                radius: w * 0.6,
            },
            Pen => Field::Path {
                points: field::smooth(&self.points),
                radius: w * 0.6,
            },
            Highlight => {
                let (dx, dy) = (b.0 - a.0, b.1 - a.1);
                let length = dx.hypot(dy).max(0.01);
                let round = w * 0.8;
                let side = w * 3.6 - round;
                let (ux, uy) = (dx / length, dy / length);
                let at = |p: Point, s: f32| (p.0 - uy * s, p.1 + ux * s);
                Field::Polygon {
                    points: vec![at(a, side), at(b, side), at(b, -side), at(a, -side)],
                    round,
                }
            }
            Rectangle | Ellipse => {
                let (mid, half) = self.corners();
                let half = (half.0.max(0.5), half.1.max(0.5));
                let shape = if self.kind == Ellipse {
                    Field::Ellipse { mid, radii: half }
                } else {
                    Field::Rect {
                        mid,
                        half,
                        round: (w * 1.5).min(half.0).min(half.1),
                    }
                };
                if self.filled {
                    shape
                } else {
                    Field::Ring {
                        shape: shape.into(),
                        half: w * 0.6,
                    }
                }
            }
            Redact | Spotlight | Blur | Pixelate => {
                let (mid, half) = self.corners();
                Field::Rect {
                    mid,
                    half,
                    round: if self.kind == Spotlight {
                        (w * 2.).min(half.0).min(half.1)
                    } else {
                        0.
                    },
                }
            }
            Enlarge => {
                let (mid, half) = self.corners();
                let round = (w * 2.).min(half.0).min(half.1);
                Field::Rect { mid, half, round }
            }
            Picture => {
                let (left, top, w, h) = self.seat();
                let half = (w / 2., h / 2.);
                Field::Rect {
                    mid: (left + half.0, top + half.1),
                    half,
                    round: (self.size * 1.8).min(half.0).min(half.1),
                }
            }
            Magnify => {
                let (mid, half) = self.corners();
                let r = half.0.min(half.1);
                Field::Ellipse { mid, radii: (r, r) }
            }
            Step => Field::Ellipse {
                mid: a,
                radii: (self.radius(), self.radius()),
            },
            Text => {
                let size = self.typeset().size;
                let half = ((size.0 / 2. + w * 2.).max(w * 3.), size.1 / 2. + w * 0.8);
                Field::Rect {
                    mid: (a.0 + size.0 / 2., a.1 + size.1 / 2.),
                    half,
                    round: (w * 1.8).min(half.1),
                }
            }
        }
    }

    /// Whether a click within `reach` source pixels lands on it.
    pub fn hit(&self, p: Point, reach: f32) -> bool {
        self.field().distance(p) <= reach
    }

    /// Left, top, right and bottom of the visible shape.
    pub fn outline(&self) -> [f32; 4] {
        self.field().bounds()
    }

    /// Every pixel it can change, including its shadow.
    fn reach(&self) -> Bounds {
        let [l, t, r, b] = self.field().bounds();
        // These two lie higher than a drawing.
        let high = self.kind.magnifies() || self.kind == Picture;
        let by = self.size * if high { 2.5 } else { 1.5 } + 2.;
        [l - by, t - by, r + by, b + by]
    }

    pub(crate) fn within(&self, full: Area) -> Option<Area> {
        pixels(self.reach(), full)
    }

    /// Top of the caret before byte `at` and its height, in source pixels.
    pub fn caret(&self, at: usize) -> (Point, f32) {
        let text = self.typeset();
        let stop = text.caret(at);
        let p = self.points[0];
        ((p.0 + stop.x, p.1 + stop.row as f32 * text.line), text.line)
    }

    /// The boxes around a part of the text, one for each row.
    pub fn highlight(&self, part: Range<usize>) -> Vec<[f32; 4]> {
        let text = self.typeset();
        let (x, y) = self.points[0];
        let row = |(from, to, row): (f32, f32, usize)| {
            let top = y + row as f32 * text.line;
            [x + from, top, x + to, top + text.line]
        };
        text.spans(part).into_iter().map(row).collect()
    }

    /// The caret position nearest to a click.
    pub fn text_index(&self, p: Point) -> usize {
        let at = self.points[0];
        self.typeset().index((p.0 - at.0, p.1 - at.1))
    }
}

fn pixels([l, t, r, b]: Bounds, full: Area) -> Option<Area> {
    let x = l.floor().max(full.x as f32) as u32;
    let y = t.floor().max(full.y as f32) as u32;
    let right = r.ceil().clamp(0., (full.x + full.w) as f32) as u32;
    let bottom = b.ceil().clamp(0., (full.y + full.h) as f32) as u32;
    (right > x && bottom > y).then(|| Area {
        x,
        y,
        w: right - x,
        h: bottom - y,
    })
}
