//! Drag geometry shared by the screen selection and the crop. Rectangles are
//! left, top, width and height inside an area that starts at zero.
#[cfg(not(windows))]
use std::cmp::Ordering::Equal;

pub type Point = (f64, f64);
pub type Span = [f64; 4];

/// A rectangle from a fixed point to the pointer. The fixed point can be its
/// center, and `ratio` keeps its width in proportion to its height.
pub fn grow(fixed: Point, to: Point, all: Point, ratio: Option<f64>, center: bool) -> Span {
    let room = |at: f64, to: f64, all: f64| match center {
        true => at.min(all - at),
        false if to < at => at,
        false => all - at,
    };
    let rooms = (room(fixed.0, to.0, all.0), room(fixed.1, to.1, all.1));
    let mut w = (to.0 - fixed.0).abs().min(rooms.0);
    let mut h = (to.1 - fixed.1).abs().min(rooms.1);
    if let Some(ratio) = ratio {
        w = w.max(h * ratio).min(rooms.0).min(rooms.1 * ratio);
        h = w / ratio;
    }
    let start = |at: f64, to: f64, size: f64| {
        if center || to < at { at - size } else { at }
    };
    let twice = if center { 2. } else { 1. };
    [
        start(fixed.0, to.0, w),
        start(fixed.1, to.1, h),
        w * twice,
        h * twice,
    ]
}

/// The line between two captured pixels that is so many of them away from the
/// pointer. It is `at` in points, and a point has `scale` pixels. The last line
/// is `end`.
pub fn line_beside(at: f64, by: f64, scale: f64, end: f64) -> f64 {
    // Desktops round a place a little.
    let slack = 0.1;
    let line = if by < 0. {
        (at * scale - slack).ceil()
    } else {
        (at * scale + slack).floor()
    };
    (line + by).clamp(0., end)
}

/// Move one side or corner to the pointer. The first number of `edge` is -1
/// for the left side and 1 for the right one, the second does the same for
/// the start and end of the other direction.
pub fn stretch(
    [left, top, wide, tall]: Span,
    (x, y): (i8, i8),
    to: Point,
    all: Point,
    ratio: Option<f64>,
    center: bool,
) -> Span {
    let fixed = |edge: i8, low: f64, len: f64| match edge {
        -1 if !center => low + len,
        1 if !center => low,
        _ => low + len / 2.,
    };
    let fixed = (fixed(x, left, wide), fixed(y, top, tall));
    if x != 0 && y != 0 {
        return grow(fixed, to, all, ratio, center);
    }
    // One side moves. With a ratio the other two follow evenly.
    let [_, _, across, down] = grow(fixed, to, all, None, center);
    let (mut w, mut h) = if x == 0 { (wide, down) } else { (across, tall) };
    if let Some(ratio) = ratio {
        if x == 0 {
            w = (h * ratio).min(2. * fixed.0.min(all.0 - fixed.0));
            h = w / ratio;
        } else {
            h = (w / ratio).min(2. * fixed.1.min(all.1 - fixed.1));
            w = h * ratio;
        }
    }
    let start = |edge: i8, fixed: f64, to: f64, len: f64| {
        if center || edge == 0 {
            fixed - len / 2.
        } else if to < fixed {
            fixed - len
        } else {
            fixed
        }
    };
    [start(x, fixed.0, to.0, w), start(y, fixed.1, to.1, h), w, h]
}
/// What someone sees of one of the windows, the front one first, in pieces
/// that no other window covers.
#[cfg(any(not(windows), test))]
pub fn seen(windows: &[Span], which: usize) -> Vec<Span> {
    let mut left = vec![windows[which]];
    for front in &windows[..which] {
        left = left.iter().flat_map(|r| minus(*r, *front)).collect();
    }
    left
}

/// What is left of the first one without the second.
#[cfg(any(not(windows), test))]
fn minus([x, y, w, h]: Span, [cx, cy, cw, ch]: Span) -> Vec<Span> {
    let (left, top) = (cx.max(x), cy.max(y));
    let (right, low) = ((cx + cw).min(x + w), (cy + ch).min(y + h));
    if left >= right || top >= low {
        return vec![[x, y, w, h]];
    }
    let mut left_over = vec![
        [x, y, w, top - y],
        [x, low, w, y + h - low],
        [x, top, left - x, low - top],
        [right, top, x + w - right, low - top],
    ];
    left_over.retain(|[_, _, w, h]| *w > 0. && *h > 0.);
    left_over
}

