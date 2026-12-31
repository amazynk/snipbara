//! One thing worth knowing, right after someone did it the long way. There is
//! no tour. Whoever never takes the long way never sees a tip.
use crate::capture::{Area, Frame};
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tip {
    /// The same area twice, dragged each time.
    Again,
    /// Parts of a page, one after the other.
    Page,
    /// Covering things by hand.
    Private,
    /// The same place again after something in it changed.
    Changes,
}

impl Tip {
    const ALL: [Self; std::mem::variant_count::<Self>()] =
        [Self::Again, Self::Page, Self::Private, Self::Changes];

    /// Its name in the settings file.
    const fn word(self) -> &'static str {
        match self {
            Self::Again => "again",
            Self::Page => "page",
            Self::Private => "private",
            Self::Changes => "changes",
        }
    }

    /// What it says. These keys take the last area.
    pub fn says(self, keys: &str) -> String {
        match self {
            Self::Again => format!("{keys} takes the same area again, without dragging"),
            Self::Page => "Snipbara can capture a whole page while you scroll".into(),
            Self::Private => "Snipbara can find emails, card numbers and passwords for you".into(),
            Self::Changes => "Snipbara can show what changed since the last picture".into(),
        }
    }
}

const DAY: u64 = 24 * 60 * 60;

/// Which ones someone has seen or doesn't need.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Tips {
    pub on: bool,
    known: Vec<Tip>,
    /// When the last one came, in seconds since 1970.
    last: u64,
}

impl Default for Tips {
    fn default() -> Self {
        Self {
            on: true,
            known: vec![],
            last: 0,
        }
    }
}

impl Tips {
    pub fn read(line: &str) -> Self {
        let mut words = line.split(' ');
        let on = words.next() != Some("off");
        let last = words.next().and_then(|n| n.parse().ok()).unwrap_or(0);
        let known = words.filter_map(|w| Tip::ALL.into_iter().find(|t| t.word() == w));
        Self {
            on,
            last,
            known: known.collect(),
        }
    }

    pub fn line(&self) -> String {
        let mut out = format!("{} {}", if self.on { "on" } else { "off" }, self.last);
        for tip in &self.known {
            out.push(' ');
            out.push_str(tip.word());
        }
        out
    }

    /// Someone uses it, so there is nothing to tell.
    pub fn knows(&mut self, tip: Tip) {
        if !self.known.contains(&tip) {
            self.known.push(tip);
        }
    }

    /// It could still come, today or later.
    pub fn open(&self, tip: Tip) -> bool {
        self.on && !self.known.contains(&tip)
    }

    /// At most one a day. A clock that was set back doesn't stop them.
    pub fn due(&self, tip: Tip, now: u64) -> bool {
        self.open(tip) && (now < self.last || now - self.last >= DAY)
    }

    pub fn shown(&mut self, tip: Tip, now: u64) {
        self.knows(tip);
        self.last = now;
    }
}

/// An area and its display.
pub type Place = (u32, Area);

/// Whether someone would call it the same place, dragged by hand twice.
pub fn same(a: Place, b: Place) -> bool {
    let ((on, a), (other, b)) = (a, b);
    let side = |a: u32, long: u32, b: u32, wide: u32| {
        u64::from((a + long).min(b + wide).saturating_sub(a.max(b)))
    };
    let both = side(a.x, a.w, b.x, b.w) * side(a.y, a.h, b.y, b.h);
    let size = |a: Area| u64::from(a.w) * u64::from(a.h);
    on == other && both * 5 >= (size(a) + size(b) - both) * 4
}

/// Pixels in a piece of a row.
const PIECE: usize = 64;

/// What was at a place, as a number for every piece of a row. The pieces lie on
/// a grid of the whole screen, because nobody drags the same pixels twice.
pub struct Print {
    place: Place,
    /// The column of the grid, the row, and what is there.
    pieces: Vec<(u32, u32, u64)>,
}

impl Print {
    pub fn of(frame: &Frame, place: Place) -> Self {
        let (wide, area) = (frame.width() as usize * 4, place.1);
        let first = (area.x as usize).div_ceil(PIECE);
        let end = (area.x + area.w) as usize / PIECE;
        let mut pieces = vec![];
        for y in area.y..area.y + area.h {
            let row = &frame.bgra()[y as usize * wide..][..wide];
            for column in first..end {
                let piece = &row[column * PIECE * 4..][..PIECE * 4];
                let words = piece.as_chunks::<8>().0;
                // Empty paper is everywhere.
                if words.iter().all(|w| *w == words[0]) {
                    continue;
                }
                let sum = words.iter().fold(0, |sum: u64, word| {
                    let next = sum ^ u64::from_le_bytes(*word);
                    next.wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(29)
                });
                pieces.push((column as u32, y, sum));
            }
        }
        Self { place, pieces }
    }

    /// The row of everything that is there only once in its column.
    fn single(&self) -> HashMap<(u32, u64), Option<u32>> {
        let mut rows = HashMap::new();
        for &(column, y, sum) in &self.pieces {
            rows.entry((column, sum))
                .and_modify(|row| *row = None)
                .or_insert(Some(y));
        }
        rows
    }

