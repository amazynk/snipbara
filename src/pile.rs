//! Where the cards of finished captures sit in the corner of a screen, and
//! what is on them. It is the same on every system. Places count from the
//! bottom right corner of what panels and docks leave free: to the left they
//! are negative, and up is positive. In the left corner everything is mirrored,
//! see `Side`.
use crate::{
    bar::{Face, Press, Spec, Tap},
    capture::{Area, Frame},
    icons::Icon,
};
use anyhow::Result;

/// The picture sits 6 inside its plate: 18 round outside, 12 inside.
pub const WIDE: f64 = 244.;
pub const EDGE: f64 = 6.;
pub const FOOT: f64 = 40.;
/// From the plate to the sides of the screen, and from card to card.
const ASIDE: f64 = 20.;
const BELOW: f64 = 18.;
const APART: f64 = 10.;
/// Room for the button on the corner.
pub const OUT: f64 = 8.;
/// What stays in sight of a card that leans into the edge.
const PEEK: f64 = 24.;
/// How many show, and how many of a closed pile.
pub const FANNED: usize = 5;
const PILED: usize = 3;
/// Sharp on a Retina display at every interface size.
pub const PICTURE: u32 = WIDE as u32 * 3;

/// What a card says about its picture and its button.
pub const TIP: &str = "Click to edit, or drag it into any app";
pub const SHUT: &str = "Put Away. It stays in your captures.";

/// The corner where they wait.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Side {
    #[default]
    Right,
    Left,
}

impl Side {
    /// Every place in this file is one of the right corner. This is the same
    /// one in this corner, counted from its edge of the screen, and it leads
    /// back again.
    pub fn mirror(self, x: f64, wide: f64) -> f64 {
        match self {
            Self::Right => x,
            Self::Left => -x - wide,
        }
    }

    /// How far a move goes out of the screen.
    pub fn out(self, dx: f64) -> f64 {
        match self {
            Self::Right => dx,
            Self::Left => -dx,
        }
    }
}

/// What becomes of cards that nobody has touched for a while. The captures
/// stay among the recent ones.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum After {
    Stay,
    /// They lean into the edge of the screen.
    #[default]
    Lean,
    Close,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pose {
    /// One in front of the others.
    Pile,
    Fan,
    Lean,
}

/// What the row under the picture shows.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub struct Foot {
    pub busy: bool,
    /// How far that is, once something takes longer.
    pub percent: u8,
    pub copied: bool,
    pub saved: bool,
    pub private: Private,
    pub agent: Agent,
}

/// A recording for someone's coding agent, which can't watch it.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Agent {
    /// Nobody said or pointed at anything in it.
    #[default]
    Nothing,
    Offered,
    /// Listening and making the pictures, in percent.
    Working(u8),
    Copied,
}

impl Agent {
    fn chip(self) -> Option<(Icon, String, &'static str)> {
        Some(match self {
            Self::Nothing => return None,
            Self::Offered => (
                Icon::Sparkle,
                "Copy for Agent".to_owned(),
                "What you said and drew, with pictures. Paste it into your coding agent.",
            ),
            Self::Working(0) => (Icon::Sparkle, "Getting Ready".to_owned(), ""),
            Self::Working(n) => (Icon::Sparkle, format!("Getting Ready {n}%"), ""),
            Self::Copied => (Icon::Check, "Copied for Agent".to_owned(), "Copy Again"),
        })
    }
}

/// Email addresses, keys and the like in a picture.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Private {
    /// None, or nobody has looked.
    #[default]
    Unseen,
    /// Someone waits for the answer.
    Reading,
    Shown(usize),
    Covered(usize),
}

impl Private {
    /// What someone may want to know about them.
    pub fn words(self) -> Option<String> {
        let details = |n| match n {
            1 => "1 Private Detail".to_owned(),
            n => format!("{n} Private Details"),
        };
        match self {
            Self::Unseen => None,
            Self::Reading => Some("Reading…".to_owned()),
            Self::Shown(n) => Some(format!("Cover {}", details(n))),
            Self::Covered(n) => Some(format!("{} Covered", details(n))),
        }
    }
}

impl Foot {
    /// What it says instead of them until the capture is ready.
    pub fn wait(self) -> String {
        match self.percent {
            0 => "Finishing".to_owned(),
            n => format!("Finishing {n}%"),
        }
    }

