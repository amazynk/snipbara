//! What hides something on an added picture belongs to that picture, so it has
//! to go wherever the picture goes. When in doubt, it covers both places.
use super::{Bounds, Kind, Markup, Point, Step};
use std::{ops::Range, sync::Arc};

fn touch(a: Bounds, b: Bounds) -> bool {
    a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3]
}

/// Half a pixel of rounding doesn't count.
fn inside(outer: Bounds, inner: Bounds) -> bool {
    outer[0] - 0.5 <= inner[0]
        && outer[1] - 0.5 <= inner[1]
        && inner[2] <= outer[2] + 0.5
        && inner[3] <= outer[3] + 0.5
}

fn meet(a: Option<&Range<u64>>, b: Option<&Range<u64>>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => a.start < b.end && b.start < a.end,
        _ => true,
    }
}

impl Markup {
    /// Where it is at a moment.
    fn place(&self, tick: u64) -> Bounds {
        let ([l, t, r, b], (x, y)) = (self.outline(), self.offset(tick));
        [l + x, t + y, r + x, b + y]
    }

    /// Whether this picture is there for as long as `mark` hides something.
    fn lasts(&self, mark: &Markup) -> bool {
        match (&self.span, &mark.span) {
            (None, _) => true,
            (Some(_), None) => false,
            (Some(a), Some(b)) => a.start <= b.start && b.end <= a.end,
        }
    }

    /// The same part of a picture after that changed from `from` to `to`.
    fn along(&self, from: &Markup, to: &Markup, tick: u64) -> Self {
        let (a, b) = (from.place(tick), to.place(tick));
        let by = (b[2] - b[0]) / (a[2] - a[0]).max(0.01);
        let (x, y) = self.offset(tick);
        let map = |p: &Point| {
            let p = (p.0 + x - a[0], p.1 + y - a[1]);
            (p.0 * by + b[0], p.1 * by + b[1])
        };
        let mut mark = self.clone();
        // Larger letters need a stronger blur.
        mark.size = (self.size * by.max(1.)).min(500.);
        if from.path == to.path {
            let scale = |v: i32| (v as f32 * by).round() as i32;
            let steps = self.path.iter().map(|s| Step {
                dx: scale(s.dx),
                dy: scale(s.dy),
                ..*s
            });
            mark.path = steps.collect();
        } else {
            mark.path = to.path.clone();
        }
        let (x, y) = mark.offset(tick);
        let points = self.points.iter().map(map);
        mark.points = points.map(|p| (p.0 - x, p.1 - y)).collect();
        if let (Some(a), Some(b), Some(own)) = (&from.span, &to.span, &self.span)
            && a != b
        {
            let shift = |tick: u64| (tick + b.start).saturating_sub(a.start);
            let start = if own.start <= a.start {
                b.start
            } else {
                shift(own.start).clamp(b.start, b.end - 1)
            };
            let end = if own.end >= a.end {
                b.end
            } else {
                shift(own.end).clamp(start + 1, b.end)
            };
            mark.span = Some(start..end);
        } else if to.span.is_none() && from.span.is_some() {
            mark.span = None;
        }
        mark.tie = to.tie;
        mark.label = Arc::default();
        mark
    }
}

/// Whether `mark` hides something on the picture at `index`, which lies below.
fn covers(marks: &[Markup], index: usize, other: usize, tick: u64) -> bool {
    let (picture, mark) = (&marks[index], &marks[other]);
    mark.kind.hides()
        && (picture.tie.is_some() && mark.tie == picture.tie
            || other > index
                && meet(picture.span.as_ref(), mark.span.as_ref())
                && touch(picture.place(tick), mark.place(tick)))
}

/// A number for a picture that no other one has.
pub fn number(marks: &[Markup]) -> u32 {
    marks
        .iter()
        .filter_map(|m| m.tie)
        .max()
        .map_or(1, |n| n + 1)
}

/// Decide which picture a box or a blur belongs to, after it was drawn or
/// moved.
pub fn tie(marks: &mut [Markup], index: usize, tick: u64) {
    let Some(mark) = marks.get(index).filter(|m| m.kind.hides()) else {
        return;
    };
    let place = mark.place(tick);
    let mut below = marks[..index]
        .iter()
        .rev()
        .filter(|m| m.kind == Kind::Picture && touch(m.place(tick), place));
    let top = below.next();
    let tie = top
        .filter(|m| inside(m.place(tick), place) && m.lasts(mark) && m.path == mark.path)
        // It could be meant for the one below as well.
        .filter(|_| below.next().is_none())
        .and_then(|m| m.tie);
    marks[index].tie = tie;
}