    /// Whether this shows the same thing as before with a difference in it.
    /// A text cursor that blinks is none.
    pub fn changed(&self, before: &Self) -> bool {
        if !same(self.place, before.place) {
            return false;
        }
        let map = |print: &Self| -> HashMap<(u32, u32), u64> {
            let pieces = print.pieces.iter();
            pieces
                .map(|(column, y, sum)| ((*column, *y), *sum))
                .collect()
        };
        let (old, new) = (map(before), map(self));
        let kept = new.iter().filter(|(at, sum)| old.get(at) == Some(sum));
        let (kept, all) = (kept.count(), old.len().max(new.len()));
        // Someone who drags again leaves out a few rows as well.
        let other = new.iter().filter(|(at, sum)| {
            let was = old.get(at);
            was.is_some_and(|was| was != *sum)
        });
        kept * 2 >= all && other.count() > 40
    }

    /// Whether this shows the same page as before, a bit further up or down.
    pub fn scrolled(&self, before: &Self) -> bool {
        if !same(self.place, before.place) {
            return false;
        }
        let old = before.single();
        let mut moves: HashMap<i64, usize> = HashMap::new();
        for (key, row) in self.single() {
            if let (Some(row), Some(Some(was))) = (row, old.get(&key)) {
                *moves.entry(i64::from(row) - i64::from(*was)).or_default() += 1;
            }
        }
        let far = moves.into_iter().filter(|(by, _)| by.abs() >= 8);
        far.map(|(_, count)| count).max() >= Some(100)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Area = Area {
        x: 100,
        y: 50,
        w: 600,
        h: 400,
    };

    /// No two rows of letters look the same.
    fn noise(x: u32, y: u32) -> u32 {
        let n = x.wrapping_mul(374_761_393) ^ y.wrapping_mul(668_265_263);
        let n = (n ^ n >> 13).wrapping_mul(1_274_126_177);
        n ^ n >> 16
    }

    /// A screen with a page on it that was scrolled this far.
    fn screen(scroll: u32) -> Frame {
        let (w, h) = (800, 500);
        let mut pixels = vec![];
        for y in 0..h {
            for x in 0..w {
                // Lines of text, and a list at the side that never moves.
                let still = x < 200;
                let at = if still { y } else { y + scroll };
                let ink = at % 20 < 12 && noise(x / 3, at) % 5 < 2;
                pixels.extend([if ink { 30 } else { 250 }; 3]);
                pixels.push(255);
            }
        }
        Frame::from_bgra(w, h, pixels).unwrap()
    }

    #[test]
    fn parts_of_a_page_are_told_from_the_same_picture_again() {
        let near = Area {
            x: 96,
            y: 57,
            w: 611,
            h: 390,
        };
        let first = Print::of(&screen(0), (1, AREA));
        assert!(!Print::of(&screen(0), (1, near)).scrolled(&first));
        assert!(Print::of(&screen(300), (1, near)).scrolled(&first));
        // Nothing of the first part is left.
        assert!(!Print::of(&screen(4000), (1, near)).scrolled(&first));
        assert!(!Print::of(&screen(300), (2, near)).scrolled(&first));
        let half = Area { w: 300, ..AREA };
        assert!(!same((1, AREA), (1, half)));
    }

    #[test]
    fn something_else_at_the_same_place_is_a_change() {
        let near = Area {
            x: 96,
            y: 57,
            w: 611,
            h: 390,
        };
        // Black at this part of it.
        let with = |x: u32, y: u32, w: u32, h: u32| {
            let frame = screen(0);
            let mut bytes = frame.bgra().to_vec();
            for y in y..y + h {
                let start = ((y * 800 + x) * 4) as usize;
                bytes[start..start + w as usize * 4].fill(0);
            }
            Frame::from_bgra(800, 500, bytes).unwrap()
        };
        let first = Print::of(&screen(0), (1, AREA));
        assert!(!Print::of(&screen(0), (1, near)).changed(&first));
        assert!(!Print::of(&with(300, 200, 2, 20), (1, near)).changed(&first));
        assert!(Print::of(&with(300, 200, 150, 60), (1, near)).changed(&first));
        assert!(!Print::of(&with(300, 200, 150, 60), (2, near)).changed(&first));
        // Nothing of it is left.
        assert!(!Print::of(&with(0, 0, 800, 500), (1, near)).changed(&first));
    }

    #[test]
    fn a_tip_comes_once_and_at_most_one_a_day() {
        let mut tips = Tips::default();
        assert!(tips.due(Tip::Again, 5 * DAY));
        tips.shown(Tip::Again, 5 * DAY);
        assert!(!tips.due(Tip::Page, 6 * DAY - 1) && tips.due(Tip::Page, 6 * DAY));
        assert!(!tips.due(Tip::Again, 9 * DAY));
        assert!(tips.due(Tip::Page, DAY));
        tips.knows(Tip::Page);
        assert_eq!(Tips::read(&tips.line()), tips);
        assert!(!Tips::read("off 0").due(Tip::Page, 9 * DAY));
    }
}
