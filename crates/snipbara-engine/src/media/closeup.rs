//! Zoom into a part of a recording for a while. The saved size stays the
//! same. Marks and the pointer grow along with the picture.
use crate::{capture::Area, pointer::Track};

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Closeup {
    /// Source ticks. The end is exclusive.
    pub from: u64,
    pub until: u64,
    /// Center in source pixels. The view still never leaves the crop.
    pub at: (f32, f32),
    pub scale: f32,
    /// Ticks for moving in, and for moving out again.
    pub ease: u64,
    /// Show where the pointer is instead, if the recording knows that.
    #[serde(default)]
    pub follow: bool,
}

/// Left, top, width and height in source pixels.
pub type View = [f64; 4];

impl Closeup {
    pub const SCALE: std::ops::RangeInclusive<f32> = 1.1..=6.0;

    pub(super) fn valid(&self, frames: u64) -> bool {
        self.from < self.until
            && self.until <= frames
            && Self::SCALE.contains(&self.scale)
            && self.at.0.is_finite()
            && self.at.1.is_finite()
            && self.ease <= 600
    }

    pub fn view(&self, crop: Area) -> View {
        let side = |at: f32, start: u32, size: u32| {
            let (start, size) = (f64::from(start), f64::from(size));
            let shown = size / f64::from(self.scale);
            let from = (f64::from(at) - shown / 2.).clamp(start, start + size - shown);
            (from, shown)
        };
        let (x, w) = side(self.at.0, crop.x, crop.w);
        let (y, h) = side(self.at.1, crop.y, crop.h);
        [x, y, w, h]
    }

    /// Short ones spend half their time on each movement.
    fn pace(&self) -> u64 {
        self.ease.min((self.until - self.from) / 2).max(1)
    }

    /// Close enough to move on without going back to the whole picture.
    fn joins(&self, next: &Self) -> bool {
        next.from <= self.until + next.ease
    }
}

fn whole(crop: Area) -> View {
    [crop.x, crop.y, crop.w, crop.h].map(f64::from)
}

