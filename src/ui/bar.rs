//! The bar and the choice on the frozen screen, drawn by our renderer. What
//! they say comes from `bar.rs`. The Mac draws the same with AppKit, and the
//! sizes here are the ones from there.
use super::*;
use crate::{
    bar::{Face, Hint, Item, Press, Spec},
    choose::Chooser,
    plan::{Aim, Extra},
    shade::Shade,
    spring::{COMES, Feel, ROOM, Spring},
};
use snipbara_engine::AudioLevels;

pub(super) const TALL: f32 = 60.;
/// Between the bar and the edge of the screen, above a panel.
const RISE: f32 = 76.;
const TEAL: u32 = 0x35c4b6ff;
/// How wide the four little bars of a level are.
const BARS: f32 = 18.;
/// Room around a bar that floats: its shadow, and what it says above.
#[cfg(target_os = "linux")]
const AROUND: (f32, f32) = (28., 48.);

/// The bar while a recording runs, or between captures.
#[cfg(target_os = "linux")]
pub struct Strip<'a> {
    pub items: &'a [Item],
    pub hint: &'a [Hint],
    pub levels: AudioLevels,
    /// It lights up once a second.
    pub lit: bool,
    /// A red edge while something needs attention.
    pub warn: bool,
    /// Nobody needs it any more, so it goes.
    pub over: bool,
    /// Where the newest capture was loaded, for a bar that shows it.
    pub newest: Option<[f32; 4]>,
    /// How many seconds have passed since the last picture.
    pub step: f64,
}

/// The longest news and how high they are.
#[cfg(target_os = "linux")]
pub const NEWS: (f32, f32) = (660., 40.);
/// The surface for them.
#[cfg(target_os = "linux")]
pub const NEWS_ROOM: (f32, f32) = (NEWS.0 + 2. * AROUND.0, NEWS.1 + 22. + 2. * AROUND.0);

/// How large a surface it needs, however long the bar gets.
#[cfg(target_os = "linux")]
const STRIP: (f32, f32) = (640., TALL + 2. * AROUND.1);
/// How wide the one is that waits between captures.
#[cfg(target_os = "linux")]
pub const RESTS: f32 = 960.;

/// Where the bar goes on a screen. While someone chooses it is at the bottom,
/// and it stays there unless it would cover what is recorded. Returns whether
/// it is clear of that. An area with no room around it keeps the bar where it
/// was.
#[cfg(target_os = "linux")]
pub fn berth(screen: (f32, f32), zone: Option<Rect>) -> (Rect, bool) {
    let (w, h) = STRIP;
    let (left, right) = (0., screen.0 - w);
    let low = screen.1 - RISE - TALL - AROUND.1;
    let middle = rect(((screen.0 - w) / 2.).round(), low, w, h);
    let spots = [
        middle,
        rect(left, low, w, h),
        rect(right, low, w, h),
        rect(middle.x, 0., w, h),
    ];
    let clear = |spot: &Rect| zone.is_none_or(|zone| !zone.touches(*spot));
    let found = spots.into_iter().find(clear);
    (found.unwrap_or(middle), found.is_some())
}

/// What is being captured, and how that goes.
#[cfg(target_os = "linux")]
pub struct Around<'a> {
    pub zone: Rect,
    pub tone: crate::app::brackets::Tone,
    pub unseen: Option<&'a crate::linux::veil::Unseen>,
}

/// How long a corner is, how thick, and how far outside the area.
#[cfg(target_os = "linux")]
const CORNER: (f32, f32, f32) = (26., 3., 6.);

/// How large a surface the countdown needs.
#[cfg(target_os = "linux")]
pub const COUNT: f32 = 164.;

/// How large a surface the note about a marked moment needs.
#[cfg(target_os = "linux")]
const NOTE: (f32, f32) = (584., 48. + 2. * AROUND.0);

/// It goes above the bar with room for the names of the buttons, or below it
/// at the top of the screen. `bar` is the berth of the bar.
#[cfg(target_os = "linux")]
pub fn note_place(screen: (f32, f32), bar: Rect) -> Rect {
    let (w, h) = NOTE;
    let x = (bar.mid().0 - w / 2.).clamp(0., (screen.0 - w).max(0.));
    let above = bar.y + AROUND.1 - 62. - h + AROUND.0;
    let y = if above < 0. {
        bar.bottom() - AROUND.1 + 14. - AROUND.0
    } else {
        above
    };
    rect(x.round(), y.round(), w, h)
}

/// Where the bar waits between captures. It is where the one while choosing
/// comes. That one has more room, so this one needs more than a recording.
#[cfg(target_os = "linux")]
pub fn rests(screen: (f32, f32)) -> Rect {
    let wide = RESTS.min(screen.0);
    let low = screen.1 - RISE - TALL - AROUND.1;
    rect(((screen.0 - wide) / 2.).round(), low, wide, STRIP.1)
}

/// What someone sees while choosing.
pub struct Choice<'a> {
    pub chooser: &'a Chooser,
    pub aim: Aim,
    /// It will be a recording.
    pub film: bool,
    /// The desktop can keep a window out of it.
    #[cfg(target_os = "linux")]
    pub hides: bool,
    /// The size of what is chosen, in pixels.
    pub size: Option<(u32, u32)>,
    /// The screen as it stands still.
    pub frame: &'a crate::capture::Frame,
    pub items: &'a [Item],
    pub hint: &'a [Hint],
    /// Where the newest capture was loaded.
    #[cfg(target_os = "linux")]
    pub newest: Option<[f32; 4]>,
    /// How many seconds have passed since the last picture.
    pub step: f64,
}

/// Captured pixels across and down the magnifier, how large each one is, and
/// the room for the color below them.
const LOUPE: (f32, f32, f32, f32) = (15., 11., 8., 26.);