    /// Its buttons, the first at the left and the others at the right. Before
    /// the capture is ready there are none.
    pub fn row(self) -> [Spec; 4] {
        let spec = |tap, face, icon, label: &str, about: &str| {
            Spec::new(Press::Card(tap), face, Some(icon), label, about)
        };
        let show = if cfg!(target_os = "macos") {
            "Show in Finder"
        } else {
            "Show in Folder"
        };
        [
            if self.copied {
                spec(Tap::Copy, Face::Did, Icon::Check, "Copied", "Copy Again")
            } else {
                spec(Tap::Copy, Face::Act, Icon::Copy, "Copy", "Copy")
            },
            if self.saved {
                spec(Tap::Reveal, Face::Tool, Icon::Check, "", show)
            } else {
                spec(Tap::Save, Face::Tool, Icon::Download, "", "Save")
            },
            spec(Tap::Edit, Face::Tool, Icon::Pencil, "", "Edit"),
            spec(Tap::More, Face::Tool, Icon::More, "", "More"),
        ]
    }

    /// On the lower edge of the picture, while there is something to say.
    pub fn chip(self) -> Option<Spec> {
        if self.busy {
            return None;
        }
        let Some(label) = self.private.words() else {
            let (icon, label, about) = self.agent.chip()?;
            let press = Press::Card(Tap::Agent);
            let mut chip = Spec::new(press, Face::Over, Some(icon), &label, about);
            chip.able = !matches!(self.agent, Agent::Working(_));
            return Some(chip);
        };
        let (tap, about) = match self.private {
            Private::Unseen | Private::Reading => (Tap::Hide, ""),
            Private::Shown(_) => (
                Tap::Hide,
                "Black them out here, in the file and on the clipboard",
            ),
            Private::Covered(_) => (Tap::Edit, "Open it to move or remove the boxes"),
        };
        let icon = Some(Icon::Shield);
        let mut chip = Spec::new(Press::Card(tap), Face::Over, icon, &label, about);
        chip.able = self.private != Private::Reading;
        Some(chip)
    }
}

/// How a picture fits its place: as wide as the card, whole if it is wide and
/// from its top if it is long. Tiny ones are not blown up.
#[derive(Clone, Copy, Debug)]
pub struct Fit {
    pub all: (f64, f64),
    /// Left, top, width and height of the picture in there.
    pub inner: [f64; 4],
    /// How much of the height shows.
    pub part: f64,
}

pub fn fit((w, h): (u32, u32), k: f64) -> Fit {
    let (w, h) = (f64::from(w), f64::from(h));
    let wide = WIDE * k;
    let scale = (wide / w).min(k);
    let (w, h) = (w * scale, h * scale);
    let tall = h.clamp(96. * k, 264. * k).round();
    let shown = h.min(tall);
    Fit {
        all: (wide, tall),
        inner: [(wide - w) / 2., (tall - shown) / 2., w, shown],
        part: shown / h,
    }
}

impl Fit {
    /// The size of the whole card.
    pub fn card(&self, k: f64) -> (f64, f64) {
        (
            self.all.0 + 2. * EDGE * k,
            self.all.1 + (2. * EDGE + FOOT) * k,
        )
    }
}

/// The place of a card.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Seat {
    /// The left side, the lower side, width and height.
    pub at: [f64; 4],
    pub seen: bool,
    /// Only its upper edge shows.
    pub behind: bool,
}

/// Where a card waits by itself.
pub fn first((w, h): (f64, f64), k: f64) -> [f64; 4] {
    [-ASIDE * k - w, BELOW * k, w, h]
}

/// The places for cards of these sizes, the newest first. `high` is how much
/// room there is above the corner.
pub fn seats(sizes: &[(f64, f64)], pose: Pose, k: f64, high: f64) -> Vec<Seat> {
    let low = BELOW * k;
    let top = low + sizes.first().map_or(0., |size| size.1);
    let mut y = low;
    let place = |(i, &(w, h)): (usize, &(f64, f64))| {
        let n = i as f64;
        let behind = i > 0 && pose != Pose::Fan;
        let (at, seen) = match pose {
            Pose::Fan => {
                let at = [-ASIDE * k - w, y, w, h];
                y += h + APART * k;
                (at, i < FANNED && (i == 0 || y <= high))
            }
            // Only the upper edge of those behind it shows.
            _ if behind => {
                let small = w * (1. - 0.05 * n);
                let (x, up) = if pose == Pose::Lean {
                    (-(PEEK - 6. * n) * k, 8. * n)
                } else {
                    (-ASIDE * k - small, 10. * n)
                };
                ([x, top - FOOT * k, small, (up + FOOT) * k], i < PILED)
            }
            Pose::Lean => ([-PEEK * k, low, w, h], true),
            Pose::Pile => (first((w, h), k), true),
        };
        Seat { at, seen, behind }
    };
    sizes.iter().enumerate().map(place).collect()
}

