//! Shapes as signed distances in source pixels. Negative is inside. One
//! description gives edges, outlines, shadows and hit testing.
use super::Point;

#[derive(Clone, Debug)]
pub(super) enum Field {
    /// Joined segments with round ends.
    Path {
        points: Vec<Point>,
        radius: f32,
    },
    /// Joined segments that change their width along the way.
    Taper(Vec<(Point, f32)>),
    Polygon {
        points: Vec<Point>,
        round: f32,
    },
    Rect {
        mid: Point,
        half: Point,
        round: f32,
    },
    Ellipse {
        mid: Point,
        radii: Point,
    },
    Ring {
        shape: Box<Field>,
        half: f32,
    },
    Together(Vec<Field>),
    /// Everything except these shapes.
    Outside(Vec<Field>),
}
use Field::*;

/// Left, top, right and bottom.
pub(super) type Bounds = [f32; 4];

/// The distance to a segment and how far along it the nearest point is.
fn nearest((x, y): Point, a: Point, b: Point) -> (f32, f32) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let (px, py) = (x - a.0, y - a.1);
    let len = dx * dx + dy * dy;
    let t = if len > 0. {
        ((px * dx + py * dy) / len).clamp(0., 1.)
    } else {
        0.
    };
    ((px - dx * t).hypot(py - dy * t), t)
}

fn segment(p: Point, a: Point, b: Point) -> f32 {
    nearest(p, a, b).0
}

fn cone(p: Point, (a, from): (Point, f32), (b, to): (Point, f32)) -> f32 {
    let (distance, t) = nearest(p, a, b);
    distance - from - (to - from) * t
}

fn path(p: Point, points: &[Point]) -> f32 {
    match points {
        [] => f32::MAX,
        [only] => segment(p, *only, *only),
        _ => points
            .windows(2)
            .map(|s| segment(p, s[0], s[1]))
            .fold(f32::MAX, f32::min),
    }
}

impl Field {
    pub fn distance(&self, p: Point) -> f32 {
        match self {
            Path { points, radius } => path(p, points) - radius,
            Taper(points) => points
                .windows(2)
                .map(|s| cone(p, s[0], s[1]))
                .fold(f32::MAX, f32::min),
            Together(shapes) => shapes
                .iter()
                .map(|s| s.distance(p))
                .fold(f32::MAX, f32::min),
            Polygon { points, round } => {
                let mut inside = false;
                let mut edge = f32::MAX;
                let mut from = points[points.len() - 1];
                for &to in points {
                    edge = edge.min(segment(p, from, to));
                    if (from.1 > p.1) != (to.1 > p.1)
                        && p.0 < (to.0 - from.0) * (p.1 - from.1) / (to.1 - from.1) + from.0
                    {
                        inside = !inside;
                    }
                    from = to;
                }
                if inside { -edge - round } else { edge - round }
            }
            Rect { mid, half, round } => {
                let x = (p.0 - mid.0).abs() - half.0 + round;
                let y = (p.1 - mid.1).abs() - half.1 + round;
                x.max(0.).hypot(y.max(0.)) + x.max(y).min(0.) - round
            }
            Ellipse { mid, radii } => {
                let (x, y) = (p.0 - mid.0, p.1 - mid.1);
                let unit = (x / radii.0).hypot(y / radii.1);
                let slope = (x / (radii.0 * radii.0)).hypot(y / (radii.1 * radii.1));
                if slope < 1e-6 {
                    -radii.0.min(radii.1)
                } else {
                    unit * (unit - 1.) / slope
                }
            }
            Ring { shape, half } => shape.distance(p).abs() - half,
            Outside(shapes) => -shapes
                .iter()
                .map(|s| s.distance(p))
                .fold(f32::MAX, f32::min),
        }
    }

    /// Never larger in magnitude than the true distance. Lets whole tiles be
    /// skipped or filled even where `distance` is only accurate near the edge.
    pub fn bound(&self, p: Point) -> f32 {
        match self {
            Ellipse { mid, radii } => {
                let unit = ((p.0 - mid.0) / radii.0).hypot((p.1 - mid.1) / radii.1);
                (unit - 1.) * radii.0.min(radii.1)
            }
            Ring { shape, half } => shape.bound(p).abs() - half,
            // Widening sides are a little closer than the middle line says.
            Taper(_) => self.distance(p) * 0.85,
            Together(shapes) => shapes.iter().map(|s| s.bound(p)).fold(f32::MAX, f32::min),
            Outside(shapes) => -shapes.iter().map(|s| s.bound(p)).fold(f32::MAX, f32::min),
            _ => self.distance(p),
        }
    }