fn between(a: View, b: View, t: f64) -> View {
    let t = t.clamp(0., 1.);
    let t = t * t * t * (t * (t * 6. - 15.) + 10.);
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

/// The one at this tick and its neighbors, taken apart into still shots.
fn near(list: &[Closeup], crop: Area, trail: Option<&Track>, tick: u64) -> Vec<Closeup> {
    let next = list.partition_point(|c| c.from <= tick);
    let part = &list[next.saturating_sub(2)..(next + 1).min(list.len())];
    part.iter().flat_map(|c| c.shots(crop, trail)).collect()
}

/// What the picture shows at this tick, unless that is everything.
pub(super) fn view(list: &[Closeup], crop: Area, trail: Option<&Track>, tick: u64) -> Option<View> {
    let list = near(list, crop, trail, tick);
    let i = list.partition_point(|c| c.from <= tick).checked_sub(1)?;
    let now = &list[i];
    let (target, pace) = (now.view(crop), now.pace());
    let entered = tick - now.from;
    if entered < pace {
        let before = i
            .checked_sub(1)
            .map(|p| &list[p])
            .filter(|p| p.joins(now))
            .map_or(whole(crop), |p| p.view(crop));
        return Some(between(before, target, (entered + 1) as f64 / pace as f64));
    }
    if list.get(i + 1).is_some_and(|next| now.joins(next)) {
        return Some(target);
    }
    let left = now.until.checked_sub(tick).filter(|left| *left > 0)?;
    if left < pace {
        return Some(between(whole(crop), target, left as f64 / pace as f64));
    }
    Some(target)
}

/// The first tick after this one that can show something else.
pub(super) fn change_after(list: &[Closeup], crop: Area, trail: Option<&Track>, tick: u64) -> u64 {
    near(list, crop, trail, tick)
        .iter()
        .flat_map(|c| {
            let pace = c.pace();
            [(c.from, c.from + pace), (c.until - pace, c.until + 1)]
        })
        .filter_map(|(start, end)| {
            if tick < start {
                Some(start)
            } else {
                (tick + 1 < end).then_some(tick + 1)
            }
        })
        .min()
        .unwrap_or(u64::MAX)
}

/// Where the pointer stayed for a while.
#[derive(Clone, Copy, Debug)]
struct Stay {
    first: u64,
    last: u64,
    /// Left, top, right and bottom of everywhere it was.
    bounds: [f32; 4],
    /// A button was down, so this is more than the way to somewhere else.
    held: bool,
}

impl Stay {
    fn with(self, tick: u64, (x, y): (f32, f32), held: bool) -> Self {
        let [l, t, r, b] = self.bounds;
        Self {
            last: tick,
            bounds: [l.min(x), t.min(y), r.max(x), b.max(y)],
            held: self.held || held,
            ..self
        }
    }

    fn fits(&self, room: (f32, f32)) -> bool {
        let [l, t, r, b] = self.bounds;
        r - l <= room.0 && b - t <= room.1
    }

    fn center(&self) -> (f32, f32) {
        let [l, t, r, b] = self.bounds;
        (l.midpoint(r), t.midpoint(b))
    }
}

/// Where the pointer is at a tick, and whether a button is down.
type Pointed = Option<((f32, f32), bool)>;

impl Closeup {
    /// What it shows one after the other. Following the pointer means to stand
    /// still where it stays and to move once in between, because nobody can
    /// read a picture that keeps moving. The whole way is known, so the picture
    /// arrives along with the pointer and not after it.
    pub(super) fn shots(&self, crop: Area, trail: Option<&Track>) -> Vec<Self> {
        match trail {
            Some(trail) if self.follow => {
                let step = (trail.fps() / 10).max(1);
                self.along(crop, step, |tick| trail.pointed(tick))
            }
            _ => vec![*self],
        }
    }

    /// The one of them that shows at this tick, or the closest to it.
    pub(super) fn shot(&self, crop: Area, trail: Option<&Track>, tick: u64) -> Self {
        let shots = self.shots(crop, trail);
        let next = shots.partition_point(|s| s.from <= tick);
        shots[next.saturating_sub(1)]
    }

    fn along(&self, crop: Area, step: u64, at: impl Fn(u64) -> Pointed) -> Vec<Self> {
        let [_, _, w, h] = self.view(crop).map(|v| v as f32);
        let inside = |(x, y): (f32, f32)| {
            let (l, t) = (crop.x as f32, crop.y as f32);
            (l..l + crop.w as f32).contains(&x) && (t..t + crop.h as f32).contains(&y)
        };
        let at = |tick| at(tick).filter(|(p, _)| inside(*p));
        let mut stays: Vec<Stay> = vec![];
        for tick in (self.from..self.until).step_by(step as usize) {
            let Some((p, held)) = at(tick) else {
                continue;
            };
            // On the way to somewhere else it crosses the view within a second
            // or so. What matters is where it arrives.
            let far = |other: Pointed| {
                other.is_some_and(|((x, y), _)| {
                    (x - p.0).abs() > 0.08 * w || (y - p.1).abs() > 0.08 * h
                })
            };
            if !held && (far(at(tick.saturating_sub(step))) || far(at(tick + step))) {
                continue;
            }
            // It can go anywhere in the middle of the view.
            let room = (0.7 * w, 0.7 * h);
            if let Some(last) = stays.last_mut() {
                let more = last.with(tick, p, held);
                if more.fits(room) {
                    *last = more;
                    continue;
                }
                // It only rested on its way.
                if !last.held && last.last - last.first < 3 * step {
                    stays.pop();
                    if let Some(last) = stays.last_mut() {
                        let more = last.with(tick, p, held);
                        if more.fits(room) {
                            *last = more;
                            continue;
                        }
                    }
                }
            }
            stays.push(Stay {
                first: tick,
                last: tick,
                bounds: [p.0, p.1, p.0, p.1],
                held,
            });
        }
        let mut shots: Vec<Self> = vec![];
        let mut left = self.from;
        for stay in stays {
            let to = Self {
                at: stay.center(),
                ..*self
            };
            let Some(before) = shots.last_mut() else {
                shots.push(to);
                left = stay.last;
                continue;
            };
            // A long way takes longer.
            let (a, b) = (before.view(crop), to.view(crop));
            let long = ((a[0] - b[0]) / a[2]).hypot((a[1] - b[1]) / a[3]).min(1.);
            let ease = (self.ease as f64 * (1. + long / 2.)) as u64;
            // Leave with the pointer, and arrive with it.
            let from = (stay.first.saturating_sub(ease * 7 / 10))
                .max(left.saturating_sub(ease * 3 / 10))
                .max(before.from + self.ease.max(1));
            left = stay.last;
            if from + self.ease.max(1) <= self.until && a != b {
                before.until = from;
                shots.push(Self { from, ease, ..to });
            }
        }
        if shots.is_empty() {
            shots.push(*self);
        }
        shots
    }
}

/// Propose close-ups for the clicks in a recording. Clicks that are near each
/// other in time and place share one.
pub fn suggest(track: &Track, crop: Area, frames: u64, fps: u64) -> Vec<Closeup> {
    const SCALE: f32 = 2.;
    struct Group {
        first: u64,
        last: u64,
        bounds: [f32; 4],
    }
    let inside = |(x, y): (f32, f32)| {
        x >= crop.x as f32
            && y >= crop.y as f32
            && x < (crop.x + crop.w) as f32
            && y < (crop.y + crop.h) as f32
    };
    // Everything in a group stays clear of the edges of the view.
    let room = (crop.w as f32 / SCALE * 0.7, crop.h as f32 / SCALE * 0.7);
    let mut groups: Vec<Group> = vec![];
    for (tick, at) in track.presses().filter(|(_, at)| inside(*at)) {
        if let Some(g) = groups.last_mut()
            && tick <= g.last + 3 * fps
        {
            let b = g.bounds;
            let b = [
                b[0].min(at.0),
                b[1].min(at.1),
                b[2].max(at.0),
                b[3].max(at.1),
            ];
            if b[2] - b[0] <= room.0 && b[3] - b[1] <= room.1 {
                (g.last, g.bounds) = (tick, b);
                continue;
            }
        }
        groups.push(Group {
            first: tick,
            last: tick,
            bounds: [at.0, at.1, at.0, at.1],
        });
    }
    let mut out: Vec<Closeup> = vec![];
    for g in &groups {
        // Arrive before the click and leave time to see what it did.
        let from = g.first.saturating_sub(fps * 4 / 5);
        let from = from.max(out.last().map_or(0, |c| c.until.min(g.first)));
        let until = (g.last + fps * 3 / 2).min(frames);
        if let Some(last) = out.last_mut() {
            last.until = last.until.min(from);
        }
        if until > from {
            out.push(Closeup {
                from,
                until,
                at: (
                    (g.bounds[0] + g.bounds[2]) / 2.,
                    (g.bounds[1] + g.bounds[3]) / 2.,
                ),
                scale: SCALE,
                ease: fps / 2,
                follow: false,
            });
        }
    }
    out.retain(|c| c.from < c.until);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const CROP: Area = Area {
        x: 0,
        y: 0,
        w: 1000,
        h: 600,
    };

    fn follow(until: u64, at: impl Fn(u64) -> Pointed) -> Vec<(u64, u64, (f32, f32))> {
        let zoom = Closeup {
            from: 0,
            until,
            at: (0., 0.),
            scale: 2.,
            ease: 30,
            follow: true,
        };
        let shots = zoom.along(CROP, 6, at);
        assert!(shots.is_sorted_by(|a, b| a.until == b.from));
        assert_eq!(shots.last().map(|s| s.until), Some(until));
        shots.iter().map(|s| (s.from, s.until, s.at)).collect()
    }

    /// Small movements keep the picture still. It moves once to the next place
    /// and is there when the pointer is.
    #[test]
    fn it_stands_still_where_the_pointer_stays() {
        let at = |tick: u64| {
            let t = tick as f32;
            Some((
                match tick {
                    0..200 => (200. + 80. * (t / 20.).sin(), 150.),
                    200..220 => (200. + (t - 200.) * 30., 150. + (t - 200.) * 15.),
                    _ => (800., 450.),
                },
                false,
            ))
        };
        let shots = follow(400, at);
        assert_eq!(shots.len(), 2, "{shots:?}");
        assert!((shots[0].2.0 - 200.).abs() < 20. && shots[0].2.1 < 170.);
        assert_eq!(shots[1].2, (800., 450.));
        assert!((180..=205).contains(&shots[1].0), "{shots:?}");
    }

    /// The pointer never leaves the picture while it moves slowly.
    #[test]
    fn a_slow_way_stays_in_view() {
        let at = |tick: u64| (50. + tick as f32 * 1.5, 300.);
        let zoom = Closeup {
            from: 0,
            until: 600,
            at: (0., 0.),
            scale: 2.,
            ease: 30,
            follow: true,
        };
        let shots = zoom.along(CROP, 6, |tick| Some((at(tick), false)));
        assert!(shots.len() > 1);
        for tick in 30..570 {
            let [x, _, w, _] = view(&shots, CROP, None, tick).unwrap_or(whole(CROP));
            let p = f64::from(at(tick).0);
            assert!(x <= p && p <= x + w, "{tick}: {p} is not in {x} + {w}");
        }
    }

    /// Without a pointer it shows what someone chose.
    #[test]
    fn a_hidden_pointer_changes_nothing() {
        assert_eq!(follow(300, |_| None), [(0, 300, (0., 0.))]);
        // Outside of the crop, for example on the way to the Stop button.
        let away = |_| Some(((2000., 300.), false));
        assert_eq!(follow(300, away), [(0, 300, (0., 0.))]);
    }
}
