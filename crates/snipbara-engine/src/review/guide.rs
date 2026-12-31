//! Notes as steps that someone can follow: a web page in a single file, or one
//! picture for a chat. Both only contain what the edit leaves visible.
use super::{Mark, Review, without_pointer};
use crate::{
    capture::{Area, Frame},
    jobs::Work,
    markup::{Kind, Markup},
    media::{Clip, Edit},
};
use anyhow::{Result, ensure};
use std::fmt::Write;

const RED: u32 = 0xf42d51ff;
const INK: u32 = 0x1d1d1fff;
/// Wide enough to read on a phone and on a sharp display.
const WIDE: u32 = 1400;
const EDGE: u32 = 60;
/// More than this makes the file larger and nothing clearer.
const SHARP: u32 = 2880;

struct Shot {
    note: String,
    picture: Frame,
    /// What it is about.
    focus: Area,
}

/// Finished steps. There is always one.
pub struct Guide(Vec<Shot>);

impl Review {
    pub fn guide(&self, clip: &Clip, edit: &Edit, work: &Work) -> Result<Guide> {
        edit.validate(clip.frames())?;
        edit.crop.checked(self.take.area().w, self.take.area().h)?;
        let bare = without_pointer(edit);
        let mut shots = vec![];
        let shown: Vec<_> = self.marks.iter().filter(|m| m.visible(edit)).collect();
        for (done, mark) in shown.iter().enumerate() {
            work.report((done * 100 / shown.len()) as u8)?;
            let edit = if mark.has_ink() { &bare } else { edit };
            let picture = edit.render_owned(self.frame(mark, work)?, mark.tick)?;
            let focus = focus(mark.target(edit.crop), picture.rect());
            let picture = point_out(mark, picture, edit.crop, focus)?;
            shots.push(Shot {
                note: mark.shared_note(edit).trim().to_owned(),
                picture,
                focus,
            });
        }
        ensure!(
            !shots.is_empty(),
            "All notes are cut out, cropped away or muted"
        );
        Ok(Guide(shots))
    }
}

/// The part to look at first. It keeps enough around it to recognize the place.
fn focus(target: Option<Area>, full: Area) -> Area {
    let Some(t) = target else {
        return full;
    };
    let w = (full.w / 2).max(1240).max(t.w * 3 / 2).min(full.w);
    let h = (w * 5 / 8).max(700).max(t.h * 3 / 2).min(full.h);
    let from = |start: u32, long: u32, size: u32, all: u32| {
        (start + long / 2).saturating_sub(size / 2).min(all - size)
    };
    Area {
        x: from(t.x, t.w, w, full.w),
        y: from(t.y, t.h, h, full.h),
        w,
        h,
    }
}

/// A ring leaves what someone clicked readable. The dot of a note would not.
fn point_out(mark: &Mark, picture: Frame, crop: Area, focus: Area) -> Result<Frame> {
    let unit = focus.w as f32 / 250.;
    let at = |(x, y): (f32, f32)| (x - crop.x as f32, y - crop.y as f32);
    let mut marks = vec![];
    for (wider, color) in [(0.6, 0xffffffff), (0., RED)] {
        for stroke in mark.strokes.iter() {
            let line = unit * (1. + wider);
            marks.push(match stroke[..] {
                // An arrow has a shadow that sets it apart.
                [_, _] if wider > 0. => continue,
                [p] => {
                    let (x, y) = at(p);
                    let r = unit * 7.;
                    let mut ring = Markup::new(Kind::Ellipse, (x - r, y - r), color, line);
                    ring.drag(1, (x + r, y + r), false);
                    ring
                }
                [from, to] => {
                    let mut arrow = Markup::new(Kind::Arrow, at(from), color, line);
                    arrow.drag(1, at(to), false);
                    arrow
                }
                _ => {
                    let points: Vec<_> = stroke.iter().copied().map(at).collect();
                    Markup::ink(&points, color, line)
                }
            });
        }
    }
    if marks.is_empty() {
        return Ok(picture);
    }
    let mut edit = Edit::new(picture.rect(), 1);
    edit.set_marks(marks);
    edit.render_owned(picture.into(), 0)
}