    pub fn bounds(&self) -> Bounds {
        let around = |points: &[Point], by: f32| {
            points.iter().fold(
                [f32::MAX, f32::MAX, f32::MIN, f32::MIN],
                |[l, t, r, b], &(x, y)| {
                    [l.min(x - by), t.min(y - by), r.max(x + by), b.max(y + by)]
                },
            )
        };
        let join = |all: &mut dyn Iterator<Item = Bounds>| {
            all.fold(
                [f32::MAX, f32::MAX, f32::MIN, f32::MIN],
                |[l, t, r, b], [x, y, right, bottom]| {
                    [l.min(x), t.min(y), r.max(right), b.max(bottom)]
                },
            )
        };
        match self {
            Path { points, radius } => around(points, *radius),
            Polygon { points, round } => around(points, *round),
            Rect { mid, half: by, .. } | Ellipse { mid, radii: by } => {
                [mid.0 - by.0, mid.1 - by.1, mid.0 + by.0, mid.1 + by.1]
            }
            Ring { shape, half } => {
                let [l, t, r, b] = shape.bounds();
                [l - half, t - half, r + half, b + half]
            }
            Taper(points) => join(&mut points.iter().map(|&(p, by)| around(&[p], by))),
            Together(shapes) => join(&mut shapes.iter().map(Field::bounds)),
            Outside(_) => [f32::MIN, f32::MIN, f32::MAX, f32::MAX],
        }
    }

    /// The part of a long stroke that can reach a tile. Freehand paths have
    /// hundreds of segments and only a few matter for each pixel.
    pub fn near(&self, p: Point, reach: f32) -> Option<Vec<Field>> {
        match self {
            Path { points, radius } if points.len() >= 8 => Some(
                runs(points, |a, b| segment(p, *a, *b) - radius <= reach)
                    .map(|points| Path {
                        points,
                        radius: *radius,
                    })
                    .collect(),
            ),
            Taper(points) => {
                let close = |a: &_, b: &_| cone(p, *a, *b) * 0.85 <= reach;
                Some(runs(points, close).map(Taper).collect())
            }
            Together(shapes) => Some(
                shapes
                    .iter()
                    .filter(|s| s.bound(p) <= reach)
                    .flat_map(|s| s.near(p, reach).unwrap_or_else(|| vec![s.clone()]))
                    .collect(),
            ),
            _ => None,
        }
    }
}

/// Neighbors that belong together, as unbroken pieces of the line.
fn runs<T: Copy>(line: &[T], close: impl Fn(&T, &T) -> bool) -> impl Iterator<Item = Vec<T>> {
    let mut runs: Vec<Vec<T>> = vec![];
    let mut open = false;
    for s in line.windows(2) {
        let close = close(&s[0], &s[1]);
        match (close, open) {
            (true, true) => runs.last_mut().unwrap().push(s[1]),
            (true, false) => runs.push(s.to_vec()),
            _ => {}
        }
        open = close;
    }
    runs.into_iter()
}

/// A smooth line through a point halfway.
pub(super) fn curve(from: Point, through: Point, to: Point) -> Vec<Point> {
    let pull = |a: f32, m: f32, b: f32| 2. * m - (a + b) / 2.;
    let pull = (pull(from.0, through.0, to.0), pull(from.1, through.1, to.1));
    (0..=64)
        .map(|i| {
            let t = i as f32 / 64.;
            let (a, b, c) = ((1. - t) * (1. - t), 2. * t * (1. - t), t * t);
            (
                from.0 * a + pull.0 * b + to.0 * c,
                from.1 * a + pull.1 * b + to.1 * c,
            )
        })
        .collect()
}

/// A line and how far along it each of its points is.
struct Way {
    points: Vec<(Point, f32)>,
    length: f32,
}

impl Way {
    fn new(line: impl Iterator<Item = Point>) -> Self {
        let mut points: Vec<(Point, f32)> = vec![];
        let mut length = 0.;
        for p in line {
            if let Some((last, _)) = points.last() {
                length += (p.0 - last.0).hypot(p.1 - last.1);
            }
            points.push((p, length));
        }
        let length = length.max(0.01);
        Self { points, length }
    }