/// Around the cards at these places. While the pointer is in there they stay
/// apart.
#[cfg(target_os = "macos")]
pub fn reach(ends: impl Iterator<Item = [f64; 4]>, wide: f64, k: f64) -> [f64; 4] {
    let tops = ends.take(FANNED).map(|[_, y, _, h]| y + h);
    let left = (ASIDE + 14.) * k + wide;
    [-left, -4., left + 4., tops.fold(0., f64::max) + 48. * k]
}

/// The pictures of a new card. A worker makes them, or the card and everything
/// else that moves would stand still for that long.
pub struct Pictures {
    /// How wide and tall the capture is, in pixels.
    pub size: (u32, u32),
    /// What shows on the card.
    pub small: Frame,
    /// For its way to the corner: what was on the screen of it.
    pub large: Frame,
    /// How much of the height of the capture that is.
    pub part: f64,
}

impl Pictures {
    /// `from` is how wide and tall it was on the screen, in points.
    pub fn of(picture: &Frame, from: Option<(f64, f64)>) -> Result<Self> {
        let (w, h) = (picture.width(), picture.height());
        let fit = fit((w, h), 1.);
        let upper = |part: f64, longest: f64| {
            let tall = ((f64::from(h) * part).round() as u32).clamp(1, h);
            Ok::<_, anyhow::Error>(picture.crop(Area::full(w, tall))?.shrink(longest as u32))
        };
        // A long page starts with what was on the screen of it.
        let first = from.map_or(0., |(fw, fh)| fh / fw * f64::from(w) / f64::from(h));
        let part = first.max(fit.part).min(1.);
        let sharp = from.map_or(WIDE, |(w, h)| w.max(h)) * 2.;
        Ok(Self {
            // Not larger than it is drawn, or thin lines would flicker.
            small: upper(fit.part, PICTURE.into())?,
            large: upper(part, sharp.clamp(PICTURE.into(), 1600.))?,
            part,
            size: (w, h),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CARDS: [(f64, f64); 4] = [(256., 200.), (256., 300.), (256., 150.), (256., 316.)];

    #[test]
    fn cards_apart_never_overlap_or_leave_the_screen() {
        let seats = seats(&CARDS, Pose::Fan, 1., 750.);
        for pair in seats.windows(2) {
            assert!(pair[1].at[1] >= pair[0].at[1] + pair[0].at[3] + APART);
        }
        // There is no room for the last one.
        let seen: Vec<_> = seats.iter().map(|s| s.seen).collect();
        assert_eq!(seen, [true, true, true, false]);
    }

    #[test]
    fn a_pile_shows_the_newest_and_the_edges_of_two_more() {
        for pose in [Pose::Pile, Pose::Lean] {
            let seats = seats(&CARDS, pose, 1., 750.);
            let seen: Vec<_> = seats.iter().map(|s| (s.seen, s.behind)).collect();
            let edge = (true, true);
            assert_eq!(seen, [(true, false), edge, edge, (false, true)]);
            let top = |seat: &Seat| seat.at[1] + seat.at[3];
            assert!(top(&seats[2]) > top(&seats[1]) && top(&seats[1]) > top(&seats[0]));
        }
    }

    /// The left corner is the right one in a mirror.
    #[test]
    fn a_card_is_as_far_from_the_left_edge_as_from_the_right_one() {
        for pose in [Pose::Pile, Pose::Fan, Pose::Lean] {
            for seat in seats(&CARDS, pose, 1., 750.) {
                let [x, _, w, _] = seat.at;
                let from_right = -Side::Right.mirror(x, w) - w;
                let from_left = Side::Left.mirror(x, w);
                assert_eq!(from_left, from_right);
                assert_eq!(Side::Left.mirror(from_left, w), x);
            }
        }
    }

    #[test]
    fn a_long_page_shows_its_top_and_a_tiny_picture_keeps_its_size() {
        let page = fit((1000, 9000), 1.);
        assert_eq!((page.all, page.inner[1]), ((WIDE, 264.), 0.));
        assert!(page.part < 0.13);
        let tiny = fit((40, 20), 1.);
        assert_eq!(tiny.inner, [102., 38., 40., 20.]);
    }
}
