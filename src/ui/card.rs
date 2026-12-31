//! The cards of finished captures and their menu on Linux. What is on them
//! comes from `pile.rs` and `bar.rs`. The Mac draws the same with AppKit.
use super::{
    bar::{plate, space},
    *,
};
use crate::{
    bar::{Entry, Face, Press, Spec, Tap},
    icons::Icon,
    linux::veil::Unseen,
    pile::{EDGE, FOOT, Fit, Foot, SHUT, TIP},
    shade::Shade,
    way::Way,
};

/// One card, as it is at this moment.
pub struct CardView<'a> {
    pub number: usize,
    pub length: Option<&'a str>,
    /// Where its plate is.
    pub at: Rect,
    pub fit: Fit,
    /// Where its picture was loaded.
    pub picture: Option<[f32; 4]>,
    pub see_through: bool,
    pub foot: Foot,
    /// How much of all of it shows, of what is on it, and of its lowest row.
    pub seen: f32,
    pub face: f32,
    pub row: f32,
    pub over: bool,
    /// It rests, so its picture can sit on whole pixels.
    pub still: bool,
    /// Seconds, for the wheel that turns while it is busy.
    pub time: f32,
}

/// A pinned picture, as it is at this moment.
pub struct PinView {
    pub number: usize,
    pub at: Rect,
    pub picture: Option<[f32; 4]>,
    pub see_through: bool,
    /// How much of it shows on its way here, once it is here, and of what it
    /// can do.
    pub seen: f32,
    pub glass: f32,
    pub tools: f32,
    pub editable: bool,
    pub still: bool,
}

/// How tall a line of a menu is, and what is around all of them.
const LINE: f32 = 30.;
const GAP: f32 = 9.;
const AROUND: f32 = 6.;
/// Its shadow.
pub const MENU_SHADE: f32 = 20.;

impl Controls {
    /// Start over with what is in the corner.
    pub fn corner(&mut self) {
        self.renew_below();
    }

    pub fn card(&mut self, c: &mut Canvas, v: &CardView<'_>, _: &Unseen) {
        if v.seen < 0.01 {
            return;
        }
        let dark = c.theme.dark;
        let r = if v.still { c.snapped(v.at) } else { v.at };
        self.cover(r);
        c.seen = v.seen;
        plate(c, r, 18.);
        c.seen = v.seen * v.face;
        if c.seen > 0.01 {
            self.picture_of(c, v, r);
            let row = rect(
                r.x + EDGE as f32,
                r.bottom() - FOOT as f32 - EDGE as f32,
                r.w - 2. * EDGE as f32,
                (FOOT + EDGE) as f32,
            );
            c.seen *= v.row;
            if c.seen > 0.01 {
                if v.foot.busy {
                    wheel(c, rect(row.x + 8., row.y + 14., 16., 16.), v.time);
                    let words = rect(row.x + 30., row.y, row.w - 30., 44.);
                    c.text(&v.foot.wait(), words, regular(13.), Shade::Sub.paint(dark));
                } else {
                    self.foot_of(c, v, row);
                }
            }
        }
        if v.over && v.face > 0.5 {
            c.seen = v.seen;
            let shut = Spec::new(on(v.number, Tap::Close), Face::Shut, None, "", SHUT);
            self.button_of(c, rect(r.x - 7., r.y - 7., 24., 24.), &shut);
        }
        c.seen = 1.;
    }

    fn picture_of(&mut self, c: &mut Canvas, v: &CardView<'_>, r: Rect) {
        let edge = EDGE as f32;
        let (wide, tall) = (v.fit.all.0 as f32, v.fit.all.1 as f32);
        let place = rect(r.x + edge, r.y + edge, wide, tall);
        self.add_bare(place, Action::Bar(Press::Grab(v.number)), TIP, "");
        c.fill(place, 12., Shade::Under.paint(c.theme.dark));
        if let Some(at) = v.picture {
            let [x, y, w, h] = v.fit.inner.map(|n| n as f32);
            let inner = rect(place.x + x, place.y + y, w, h);
            let inner = if v.still { c.snapped(inner) } else { inner };
            let full = w >= wide - 0.5 && h >= tall - 0.5;
            c.loaded_picture(inner, at, if full { 12. } else { 0. }, v.see_through);
        }
        c.border(place, 12., 0.5, 0x0000002e);
        if let Some(length) = v.length {
            tag(c, place, length);
        }
        if let Some(mut chip) = v.foot.chip() {
            let (w, h) = space(c, &chip);
            // The length of a recording is in the other corner.
            let x = match chip.press {
                Press::Card(Tap::Agent) => place.right() - 8. - w,
                _ => place.x + 8.,
            };
            if let Press::Card(tap) = chip.press {
                chip.press = on(v.number, tap);
            }
            let at = rect(x, (place.bottom() - 8. - h).round(), w, h);
            self.button_of(c, at, &chip);
        }
    }