impl Guide {
    pub fn steps(&self) -> usize {
        self.0.len()
    }

    /// A page that needs nothing else. A click on a picture shows all of it.
    pub fn page(&self, title: &str, work: &Work) -> Result<String> {
        let title = escape(title);
        let mut page = String::from(include_str!("guide.html")).replace("{title}", &title);
        for (i, shot) in self.0.iter().enumerate() {
            work.report((i * 100 / self.0.len()) as u8)?;
            let (all, f) = (shot.picture.rect(), shot.focus);
            let note = escape(&shot.note);
            page.push_str("<li>\n");
            if !note.is_empty() {
                writeln!(page, "<h2>{note}</h2>")?;
            }
            let zoom = (all.w as f32 / f.w as f32).min(all.h as f32 / f.h as f32);
            // What scales around this point ends up where the close-up begins.
            let share = |at: u32, size: u32, all: u32| {
                let seen = all as f32 / zoom;
                let rest = (all as f32 - seen).max(1.);
                let from = at as f32 + (size as f32 - seen) / 2.;
                100. * from.clamp(0., rest) / rest
            };
            let (x, y) = (share(f.x, f.w, all.w), share(f.y, f.h, all.h));
            let closer = zoom > 1.02;
            let look = if closer { " class=near" } else { "" };
            writeln!(
                page,
                "<label{look} style=\"--w:{};--h:{};--x:{x:.2}%;--y:{y:.2}%;--z:{zoom:.3}\">",
                all.w, all.h
            )?;
            if closer {
                page.push_str("<input type=checkbox aria-label=\"Show the whole picture\">");
            }
            let small = shot.picture.shrink(SHARP);
            page.push_str("<img alt=\"");
            page.push_str(&note);
            page.push_str("\" src=\"data:image/png;base64,");
            base64(&small.png()?, &mut page);
            page.push_str("\"></label>\n</li>\n");
        }
        page.push_str("</ol>\n</main>\n");
        Ok(page)
    }

    /// All steps below each other.
    pub fn picture(&self, work: &Work) -> Result<Frame> {
        let room = WIDE - 2 * EDGE;
        let (mut marks, mut parts) = (vec![], vec![]);
        let mut y = EDGE;
        for (i, shot) in self.0.iter().enumerate() {
            work.report((i * 100 / self.0.len()) as u8)?;
            let (size, big) = (6.5, 26.);
            let mut number = Markup::new(Kind::Step, (0., 0.), RED, 7.6);
            number.set_text(&(i + 1).to_string());
            let mut tall = 52.;
            if !shot.note.is_empty() {
                let mut note = Markup::new(Kind::Text, (0., 0.), INK, size);
                note.set_filled(false);
                note.set_text(&shot.note);
                let left = (EDGE + 72) as f32;
                note.set_wide(Some((WIDE - EDGE) as f32 - left));
                let [_, _, _, high] = note.outline();
                tall = high.max(tall);
                note.shift(left, y as f32 + (tall - high) / 2.);
                marks.push(note);
            }
            number.shift(EDGE as f32 + big, y as f32 + 26.);
            marks.push(number);
            y += tall.ceil() as u32 + 22;
            let part = shot.picture.crop(shot.focus)?;
            let most = part.width().min(room);
            let high =
                (u64::from(part.height()) * u64::from(most) / u64::from(part.width())) as u32;
            let part = part.resize(most, high.max(1));
            parts.push((y, part));
            y += high.max(1) + 56;
        }
        let tall = y - 56 + EDGE;
        let mut pixels = vec![255; (WIDE * tall * 4) as usize];
        for (y, part) in &parts {
            lay(&mut pixels, *y, part);
        }
        let page = Frame::from_bgra(WIDE, tall, pixels)?;
        let mut edit = Edit::new(page.rect(), 1);
        edit.set_marks(marks);
        edit.render_owned(page.into(), 0)
    }
}