/// Where something of this size goes beside the pointer: to the right below it,
/// or on another side to stay on the screen and off what is in the way.
pub fn beside((x, y): Point, (w, h): Point, (wide, tall): Point, way: Option<Span>) -> Point {
    const APART: f64 = 22.;
    let (right, low) = (x + APART, y + APART);
    let (left, high) = (x - APART - w, y - APART - h);
    let places = [(right, low), (right, high), (left, low), (left, high)];
    let fits = |(x, y): &Point| *x >= 0. && *y >= 0. && x + w <= wide && y + h <= tall;
    let clear = |(x, y): &Point| {
        way.is_none_or(|[l, t, long, deep]| {
            *x >= l + long || x + w <= l || *y >= t + deep || y + h <= t
        })
    };
    let there = || places.into_iter().filter(fits);
    let best = there().find(clear).or_else(|| there().next());
    best.unwrap_or(places[0])
}

/// Where a button of this size goes on one of the windows, the front one
/// first: in its upper right corner, or as close to that as no other window
/// covers it. It stays inside `within`, or away if it would hide all of that.
#[cfg(not(windows))]
pub fn tag(windows: &[Span], which: usize, within: Span, (w, h): Point) -> Option<Point> {
    const APART: f64 = 16.;
    if within[2] < w + 2. * APART || within[3] < h + 2. * APART {
        return None;
    }
    let inside = |[x, y, wide, tall]: Span| {
        let (left, top) = (x.max(within[0]), y.max(within[1]));
        let right = (x + wide).min(within[0] + within[2]);
        let low = (y + tall).min(within[1] + within[3]);
        (left < right && top < low).then_some([left, top, right - left, low - top])
    };
    let pieces = seen(windows, which).into_iter().filter_map(inside);
    let pieces: Vec<_> = pieces.collect();
    let fits = |r: &&Span| r[2] >= w + 2. * APART && r[3] >= h + 2. * APART;
    let corner = |r: &&Span| (r[1], -(r[0] + r[2]));
    let highest = pieces.iter().filter(fits);
    let highest = highest.min_by(|a, b| corner(a).partial_cmp(&corner(b)).unwrap_or(Equal));
    let size = |r: &&Span| r[2] * r[3];
    let largest = || pieces.iter().max_by(|a, b| size(a).total_cmp(&size(b)));
    let [x, y, wide, _] = highest.or_else(largest)?;
    let at = (x + wide - APART - w).max(within[0]);
    let y = (y + APART).min(within[1] + within[3] - h);
    Some((at, y.max(within[1])))
}

#[cfg(not(windows))]
#[test]
fn a_button_on_a_window_keeps_clear_of_the_ones_over_it() {
    let all = [0., 0., 1000., 800.];
    let windows = [[700., 80., 300., 300.], [100., 100., 800., 500.]];
    assert_eq!(tag(&windows, 0, all, (120., 28.)), Some((864., 96.)));
    // The one in front covers its corner.
    assert_eq!(tag(&windows, 1, all, (120., 28.)), Some((564., 116.)));
    // Only a part of it will be recorded.
    let part = [0., 200., 400., 300.];
    assert_eq!(tag(&windows, 1, part, (120., 28.)), Some((264., 216.)));
    assert_eq!(tag(&windows, 0, part, (120., 28.)), None);
    // A choice this small would be gone below it.
    let tiny = [200., 200., 40., 30.];
    assert_eq!(tag(&windows, 1, tiny, (120., 28.)), None);
    // A full window behind one that hides its whole upper half.
    let windows = [[0., 0., 1000., 400.], all];
    assert_eq!(tag(&windows, 1, all, (120., 28.)), Some((864., 416.)));
    // Only a strip of it shows.
    let windows = [[0., 0., 1000., 780.], all];
    assert_eq!(tag(&windows, 1, all, (120., 28.)), Some((864., 772.)));
}

#[test]
fn the_magnifier_stays_on_the_screen_and_off_the_bar() {
    let (size, all) = ((120., 114.), (1000., 800.));
    let bar = Some([200., 650., 600., 100.]);
    assert_eq!(beside((100., 100.), size, all, bar), (122., 122.));
    assert_eq!(beside((950., 750.), size, all, None), (808., 614.));
    // Beside the bar at the bottom, and just over it.
    assert_eq!(beside((100., 700.), size, all, bar), (122., 564.));
    assert_eq!(beside((400., 600.), size, all, bar), (422., 464.));
}

#[test]
fn an_arrow_key_moves_the_pointer_by_a_pixel() {
    // A screen at 125 percent, and one with two pixels in a point.
    for (scale, end) in [(1.25, 1920.), (2., 2560.)] {
        let go = |at: f64, by: f64| line_beside(at, by, scale, end);
        // Wayland has 256 places in a point.
        let place = |line: f64| (line / scale * 256.).round() / 256.;
        // From the middle of a pixel to its edge first.
        assert_eq!(go(100.6 / scale, 1.), 101.);
        assert_eq!(go(100.6 / scale, -1.), 100.);
        for line in 1..60 {
            let line = f64::from(line);
            assert_eq!(go(place(line), 1.), line + 1.);
            assert_eq!(go(place(line), -1.), line - 1.);
        }
        assert_eq!((go(place(end), 1.), go(place(4.), -10.)), (end, 0.));
    }
}
