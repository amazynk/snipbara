//! The strip with the captures from before on Linux: their pictures, and a row
//! with what to do. The Mac draws the same with AppKit.
use super::{
    bar::{TALL as ROW, plate, space},
    card::tag,
    *,
};
use crate::{
    bar::{Face, Item, Press, Reel, Spec, Still, Tap},
    icons::Icon,
    linux::veil::Unseen,
    reel::{self, ABOVE, ARROW, HIGH, SIDE, TALL},
    shade::Shade,
    spring::State,
};
use snipbara_engine::AudioLevels;

/// What is around it on its surface, and how high that is. It keeps the
/// distance of the bar from the edge of the screen.
const AROUND: f32 = 28.;
const RISE: f32 = 26.;
pub const REEL_ROOM: (f32, f32) = (AROUND, TALL as f32 + ROW + AROUND + RISE + 16.);

pub struct ReelView<'a> {
    pub reel: &'a Reel,
    pub items: &'a [Item],
    /// Where the picture of each one was loaded.
    pub pictures: &'a [Option<[f32; 4]>],
    /// How far it has moved on.
    pub from: f32,
    pub wide: f32,
    /// How much lower it is than its place, and how much of it shows.
    pub at: State,
    /// The one under the pointer, and how much of its buttons shows.
    pub lit: Option<(usize, f32)>,
    /// What someone is looking for.
    pub field: Option<Written<'a>>,
}

/// Where the strip rests on a surface of this size.
pub fn reel_place((w, h): (f32, f32), wide: f32) -> Rect {
    let high = TALL as f32 + ROW;
    let y = (h - RISE - high).round();
    rect(((w - wide) / 2.).round(), y, wide, high)
}

impl Controls {
    /// Returns where it is.
    pub fn reel(&mut self, c: &mut Canvas, v: &ReelView<'_>, _: &Unseen) -> Rect {
        self.renew_below();
        let dark = c.theme.dark;
        let still = reel_place(c.size(), v.wide);
        let r = rect(
            still.x,
            (still.y + v.at[1] as f32).round(),
            still.w,
            still.h,
        );
        c.seen = (v.at[4] as f32).clamp(0., 1.);
        self.cover(r);
        plate(c, r, ROW / 2.);
        let film = rect(r.x, r.y, r.w, TALL as f32);
        c.clip_overlays(film, |c| {
            c.fill(r, ROW / 2., Shade::Fill.paint(dark));
            let line = rect(film.x, film.bottom() - 0.5, film.w, 0.5);
            c.fill(line, 0., Shade::Line.paint(dark));
            let mut x = r.x + SIDE as f32 - v.from;
            for (index, still) in v.reel.stills.iter().enumerate() {
                let wide = reel::wide(still) as f32;
                let page = rect(x, r.y + ABOVE as f32, wide, HIGH as f32);
                x += wide + reel::APART as f32;
                if page.touches(film.inset(-20.)) {
                    let seen = page.clip(film);
                    self.still(c, v, index, still, page, seen);
                }
            }
        });
        if v.reel.stills.is_empty() {
            let words = film.inset(SIDE as f32);
            let lines = v.reel.none.lines().count() as f32;
            for (i, line) in v.reel.none.lines().enumerate() {
                let down = (i as f32 - (lines - 1.) / 2.) * 20.;
                let at = rect(words.x, words.y + down, words.w, words.h);
                c.center(line, at, regular(13.), Shade::Sub.paint(dark));
            }
        }
        let all = reel::all(v.reel) as f32;
        for (on, icon, about, more) in [
            (false, Icon::Back, "Newer Captures", v.from > 1.),
            (
                true,
                Icon::Next,
                "Older Captures",
                v.from + v.wide < all - 1.,
            ),
        ] {
            if more {
                let side = ARROW as f32;
                let x = if on {
                    r.right() - side - 10.
                } else {
                    r.x + 10.
                };
                let place = rect(x, (film.mid().1 - side / 2.).round(), side, side);
                let spec = Spec::new(Press::Page(on), Face::Arrow, Some(icon), "", about);
                self.button_of(c, place, &spec);
            }
        }
        let row = rect(r.x, r.bottom() - ROW, r.w, ROW);
        // Round like the end of the strip, so it needs less room than words.
        let from = if v.field.is_some() { 12. } else { 24. };
        self.row(c, v.items, row, row.x + from, AudioLevels::default());
        if let (Some(field), Some(place)) = (&v.field, self.field) {
            let accent = Shade::Accent.paint(dark);
            let inks = Inks {
                text: Shade::Ink.paint(dark),
                hint: Shade::Sub.paint(dark),
                caret: Shade::AccentInk.paint(dark),
                chosen: accent & 0xffffff00 | 0x50,
            };
            field.draw(c, place, &inks);
        }
        c.seen = 1.;
        r
    }