/// With round corners and a thin edge, so white pictures end somewhere.
fn lay(page: &mut [u8], top: u32, part: &Frame) {
    const ROUND: f32 = 18.;
    let (w, h) = (part.width() as f32, part.height() as f32);
    let line = part.width() as usize * 4;
    for (y, row) in part.bgra().chunks_exact(line).enumerate() {
        let start = ((top as usize + y) * WIDE as usize + EDGE as usize) * 4;
        let (to, from) = (
            page[start..start + line].as_chunks_mut::<4>().0,
            row.as_chunks::<4>().0,
        );
        for (x, (to, from)) in to.iter_mut().zip(from).enumerate() {
            let beyond = |at: usize, long: f32| (at as f32 + 0.5 - long / 2.).abs() - long / 2.;
            let (dx, dy) = (beyond(x, w), beyond(y, h));
            let (cx, cy) = ((dx + ROUND).max(0.), (dy + ROUND).max(0.));
            let out = cx.hypot(cy) - ROUND + (dx.max(dy) + ROUND).min(0.);
            let (seen, edge) = ((0.5 - out).clamp(0., 1.), (out + 2.).clamp(0., 1.) * 0.16);
            for (to, from) in to.iter_mut().zip(from).take(3) {
                let color = f32::from(*from) * (1. - edge);
                *to = (color * seen + f32::from(*to) * (1. - seen)).round() as u8;
            }
        }
    }
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(c),
        }
    }
    out
}

fn base64(bytes: &[u8], out: &mut String) {
    const SIGNS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    out.reserve(bytes.len().div_ceil(3) * 4);
    for part in bytes.chunks(3) {
        let all = part.iter().fold(0, |n, b| n << 8 | u32::from(*b)) << (8 * (3 - part.len()));
        for i in 0..4 {
            out.push(if i <= part.len() {
                char::from(SIGNS[(all >> (18 - 6 * i) & 63) as usize])
            } else {
                '='
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn guide(notes: &[&str], (w, h): (u32, u32), focus: Area) -> Guide {
        let pixels = [40, 160, 90, 255].repeat((w * h) as usize);
        let picture = Frame::from_bgra(w, h, pixels).unwrap();
        let shot = |note: &&str| Shot {
            note: (*note).into(),
            picture: picture.clone(),
            focus,
        };
        Guide(notes.iter().map(shot).collect())
    }

    #[test]
    fn a_page_keeps_notes_as_text_and_needs_no_other_file() {
        let close = Area {
            x: 300,
            y: 100,
            w: 200,
            h: 125,
        };
        let guide = guide(&["Click <script>“A & B”", ""], (800, 500), close);
        let page = guide.page("How to \"pay\"", &Work::headless()).unwrap();
        assert!(page.contains("<title>How to &quot;pay&quot;</title>"));
        assert!(page.contains("<h2>Click &lt;script&gt;“A &amp; B”</h2>"));
        assert_eq!(page.matches("<li>").count(), 2);
        assert_eq!(page.matches("<h2>").count(), 1);
        // A corner of the close-up stays where it is while it grows.
        assert!(page.contains("--x:50.00%;--y:26.67%;--z:4.000"));
        assert!(!page.contains("{title}") && !page.contains("http"));
        let mut out = String::new();
        for text in ["", "f", "fo", "foo", "foob"] {
            base64(text.as_bytes(), &mut out);
            out.push(' ');
        }
        assert_eq!(out, " Zg== Zm8= Zm9v Zm9vYg== ");
    }

    #[test]
    fn a_picture_has_every_step_and_long_notes_push_it_down() {
        let full = Area::full(640, 400);
        let work = Work::headless();
        let short = guide(&["Click “Apply”"], (640, 400), full);
        let short = short.picture(&work).unwrap();
        let long = "Open the settings and look for the one that says what happens. ".repeat(6);
        let two = guide(&[&long, "Done"], (640, 400), full);
        let two = two.picture(&work).unwrap();
        assert_eq!((short.width(), two.width()), (WIDE, WIDE));
        assert!(two.height() > 2 * short.height());
        // The page is white around a picture that ends before its edge.
        let row = short.height() - EDGE - 200;
        assert_eq!(short.color((EDGE + 320, row)), 0x5aa028);
        assert_eq!(short.color((EDGE + 660, row)), 0xffffff);
        assert_eq!(short.color((EDGE, short.height() - EDGE - 1)), 0xffffff);
    }
}