/// The marks after the one at `index` turned into `to`.
pub fn carry(marks: &[Markup], index: usize, to: Markup, tick: u64) -> Vec<Markup> {
    let from = &marks[index];
    let mut out = Vec::with_capacity(marks.len());
    let picture = to.kind == Kind::Picture && *from != to;
    for (i, mark) in marks.iter().enumerate() {
        if i == index {
            out.push(to.clone());
            continue;
        }
        let covers = picture && covers(marks, index, i, tick);
        let own = covers && from.tie.is_some() && mark.tie == from.tie;
        if !own {
            out.push(mark.clone());
        }
        if covers {
            out.push(mark.along(from, &to, tick));
        }
    }
    out
}

/// Leave the mark at `index` as it is and put `to` in front of it.
pub fn copy(marks: &[Markup], index: usize, mut to: Markup, tick: u64) -> Vec<Markup> {
    let from = &marks[index];
    let picture = to.kind == Kind::Picture;
    if picture {
        to.tie = Some(number(marks));
    }
    let mut out = Vec::with_capacity(marks.len() + 1);
    for (i, mark) in marks.iter().enumerate() {
        out.push(mark.clone());
        if i == index {
            out.push(to.clone());
        } else if picture && covers(marks, index, i, tick) {
            out.push(mark.along(from, &to, tick));
        }
    }
    out
}

/// Take a mark away, with everything that only belonged to it.
pub fn remove(marks: &[Markup], index: usize) -> Vec<Markup> {
    let gone = &marks[index];
    let tied = |m: &Markup| gone.kind == Kind::Picture && gone.tie.is_some() && m.tie == gone.tie;
    let rest = marks.iter().enumerate();
    rest.filter(|(i, m)| *i != index && !tied(m))
        .map(|(_, m)| m.clone())
        .collect()
}

/// In front of the other marks, or behind them.
pub fn restack(marks: &[Markup], index: usize, front: bool, tick: u64) -> (Vec<Markup>, usize) {
    let mark = &marks[index];
    let picture = mark.kind == Kind::Picture;
    let goes = |i: usize| i == index || picture && front && covers(marks, index, i, tick);
    let (moved, rest): (Vec<_>, Vec<_>) = (0..marks.len()).partition(|i| goes(*i));
    // Behind a picture a box would no longer hide anything on it.
    let order: Vec<usize> = match front {
        true => rest.into_iter().chain(moved).collect(),
        false if mark.kind.hides() => (0..marks.len()).collect(),
        false => moved.into_iter().chain(rest).collect(),
    };
    let at = order.iter().position(|i| *i == index).unwrap_or(index);
    (order.iter().map(|i| marks[*i].clone()).collect(), at)
}

#[test]
fn what_hides_something_on_a_picture_stays_on_it() {
    use crate::frame::{Area, Frame};
    let mark = |kind, x, y, w, h| Markup::covering(kind, Area { x, y, w, h }, 4.);
    let white = |w: u32, h: u32| Frame::from_bgra(w, h, vec![255; (w * h * 4) as usize]).unwrap();
    let on = Area::full(400, 400);
    let mut picture = Markup::inset(super::Inset::new(&white(100, 100)), on, 4.);
    picture.tie = Some(1);
    let [l, t, r, b] = picture.outline().map(|v| v as u32);
    let mut marks = vec![
        // On the capture, before the picture came.
        mark(Kind::Redact, l + 40, t + 40, 20, 20),
        picture.clone(),
        // On the picture, and over its edge.
        mark(Kind::Redact, l + 5, t + 5, 20, 20),
        mark(Kind::Redact, r - 10, b - 10, 30, 30),
    ];
    tie(&mut marks, 2, 0);
    tie(&mut marks, 3, 0);
    assert_eq!((marks[2].tie, marks[3].tie), (Some(1), None));
    let mut to = picture.clone();
    to.shift(-200., 100.);
    let moved = carry(&marks, 1, to.clone(), 0);
    assert_eq!(moved.len(), 5);
    assert!(moved[0] == marks[0] && moved[3] == marks[3]);
    let [x, y, ..] = moved[2].outline();
    assert_eq!((x, y), (l as f32 - 195., t as f32 + 105.));
    assert_eq!(moved[4].tie, Some(1));
    // Moved over a box that hides something else, it must not take that away.
    let away = carry(&moved, 1, picture, 0);
    assert!(away.contains(&moved[0]) && away.contains(&moved[3]));
    // Both copies are covered.
    let both = copy(&marks, 1, to, 0);
    assert_eq!(both.iter().filter(|m| m.kind.hides()).count(), 5);
    assert_eq!(remove(&marks, 1).len(), 2);
}