    /// One of the pictures. `seen` is the part of it that is on the strip.
    fn still(
        &mut self,
        c: &mut Canvas,
        v: &ReelView<'_>,
        index: usize,
        still: &Still,
        page: Rect,
        seen: Rect,
    ) {
        let dark = c.theme.dark;
        self.add_bare(seen, Action::Bar(Press::Grab(index)), &still.name, "");
        let chosen = v.reel.chosen == index;
        self.last(|i| i.on = Some(chosen));
        let lit = v.lit.filter(|(i, _)| *i == index).map(|(_, glow)| glow);
        if chosen || lit.is_some() {
            let shade = if chosen { Shade::Accent } else { Shade::Faint };
            c.border(page.inset(-5.), 13., 3., shade.paint(dark));
        }
        c.shadow(page, 8., 6., 3., 0x00000033);
        c.fill(page, 8., Shade::Under.paint(dark));
        if let (Some(at), Some(picture)) =
            (v.pictures.get(index).copied().flatten(), &still.picture)
        {
            let frame = picture.frame();
            let (w, h) = (frame.width() as f32, frame.height() as f32);
            // As large as it was, or as large as it fits.
            let fits = (page.w / w).min(page.h / h);
            let scale = if still.tiny { fits.min(1.) } else { fits };
            let (w, h) = (w * scale, h * scale);
            let full = w >= page.w - 1. && h >= page.h - 1.;
            let inner = if full {
                page
            } else {
                rect(page.mid().0 - w / 2., page.mid().1 - h / 2., w, h)
            };
            let round = if full { 8. } else { 0. };
            c.loaded_picture(inner, at, round, frame.translucent());
        }
        c.border(page, 8., 0.5, 0x00000033);
        if !still.length.is_empty() {
            tag(c, page, &still.length);
        }
        if let Some(glow) = lit {
            let before = c.seen;
            c.seen *= glow;
            c.fill(page, 8., 0x00000052);
            self.tools(c, index, page);
            c.seen = before;
        }
    }

    /// What people do most in the middle, and the dots in the corner.
    fn tools(&mut self, c: &mut Canvas, index: usize, page: Rect) {
        let one = |tap, face, icon, name, about| {
            Spec::new(Press::On(index, tap), face, Some(icon), name, about)
        };
        let copy = one(Tap::Copy, Face::Over, Icon::Copy, "Copy", "");
        let edit = one(Tap::Edit, Face::Over, Icon::Pencil, "Edit", "");
        let ((cw, high), (ew, _)) = (space(c, &copy), space(c, &edit));
        let (wide, apart) = (cw.max(ew), 8.);
        let (x, y) = (page.mid().0 - wide / 2., page.mid().1 - high - apart / 2.);
        for (spec, y) in [(copy, y), (edit, y + high + apart)] {
            self.button_of(c, rect(x.round(), y.round(), wide, high), &spec);
        }
        let more = one(Tap::More, Face::Dots, Icon::More, "", "More");
        let (w, h) = space(c, &more);
        self.button_of(c, rect(page.right() - w - 5., page.y + 5., w, h), &more);
    }
}
