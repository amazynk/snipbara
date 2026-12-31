//! How the captures from before lie beside each other, the newest first. Every
//! picture is whole and equally high. Only very long pages are cut, at the
//! bottom. The same on every system, which only has to draw it.
use crate::bar::{Reel, Still};
use std::time::{Duration, Instant};

pub const HIGH: f64 = 136.;
pub const APART: f64 = 14.;
pub const SIDE: f64 = 24.;
pub const ABOVE: f64 = 18.;
pub const TALL: f64 = HIGH + 2. * ABOVE;
/// How long the strip can get, however few or many there are. The name of a
/// capture has to fit beside the buttons.
pub const LONG: (f64, f64) = (760., 1060.);

/// What a notch of a mouse wheel moves, about a picture.
pub const NOTCH: f64 = 110.;
/// The buttons at both ends.
pub const ARROW: f64 = 34.;

/// How wide a picture is allowed to be for its height.
pub const NARROW: f64 = 0.62;
pub const WIDE: f64 = 2.4;

pub fn wide(still: &Still) -> f64 {
    (HIGH * still.ratio).round()
}

/// How wide all of them are together.
pub fn all(reel: &Reel) -> f64 {
    let pictures: f64 = reel.stills.iter().map(|s| wide(s) + APART).sum();
    pictures - APART + 2. * SIDE
}

/// Where to go on to, so one from `left` that is this wide is in sight. As far
/// as that goes it ends in the middle. Nothing if it is in sight already.
pub fn reveal((left, wide): (f64, f64), from: f64, seen: f64, edge: f64) -> Option<f64> {
    if left >= from + edge && left + wide <= from + seen - edge {
        return None;
    }
    Some(left + wide / 2. - seen / 2.)
}

/// Which way a mouse wheel goes on, and when it last turned.
#[derive(Clone, Copy, Default)]
pub struct Wheel {
    back: bool,
    last: Option<Instant>,
}

/// One turn of the wheel ends after this much rest.
const REST: Duration = Duration::from_millis(350);

impl Wheel {
    /// How far to go for this turn. There is nothing before the first picture,
    /// so a wheel goes on from there whichever way it turns, and the other way
    /// leads back.
    pub fn turn(&mut self, turn: f64, first: bool, now: Instant) -> f64 {
        let resting = self.last.is_none_or(|t| now - t > REST);
        if resting && first {
            self.back = turn > 0.;
        }
        self.last = Some(now);
        if self.back { turn } else { -turn }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With natural scrolling, turning a wheel down did nothing here.
    #[test]
    fn a_wheel_moves_on_from_the_start_either_way() {
        for down in [1., -1.] {
            let (mut wheel, start) = (Wheel::default(), Instant::now());
            let at = |ms| start + Duration::from_millis(ms);
            assert_eq!(wheel.turn(9. * down, true, at(0)), 9.);
            assert_eq!(wheel.turn(9. * down, false, at(900)), 9.);
            assert_eq!(wheel.turn(-9. * down, false, at(1800)), -9.);
            // Still the same turn when it arrives back at the start.
            assert_eq!(wheel.turn(-9. * down, true, at(1820)), -9.);
        }
    }
}