    fn foot_of(&mut self, c: &mut Canvas, v: &CardView<'_>, r: Rect) {
        let mut x = r.right() - 3. * 32.;
        for (i, mut spec) in v.foot.row().into_iter().enumerate() {
            if let Press::Card(tap) = spec.press {
                spec.press = on(v.number, tap);
            }
            let (w, h) = space(c, &spec);
            let left = if i == 0 { r.x } else { x };
            let place = rect(left.round(), (r.y + 22. - h / 2.).round(), w, h);
            self.button_of(c, place, &spec);
            if i > 0 {
                x += w;
            }
        }
    }

    pub fn pin(&mut self, c: &mut Canvas, v: &PinView, _: &Unseen) {
        let r = if v.still { c.snapped(v.at) } else { v.at };
        let Some(picture) = v.picture else { return };
        c.seen = v.seen * v.glass;
        c.shadow(r, 12., 18., 6., 0x00000059);
        c.loaded_picture(r, picture, 12., v.see_through);
        c.border(r, 12., 0.5, 0x0000004d);
        c.seen = v.tools;
        if v.tools > 0. {
            // This corner resizes it.
            let grip = rect(r.right() - 16., r.bottom() - 16., 11., 11.);
            c.fill(grip, 5.5, 0xffffffff);
            c.border(grip, 5.5, 1., 0x00000073);
        }
        c.seen = 1.;
    }

    /// What a pin can do, above it, or below it or on it where there is no
    /// room. Returns where that is, and the slider in it.
    pub fn pin_tools(&mut self, c: &mut Canvas, v: &PinView, _: &Unseen) -> (Rect, Rect) {
        const TALL: f32 = 36.;
        const APART: f32 = 8.;
        let dark = c.theme.dark;
        let (w, h) = c.size();
        let part = |tap, icon, about: &str| {
            Spec::new(on(v.number, tap), Face::Tool, Some(icon), "", about)
        };
        let lock = "Lock in Place. Clicks go through until you unlock it.";
        let parts: Vec<_> = [
            Some(part(Tap::Lock, Icon::Lock, lock)),
            Some(part(Tap::Copy, Icon::Copy, "Copy")),
            v.editable.then(|| part(Tap::Edit, Icon::Pencil, "Edit")),
            Some(part(Tap::Close, Icon::Close, "Unpin")),
        ]
        .into_iter()
        .flatten()
        .map(|spec| (space(c, &spec), spec))
        .collect();
        let wide = 128. + parts.iter().map(|((w, _), _)| w).sum::<f32>() + 4.;
        let pin = v.at;
        let y = if pin.y - APART - TALL >= APART {
            pin.y - APART - TALL
        } else if pin.bottom() + APART + TALL <= h - APART {
            pin.bottom() + APART
        } else {
            pin.y + APART
        };
        let x = (pin.mid().0 - wide / 2.).clamp(APART, (w - APART - wide).max(APART));
        let r = rect(x.round(), y.round(), wide, TALL);
        self.cover(r);
        c.seen = v.tools;
        plate(c, r, TALL / 2.);
        let sun = rect(r.x + 13., r.y, 14., r.h);
        c.icon(Icon::Sun, sun, 14., Shade::Sub.paint(dark));
        let dial = rect(r.x + 36., r.y + 8., 84., 20.);
        self.add_bare(dial, Action::Bar(Press::Grab(v.number)), "Opacity", "");
        let least = 0.2;
        let part = (v.glass - least) / (1. - least);
        let knob = rect(dial.x + (dial.w - 14.) * part, dial.y + 3., 14., 14.);
        let rail = rect(dial.x, dial.mid().1 - 2., dial.w, 4.);
        c.fill(rail, 2., Shade::Press.paint(dark));
        let full = rect(rail.x, rail.y, knob.mid().0 - rail.x, 4.);
        c.fill(full, 2., Shade::Accent.paint(dark));
        c.fill(knob, 7., 0xffffffff);
        c.border(knob, 7., 0.5, 0x0000004d);
        let mut x = r.x + 128.;
        for ((w, h), spec) in parts {
            let place = rect(x, (r.mid().1 - h / 2.).round(), w, h);
            self.button_of(c, place, &spec);
            x += w;
        }
        c.seen = 1.;
        (r, dial)
    }

    /// How large a menu with these is, with its shadow.
    pub fn menu_size(c: &Canvas, entries: &[Entry]) -> (f32, f32) {
        let words = entries.iter().map(|entry| match entry {
            Entry::Do(title, _, "") | Entry::Head(title) => c.width(title, regular(13.)),
            Entry::One(title, ..) => c.width(title, regular(13.)) + 28.,
            Entry::Do(title, _, keys) => {
                c.width(title, regular(13.)) + 28. + c.width(keys, regular(12.))
            }
            Entry::Line => 0.,
        });
        let wide = words.fold(0., f32::max).ceil() + 2. * (AROUND + 12.) + 24.;
        let tall: f32 = entries.iter().map(high).sum();
        (
            wide.max(168.) + 2. * MENU_SHADE,
            tall + 2. * (AROUND + MENU_SHADE),
        )
    }

