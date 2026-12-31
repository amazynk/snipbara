//! What someone did with the mouse, told by its buttons.
use super::Track;

type Point = (f32, f32);

/// A hand that isn't steady still means to click.
const STEADY: f32 = 24.;
/// Two presses of a double click are this close together.
const NEAR: f32 = 12.;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Way {
    Click,
    Twice,
    /// With the other button, which usually opens a menu.
    Other,
    /// To where the button came up.
    Drag(Point),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Deed {
    /// Just before it, so the picture shows what there was to click.
    pub tick: u64,
    pub at: Point,
    pub way: Way,
}

impl Track {
    /// When someone pressed a button of the mouse or a shortcut.
    pub(crate) fn busy(&self) -> Vec<u64> {
        let clicks = self.clicks.iter().map(|c| c.from);
        clicks.chain(self.presses.iter().map(|p| p.from)).collect()
    }

    pub fn deeds(&self) -> Vec<Deed> {
        let far = |a: Point, b: Point, most: f32| (a.0 - b.0).hypot(a.1 - b.1) > most;
        let mut deeds: Vec<Deed> = vec![];
        let mut last = None;
        for click in &self.clicks {
            let again = last.is_some_and(|(from, at)| {
                click.from < from + self.fps / 2 && !far(click.at, at, NEAR)
            });
            last = Some((click.from, click.at));
            if again && let Some(deed) = deeds.last_mut() {
                // A third one selects more of the same.
                deed.way = Way::Twice;
                continue;
            }
            let way = if far(click.at, click.end, STEADY) {
                Way::Drag(click.end)
            } else if click.other {
                Way::Other
            } else {
                Way::Click
            };
            deeds.push(Deed {
                tick: click.from.saturating_sub(self.fps / 15),
                at: click.at,
                way,
            });
        }
        deeds
    }
}

#[cfg(test)]
mod tests {
    use super::{super::CLICK, *};
    use crate::frame::Area;

    fn track(presses: &[(u32, Point, Point, bool)]) -> Track {
        let mut track = Track {
            fps: 30,
            ..Track::default()
        };
        for &(tick, from, to, other) in presses {
            for (tick, at, down) in [(tick, from, true), (tick + 2, to, false)] {
                let mut data = tick.to_le_bytes().to_vec();
                data.extend(at.0.to_le_bytes());
                data.extend(at.1.to_le_bytes());
                data.extend([u8::from(down), u8::from(other)]);
                let full = Area::full(800, 600);
                track.record(CLICK, &data, 0, full, 900).unwrap();
            }
        }
        track
    }

    #[test]
    fn presses_become_what_someone_did() {
        let (a, b) = ((100., 100.), (400., 300.));
        let track = track(&[
            (1, a, a, false),
            (60, b, (402., 303.), false),
            (66, (401., 301.), b, false),
            (120, a, b, false),
            (180, b, b, true),
            // Soon after another one, but elsewhere.
            (185, a, a, false),
        ]);
        let deed = |tick, at, way| Deed { tick, at, way };
        assert_eq!(
            track.deeds(),
            [
                deed(0, a, Way::Click),
                deed(58, b, Way::Twice),
                deed(118, a, Way::Drag(b)),
                deed(178, b, Way::Other),
                deed(183, a, Way::Click),
            ]
        );
    }
}