/// A piece of a button.
enum Bit<'a> {
    Gap(f32),
    Icon(Icon, f32, Shade),
    Words(&'a str, Type, Shade),
    /// A shortcut, on a key of its own. Beside the name without one it reads
    /// like a part of it.
    Key(&'a str, Shade, Shade),
}

/// How high a key on a button is, and the room beside what is on it.
const KEY: (f32, f32) = (20., 6.);

/// What is written on a button, from left to right. It is lit under the
/// pointer.
fn line(spec: &Spec, lit: bool) -> Vec<Bit<'_>> {
    use Bit::*;
    let on = spec.on == Some(true);
    let alone = |edge: f32, size: f32, shade: Shade| {
        let icon = spec.icon.map(|icon| Icon(icon, size, shade));
        [Some(Gap(edge)), icon, Some(Gap(edge))]
            .into_iter()
            .flatten()
            .collect()
    };
    let label = spec.label.as_str();
    let ink = |shade: Shade| if spec.able { shade } else { Shade::Faint };
    match spec.face {
        Face::Round if spec.icon == Some(crate::icons::Icon::Close) => alone(10., 16., Shade::Ink),
        Face::Round => alone(9., 18., ink(Shade::Ink)),
        Face::Switch => {
            let shade = if on { Shade::AccentInk } else { Shade::Sub };
            let mut bits = alone(11., 18., shade);
            if !label.is_empty() {
                // How long it waits, right beside the clock.
                bits.pop();
                bits.extend([Gap(6.), Words(label, medium(13.), shade), Gap(13.)]);
            }
            bits
        }
        Face::Target => {
            let style = if on { medium(11.) } else { regular(11.) };
            vec![Gap(7.), Words(label, style, Shade::Ink), Gap(7.)]
        }
        Face::Half => {
            let record = spec.icon == Some(crate::icons::Icon::Dot);
            let mut bits = vec![Gap(15.)];
            bits.extend(
                spec.icon
                    .map(|i| Icon(i, 16., if record { Shade::Red } else { Shade::Ink })),
            );
            bits.extend([Gap(6.), Words(label, regular(13.), Shade::Ink), Gap(15.)]);
            bits
        }
        Face::Main | Face::Record => {
            let mut bits = vec![Gap(14.)];
            bits.extend(spec.icon.map(|icon| Icon(icon, 16., Shade::White)));
            bits.extend([Gap(7.), Words(label, medium(13.), Shade::White)]);
            bits.extend(keys(spec, 18., Shade::White, Shade::KeyLoud));
            bits
        }
        Face::Meter => {
            let shade = if spec.off { Shade::Sub } else { Shade::Ink };
            let mut bits = vec![Gap(9.)];
            bits.extend(spec.icon.map(|icon| Icon(icon, 15., shade)));
            bits.push(Gap(5. + BARS + 9.));
            bits
        }
        Face::Plain | Face::Bare | Face::Danger | Face::Done if spec.icon.is_some() => {
            let done = spec.face == Face::Done;
            let mut bits = vec![Gap(14.)];
            bits.extend(spec.icon.map(|icon| {
                let shade = match icon {
                    _ if done => Shade::AccentInk,
                    crate::icons::Icon::Dot => Shade::Light,
                    _ => Shade::Ink,
                };
                Icon(icon, 16., shade)
            }));
            let style = if done { medium(13.) } else { regular(13.) };
            bits.extend([Gap(7.), Words(label, style, Shade::Ink)]);
            bits.extend(keys(spec, 18., Shade::Sub, Shade::Key));
            bits
        }
        Face::Over => {
            let shade = if lit { Shade::White } else { Shade::Ink };
            let mut bits = vec![Gap(10.)];
            bits.extend(spec.icon.map(|icon| Icon(icon, 14., shade)));
            bits.extend([Gap(6.), Words(label, medium(13.), shade)]);
            let key = if lit {
                (Shade::White, Shade::KeyLoud)
            } else {
                (Shade::Sub, Shade::Key)
            };
            bits.extend(keys(spec, 13., key.0, key.1));
            bits
        }
        Face::Dots => alone(5., 16., if lit { Shade::White } else { Shade::Ink }),
        Face::Arrow => alone(8., 18., if lit { Shade::White } else { Shade::Ink }),
        Face::Plain | Face::Bare | Face::Done => {
            let mut bits = vec![Gap(16.), Words(label, regular(13.), Shade::Ink)];
            bits.extend(keys(spec, 16., Shade::Sub, Shade::Key));
            bits
        }
        Face::Shot => vec![],
        Face::Danger => vec![Gap(16.), Words(label, regular(13.), Shade::Red), Gap(16.)],
        Face::Act | Face::Did => {
            let (ink, mark) = if spec.face == Face::Did {
                (Shade::Ink, Shade::AccentInk)
            } else {
                (Shade::White, Shade::White)
            };
            let mut bits = vec![Gap(11.)];
            bits.extend(spec.icon.map(|icon| Icon(icon, 14., mark)));
            bits.extend([Gap(5.), Words(label, medium(13.), ink), Gap(14.)]);
            bits
        }
        Face::Tool if spec.icon == Some(crate::icons::Icon::Check) => {
            alone(8., 16., Shade::AccentInk)
        }
        Face::Tool => alone(8., 16., Shade::Ink),
        Face::Shut => {
            let shade = if lit { Shade::Paper } else { Shade::Ink };
            vec![
                Gap(6.5),
                Icon(crate::icons::Icon::Close, 11., shade),
                Gap(6.5),
            ]
        }
        Face::Small => vec![Gap(11.), Words(label, regular(13.), Shade::Ink), Gap(11.)],
        Face::Wide => vec![Gap(16.), Words(label, regular(13.), Shade::Ink), Gap(16.)],
    }
}

/// The keys that do the same as the button, and its end. Without any it ends
/// after `edge`.
fn keys(spec: &Spec, edge: f32, ink: Shade, ground: Shade) -> Vec<Bit<'_>> {
    match spec.keys.as_str() {
        "" => vec![Bit::Gap(edge)],
        keys => vec![Bit::Gap(8.), Bit::Key(keys, ink, ground), Bit::Gap(9.)],
    }
}