    /// Everything to do with a capture. `lit` is the line that the keyboard is
    /// on. Returns where the menu is.
    pub fn menu(
        &mut self,
        c: &mut Canvas,
        entries: &[Entry],
        lit: Option<usize>,
        _: &Unseen,
    ) -> Rect {
        self.renew_below();
        let dark = c.theme.dark;
        let (w, h) = c.size();
        let r = rect(0., 0., w, h).inset(MENU_SHADE);
        self.cover(r);
        c.shadow(r, 12., 14., 4., 0x00000048);
        c.fill(r, 12., Shade::Paper.paint(dark));
        c.border(r, 12., 0.5, Shade::Edge.paint(dark));
        let mut y = r.y + AROUND;
        for (i, entry) in entries.iter().enumerate() {
            let line = rect(r.x + AROUND, y, r.w - 2. * AROUND, high(entry));
            y += line.h;
            match entry {
                Entry::Line => {
                    let thin = rect(line.x + 10., line.mid().1.round(), line.w - 20., 1.);
                    c.fill(thin, 0., Shade::Line.paint(dark));
                }
                Entry::Do(title, press, _) | Entry::One(title, press, _) => {
                    let over = self.add(line, Action::Bar(*press), title, "");
                    // Whichever moved last, so only one line is lit.
                    if lit.map_or(over, |lit| lit == i) {
                        c.fill(line, 7., Shade::Press.paint(dark));
                    }
                    let danger = *press == Press::Card(Tap::Trash);
                    let ink = if danger { Shade::Red } else { Shade::Ink };
                    let words = rect(line.x + 12., line.y, line.w - 24., line.h);
                    c.text(title, words, regular(13.), ink.paint(dark));
                    match entry {
                        Entry::Do(_, _, keys) => {
                            c.right(keys, words, regular(12.), Shade::Sub.paint(dark));
                        }
                        Entry::One(_, _, chosen) => {
                            self.last(|i| i.on = Some(*chosen));
                            if *chosen {
                                let mark = rect(words.right() - 16., line.y, 16., line.h);
                                let ink = Shade::AccentInk.paint(dark);
                                c.icon(crate::icons::Icon::Check, mark, 15., ink);
                            }
                        }
                        Entry::Line | Entry::Head(_) => {}
                    }
                }
                Entry::Head(title) => {
                    let words = rect(line.x + 12., line.y, line.w - 14., line.h);
                    c.text(title, words, medium(11.), Shade::Sub.paint(dark));
                }
            }
        }
        r
    }

    /// The picture of a new capture on its way to the corner: the large one,
    /// and the one of the card over it.
    pub fn flight(c: &mut Canvas, way: &Way, [large, small]: [[f32; 4]; 2], _: &Unseen) {
        let (r, round) = (way.at, way.round);
        c.seen = way.shade;
        c.shadow(r, round, 24., 14., 0x00000066);
        c.seen = 1.;
        let [x, y, w, h] = large;
        c.loaded_picture(r, [x, y, w, h * way.part], round, false);
        c.seen = way.small;
        c.loaded_picture(r, small, round, false);
        c.seen = way.edge;
        c.border(r, round, 1., 0xffffffcc);
        c.seen = 1.;
    }
}

/// How long a recording is, in the corner of its picture.
pub(super) fn tag(c: &mut Canvas, picture: Rect, length: &str) {
    let style = medium(11.);
    let long = c.width(length, style).ceil();
    let tag = rect(picture.x + 6., picture.y + 6., long + 27., 18.);
    c.fill(tag, 9., Shade::Dark.paint(false));
    let icon = rect(tag.x + 7., tag.y, 9., tag.h);
    c.icon(Icon::Play, icon, 9., 0xffffffff);
    let words = rect(tag.x + 20., tag.y, long + 1., tag.h);
    c.text(length, words, style, 0xffffffff);
}

const fn on(number: usize, tap: Tap) -> Press {
    Press::On(number, tap)
}

fn high(entry: &Entry) -> f32 {
    match entry {
        Entry::Line => GAP,
        Entry::Do(..) | Entry::One(..) | Entry::Head(_) => LINE,
    }
}

/// Eight dots, the brightest one going round.
fn wheel(c: &mut Canvas, r: Rect, time: f32) {
    let ink = Shade::Ink.paint(c.theme.dark) & 0xffffff00;
    let turn = (time * 10.) as u32;
    for i in 0..8u32 {
        let (sin, cos) = (i as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
        let (x, y) = (r.mid().0 + sin * 6., r.mid().1 - cos * 6.);
        // It gets darker towards the one that leads.
        let back = (turn + 8 - i) % 8;
        let part = 190 - 20 * back.min(8);
        c.fill(rect(x - 1.25, y - 1.25, 2.5, 2.5), 1.25, ink | part);
    }
}
