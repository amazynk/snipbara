//! One line that someone types into. It shows the part around the caret.
use super::*;
use crate::caret::Caret;

pub struct Written<'a> {
    pub text: &'a str,
    pub caret: Caret,
    /// What to write there, until somebody does.
    pub hint: &'a str,
    pub font: Type,
}

/// What a field is drawn with.
pub struct Inks {
    pub text: u32,
    pub hint: u32,
    pub caret: u32,
    pub chosen: u32,
}

impl Written<'_> {
    /// The first letter that shows, so that the caret does as well.
    fn start(&self, c: &Canvas, room: f32) -> usize {
        let mut start = self.caret.at;
        let mut width = 0.;
        for (i, ch) in self.text[..self.caret.at].char_indices().rev() {
            width += c.width(ch.encode_utf8(&mut [0; 4]), self.font);
            if width > room {
                break;
            }
            start = i;
        }
        start
    }

    /// The place in the text that is closest to this one in the field.
    pub fn at(&self, c: &Canvas, r: Rect, x: f32) -> usize {
        let mut at = self.start(c, r.w);
        let mut edge = r.x;
        for ch in self.text[at..].chars() {
            let advance = c.width(ch.encode_utf8(&mut [0; 4]), self.font);
            if edge + advance * 0.5 > x {
                break;
            }
            at += ch.len_utf8();
            edge += advance;
        }
        at
    }

    pub fn draw(&self, c: &mut Canvas, r: Rect, inks: &Inks) {
        let y = r.mid().1;
        let start = self.start(c, r.w);
        let to = |c: &Canvas, at: usize| c.width(&self.text[start..at.max(start)], self.font);
        let x = r.x + to(c, self.caret.at);
        if self.text.is_empty() {
            c.cut(
                self.hint,
                line((r.x + 4., y), r.w - 4.),
                self.font,
                inks.hint,
            );
        } else {
            if let Some(part) = self.caret.part() {
                let from = to(c, part.start);
                let len = (to(c, part.end) - from).min(r.w - from);
                let chosen = rect(r.x + from - 1., y - 9., len + 2., 18.);
                c.fill(chosen, 3., inks.chosen);
            }
            let rest = &self.text[start..];
            c.cut(rest, line((r.x, y), r.w), self.font, inks.text);
        }
        c.fill(rect(x, y - 8., 1.5, 16.), 0., inks.caret);
    }
}