fn wide(c: &Canvas, bits: &[Bit<'_>]) -> f32 {
    let each = bits.iter().map(|bit| match bit {
        Bit::Gap(wide) | Bit::Icon(_, wide, _) => *wide,
        Bit::Words(words, style, _) => c.width(words, *style),
        Bit::Key(words, ..) => key(c, words),
    });
    each.sum()
}

/// How wide the key for these is. One for a single sign is square.
fn key(c: &Canvas, words: &str) -> f32 {
    (c.width(words, regular(12.)).ceil() + 2. * KEY.1).max(KEY.0)
}

/// Draw it in the middle of its place.
fn write(c: &mut Canvas, r: Rect, bits: &[Bit<'_>]) {
    let dark = c.theme.dark;
    let mut x = r.x + (r.w - wide(c, bits)) / 2.;
    for bit in bits {
        match *bit {
            Bit::Gap(wide) => x += wide,
            Bit::Icon(icon, size, shade) => {
                c.icon(icon, rect(x, r.y, size, r.h), size, shade.paint(dark));
                x += size;
            }
            Bit::Words(words, style, shade) => {
                let wide = c.width(words, style);
                c.text(
                    words,
                    rect(x, r.y, wide + 1., r.h),
                    style,
                    shade.paint(dark),
                );
                x += wide;
            }
            Bit::Key(words, ink, ground) => {
                let wide = key(c, words);
                let cap = rect(x, (r.mid().1 - KEY.0 / 2.).round(), wide, KEY.0);
                c.fill(cap, 6., ground.paint(dark));
                c.center(words, cap, regular(12.), ink.paint(dark));
                x += wide;
            }
        }
    }
}

pub(super) fn space(c: &Canvas, spec: &Spec) -> (f32, f32) {
    let (least, high) = match spec.face {
        Face::Target => (62., 46.),
        Face::Shot => (46., 34.),
        Face::Meter | Face::Act | Face::Did | Face::Tool | Face::Over => (0., 28.),
        Face::Dots => (0., 26.),
        Face::Arrow => (0., 34.),
        Face::Small => (0., 26.),
        Face::Shut => (0., 24.),
        _ => (0., 36.),
    };
    // As wide as when it is on, so nothing beside it moves.
    let on = Spec {
        on: Some(true),
        ..spec.clone()
    };
    (wide(c, &line(&on, false)).max(least).ceil(), high)
}

/// Space before and after an item. The parts of one choice touch.
fn room(before: Option<&Item>, item: &Item) -> (f32, f32) {
    let face = |i: &Item| match i {
        Item::Part(spec) => Some(spec.face),
        _ => None,
    };
    let (last, this) = (before.and_then(face), face(item));
    let touching = matches!(this, Some(Face::Half | Face::Target)) && last == this;
    let left = if before.is_none() || touching { 0. } else { 4. };
    match (item, this) {
        (Item::Rule, _) => (left + 6., 6.),
        (Item::Words(_) | Item::Quote(_), _) => (left, 10.),
        (Item::Icon(..), _) => (left, 4.),
        (_, Some(Face::Main | Face::Record)) => (left + 4., 0.),
        (_, Some(Face::Shot)) => (left + 6., 8.),
        _ => (left, 0.),
    }
}

/// How long a row of these is.
fn long(c: &Canvas, items: &[Item]) -> f32 {
    let each = items.iter().enumerate().map(|(i, item)| {
        let (left, right) = room(i.checked_sub(1).map(|i| &items[i]), item);
        left + size(c, item).0 + right
    });
    each.sum()
}

/// Where each item goes. A spring takes the room that is left, and a name
/// makes do with less.
fn seats(c: &Canvas, items: &[Item], r: Rect, from: f32) -> Vec<Rect> {
    let mut x = from;
    let spare = r.right() - 12. - from - long(c, items);
    let place = |(i, item): (usize, &Item)| {
        let (left, right) = room(i.checked_sub(1).map(|i| &items[i]), item);
        x += left;
        let (own, high) = match (item, size(c, item)) {
            (Item::Spring, (_, high)) => (spare.max(0.), high),
            (Item::Name(..), (own, high)) => ((own + spare.min(0.)).max(60.), high),
            (_, size) => size,
        };
        let place = rect(x.round(), r.y + ((r.h - high) / 2.).round(), own, high);
        x += own + right;
        place
    };
    items.iter().enumerate().map(place).collect()
}

/// Where the bar is, for what is on it.
fn place(c: &Canvas, items: &[Item], rise: f32) -> Rect {
    let (w, h) = c.size();
    let long = long(c, items) + lead(items) + 12.;
    rect(((w - long) / 2.).round(), h - rise - TALL, long, TALL)
}

/// What everything that floats lies on.
pub(super) fn plate(c: &mut Canvas, r: Rect, radius: f32) {
    let dark = c.theme.dark;
    c.shadow(r, radius, 18., 6., 0x00000040);
    #[cfg(target_os = "linux")]
    let mut ground = Shade::Glass;
    // Blurred or not is all there is, so it waits until most of it shows.
    #[cfg(target_os = "linux")]
    if c.seen > 0.6
        && let Some(frost) = &mut c.frost
    {
        frost.push((r, radius));
        ground = Shade::Frost;
    }
    #[cfg(windows)]
    let ground = Shade::Glass;
    c.fill(r, radius, ground.paint(dark));
    c.border(r, radius, 0.5, Shade::Edge.paint(dark));
}

/// Space before the first item. Words and the lamp are not round like a
/// button, so they need more.
fn lead(items: &[Item]) -> f32 {
    match items.first() {
        Some(Item::Words(_)) => 24.,
        Some(Item::Lamp { .. }) => 20.,
        _ => 12.,
    }
}

const WORDS: Type = bold(13.);
const TIME: Type = bold(17.).even();
const SIZE: Type = regular(17.).even();
const WHEN: Type = regular(11.);

fn size(c: &Canvas, item: &Item) -> (f32, f32) {
    match item {
        Item::Part(spec) => space(c, spec),
        Item::Lamp { .. } => (20., 22.),
        // Room for a few more digits, so nothing moves while they change.
        Item::Time(time) => (c.width(time, TIME).ceil().max(46.), 36.),
        Item::Words(words) => (c.width(words, WORDS).ceil(), 36.),
        Item::Quote(words) => (c.width(words, regular(13.)).ceil(), 36.),
        Item::Icon(..) => (18., 18.),
        Item::Rule => (1., 30.),
        Item::Size(size) => (c.width(size, SIZE).ceil().max(46.), 36.),
        Item::Find => (268., 36.),
        Item::Spring => (0., 0.),
        Item::Name(name, when) => {
            let wide = c.width(name, WORDS).max(c.width(when, WHEN));
            (wide.ceil(), 36.)
        }
    }
}

/// A window that stays out of the recording. Nobody knows yet what is behind
/// it, so it is only covered.
#[cfg(target_os = "linux")]
fn conceal(c: &mut Canvas, pieces: &[crate::shape::Span]) {
    let pieces = pieces
        .iter()
        .map(|r| r.map(|n| n as f32))
        .map(|[x, y, w, h]| rect(x, y, w, h));
    let mut largest = Rect::default();
    for piece in pieces {
        c.fill(piece, 0., 0x1c1c1ef0);
        if piece.w * piece.h > largest.w * largest.h {
            largest = piece;
        }
    }
    let style = medium(13.);
    let words = "Not in the recording";
    let long = c.width(words, style).ceil() + 24.;
    if largest.h < 24. || largest.w < 30. {
        return;
    }
    let (x, y) = largest.mid();
    if largest.w < long + 16. {
        let icon = rect(x - 9., y - 9., 18., 18.);
        return c.icon(crate::icons::Icon::Hidden, icon, 18., 0xffffffb8);
    }
    let icon = rect(x - long / 2., y - 9., 18., 18.);
    c.icon(crate::icons::Icon::Hidden, icon, 18., 0xffffffb8);
    let place = rect(icon.right() + 7., y - 10., long, 20.);
    c.text(words, place, style, 0xffffffd9);
}

/// How the bar gets from one size to the next, the same as on the Mac. What
/// was on it before keeps its distance from the end that it is closer to, so
/// the bar takes it along. What is new shows up where it belongs.
#[derive(Clone, Default)]
pub(super) struct Sill {
    spring: Option<Spring>,
    seats: Vec<Seat>,
    /// Another bar was here just now, so it doesn't come from below.
    #[cfg(target_os = "linux")]
    here: bool,
}

#[derive(Clone)]
struct Seat {
    item: Item,
    /// How far it is from both ends.
    ends: (f32, f32),
    /// It keeps to the right one.
    right: bool,
    /// For how many seconds it has been there.
    age: f64,
}

/// It comes from this much lower, and later it goes there.
const BELOW: f64 = 46.;
#[cfg(target_os = "linux")]
const AWAY: f64 = 40.;

impl Sill {
    /// Some seconds pass on the way to this place with these items. Returns
    /// whether it isn't there yet.
    fn go(&mut self, r: Rect, items: &[Item], places: &[Rect], aside: bool, step: f64) -> bool {
        let place = |low: f64, seen: f64| {
            let [x, y, w, h] = [r.x, r.y, r.w, r.h].map(f64::from);
            [x, y + low, w, h, seen]
        };
        // A drag needs the room.
        let to = if aside { place(20., 0.) } else { place(0., 1.) };
        let first = self.spring.is_none();
        let spring = self.spring.get_or_insert_with(|| {
            let here = cfg_select! {
                target_os = "linux" => self.here,
                _ => false,
            };
            let (from, feel) = if here {
                (0., Feel::QUICK)
            } else {
                (BELOW, Feel::SOFT)
            };
            let mut spring = Spring::still(place(from, 0.));
            spring.aim(to, feel);
            spring
        });
        if spring.end() != to {
            spring.aim(to, Feel::SETTLE);
        }
        let mut moves = spring.advance(step);
        let mut old = std::mem::take(&mut self.seats);
        for (item, at) in items.iter().zip(places) {
            let ends = (at.x - r.x, r.right() - at.right());
            let known = old.iter().position(|seat| alike(&seat.item, item));
            let mut seat = match known.map(|at| old.remove(at)) {
                Some(seat) if seat.ends == ends => seat,
                Some(seat) => {
                    let by = (ends.0 - seat.ends.0).abs() - (ends.1 - seat.ends.1).abs();
                    let right = by > 0.;
                    Seat { right, ..seat }
                }
                None => Seat {
                    item: item.clone(),
                    ends,
                    right: self.seats.last().is_some_and(|before| before.right),
                    age: if first { ROOM + COMES } else { 0. },
                },
            };
            seat.ends = ends;
            seat.age += step;
            moves |= seat.age < ROOM + COMES;
            self.seats.push(seat);
        }
        moves
    }

    /// It goes where it came from. Returns whether something still shows.
    #[cfg(target_os = "linux")]
    fn leave(&mut self, step: f64) -> bool {
        let Some(spring) = &mut self.spring else {
            return false;
        };
        let mut to = spring.end();
        if to[4] > 0. {
            (to[1], to[4]) = (to[1] + AWAY, 0.);
            spring.aim(to, Feel::QUICK);
        }
        spring.advance(step)
    }

    /// Where the bar is now, and how much of it shows.
    fn now(&self, r: Rect) -> (Rect, f32) {
        let Some(spring) = &self.spring else {
            return (r, 1.);
        };
        let [x, y, w, h, seen] = spring.now().map(|n| n as f32);
        // Both sides move alike, or everything between them would tremble.
        let (left, right) = (x.round(), (x + w).round());
        (rect(left, y.round(), right - left, h), seen.clamp(0., 1.))
    }
}

impl Seat {
    /// Where it starts while the bar is here.
    fn across(&self, bar: Rect, wide: f32) -> f32 {
        if self.right {
            bar.right() - self.ends.1 - wide
        } else {
            bar.x + self.ends.0
        }
    }

    /// How much of it shows.
    fn seen(&self) -> f32 {
        ((self.age - ROOM) / COMES).clamp(0., 1.) as f32
    }
}

/// Whether one can take the place of the other.
fn alike(a: &Item, b: &Item) -> bool {
    match (a, b) {
        (Item::Part(a), Item::Part(b)) => a.press == b.press,
        _ => std::mem::discriminant(a) == std::mem::discriminant(b),
    }
}

/// Four little bars that follow a voice.
fn meter(c: &mut Canvas, r: Rect, spec: &Spec, levels: AudioLevels) {
    let peak = match spec.press {
        Press::Flip(Extra::Microphone) => levels.microphone,
        Press::Flip(Extra::System) => levels.system,
        _ => 0.,
    };
    // A quiet voice still moves them.
    let level: f32 = (1. + peak.max(1e-4).log10() / 3.).clamp(0., 1.);
    let shade = if spec.off { Shade::Faint } else { Shade::Sub };
    let color = shade.paint(c.theme.dark);
    for i in 0..4u8 {
        // The middle ones reach higher.
        let part = level * (1.25 - (f32::from(i) - 1.5).abs() * 0.32);
        let high = 18. * part.clamp(0.14, 1.);
        let x = r.x + 29. + 5. * f32::from(i);
        c.fill(rect(x, r.mid().1 - high / 2., 3., high), 1.5, color);
    }
}

impl Controls {
    /// The bar takes the place of another one that was there just now.
    #[cfg(target_os = "linux")]
    pub fn takes_over(&mut self) {
        self.sill.here = true;
    }

    /// The whole screen while someone chooses a part of it. Returns whether
    /// something still moves.
    pub fn desk(&mut self, c: &mut Canvas, v: &Choice<'_>) -> bool {
        let (w, h) = c.size();
        let all = rect(0., 0., w, h);
        c.image(all);
        self.dragging = v.chooser.dragging();
        let bar = place(c, v.items, RISE);
        let places = seats(c, v.items, bar, bar.x + lead(v.items));
        let moves = self.sill.go(bar, v.items, &places, self.dragging, v.step);
        if !self.dragging {
            self.cover(self.sill.now(bar).0);
        }
        let lit = v.chooser.lit(v.aim);
        // The words around the chosen ones stay readable.
        let (veil, shade) = match v.aim {
            Aim::Text => (0x00000032, 0x00000036),
            Aim::Area | Aim::Window | Aim::Screen | Aim::Scroll => (0x00000047, 0x0000006b),
        };
        match lit {
            None => c.fill(all, 0., veil),
            Some([x, y, wide, tall]) => {
                let r = rect(x as f32, y as f32, wide as f32, tall as f32);
                // Four pieces around what stays bright.
                for side in [
                    rect(0., 0., w, r.y),
                    rect(0., r.bottom(), w, h - r.bottom()),
                    rect(0., r.y, r.x, r.h),
                    rect(r.right(), r.y, w - r.right(), r.h),
                ] {
                    c.fill(side, 0., shade);
                }
                self.frame(c, v, r);
            }
        }
        #[cfg(target_os = "linux")]
        if v.film {
            v.chooser.concealed().iter().for_each(|w| conceal(c, w));
            self.hider(c, v);
        }
        if let Some(last) = v.chooser.last(v.aim) {
            before(c, last);
        }
        let (across, down) = v.chooser.guides();
        for line in [
            across.map(|x| rect((x as f32).round(), 0., 1., h)),
            down.map(|y| rect(0., (y as f32).round(), w, 1.)),
        ] {
            line.into_iter().for_each(|line| c.fill(line, 0., TEAL));
        }
        let (x, y) = self.mouse;
        let there = x >= 0. && (self.dragging || !self.covered());
        if there && v.chooser.precise() {
            if v.chooser.phase() == crate::bar::Phase::Aim && lit.is_none() {
                c.fill(rect(0., y.round(), w, 1.), 0., 0xffffff8c);
                c.fill(rect(x.round(), 0., 1., h), 0., 0xffffff8c);
            }
            if v.aim == Aim::Area {
                let way = (!self.dragging).then_some(bar);
                loupe(c, v, way);
            }
        }
        self.bar(c, v.items, v.hint, bar, AudioLevels::default());
        if let Some((typed, wrong)) = v.chooser.typed() {
            field(c, typed, wrong);
        }
        #[cfg(target_os = "linux")]
        self.stack(c, v.newest);
        c.seen = 1.;
        if self.dragging {
            // Nobody can press what is on its way out.
            self.forget();
        }
        moves
    }

    /// The button on the window under the pointer.
    #[cfg(target_os = "linux")]
    fn hider(&mut self, c: &mut Canvas, v: &Choice<'_>) {
        let still = matches!(v.aim, Aim::Area | Aim::Screen);
        if !v.hides || !still || self.covered() {
            return;
        }
        let size = |hidden| wide(c, &line(&crate::bar::hider(hidden), false)).ceil();
        let long = size(true).max(size(false));
        if let Some(((x, y), hidden)) = v.chooser.tag((long.into(), 28.)) {
            let r = rect((x as f32).round(), (y as f32).round(), long, 28.);
            self.cover(r);
            self.button_of(c, r, &crate::bar::hider(hidden));
        }
    }

    /// The captures from before on the bar, the newest one on top.
    #[cfg(target_os = "linux")]
    fn stack(&self, c: &mut Canvas, newest: Option<[f32; 4]>) {
        let shots = Action::Bar(Press::Shots);
        let Some(r) = self.items().iter().find(|i| i.action == shots) else {
            return;
        };
        let r = r.rect;
        let up = if self.hit() == Some(shots) { 2. } else { 0. };
        let page = rect(r.x + 1.5, r.y + 3.5, 42., 28.);
        for (x, y) in [(3. + up, -3. - up), (0., 0.)] {
            let sheet = rect(page.x + x, page.y + y, page.w, page.h);
            c.shadow(sheet, 7., 2., 1., 0x00000026);
            c.fill(sheet, 7., 0xffffffff);
            c.border(sheet, 7., 0.5, 0x0000004d);
        }
        if let Some(at) = newest {
            c.loaded_picture(page.inset(1.5), at, 5.5, false);
        }
    }

    fn frame(&mut self, c: &mut Canvas, v: &Choice<'_>, r: Rect) {
        let set = v.chooser.phase() == crate::bar::Phase::Set;
        let edge = if set || v.chooser.dragging() {
            TEAL
        } else {
            0xffffffcc
        };
        c.border(r.inset(-1.5), 0., 1.5, edge);
        if set {
            for (x, y) in [
                (r.x, r.y),
                (r.mid().0, r.y),
                (r.right(), r.y),
                (r.right(), r.mid().1),
                (r.right(), r.bottom()),
                (r.mid().0, r.bottom()),
                (r.x, r.bottom()),
                (r.x, r.mid().1),
            ] {
                let grip = rect(x - 6., y - 6., 12., 12.);
                c.shadow(grip, 6., 2.5, 1., 0x00000059);
                c.fill(grip, 6., 0xffffffff);
            }
        }
        let Some((wide, tall)) = v.size.filter(|_| v.chooser.lit(v.aim).is_some()) else {
            return;
        };
        let words = format!("{wide} × {tall}");
        let style = medium(11.).even();
        let long = c.width(&words, style).ceil() + 20.;
        // Above it, or inside if there is no room.
        let y = if r.y > 40. { r.y - 34. } else { r.y + 10. };
        let chip = rect((r.mid().0 - long / 2.).max(8.), y, long, 24.);
        // The size can be typed instead.
        let over = set && {
            self.cover(chip);
            let action = Action::Bar(Press::Size);
            self.add(chip, action, "Type a Size", "")
        };
        let back = if over {
            0x3a3a3cf5
        } else {
            Shade::Dark.paint(false)
        };
        c.fill(chip, 12., back);
        c.center(&words, chip, style, 0xffffffff);
    }

    /// The bar that floats by itself. Returns where it is, and
    /// whether it still moves.
    #[cfg(target_os = "linux")]
    pub fn strip(
        &mut self,
        c: &mut Canvas,
        v: &Strip<'_>,
        _: &crate::linux::veil::Unseen,
    ) -> (Rect, bool) {
        self.renew_below();
        let r = place(c, v.items, AROUND.1);
        let places = seats(c, v.items, r, r.x + lead(v.items));
        let moves = if v.over {
            self.sill.leave(v.step)
        } else {
            self.sill.go(r, v.items, &places, false, v.step)
        };
        let (now, _) = self.sill.now(r);
        self.cover(now);
        self.bar(c, v.items, v.hint, r, v.levels);
        if v.warn {
            let edge = Shade::Red.paint(c.theme.dark);
            c.border(now, TALL / 2., 2., edge);
        }
        if let Some(Item::Lamp { paused }) = v.items.first() {
            let at = (now.x + lead(v.items) + 5.5, now.mid().1);
            let round = |side: f32| rect(at.0 - side / 2., at.1 - side / 2., side, side);
            let shade = if *paused { Shade::Faint } else { Shade::Light };
            let color = shade.paint(c.theme.dark);
            if v.lit && !paused {
                c.fill(round(19.), 9.5, color & 0xffffff00 | 0x38);
            }
            c.fill(round(11.), 5.5, color);
        }
        self.stack(c, v.newest);
        c.seen = 1.;
        (now, moves)
    }

    /// `r` is where it will be. The one who calls this turns `c.seen` back.
    fn bar(&mut self, c: &mut Canvas, items: &[Item], hint: &[Hint], r: Rect, levels: AudioLevels) {
        let (now, seen) = self.sill.now(r);
        c.seen = seen;
        self.hint(c, hint, now);
        plate(c, now, TALL / 2.);
        let kept = std::mem::take(&mut self.sill.seats);
        let seats: Vec<_> = kept
            .iter()
            .zip(items)
            .zip(seats(c, items, r, r.x + lead(items)))
            .map(|((seat, item), at)| {
                let x = seat.across(now, at.w);
                (item, rect(x, at.y + now.y - r.y, at.w, at.h), seat.seen())
            })
            .collect();
        self.items_at(c, &seats, now, levels);
        self.sill.seats = kept;
    }

    /// Short news at the bottom of the screen. Returns where it is. `at` says
    /// how much lower than its place, and how much of it shows.
    #[cfg(target_os = "linux")]
    pub fn brief(
        &mut self,
        c: &mut Canvas,
        items: &[Item],
        at: crate::spring::State,
        _: &crate::linux::veil::Unseen,
    ) -> Rect {
        self.renew_below();
        let (w, h) = c.size();
        let mut items = items.to_vec();
        // Someone else's words make room for everything else.
        while long(c, &items) + 32. > w - 2. * AROUND.0 {
            let Some(words) = items.iter_mut().rev().find_map(|item| match item {
                Item::Quote(words) | Item::Words(words) if words.chars().count() > 9 => Some(words),
                _ => None,
            }) else {
                break;
            };
            let less = words.trim_end_matches('…').chars().count() - 4;
            *words = words.chars().take(less).chain(['…']).collect();
        }
        let wide = long(c, &items) + 32.;
        let y = h - NEWS.1 - AROUND.0 + at[1] as f32;
        let r = rect(((w - wide) / 2.).round(), y.round(), wide, NEWS.1);
        self.cover(r);
        c.seen = (at[4] as f32).clamp(0., 1.);
        plate(c, r, NEWS.1 / 2.);
        self.row(c, &items, r, r.x + 14., AudioLevels::default());
        c.seen = 1.;
        r
    }

    /// Corners around the area, and the rest of the screen a little darker.
    #[cfg(target_os = "linux")]
    pub fn around(&mut self, c: &mut Canvas, v: &Around<'_>) {
        use crate::app::brackets::Tone;
        let (w, h) = c.size();
        let r = v.zone;
        let (dark, ink) = match v.tone {
            Tone::Waiting => (0x0000005c, 0xffffffff),
            Tone::Live => (0x0000002e, 0xff383cff),
            Tone::Paused => (0x0000002e, 0xffffffff),
        };
        for side in [
            rect(0., 0., w, r.y),
            rect(0., r.bottom(), w, h - r.bottom()),
            rect(0., r.y, r.x, r.h),
            rect(r.right(), r.y, w - r.right(), r.h),
        ] {
            if side.w > 0. && side.h > 0. {
                c.fill(side, 0., dark);
            }
        }
        let (arm, thick, out) = CORNER;
        // They stay on the screen when the area goes to its edge.
        let (left, top) = ((r.x - out).max(0.), (r.y - out).max(0.));
        let (right, low) = ((r.right() + out).min(w), (r.bottom() + out).min(h));
        for (x, y) in [(0., 0.), (1., 0.), (0., 1.), (1., 1.)] {
            let at = (left + x * (right - left - arm), top + y * (low - top - arm));
            let flat = rect(at.0, at.1 + y * (arm - thick), arm, thick);
            let high = rect(at.0 + x * (arm - thick), at.1, thick, arm);
            // In front of the area it would be in the recording.
            if v.unseen.is_none() && (flat.touches(r) || high.touches(r)) {
                continue;
            }
            for bar in [flat, high] {
                c.fill(bar.inset(-0.75), 2., 0x00000040);
            }
            for bar in [flat, high] {
                c.fill(bar, 1.5, ink);
            }
        }
    }

    /// How many seconds are left, in a ring that gets shorter.
    #[cfg(target_os = "linux")]
    pub fn countdown(
        &mut self,
        c: &mut Canvas,
        left: f64,
        all: f64,
        _: &crate::linux::veil::Unseen,
    ) {
        const PARTS: u32 = 90;
        self.renew_below();
        let r = rect(0., 0., COUNT, COUNT).inset(20.);
        c.shadow(r, r.w / 2., 16., 6., 0x00000050);
        c.fill(r, r.w / 2., 0x1e1e1eeb);
        let ring = r.inset(7.);
        c.border(ring, ring.w / 2., 5., 0xffffff38);
        let (x, y) = ring.mid();
        let reach = ring.w / 2. - 2.5;
        let at = |part: f64| {
            // It starts at the top and goes around with the clock.
            let turn = part * std::f64::consts::TAU;
            let (across, up) = (turn.sin() as f32, turn.cos() as f32);
            (x + across * reach, y - up * reach)
        };
        let from = 1. - (left / all.max(0.1)).clamp(0., 1.);
        let step = (1. - from) / f64::from(PARTS);
        for i in 0..PARTS {
            let start = from + step * f64::from(i);
            c.line(at(start), at(start + step), 5., 0xffffffff);
        }
        // At least one, however little is left.
        let number = left.ceil().max(1.);
        // Each one comes up in a fifth of a second.
        let age = number - left;
        c.seen = ((age / 0.2) as f32).clamp(0., 1.);
        c.center(&format!("{number}"), r, bold(54.).even(), 0xffffffff);
        c.seen = 1.;
    }

    /// What a marked moment is about. Returns where the pointer counts.
    #[cfg(target_os = "linux")]
    pub fn note_about(
        &mut self,
        c: &mut Canvas,
        time: &str,
        note: &Written<'_>,
        at: crate::spring::State,
        _: &crate::linux::veil::Unseen,
    ) -> Rect {
        let dark = c.theme.dark;
        let (w, h) = c.size();
        let low = AROUND.0 + at[1] as f32;
        let r = rect(AROUND.0, low, w - 2. * AROUND.0, h - 2. * AROUND.0);
        let from = r.x + 42. + c.width(time, WORDS).ceil() + 14.;
        let edge = key(c, "Enter") + 24.;
        let field = rect(from, r.y, r.right() - edge - from, r.h);
        self.cover(r);
        c.seen = (at[4] as f32).clamp(0., 1.);
        plate(c, r, r.h / 2.);
        let flag = rect(r.x + 18., r.mid().1 - 8., 16., 16.);
        c.icon(Icon::Flag, flag, 16., Shade::AccentInk.paint(dark));
        let title = rect(r.x + 42., r.y, field.x - r.x - 42., r.h);
        c.text(time, title, WORDS, Shade::Ink.paint(dark));
        let accent = Shade::Accent.paint(dark);
        let inks = Inks {
            text: Shade::Ink.paint(dark),
            hint: Shade::Sub.paint(dark),
            caret: Shade::AccentInk.paint(dark),
            chosen: accent & 0xffffff00 | 0x50,
        };
        note.draw(c, field, &inks);
        self.field = Some(field);
        let enter = Bit::Key("Enter", Shade::Sub, Shade::Fill);
        write(c, rect(field.right() + 10., r.y, edge - 10., r.h), &[enter]);
        c.seen = 1.;
        r
    }

    /// The items beside each other.
    #[cfg(target_os = "linux")]
    pub(super) fn row(
        &mut self,
        c: &mut Canvas,
        items: &[Item],
        r: Rect,
        from: f32,
        levels: AudioLevels,
    ) {
        let places = seats(c, items, r, from);
        let all: Vec<_> = items.iter().zip(places).map(|(i, r)| (i, r, 1.)).collect();
        self.items_at(c, &all, r, levels);
    }

    /// Each item at its place, with how much of it shows.
    fn items_at(
        &mut self,
        c: &mut Canvas,
        items: &[(&Item, Rect, f32)],
        r: Rect,
        levels: AudioLevels,
    ) {
        let dark = c.theme.dark;
        let halves = items
            .iter()
            .filter(|(item, ..)| matches!(item, Item::Part(spec) if spec.face == Face::Half));
        let (mut from, mut to) = (f32::MAX, 0_f32);
        for (_, place, _) in halves {
            (from, to) = (from.min(place.x), to.max(place.right()));
        }
        if to > from {
            let well = rect(from, r.y + 12., to - from, 36.);
            c.fill(well, 18., Shade::Fill.paint(dark));
        }
        let all = c.seen;
        for (item, place, seen) in items {
            let place = *place;
            c.seen = all * seen;
            match item {
                Item::Part(spec) => {
                    self.button_of(c, place, spec);
                    if spec.face == Face::Meter {
                        meter(c, place, spec, levels);
                    }
                }
                Item::Rule => c.fill(place, 0., Shade::Line.paint(dark)),
                Item::Time(time) => {
                    c.text(time, place, TIME, Shade::Ink.paint(dark));
                }
                Item::Size(size) => {
                    c.text(size, place, SIZE, Shade::Sub.paint(dark));
                }
                Item::Words(words) => {
                    let place = rect(place.x, place.y, place.w + 1., place.h);
                    c.text(words, place, WORDS, Shade::Ink.paint(dark));
                }
                Item::Quote(words) => {
                    let place = rect(place.x, place.y, place.w + 1., place.h);
                    c.cut(words, place, regular(13.), Shade::Sub.paint(dark));
                }
                Item::Icon(icon, shade) => c.icon(*icon, place, 18., shade.paint(dark)),
                // The strip draws it, because only that one blinks.
                Item::Lamp { .. } | Item::Spring => {}
                // Whoever knows what is in it writes that.
                Item::Find => {
                    c.fill(place, place.h / 2., Shade::Fill.paint(dark));
                    let icon = rect(place.x + 12., place.y, 16., place.h);
                    c.icon(Icon::Search, icon, 16., Shade::Sub.paint(dark));
                    self.field = Some(rect(place.x + 36., place.y, place.w - 50., place.h));
                }
                Item::Name(name, when) => {
                    let line = |y, high| rect(place.x, place.y + y, place.w + 1., high);
                    c.cut(name, line(1., 19.), WORDS, Shade::Ink.paint(dark));
                    c.cut(when, line(20., 15.), WHEN, Shade::Sub.paint(dark));
                }
            }
        }
        c.seen = all;
    }

    pub(super) fn button_of(&mut self, c: &mut Canvas, r: Rect, spec: &Spec) {
        let dark = c.theme.dark;
        let action = Action::Bar(spec.press);
        let name = if spec.label.is_empty() {
            &spec.about
        } else {
            &spec.label
        };
        let over = if !spec.able {
            false
        } else if spec.label.is_empty() {
            self.add_bare(r, action, name, &spec.keys)
        } else {
            self.add(r, action, name, &spec.keys)
        };
        if spec.able {
            self.last(|i| {
                i.on = spec.on;
                i.about = if spec.about == *name {
                    String::new()
                } else {
                    spec.about.clone()
                };
            });
        }
        let (down, on) = (self.held(action), spec.on == Some(true));
        let ground = match spec.face {
            Face::Record if over => Some(Shade::RecordOver),
            Face::Record => Some(Shade::Record),
            Face::Main if over => Some(Shade::AccentOver),
            Face::Main => Some(Shade::Accent),
            Face::Switch if down => Some(Shade::Press),
            Face::Switch if on => Some(Shade::Fill),
            Face::Switch if over => Some(Shade::Hover),
            Face::Switch => None,
            Face::Act if over || down => Some(Shade::AccentOver),
            Face::Act => Some(Shade::Accent),
            Face::Did if over || down => Some(Shade::Press),
            Face::Did => Some(Shade::Fill),
            Face::Shut if over || down => Some(Shade::Solid),
            Face::Over | Face::Dots | Face::Arrow if over || down => Some(Shade::Accent),
            Face::Shut | Face::Over | Face::Dots | Face::Arrow => Some(Shade::Paper),
            // Whoever loaded its picture draws it.
            Face::Shot => None,
            _ if down || on => Some(Shade::Press),
            Face::Plain | Face::Small | Face::Danger if !over => Some(Shade::Fill),
            Face::Plain | Face::Small | Face::Danger => Some(Shade::Press),
            _ if over => Some(Shade::Hover),
            Face::Meter | Face::Round if spec.off => Some(Shade::Fill),
            _ => None,
        };
        let round = if spec.face == Face::Target {
            12.
        } else {
            r.h / 2.
        };
        if let Some(ground) = ground {
            c.fill(r, round, ground.paint(dark));
        }
        if matches!(
            spec.face,
            Face::Shut | Face::Over | Face::Dots | Face::Arrow
        ) {
            c.border(r, round, 0.5, 0x00000038);
        }
        let mut words = r;
        if let (Face::Target, Some(icon)) = (spec.face, spec.icon) {
            c.icon(icon, rect(r.x, r.y, r.w, 32.), 20., Shade::Ink.paint(dark));
            words = rect(r.x, r.y + 25., r.w, r.h - 25.);
        }
        write(c, words, &line(spec, over || down));
    }

    /// What to do next, above the bar.
    fn hint(&self, c: &mut Canvas, hint: &[Hint], bar: Rect) {
        if hint.is_empty() {
            return;
        }
        let style = |piece: &Hint| match piece {
            Hint::Say(_) => regular(12.),
            Hint::Key(_) => medium(12.),
        };
        let words = |piece: &Hint| match *piece {
            Hint::Say(words) | Hint::Key(words) => words,
        };
        let long: f32 = hint.iter().map(|p| c.width(words(p), style(p)) + 5.).sum();
        let r = rect(bar.mid().0 - long / 2. - 12., bar.y - 40., long + 19., 28.);
        c.fill(r, 14., Shade::Dark.paint(false));
        let mut x = r.x + 12.;
        for piece in hint {
            let wide = c.width(words(piece), style(piece));
            let ink = match piece {
                Hint::Say(_) => 0xffffffcc,
                Hint::Key(_) => 0xffffffff,
            };
            c.text(
                words(piece),
                rect(x, r.y, wide + 1., r.h),
                style(piece),
                ink,
            );
            x += wide + 5.;
        }
    }
}

/// The last area, until something else is chosen.
fn before(c: &mut Canvas, last: [f64; 4]) {
    let [x, y, w, h] = last.map(|v| v as f32);
    let r = rect(x, y, w, h);
    let (dash, gap) = (6., 5.);
    let marks = |long: f32| {
        let many = (long / (dash + gap)).ceil() as usize;
        (0..many).map(move |i| {
            let at = i as f32 * (dash + gap);
            (at, dash.min(long - at))
        })
    };
    for (at, long) in marks(r.w) {
        c.fill(rect(r.x + at, r.y, long, 1.), 0., 0xffffffb8);
        c.fill(rect(r.x + at, r.bottom() - 1., long, 1.), 0., 0xffffffb8);
    }
    for (at, long) in marks(r.h) {
        c.fill(rect(r.x, r.y + at, 1., long), 0., 0xffffffb8);
        c.fill(rect(r.right() - 1., r.y + at, 1., long), 0., 0xffffffb8);
    }
    let (words, style) = ("Last area", medium(11.));
    let long = c.width(words, style).ceil() + 18.;
    let chip = rect(r.x + 8., r.y + 8., long, 22.);
    c.fill(chip, 11., Shade::Dark.paint(false));
    c.center(words, chip, style, 0xffffffff);
}

/// The pixels around the pointer, with the one below it in the middle, and
/// its color.
fn loupe(c: &mut Canvas, v: &Choice<'_>, bar: Option<Rect>) {
    let (across, down, each, caption) = LOUPE;
    let (w, h) = (across * each, down * each);
    let all = h + caption;
    let (wide, tall) = c.size();
    // Off its hint as well.
    let way = bar.map(|b| [b.x, b.y - 44., b.w, b.h + 44.].map(f64::from));
    let (size, screen) = ((w.into(), all.into()), (wide.into(), tall.into()));
    let (x, y) = crate::shape::beside(v.chooser.pointer(), size, screen, way);
    let plate = rect((x as f32).round(), (y as f32).round(), w, all);
    c.shadow(plate, 16., 18., 6., 0x00000073);
    c.fill(plate, 16., 0x1e1e1eff);
    let full = v.frame.rect();
    let (fw, fh) = (full.w as f32, full.h as f32);
    let (ax, ay) = v.chooser.pixel(full);
    let first = |at: u32, many: f32| at as f32 - (many / 2.).floor();
    let part = [
        first(ax, across) / fw,
        first(ay, down) / fh,
        across / fw,
        all / each / fh,
    ];
    let pixels = rect(plate.x, plate.y, w, h);
    c.clip_overlays(pixels, |c| {
        c.image_enlarged(plate, part, 16., 0x1e1e1eff);
        let line = 0x6e828a47;
        for i in 1..across as u32 {
            c.fill(rect(plate.x + i as f32 * each, plate.y, 0.5, h), 0., line);
        }
        for i in 1..down as u32 {
            c.fill(rect(plate.x, plate.y + i as f32 * each, w, 0.5), 0., line);
        }
    });
    let middle = rect(
        plate.x + (w - each) / 2.,
        plate.y + (h - each) / 2.,
        each,
        each,
    );
    // It shows on any color.
    c.border(middle.inset(-1.), 0., 1., 0x1e1e1eff);
    c.border(middle, 0., 1., 0xffffffff);
    c.border(plate, 16., 1.5, 0xffffffeb);
    let rgb = v.frame.color((ax, ay));
    let copied = v.chooser.has_color();
    let words = if copied {
        "Copied".to_owned()
    } else {
        format!("#{rgb:06X}")
    };
    let style = medium(11.).even();
    let line = rect(plate.x, pixels.bottom(), w, caption);
    let long = c.width(&words, style).ceil();
    // For a recording that key turns the camera on, and in a drag no letter
    // does anything.
    let copies = !v.film && !v.chooser.dragging();
    let cap = if copies { 24. } else { 0. };
    let start = line.x + (w - 17. - long - cap) / 2.;
    let swatch = rect(start, line.mid().1 - 5.5, 11., 11.);
    c.fill(swatch, 3., rgb << 8 | 0xff);
    c.border(swatch, 3., 1., 0xffffff4d);
    c.text(
        &words,
        rect(start + 17., line.y, long + 1., caption),
        style,
        0xffffffff,
    );
    if copies {
        let cap = rect(start + 17. + long + 7., line.mid().1 - 8., 17., 16.);
        c.fill(cap, 4., 0xffffff2e);
        c.center("C", cap, medium(10.), 0xffffffdb);
    }
}

/// A size that someone types.
fn field(c: &mut Canvas, typed: &str, wrong: bool) {
    let (w, h) = c.size();
    let style = regular(22.);
    let (words, ink) = match typed {
        "" => ("1280 × 720 or 16:9".to_owned(), 0xffffff94),
        typed => (typed.replace('x', " × "), 0xffffffff),
    };
    let hint = if wrong {
        "Type a size like 1280 × 720, or a shape like 16:9"
    } else {
        crate::bar::RETURN
    };
    let long = c.width(&words, style).ceil();
    let room = long.max(230.);
    let end = c.width(hint, regular(13.)).ceil();
    let wide = 24. + room + 14. + end + 22.;
    let r = rect((w - wide) / 2., (h * 0.42 - 30.).round(), wide, 60.);
    c.shadow(r, 30., 24., 8., 0x00000059);
    c.fill(r, 30., 0x1e1e1ef0);
    c.border(r, 30., 0.5, 0xffffff33);
    c.text(&words, rect(r.x + 24., r.y, long + 1., r.h), style, ink);
    // It starts in front of the example.
    let caret = r.x + 24. + if typed.is_empty() { -2. } else { long + 2. };
    c.fill(rect(caret, r.mid().1 - 13., 1.5, 26.), 0.75, TEAL);
    let at = rect(r.x + 24. + room + 14., r.y, end + 1., r.h);
    c.text(hint, at, regular(13.), 0xffffffad);
}

#[cfg(test)]
mod key_tests {
    use super::*;

    /// "Edit Enter" read like the name of the button.
    #[test]
    fn a_shortcut_is_never_a_part_of_the_name() {
        for face in [
            Face::Main,
            Face::Record,
            Face::Plain,
            Face::Bare,
            Face::Done,
        ] {
            for icon in [None, Some(Icon::Copy)] {
                let spec = Spec::new(Press::Go, face, icon, "Edit", "").keys("Enter");
                let words: Vec<_> = line(&spec, false)
                    .into_iter()
                    .filter_map(|bit| match bit {
                        Bit::Words(words, ..) => Some((words, false)),
                        Bit::Key(words, ..) => Some((words, true)),
                        Bit::Gap(_) | Bit::Icon(..) => None,
                    })
                    .map(|(words, key)| (words.to_owned(), key))
                    .collect();
                let right = [("Edit".to_owned(), false), ("Enter".to_owned(), true)];
                assert_eq!(words, right);
            }
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn the_bar_keeps_clear_of_what_is_recorded() {
        let screen = (1920., 1080.);
        let (usual, clear) = berth(screen, None);
        assert!(clear);
        // Above it is enough room.
        assert_eq!(
            berth(screen, Some(rect(600., 200., 700., 500.))),
            (usual, true)
        );
        for zone in [
            // It covers the usual place, the lower half and all but the top.
            rect(700., 300., 500., 700.),
            rect(0., 540., 1920., 540.),
            rect(0., 200., 1920., 880.),
        ] {
            let (spot, clear) = berth(screen, Some(zone));
            assert!(clear && spot != usual && !zone.touches(spot));
        }
        let all = rect(0., 0., 1920., 1080.);
        assert_eq!(berth(screen, Some(all)), (usual, false));
    }

    /// Everything jumped to its new place while the bar was still growing. The
    /// button at the end was cut off, and new ones lay on top of it.
    #[test]
    fn the_bar_takes_its_buttons_along() {
        let part = |press| Item::Part(crate::bar::part(press, Face::Round, None, "", ""));
        let (first, last, new) = (part(Press::Shots), part(Press::Away), part(Press::Go));
        let small = rect(400., 0., 360., TALL);
        let large = rect(320., 0., 520., TALL);
        let at = |x: f32, w: f32| rect(x, 0., w, TALL);
        let mut sill = Sill::default();
        let two = [first.clone(), last.clone()];
        let step = 1. / 120.;
        while sill.go(small, &two, &[at(412., 30.), at(718., 30.)], false, step) {}
        let three = [first, new, last];
        let places = [at(332., 30.), at(640., 150.), at(798., 30.)];
        let mut pictures = 0;
        loop {
            let moves = sill.go(large, &three, &places, false, step);
            let bar = sill.now(large).0;
            let [first, new, last] = [0, 1, 2].map(|i| sill.seats[i].across(bar, places[i].w));
            assert_eq!((first - bar.x, bar.right() - last), (12., 42.));
            let over = new + 150. - last;
            assert!(over < 12. || sill.seats[1].seen() < 0.2, "{over} of it");
            pictures += 1;
            if !moves {
                break;
            }
        }
        assert_eq!((sill.now(large).0, sill.seats[1].seen()), (large, 1.));
        assert!((30..90).contains(&pictures));
    }
}
