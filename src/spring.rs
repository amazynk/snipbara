//! How things with weight move: a quick start and a soft end. They can change
//! their mind halfway and take their speed along. Whoever draws them has the
//! clock.

/// How stiff the spring is and how soon it comes to rest.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Feel(f64, f64);

impl Feel {
    pub const QUICK: Self = Self(700., 46.);
    pub const SETTLE: Self = Self(380., 32.);
    pub const SOFT: Self = Self(210., 25.);
    /// For what someone moves with a wheel. It never goes too far.
    #[cfg(not(windows))]
    pub const SCROLL: Self = Self(900., 60.);

    /// How far it still is from its end after some seconds, and how fast it
    /// moves, if it began this far away and this fast.
    fn after(self, t: f64, away: f64, speed: f64) -> (f64, f64) {
        let Self(stiff, drag) = self;
        let drag = drag / 2.;
        let swing = (stiff - drag * drag).max(0.01).sqrt();
        let (sin, cos) = (swing * t).sin_cos();
        let fade = (-drag * t).exp();
        (
            fade * (away * cos + (speed + drag * away) / swing * sin),
            fade * (speed * cos - (drag * speed + stiff * away) / swing * sin),
        )
    }
}

/// Something new on a bar waits this long, until there is room for it, and
/// then it shows up in this time. In seconds.
pub const ROOM: f64 = 0.12;
pub const COMES: f64 = 0.16;

/// Where it is across and up or down, how wide and tall it is, and how much of
/// it is visible.
pub type State = [f64; 5];

/// If the app was busy, the motion waits for it. Otherwise it would skip the
/// beginning, which is when things have to be built.
const LATE: f64 = 1. / 30.;

#[derive(Clone, Copy, Debug)]
pub struct Spring {
    from: State,
    /// Per second, when it began.
    speed: State,
    to: State,
    feel: Feel,
    /// How long it has been moving. Nothing once it has arrived.
    time: Option<f64>,
}

impl Spring {
    pub fn still(at: State) -> Self {
        Self {
            from: at,
            speed: State::default(),
            to: at,
            feel: Feel::SETTLE,
            time: None,
        }
    }

    /// Where it is now, and where it will be.
    pub fn now(&self) -> State {
        self.time.map_or(self.to, |time| self.at(time).0)
    }

    pub fn end(&self) -> State {
        self.to
    }

    #[cfg(target_os = "linux")]
    pub fn moving(&self) -> bool {
        self.time.is_some()
    }

    /// Go there from wherever it is.
    pub fn aim(&mut self, to: State, feel: Feel) {
        let (from, speed) = self.time.map_or((self.to, State::default()), |time| {
            let (now, speed, _) = self.at(time);
            (now, speed)
        });
        // Someone doesn't want things to move. A Mac's own clock looks at that.
        #[cfg(target_os = "linux")]
        if crate::linux::taste::now().calm {
            *self = Self::still(to);
            return;
        }
        *self = Self {
            from,
            speed,
            to,
            feel,
            time: Some(0.),
        };
    }

    /// Some seconds pass. Returns whether it still moves.
    pub fn advance(&mut self, step: f64) -> bool {
        let Some(time) = self.time else {
            return false;
        };
        let time = time + step.clamp(0., LATE);
        self.time = (!self.at(time).2).then_some(time);
        self.time.is_some()
    }

    /// Where it is after some seconds, how fast, and whether it has arrived.
    fn at(&self, time: f64) -> (State, State, bool) {
        let (mut now, mut fast, mut there) = (self.to, State::default(), true);
        for i in 0..self.to.len() {
            let away = self.from[i] - self.to[i];
            let (away, by) = self.feel.after(time, away, self.speed[i]);
            let fine = if i == 4 { 0.002 } else { 0.05 };
            there &= away.abs() < fine && by.abs() < fine * 10.;
            (now[i], fast[i]) = (self.to[i] + away, by);
        }
        (now, fast, there)
    }
}

/// Turns the moments at which a picture could be drawn into whole pictures of
/// the display. Nobody wakes up at even times, and steps as uneven as that
/// tremble. A Mac has a clock for this.
#[cfg(any(not(target_os = "macos"), test))]
#[derive(Clone, Copy, Default, Debug)]
pub struct Beat(Option<std::time::Instant>);

#[cfg(any(not(target_os = "macos"), test))]
impl Beat {
    /// How many seconds to move on for the picture that comes now, if each one
    /// lasts `one`. A pause before the first is not part of the motion.
    pub fn step(&mut self, now: std::time::Instant, one: f64) -> f64 {
        use std::time::Duration;
        let one = one.clamp(1. / 500., LATE);
        let Some(last) = self.0 else {
            self.0 = Some(now);
            return one;
        };
        let since = now.saturating_duration_since(last).as_secs_f64();
        let ahead = last.saturating_duration_since(now).as_secs_f64();
        let pictures = (since / one).round();
        // It can be a little early, but not again and again.
        let pictures = if ahead > one { 0. } else { pictures.max(1.) };
        self.0 = Some(last + Duration::from_secs_f64(pictures * one));
        pictures * one
    }

    /// Nothing moves any more.
    pub fn rest(&mut self) {
        self.0 = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    /// On Linux every motion began with a jump, because the time since the
    /// last picture before it counted. Then it trembled with each wakeup.
    #[test]
    fn a_motion_goes_on_in_whole_pictures_from_its_first_one() {
        let (start, one) = (Instant::now(), 1. / 120.);
        let mut beat = Beat::default();
        let mut at = |ms: f64| {
            let now = start + Duration::from_secs_f64(ms / 1000.);
            (beat.step(now, one) / one).round() as u32
        };
        // As it was on KDE: 3, 9, 8, 10 and 7 ms apart.
        let woke = [0., 3.3, 12.7, 20.4, 30.6, 38.1];
        assert_eq!(woke.map(&mut at), [1; 6]);
        // One was lost, so the next one goes twice as far.
        assert_eq!([at(54.8), at(63.1)], [2, 1]);
        // The display can be slower than someone thinks, or faster.
        let slow = [100., 116.7, 133.3, 150.].map(&mut at);
        assert_eq!(slow[1..], [2; 3]);
        let fast: u32 = (1..=48).map(|i| at(150. + f64::from(i) * 4.17)).sum();
        assert!((23..=26).contains(&fast), "{fast}");
        beat.rest();
        assert!((beat.step(start + Duration::from_secs(9), one) - one).abs() < 1e-9);
    }

    #[test]
    fn a_change_of_mind_takes_the_speed_along() {
        let mut spring = Spring::still([0., 0., 100., 50., 1.]);
        spring.aim([400., 0., 100., 50., 1.], Feel::SETTLE);
        for _ in 0..10 {
            assert!(spring.advance(1. / 120.));
        }
        let (before, speed, _) = spring.at(spring.time.unwrap());
        assert!(before[0] > 20. && speed[0] > 100.);
        spring.aim([0., 0., 100., 50., 1.], Feel::SETTLE);
        assert_eq!(spring.now()[0], before[0]);
        // It goes on to the right for a moment.
        spring.advance(1. / 120.);
        assert!(spring.now()[0] > before[0]);
        while spring.advance(1. / 120.) {}
        assert_eq!(spring.now(), spring.end());
    }
}