    fn at(&self, at: f32) -> Point {
        let all = &self.points;
        let next = all.partition_point(|p| p.1 < at).clamp(1, all.len() - 1);
        let ((a, from), (b, to)) = (all[next - 1], all[next]);
        let t = ((at - from) / (to - from).max(1e-6)).clamp(0., 1.);
        (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
    }

    /// What lies strictly between these two, ends included.
    fn between(&self, from: f32, to: f32) -> impl Iterator<Item = f32> {
        let inner = self.points.iter().map(|p| p.1);
        let inner = inner.filter(move |&d| d > from && d < to);
        [from].into_iter().chain(inner).chain([to])
    }

    /// Places at its end, counted back from the tip and out to the side. The
    /// head points along the last part of the line.
    fn tip(&self, part: f32) -> impl Fn(f32, f32) -> Point + use<> {
        let (tip, neck) = (self.at(self.length), self.at(self.length - part));
        let (dx, dy) = (tip.0 - neck.0, tip.1 - neck.1);
        let straight = dx.hypot(dy).max(0.01);
        let (ux, uy) = (dx / straight, dy / straight);
        move |back, side| (tip.0 - ux * back - uy * side, tip.1 - uy * back + ux * side)
    }

    /// A solid head with swept-back barbs.
    fn head(&self, w: f32) -> Field {
        let at = self.tip(w * 3.9);
        let round = w * 0.28;
        Polygon {
            points: vec![
                at(round * 1.6, 0.),
                at(w * 4.6, w * 1.95),
                at(w * 3.9, w * 0.42),
                at(w * 3.9, -w * 0.42),
                at(w * 4.6, -w * 1.95),
            ],
            round,
        }
    }
}

/// An arrow along this line with a tapered shaft.
pub(super) fn arrow(line: &[Point], width: f32) -> Field {
    let way = Way::new(line.iter().copied());
    // A short arrow shrinks as a whole and keeps its shape.
    let w = width.min(way.length / 5.);
    // The shaft reaches into the head, so no seam shows.
    let (start, base) = (w * 0.38, way.length - w * 3.9);
    let shaft = way
        .between(start, base)
        .chain([way.length - w * 2.6])
        .map(|d| {
            let t = ((d - start) / (base - start)).min(1.);
            (way.at(d), w * (0.38 + 0.32 * t))
        })
        .collect();
    Together(vec![Taper(shaft), way.head(w)])
}

/// The same with a head at each end, for a distance.
pub(super) fn span(line: &[Point], width: f32) -> Field {
    let way = Way::new(line.iter().copied());
    let back = Way::new(line.iter().rev().copied());
    let w = width.min(way.length / 10.);
    let inside = w * 2.6;
    let shaft = way.between(inside, way.length - inside);
    Together(vec![
        Path {
            points: shaft.map(|d| way.at(d)).collect(),
            radius: w * 0.55,
        },
        way.head(w),
        back.head(w),
    ])
}

/// A thin line with an open head.
pub(super) fn thin(line: &[Point], width: f32) -> Field {
    let way = Way::new(line.iter().copied());
    let w = width.min(way.length / 4.);
    let radius = w * 0.4;
    let at = way.tip(w * 3.);
    let shaft = way.between(radius, way.length - radius);
    Together(vec![
        Path {
            points: shaft.map(|d| way.at(d)).collect(),
            radius,
        },
        Path {
            points: vec![at(w * 3., w * 2.2), at(radius, 0.), at(w * 3., -w * 2.2)],
            radius,
        },
    ])
}

/// Cut the corners of a freehand path twice. Its ends stay in place.
pub(super) fn smooth(points: &[Point]) -> Vec<Point> {
    let mut line = points.to_vec();
    if line.len() < 3 {
        return line;
    }
    for _ in 0..2 {
        let mut next = Vec::with_capacity(line.len() * 2);
        next.push(line[0]);
        for s in line.windows(2) {
            let mix = |t: f32| {
                (
                    s[0].0 + (s[1].0 - s[0].0) * t,
                    s[0].1 + (s[1].1 - s[0].1) * t,
                )
            };
            next.extend([mix(0.25), mix(0.75)]);
        }
        next.push(line[line.len() - 1]);
        line = next;
    }
    line
}
