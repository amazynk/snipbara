use super::*;

const PAGE: [u8; 4] = [250, 250, 250, 255];

/// A page to write on. Every number stands for one word.
struct Paper {
    w: u32,
    h: u32,
    bytes: Vec<u8>,
}

impl Paper {
    fn new(w: u32, h: u32) -> Self {
        let bytes = PAGE.repeat((w * h) as usize);
        Self { w, h, bytes }
    }

    fn fill(&mut self, area: Area, color: [u8; 4]) {
        for y in area.y..(area.y + area.h).min(self.h) {
            for x in area.x..(area.x + area.w).min(self.w) {
                let at = ((y * self.w + x) * 4) as usize;
                self.bytes[at..at + 4].copy_from_slice(&color);
            }
        }
    }

    /// Letters 12 pixels high, always the same for the same number.
    fn word(&mut self, x: u32, y: u32, number: u32) {
        let mut seed = number.wrapping_mul(2_654_435_761) | 1;
        for letter in 0..6 {
            for part in 0..6 {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                let (w, h) = (1 + seed % 5, 1 + (seed >> 8) % 5);
                let area = Area {
                    x: x + letter * 8 + (seed >> 16) % 3,
                    y: y + part * 2,
                    w,
                    h: h.min(12 - part * 2),
                };
                self.fill(area, [40, 40, 40, 255]);
            }
        }
    }

    /// Rows with three words each, 32 pixels apart.
    fn rows(&mut self, top: u32, numbers: impl IntoIterator<Item = u32>) {
        for (row, number) in numbers.into_iter().enumerate() {
            let y = top + row as u32 * 32;
            if y + 12 > self.h {
                break;
            }
            for (column, x) in [20, 160, 300].into_iter().enumerate() {
                self.word(x, y, number * 10 + column as u32);
            }
        }
    }

    fn frame(self) -> Frame {
        Frame::from_bgra(self.w, self.h, self.bytes).unwrap()
    }
}

/// A heading that stays where it is, and a list below it.
fn list(numbers: impl IntoIterator<Item = u32>) -> Paper {
    let mut paper = Paper::new(400, 480);
    paper.rows(20, [900, 901, 902]);
    paper.rows(140, numbers);
    paper
}

fn found(now: Paper, then: Paper) -> Option<Changes> {
    compare(&now.frame(), &then.frame(), &Work::headless()).unwrap()
}

fn holds(a: Area, x: u32, y: u32) -> bool {
    (a.x..a.x + a.w).contains(&x) && (a.y..a.y + a.h).contains(&y)
}

#[test]
fn a_word_that_changed_gets_a_box() {
    let mut now = list(1..11);
    now.fill(
        Area {
            x: 160,
            y: 204,
            w: 60,
            h: 12,
        },
        PAGE,
    );
    now.word(160, 204, 777);
    // The text cursor blinks.
    now.fill(
        Area {
            x: 380,
            y: 40,
            w: 2,
            h: 18,
        },
        [0, 0, 0, 255],
    );
    let changes = found(now, list(1..11)).unwrap();
    assert_eq!(changes.now.len(), 1, "{:?}", changes.now);
    let area = changes.now[0];
    assert!(holds(area, 180, 210) && area.w <= 52 && area.h <= 12);
    assert_eq!(changes.then.len(), 1);
    assert!(changes.gone.is_empty() && !changes.moved);

    let same = found(list(1..11), list(1..11)).unwrap();
    assert_eq!((same.count(), same.moved), (0, false));
}

/// "24.00" and "48.00" end the same.
#[test]
fn a_box_goes_around_the_whole_number() {
    let with = |digit: [u8; 4]| {
        let mut paper = list(1..11);
        for i in 0..5 {
            let area = Area {
                x: 240 + i * 9,
                y: 204,
                w: 7,
                h: 12,
            };
            let ink = if i < 2 { digit } else { [40, 40, 40, 255] };
            paper.fill(area, ink);
        }
        paper
    };
    let changes = found(with([90, 90, 90, 255]), with([10, 10, 10, 255])).unwrap();
    let number = Area {
        x: 240,
        y: 204,
        w: 43,
        h: 12,
    };
    assert_eq!((changes.now, changes.then), (vec![number], vec![number]));
}

/// The rows below a new one look different at every pixel.
#[test]
fn what_only_moved_did_not_change() {
    let more = || list([1, 2, 50, 3, 4, 5, 6, 7, 8, 9, 10]);
    let changes = found(more(), list(1..11)).unwrap();
    assert!(changes.moved);
    assert_eq!(changes.now.len(), 1, "{:?}", changes.now);
    // The new row, across all of its words.
    let area = changes.now[0];
    assert!((204..220).contains(&area.y) && area.h <= 12, "{area:?}");
    assert!(holds(area, 30, 210) && area.x + area.w > 300);
    assert_eq!(changes.then, []);

    // The other way round it is missing.
    let changes = found(list(1..11), more()).unwrap();
    assert_eq!(changes.now, [], "nothing is new");
    assert_eq!(changes.then.len(), 1, "{:?}", changes.then);
    assert_eq!(changes.gone.len(), 1);
    assert!((190..=210).contains(&changes.gone[0].y));
    assert_eq!(changes.count(), 1);
}

/// Every row ends with the same sign and has the same box behind its picture.
#[test]
fn a_new_row_is_whole_although_part_of_it_was_there_before() {
    let table = |numbers: &[u32]| {
        let mut paper = list([]);
        paper.rows(140, numbers.iter().copied());
        for row in 0..numbers.len() as u32 {
            let y = 140 + row * 32;
            paper.word(360, y, 5);
            let back = Area {
                x: 2,
                y,
                w: 14,
                h: 12,
            };
            paper.fill(back, [180, 220, 180, 255]);
        }
        paper
    };
    let now = table(&[1, 2, 50, 3, 4, 5, 6, 7]);
    let changes = found(now, table(&[1, 2, 3, 4, 5, 6, 7])).unwrap();
    assert_eq!(changes.at, (0, 0));
    assert_eq!(changes.now.len(), 1, "{:?}", changes.now);
    let area = changes.now[0];
    assert!(holds(area, 372, 210), "{area:?}");
    assert!((200..=204).contains(&area.y) && area.y + area.h <= 216);
}

/// Nobody drags over exactly the same area twice.
#[test]
fn two_areas_dragged_by_hand_still_match() {
    let work = Work::headless();
    let screen = |numbers: Vec<u32>| list(numbers).frame();
    let then = screen((1..11).collect());
    let now = screen(vec![1, 2, 3, 40, 5, 6, 7, 8, 9, 10]);
    let part = |x, y, w, h| Area { x, y, w, h };
    let old = then.crop(part(10, 7, 380, 440)).unwrap();
    let new = now.crop(part(3, 12, 391, 452)).unwrap();
    let changes = compare(&new, &old, &work).unwrap().unwrap();
    assert_eq!(changes.at, (7, -5));
    // The words of the fourth row, which is at 236 on the screen.
    assert_eq!(changes.now.len(), 3, "{:?}", changes.now);
    assert!(holds(changes.now[0], 30, 236 + 6 - 12));
    assert!(changes.gone.is_empty() && !changes.moved);

    let other = list(300..320).frame().crop(part(0, 130, 400, 350)).unwrap();
    assert!(compare(&other, &old, &work).unwrap().is_none());
}
