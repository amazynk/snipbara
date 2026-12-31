//! The way of a new picture from where it was taken into its card. Every system
//! shows it with its own means, but the way is the same.
use crate::draw::{Rect, rect};
use std::time::Duration;

pub const FLIGHT: Duration = Duration::from_millis(620);
/// The card shows up under its picture when that is almost there.
pub const MEETS: Duration = Duration::from_millis(560);
/// By then all of the card shows, so nobody sees the picture above it go.
pub const OVER: Duration = Duration::from_millis(760);

/// Where the picture is at one moment, and what shows of it.
#[derive(Clone, Copy, Debug)]
pub struct Way {
    pub at: Rect,
    pub round: f32,
    /// How much of its height shows, from the top.
    pub part: f32,
    /// Its shadow and its light edge.
    pub shade: f32,
    pub edge: f32,
    /// How much of the small picture covers the large one.
    #[cfg(not(target_os = "macos"))]
    pub small: f32,
}

impl Way {
    /// `time` goes from 0 to 1, and places count from the top. `part` is how
    /// much of the height still shows at the end.
    ///
    /// One curve goes through all of it. With one for each half, the picture
    /// stood still in the middle of its way.
    pub fn at(time: f32, from: Rect, to: Rect, part: f32) -> Self {
        let time = time.clamp(0., 1.);
        let gone = ease(time, [0.4, 0., 0.2, 1.]);
        let on = |a: f32, b: f32| a + (b - a) * gone;
        // A short way goes up a little first. A long one falls sooner.
        let bend = (to.y - from.y) * 0.12 - 26.;
        let x = from.x + (to.x - from.x) * ease(time, [0.5, 0.02, 0.2, 1.]);
        // Only a long page shows more of itself at the end.
        let first = ((from.h / from.w) / (to.h / to.w) * part).min(1.);
        let late = |after: f32| 1. - ((gone - after) / (1. - after)).clamp(0., 1.);
        Self {
            at: rect(
                x,
                on(from.y, to.y) + bend * 4. * gone * (1. - gone),
                on(from.w, to.w),
                on(from.h, to.h),
            ),
            round: on(4., 12.),
            part: on(first, part),
            shade: late(0.55),
            edge: late(0.6),
            #[cfg(not(target_os = "macos"))]
            small: ((time - 0.5) * 2.5).clamp(0., 1.),
        }
    }
}

/// A curve like in Core Animation or CSS.
fn ease(x: f32, [a, b, c, d]: [f32; 4]) -> f32 {
    let bend = |t: f32, p: f32, q: f32| {
        let s = 1. - t;
        3. * s * s * t * p + 3. * s * t * t * q + t * t * t
    };
    let (mut low, mut high) = (0., 1.);
    for _ in 0..16 {
        let t = f32::midpoint(low, high);
        if bend(t, a, c) < x {
            low = t;
        } else {
            high = t;
        }
    }
    bend(f32::midpoint(low, high), b, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FROM: Rect = rect(100., 80., 800., 400.);
    const TO: Rect = rect(1010., 600., 244., 122.);

    #[test]
    fn the_picture_starts_where_it_was_taken_and_lands_in_its_card() {
        let near = |a: Rect, b: Rect| {
            [(a.x, b.x), (a.y, b.y), (a.w, b.w), (a.h, b.h)]
                .iter()
                .all(|(a, b)| (a - b).abs() < 0.5)
        };
        let (start, end) = (Way::at(0., FROM, TO, 1.), Way::at(1., FROM, TO, 1.));
        assert!(near(start.at, FROM) && near(end.at, TO));
        assert!((start.part - 1.).abs() < 0.01 && (end.part - 1.).abs() < 0.01);
    }

    /// It braked until it stood still halfway on Linux, and lost half its
    /// speed at once on the Mac.
    #[test]
    fn the_picture_never_stops_or_jerks_on_its_way() {
        const STEPS: usize = 74;
        let at = |i: usize| Way::at(i as f32 / STEPS as f32, FROM, TO, 1.).at;
        let speed: Vec<_> = (0..STEPS)
            .map(|i| (at(i + 1).x - at(i).x).hypot(at(i + 1).y - at(i).y))
            .collect();
        let most = speed.iter().copied().fold(0., f32::max);
        let top = speed.iter().position(|s| *s == most).unwrap();
        // Faster up to one moment, and slower from then on.
        assert!(speed[4..top].is_sorted());
        assert!(speed[top..].is_sorted_by(|a, b| a >= &(b - 0.05)));
        let jerk = speed.windows(2).map(|s| (s[1] - s[0]).abs());
        assert!(jerk.fold(0., f32::max) < most * 0.15);
    }
}
