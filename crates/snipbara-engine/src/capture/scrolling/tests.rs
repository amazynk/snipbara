//! Pages that once lost their place or came out wrong, one for each reason.
//!
//! They are all drawn here. So every pixel of the result is known, and there
//! is no picture of anyone's page in the project.
//!
//! What helps one page often breaks another, so this has to stay quick enough
//! to run after every change. When a page fails out there, draw what is special
//! about it and add it here first.
use super::{super::stitch::View, Page};
use crate::capture::{Alignment, Area, Frame};
use sheet::{Rng, Sheet, noise};
use std::{ops::Range, thread};

mod sheet;

/// The size of most views.
const W: usize = 900;
const H: usize = 640;

/// A page, and what a window shows of it.
struct Site<'a> {
    /// All that scrolls.
    page: &'a Sheet,
    height: usize,
    /// What the view shows after it has been at all of these rows.
    view: &'a (dyn Fn(&[usize]) -> Sheet + Sync),
    /// The lines at both ends of it with something in front of the page.
    ends: (usize, usize),
    /// The columns that scroll.
    columns: Range<usize>,
    /// What changes on its own, by its column and its row in the page.
    lives: &'a (dyn Fn(usize, usize) -> bool + Sync),
    /// How much of a view has to be known already to find it, in percent.
    enough: usize,
    /// While there is nothing to see, nobody can tell how far a page went.
    blank: bool,
}

/// It may lose its place for this many views in a row. The app says nothing
/// before a third of a second has passed.
const PATIENCE: usize = 5;

/// Nothing changes on its own.
const CALM: &(dyn Fn(usize, usize) -> bool + Sync) = &|_, _| false;

impl<'a> Site<'a> {
    fn new(page: &'a Sheet, view: &'a (dyn Fn(&[usize]) -> Sheet + Sync)) -> Self {
        Self {
            page,
            height: H,
            view,
            ends: (0, 0),
            columns: 0..page.w,
            lives: CALM,
            enough: 40,
            blank: false,
        }
    }

    /// Scroll in all of these ways, and list everything that goes wrong.
    #[track_caller]
    fn check(&self, paths: &[(&str, Vec<usize>)]) {
        let wrong: Vec<_> = thread::scope(|scope| {
            let runs = paths.iter().map(|(name, path)| {
                scope.spawn(move || self.follow(path).err().map(|e| format!("{name}: {e}")))
            });
            let runs: Vec<_> = runs.collect();
            let done = runs.into_iter().map(|run| run.join().unwrap());
            done.flatten().collect()
        });
        assert!(wrong.is_empty(), "\n  {}\n", wrong.join("\n  "));
    }

    fn follow(&self, path: &[usize]) -> Result<(), String> {
        let (w, h) = (self.page.w, self.height);
        let area = Area {
            x: 0,
            y: 0,
            w: w as u32,
            h: h as u32,
        };
        let mut pages = Page::new(area, None).unwrap();
        let end = self.page.h - h;
        // The first and the last row so far, and what was to see there.
        let (mut first, mut last) = ((path[0], vec![]), (path[0], vec![]));
        let mut at = path[0];
        let mut lost = 0;
        for (t, &top) in path.iter().enumerate() {
            let view = (self.view)(&path[..=t]);
            assert_eq!((view.w, view.h), (w, h));
            let found = pages.push(View {
                pixels: view.px.as_flattened(),
                pitch: w * 4,
                area,
            });
            if found == Alignment::Full {
                return Err(format!("too long at view {t}"));
            }
            // A pixel more or less can take another view until it is noticed.
            let missed = found == Alignment::Still && top != at;
            if found == Alignment::Seeking || missed {
                let known = (top + h).min(last.0 + h).saturating_sub(top.max(first.0));
                let common = known.min(h - at.abs_diff(top).min(h));
                // Without a line in it, one view is like the other.
                let lines = self.ends.0..h - self.ends.1;
                let plain = lines.clone().all(|y| view.row(y) == view.row(lines.start));
                let near = missed && (top.abs_diff(at) <= 3 || plain);
                if common * 100 >= h * self.enough && !near {
                    lost += 1;
                }
                if lost > PATIENCE {
                    return Err(format!(
                        "still lost at view {t} of {}, row {top}",
                        path.len()
                    ));
                }
                continue;
            }
            (at, lost) = (top, 0);
            if top <= first.0 {
                first.1.retain(|_| top == first.0);
                first = (top, first.1);
                first.1.push(view.clone());
            }
            if top.min(end) >= last.0 {
                last.1.retain(|_| top == last.0);
                last = (top.min(end), last.1);
                last.1.push(view);
            }
            let Some(down) = pages.0.iter().find(|page| !page.is_sideways()) else {
                return Err(format!("took it for scrolling sideways at view {t}"));
            };
            let size = down.size().1 as usize;
            let should = last.0 - first.0 + h;
            if size != should && !self.blank && top <= end && !path[..t].iter().any(|&p| p > end) {
                return Err(format!(
                    "at view {t}, row {top}, there are {size} rows and not {should}"
                ));
            }
        }
        if lost > 0 {
            return Err(format!("lost at the end, row {}", path[path.len() - 1]));
        }
        let lead = pages.lead();
        let stitch = pages.0.swap_remove(lead);
        if stitch.is_sideways() {
            return Err("shows more to the side than down".into());
        }
        let pane = stitch.pane();
        let made = stitch.finish().unwrap();
        self.compare(&made, pane, (first.0, &first.1), (last.0, &last.1))
    }

    /// Whether the result shows the page from one view to another.
    fn compare(
        &self,
        made: &Frame,
        pane: Range<usize>,
        (first, starts): (usize, &[Sheet]),
        (last, ends): (usize, &[Sheet]),
    ) -> Result<(), String> {
        let h = self.height;
        let columns = self.columns.clone();
        if pane.start > columns.start || pane.end < columns.end {
            return Err(format!("only shows the columns {pane:?} of {columns:?}"));
        }
        let rows = made.bgra().as_chunks::<4>().0.chunks_exact(pane.len());
        let rows: Vec<_> = rows
            .map(|row| &row[columns.start - pane.start..columns.end - pane.start])
            .collect();
        let all = last - first + h;
        // What each row can look like. Both ends have seen more than one view.
        let truth = |y: usize| {
            let mut looks = vec![];
            if y < self.ends.0 {
                looks.extend(starts.iter().map(|view| view.row(y)));
            } else if y >= all - self.ends.1 {
                looks.extend(ends.iter().map(|view| view.row(y + h - all)));
            } else {
                looks.push(self.page.row(first + y));
            }
            looks
                .iter_mut()
                .for_each(|row| *row = &row[columns.clone()]);
            looks
        };
        let same = |y: usize, row: &[[u8; 4]]| {
            let looks = truth(y);
            looks.contains(&row)
                || row.iter().enumerate().all(|(x, p)| {
                    looks.iter().any(|look| look[x] == *p)
                        || (self.lives)(columns.start + x, first + y)
                })
        };
        if self.blank {
            // Everything has to be there once and in order.
            let mut made = rows;
            made.dedup();
            let mut should: Vec<_> = (0..all).collect();
            should.dedup_by(|b, a| truth(*a) == truth(*b));
            let pairs = should.iter().zip(&made);
            return match pairs.clone().find(|&(&y, row)| !same(y, row)) {
                Some((y, _)) => Err(format!("row {} is missing", first + y)),
                None if made.len() != should.len() => Err(format!(
                    "has {} changes and not {}",
                    made.len(),
                    should.len()
                )),
                None => Ok(()),
            };
        }
        // It may leave out empty rows past the last view.
        let gone = all.saturating_sub(rows.len());
        let plain = |mut lines: Range<usize>| {
            let one = truth(lines.start)[0][0];
            lines.all(|y| truth(y)[0].iter().all(|p| *p == one))
        };
        let skip = usize::from(gone > 0 && !plain(all - gone..all)) * gone;
        if rows.len() > all || gone > 0 && (gone > h / 10 || !plain(skip..skip + 1)) {
            return Err(format!("has {} rows and not {all}", rows.len()));
        }
        let mut wrong = (0..rows.len()).filter(|&y| !same(y + skip, rows[y]));
        match wrong.next() {
            None => Ok(()),
            Some(y) => Err(format!(
                "row {y} of {all} is wrong, and {} more",
                wrong.count()
            )),
        }
    }
}

/// Nobody scrolls right away, or is done right after. These are about 0.1 and
/// half a second.
const REST: usize = 7;
const AFTER: usize = 30;

/// The same distance from view to view.
fn steady(from: usize, step: isize, views: usize) -> Vec<usize> {
    let far = |t: usize| step * t.saturating_sub(REST) as isize;
    let at = |t: usize| (from as isize + far(t.min(views + REST))).max(0) as usize;
    (0..views + REST + AFTER).map(at).collect()
}

/// A few flicks one after the other. Each slows down on its own.
fn flicks(from: usize, step: isize, end: usize) -> Vec<usize> {
    let (mut path, mut at) = (vec![from; REST], from as f64);
    for _ in 0..3 {
        let mut speed = step as f64;
        while speed.abs() > 1. {
            at = (at + speed).clamp(0., end as f64);
            speed *= 0.88;
            path.push(at.round() as usize);
        }
    }
    path
}

/// Like fingers: faster and slower, back and forth, with a rest now and then.
fn wander(seed: u64, most: usize, from: usize, end: usize) -> Vec<usize> {
    let mut r = Rng::new(seed);
    let (mut at, mut speed, mut goal) = (from as f64, 0f64, 0f64);
    let step = |t: usize| {
        if t % 24 == REST {
            let way = [1., 1., -1., 0.][r.next(4)];
            goal = way * (r.next(1000) as f64 / 1000.).powi(2) * most as f64;
        }
        speed += (goal - speed) * 0.15;
        at = (at + speed).clamp(0., end as f64);
        at.round() as usize
    };
    (0..100).map(step).collect()
}

/// From anywhere to anywhere, often too far to follow.
fn jumps_of(seed: u64, height: usize, end: usize) -> Vec<usize> {
    let mut r = Rng::new(seed);
    let mut at = r.next(end);
    let jump = |_| {
        let most = [20, height / 4, height * 3 / 4, height * 5 / 4][r.next(4)];
        let far = r.next(most) as isize;
        let far = if r.next(3) == 0 { -far } else { far };
        at = (at as isize + far).clamp(0, end as isize) as usize;
        at
    };
    (0..25).map(jump).collect()
}

/// The usual ways to scroll through a page.
fn ways(height: usize, end: usize) -> Vec<(&'static str, Vec<usize>)> {
    let most = height / 7;
    let mut ways = vec![
        ("slowly down", steady(200, 3, 40)),
        ("down", steady(100, 47, 50)),
        (
            "fast down",
            steady(0, height as isize * 2 / 5, end * 5 / 2 / height),
        ),
        ("slowly up", steady(end - 100, -2, 40)),
        ("up", steady(end, -61, 50)),
        ("flicks", flicks(300, height as isize / 4, end)),
        ("flicks up", flicks(end, -(height as isize) / 4, end)),
        ("back and forth", wander(3, most, end / 3, end)),
        ("back and forth again", wander(8, most, end / 2, end)),
    ];
    for (_, path) in &mut ways {
        path.iter_mut().for_each(|top| *top = end.min(*top));
    }
    ways
}

/// Rows of text, headings and pictures.
fn article(w: usize, h: usize) -> Sheet {
    let mut page = Sheet::new(w, h, 255);
    let (mut r, mut y) = (Rng::new(5), 30);
    while y + 220 < h {
        match r.next(7) {
            0 => {
                page.text(40, y, 3, 20, &r.words(18));
                y += 46;
            }
            1 => {
                page.picture(40..w - 40, y..y + 150, &mut r);
                y += 174;
            }
            _ => {
                for _ in 0..2 + r.next(5) {
                    let long = (w - 80) / 12;
                    let short = r.next(8).pow(2) % long;
                    let line = r.words(long - short);
                    page.text(40, y, 2, 50, &line);
                    y += 26;
                }
                y += 20;
            }
        }
    }
    page
}

fn plain(page: &Sheet, height: usize) -> impl Fn(&[usize]) -> Sheet {
    move |past| page.part(past[past.len() - 1], height)
}

#[test]
fn an_article() {
    let page = article(W, 5000);
    Site::new(&page, &plain(&page, H)).check(&ways(H, 5000 - H));
}

#[test]
fn a_dark_page() {
    let mut page = article(W, 4000);
    for p in &mut page.px {
        *p = [
            30 + (255 - p[0]) / 2,
            28 + (255 - p[1]) / 2,
            26 + (255 - p[2]) / 2,
            255,
        ];
    }
    Site::new(&page, &plain(&page, H)).check(&ways(H, 4000 - H));
}

#[test]
fn small_and_narrow_areas() {
    for (w, h) in [(420, 220), (230, 640)] {
        let page = article(w, 3000);
        let view = plain(&page, h);
        let mut site = Site::new(&page, &view);
        site.height = h;
        site.check(&ways(h, 3000 - h));
    }
}

// The next view always has something in common with this one, but less and less.
#[test]
fn a_long_photo_that_hardly_changes() {
    let mut page = Sheet::new(W, 3000, 0);
    for y in 0..3000 {
        for x in 0..W {
            let wave = |a: f32, b: f32| (x as f32 * a + y as f32 * b).sin() * 45.;
            let v = 128. + wave(0.011, 0.009) + wave(0.031, -0.021) + wave(-0.007, 0.043);
            let grain = (noise(x, y, 0) % 5) as f32;
            let v = (v + grain).clamp(0., 255.) as u8;
            page.px[y * W + x] = [v, v / 2 + 90, v / 3 + 60, 255];
        }
    }
    Site::new(&page, &plain(&page, H)).check(&ways(H, 3000 - H));
}

/// Cards in three columns. Each has a picture on top.
struct Cards {
    page: Sheet,
    spots: Vec<(usize, usize)>,
}

const CARD: (usize, usize) = (268, 170);

fn cards(rows: usize) -> Cards {
    let mut page = Sheet::new(W, 80 + rows * 300, 246);
    // A grain that repeats, as on the page where this first went wrong.
    for (i, p) in page.px.iter_mut().enumerate() {
        let v = 240 + (noise(i % W % 200, i / W % 200, 9) % 12) as u8;
        *p = [v, v, v, 255];
    }
    let mut r = Rng::new(21);
    let mut spots = vec![];
    for row in 0..rows {
        for column in 0..3 {
            let (x, y) = (24 + column * 292, 80 + row * 300);
            page.fill(x..x + CARD.0, y..y + 270, [255; 3]);
            page.text(x + 12, y + CARD.1 + 14, 2, 20, &r.words(18));
            page.text(x + 12, y + CARD.1 + 44, 2, 130, &r.words(20));
            page.text(x + 12, y + CARD.1 + 70, 2, 130, &r.words(12));
            spots.push((x, y));
        }
    }
    Cards { page, spots }
}

impl Cards {
    fn film(&self, x: usize, row: usize) -> bool {
        let inside = |&(a, b): &(usize, usize)| {
            (a..a + CARD.0).contains(&x) && (b..b + CARD.1).contains(&row)
        };
        self.spots.iter().any(inside)
    }

    /// The cards slide in once they come into view, and their films play even
    /// while the page rests.
    fn view(&self, past: &[usize]) -> Sheet {
        let (t, top) = (past.len() - 1, past[past.len() - 1]);
        let mut out = self.page.part(top, H);
        for &(x, y) in &self.spots {
            let seen = |&top: &usize| y + 270 > top && y + 30 < top + H;
            if !seen(&top) {
                continue;
            }
            let age = past.iter().rev().take_while(|p| seen(p)).count();
            if age <= 6 && age <= t {
                out.slide(&self.page, (x..x + CARD.0, y..y + 270), top, age);
            }
            out.film(x..x + CARD.0, (y, top), CARD.1, t + x);
        }
        out.bar(56, 7);
        out
    }
}

// onepagelove.com, where it lost its place in 167 of 181 views.
#[test]
fn cards_that_slide_in_and_play_films() {
    let cards = cards(14);
    let view = |past: &[usize]| cards.view(past);
    let lives = |x: usize, row: usize| cards.film(x, row);
    let mut site = Site::new(&cards.page, &view);
    (site.ends, site.lives) = ((56, 0), &lives);
    let end = cards.page.h - H;
    site.check(&[
        ("slowly", steady(0, 5, 60)),
        ("down", steady(0, 34, 90)),
        ("up", steady(end, -28, 90)),
        ("back and forth", wander(4, 40, 900, end)),
    ]);
}

/// The width and height of the films on large cards in two columns.
const FILM: (usize, usize) = (408, 270);

fn large_cards() -> Cards {
    let mut page = Sheet::new(W, 60 + 9 * 350, 244);
    let mut r = Rng::new(33);
    let mut spots = vec![];
    for card in 0..18 {
        let (x, y) = (24 + card % 2 * 444, 84 + card / 2 * 350);
        page.text(x, y + FILM.1 + 12, 2, 30, &r.words(22));
        page.text(x, y + FILM.1 + 36, 1, 120, &r.words(26));
        // An arrow at the end of both lines.
        page.text(x + FILM.0 - 40, y + FILM.1 + 12, 2, 30, "->");
        page.text(x + FILM.0 - 40, y + FILM.1 + 36, 1, 120, &r.words(6));
        spots.push((x, y));
    }
    Cards { page, spots }
}

impl Cards {
    /// A view with what each film shows: a card, a column and a row of it.
    fn play(&self, top: usize, dot: impl Fn(usize, usize, usize) -> [u8; 4]) -> Sheet {
        let mut out = self.page.part(top, H);
        for (card, &(x, y)) in self.spots.iter().enumerate() {
            for row in (y.max(top)..y + FILM.1).take_while(|row| *row < top + H) {
                let to = &mut out.px[(row - top) * W + x..][..FILM.0];
                for (i, to) in to.iter_mut().enumerate() {
                    *to = dot(card, i, row - y);
                }
            }
        }
        // The window's own bar, and one of the page.
        out.bar(104, 7);
        out
    }

    fn plays(&self, x: usize, row: usize) -> bool {
        let inside = |&(a, b): &(usize, usize)| {
            (a..a + FILM.0).contains(&x) && (b..b + FILM.1).contains(&row)
        };
        self.spots.iter().any(inside)
    }
}

/// The first one, but only after it has been still for a while.
fn late(path: Vec<usize>) -> Vec<usize> {
    [vec![path[0]; 80], path].concat()
}

/// Each card plays a film of another page that rests, scrolls on for a moment
/// and rests again. In a browser that showed the bar of the page once more in
/// the middle of the picture, or it stopped halfway.
#[test]
fn films_that_scroll_like_the_page() {
    let cards = large_cards();
    let other = article(FILM.0, 6000);
    let view = |past: &[usize]| {
        let (t, top) = (past.len() - 1, past[past.len() - 1]);
        cards.play(top, |card, x, y| {
            let t = t + card * 19;
            let from = t / 60 * 260 + (t % 60).clamp(24, 44) * 13 + card * 97;
            // What moves never looks the same twice after a codec.
            let off = (noise(x / 8, y / 8, from) % 3) as u8;
            other.row((from + y) % other.h)[x].map(|v| v.saturating_sub(off))
        })
    };
    let lives = |x: usize, row: usize| cards.plays(x, row);
    let mut site = Site::new(&cards.page, &view);
    (site.ends, site.lives) = ((104, 0), &lives);
    let end = cards.page.h - H;
    site.check(&[
        ("slowly", steady(0, 4, 150)),
        ("down", steady(0, 13, 120)),
        ("up", steady(end, -9, 120)),
        ("up from the middle", late(steady(end / 2, -10, 90))),
        ("a little, then a rest", late(steady(700, 6, 20))),
        ("back and forth", wander(4, 40, 900, end)),
    ]);
}

/// All of them show a still picture until their films have loaded. So much
/// never goes at once unless a link leads somewhere else, and so the page
/// stayed lost from there on.
#[test]
fn films_that_start_together() {
    let cards = large_cards();
    let still = article(FILM.0, 6000);
    let view = |past: &[usize]| {
        let (t, top) = (past.len() - 1, past[past.len() - 1]);
        cards.play(top, |card, x, y| {
            if t < 40 {
                return still.row((card * 311 + y) % still.h)[x];
            }
            let v = 40 + noise(x / 9, y / 7, (t + card * 3) / 8 * 20 + card) % 150;
            [v as u8, (v / 2 + 40) as u8, 220 - v as u8, 255]
        })
    };
    let lives = |x: usize, row: usize| cards.plays(x, row);
    let mut site = Site::new(&cards.page, &view);
    (site.ends, site.lives) = ((104, 0), &lives);
    let end = cards.page.h - H;
    site.check(&[
        ("slowly", steady(100, 4, 150)),
        ("down", steady(0, 13, 120)),
        ("up", steady(end, -9, 120)),
        ("back and forth", wander(6, 40, 900, end)),
    ]);
}

/// Pages of a document on a desk. Most of them have next to nothing on them.
fn document() -> Sheet {
    const PAGE: usize = 820;
    let mut desk = Sheet::new(W, 7 * PAGE, 210);
    let mut r = Rng::new(31);
    for page in 0..7 {
        let top = page * PAGE + 16;
        desk.fill(70..W - 70, top..top + PAGE - 16, [255; 3]);
        let lines = [24, 5, 0, 0, 1, 2, 24][page];
        for line in 0..lines {
            desk.text(130, top + 60 + line * 28, 2, 40, &r.words(50));
        }
        if lines == 0 {
            desk.text(444, top + 90, 2, 40, &(page + 1).to_string());
        }
    }
    desk
}

// A PDF in Preview. It gave up where a line went under the toolbar, and nothing
// else was left on the page.
#[test]
fn a_document_with_little_on_its_pages() {
    let page = document();
    let view = |past: &[usize]| {
        let mut out = page.part(past[past.len() - 1], H);
        out.glass(52);
        out
    };
    let mut site = Site::new(&page, &view);
    (site.ends, site.blank) = ((52, 0), true);
    let end = page.h - H;
    site.check(&[
        ("slowly", steady(300, 10, 100)),
        ("down", steady(0, 40, 120)),
        ("up", steady(end, -40, 120)),
        ("fast", steady(0, 80, 60)),
    ]);
}

/// Lines that only differ in a number.
fn list(kind: usize) -> Sheet {
    let pitch = [30, 44, 26, 26][kind];
    let mut page = Sheet::new(W, 220 * pitch, 255);
    for i in 0..220 {
        let price = noise(i, 0, 4) % 900 + 100;
        let line = match kind {
            0 => format!("line {:04} of the list that repeats the same words", i + 1),
            1 => format!("{:04}   coffee beans   2 kg   in stock   {price}", 7000 + i),
            2 => format!(
                "12:{:02}:{:02} worker {} finished job {} in {} ms",
                i / 60 % 60,
                i % 60,
                price % 3,
                50000 + i,
                price % 90 + 10
            ),
            _ => {
                let code = [
                    "fn main",
                    "    let value",
                    "        call",
                    "",
                    "    return",
                    "end",
                ];
                format!("{:4} {}", i + 1, code[i % 6])
            }
        };
        page.text(30, i * pitch + 8, 2, 40, &line);
        if kind == 1 {
            page.fill(20..W - 20, i * pitch..i * pitch + 1, [225; 3]);
        }
    }
    page
}

// It has to say that it lost its place rather than join lines that don't follow
// each other. One missing entry in a list of payments would never be noticed.
fn check_list(kind: usize) {
    let page = list(kind);
    let view = plain(&page, H);
    let mut site = Site::new(&page, &view);
    // With less in common, it may ask for more.
    site.enough = 75;
    let end = page.h - H;
    let names: Vec<_> = (0..24).map(|seed| format!("jumps {seed}")).collect();
    let jumps = names.iter().zip(0..);
    let mut paths: Vec<_> = jumps
        .map(|(name, seed)| (&name[..], jumps_of(seed, H, end)))
        .collect();
    paths.extend(ways(H, end));
    site.check(&paths);
}

#[test]
fn a_list_of_numbered_lines() {
    check_list(0);
}

#[test]
fn a_table_of_prices() {
    check_list(1);
}

#[test]
fn a_log() {
    check_list(2);
}

#[test]
fn code_that_repeats() {
    check_list(3);
}

/// Messages of different lengths.
fn messages() -> Sheet {
    let mut page = Sheet::new(W, 6000, 250);
    let (mut r, mut y) = (Rng::new(77), 20);
    while y + 260 < 6000 {
        let (lines, mine) = (1 + r.next(7), r.next(3) == 0);
        let x = if mine { 420 } else { 240 };
        if mine {
            page.fill(x - 16..W - 30, y - 10..y + lines * 26 + 6, [235, 238, 240]);
        }
        for line in 0..lines {
            page.text(
                x,
                y + line * 26,
                2,
                45,
                &r.words(if mine { 34 } else { 48 }),
            );
        }
        y += lines * 26 + 40;
    }
    page
}

// The first thing that was reported: "it said scroll slowly" at any speed.
// Most of a chat window never moves.
#[test]
fn a_chat_between_a_list_and_a_field() {
    let page = messages();
    let mut shell = Sheet::new(W, H, 244);
    let mut r = Rng::new(3);
    for i in 0..20 {
        shell.text(16, 20 + i * 32, 2, 90, &r.words(13));
    }
    shell.fill(199..200, 0..H, [215; 3]);
    shell.fill(200..W, H - 110..H, [250; 3]);
    shell.fill(230..W - 30, H - 96..H - 20, [255; 3]);
    shell.fill(230..W - 30, H - 96..H - 95, [205; 3]);
    shell.text(250, H - 70, 2, 170, "reply to this");
    let view = |past: &[usize]| {
        let (t, top) = (past.len() - 1, past[past.len() - 1]);
        let mut out = shell.clone();
        for y in 0..H - 110 {
            let from = &page.row(top + y)[200..];
            out.px[y * W + 200..][..W - 200].copy_from_slice(from);
        }
        // A caret, and dots that say that someone is typing.
        if t / 12 % 2 == 0 {
            out.fill(420..423, H - 72..H - 54, [40; 3]);
        }
        for i in 0..3 {
            let gray = 120 + (t * 9 + i * 30) % 90;
            out.fill(250 + i * 14..258 + i * 14, H - 40..H - 32, [gray as u8; 3]);
        }
        out
    };
    let mut site = Site::new(&page, &view);
    (site.ends, site.columns) = ((0, 110), 200..W);
    let end = page.h - H;
    let mut paths = ways(H, end);
    paths.push(("very slowly up", steady(end, -1, 90)));
    site.check(&paths);
}

// Wikipedia and MDN. Lists on both sides come along at first, and then stay.
#[test]
fn side_lists_that_stay_after_a_while() {
    const STICK: usize = 130;
    let mut page = article(W, 5000);
    let mut sides = Sheet::new(W, H, 255);
    let mut r = Rng::new(41);
    for y in 0..5000 {
        page.px[y * W..][..200].fill([255; 4]);
        page.px[y * W + 720..][..180].fill([255; 4]);
    }
    for i in 0..19 {
        sides.text(20, i * 28, 2, 70, &r.words(12));
        sides.text(740, i * 28, 2, 70, &r.words(11));
    }
    let view = |past: &[usize]| {
        let top = past[past.len() - 1];
        let mut out = page.part(top, H);
        let y = 60 + STICK - top.min(STICK);
        for row in y..H {
            let from = sides.row(row - y);
            out.px[row * W..][..200].copy_from_slice(&from[..200]);
            out.px[row * W + 720..][..180].copy_from_slice(&from[720..]);
        }
        out.bar(50, 2);
        out
    };
    let mut site = Site::new(&page, &view);
    (site.ends, site.columns) = ((50, 0), 210..710);
    let end = page.h - H;
    let mut paths = ways(H, end);
    paths.push(("from the start", steady(0, 12, 60)));
    // A link in the list goes far away. Then only the lists look the same.
    let far = [
        vec![0; REST],
        vec![1500; 5],
        vec![60; 5],
        steady(60, 30, 20),
    ];
    paths.push(("a jump and back", far.concat()));
    site.check(&paths);
}

/// A film somewhere in a page, or next to it.
fn film_in(part: (Range<usize>, Range<usize>), stays: bool, tests: &[(&str, Vec<usize>)]) {
    let page = article(W, 4000);
    let (columns, rows) = part;
    let view = |past: &[usize]| {
        let (t, top) = (past.len() - 1, past[past.len() - 1]);
        let mut out = page.part(top, H);
        let place = if stays {
            (rows.start, 0)
        } else {
            (rows.start, top)
        };
        out.film(columns.clone(), place, rows.len(), t);
        out
    };
    let lives = |x: usize, row: usize| columns.contains(&x) && (stays || rows.contains(&row));
    let mut site = Site::new(&page, &view);
    site.lives = &lives;
    if stays {
        site.columns = 0..columns.start - 30;
    }
    site.check(tests);
}

#[test]
fn a_film_in_the_page() {
    let rows = 1300..1300 + H * 2 / 3;
    film_in((150..750, rows), false, &ways(H, 4000 - H));
}

#[test]
fn a_film_beside_the_page() {
    film_in((620..W, 0..H), true, &ways(H, 4000 - H));
}

// Someone waits and watches. Nothing may be added for that.
#[test]
fn a_page_that_rests_while_a_camera_pans() {
    let page = article(W, 4000);
    let scene = article(W, 3000);
    let view = |past: &[usize]| {
        let (t, top) = (past.len() - 1, past[past.len() - 1]);
        let mut out = page.part(top, H);
        // Real ones don't go by whole pixels, and compressing adds some noise.
        for y in 90..430 {
            let at = y * 10 + t * 64;
            let (one, two) = (scene.row(at / 10), scene.row(at / 10 + 1));
            for x in 100..800 {
                let grain = (noise(x / 8, y / 8, t) % 9) as u8;
                let p = sheet::mix(one[x], two[x], at % 10, 10);
                out.px[y * W + x] = p.map(|v| v.saturating_sub(grain));
            }
        }
        out
    };
    let lives = |x: usize, row: usize| {
        (100..800).contains(&x) && (90..430).contains(&row.saturating_sub(700))
    };
    let mut site = Site::new(&page, &view);
    site.lives = &lives;
    site.check(&[("rests", vec![700; 60])]);
}

// A header that goes away on the way down and slides in on the way up.
#[test]
fn a_header_that_comes_and_goes() {
    let page = article(W, 4000);
    let mut bar = Sheet::new(W, 60, 255);
    bar.bar(60, 6);
    let view = |past: &[usize]| {
        let mut out = page.part(past[past.len() - 1], H);
        let mut shown = 60isize;
        for pair in past.windows(2) {
            let way = (pair[1] as isize - pair[0] as isize).signum();
            shown = (shown - way * 12).clamp(0, 60);
        }
        let shown = shown as usize;
        let from = &bar.px[(60 - shown) * W..60 * W];
        out.px[..shown * W].copy_from_slice(from);
        out
    };
    let mut site = Site::new(&page, &view);
    site.ends = (60, 0);
    site.check(&ways(H, page.h - H));
}

// Browsers paint parts of a page a moment after they come into view.
#[test]
fn parts_that_paint_late() {
    const PART: usize = 256;
    let page = article(W, 5000);
    let view = |past: &[usize]| {
        let (t, top) = (past.len() - 1, past[past.len() - 1]);
        let mut out = page.part(top, H);
        let before = past[t.saturating_sub(1)];
        for part in top / PART..=(top + H) / PART {
            let rows = part * PART..(part + 1) * PART;
            if t > 1 && (rows.end <= before || rows.start >= before + H) {
                let y = rows.start.max(top) - top..rows.end.min(top + H).saturating_sub(top);
                out.fill(0..W, y, [255; 3]);
            }
        }
        out
    };
    Site::new(&page, &view).check(&ways(H, page.h - H));
}

// At the end a page goes on for a moment, shows the desk and comes back.
#[test]
fn a_page_that_bounces_at_its_end() {
    let page = article(W, 2400);
    let end = page.h - H;
    let past_it = [40, 70, 85, 90, 88, 78, 60, 40, 24, 12, 5, 1, 0, 0, 0];
    let mut path = steady(end - 60 * 14, 60, 15);
    path.extend(past_it.map(|by| end + by));
    Site::new(&page, &plain(&page, H)).check(&[("bounce", path)]);
}

// The page itself stands still. Only what is in one part of it scrolls.
#[test]
fn a_pane_in_a_page_that_stands_still() {
    let shell = article(W, H);
    let page = messages();
    let view = |past: &[usize]| {
        let top = past[past.len() - 1];
        let mut out = shell.clone();
        for y in 120..H - 70 {
            out.px[y * W..][..W].copy_from_slice(page.row(top + y));
        }
        out
    };
    let mut site = Site::new(&page, &view);
    site.ends = (120, 70);
    site.check(&ways(H, page.h - H));
}

// Messages on a wallpaper that stays.
#[test]
fn a_background_that_stays() {
    const CLEAR: [u8; 4] = [1, 2, 3, 255];
    let mut page = Sheet::new(W, 5000, 0);
    page.px.fill(CLEAR);
    let (mut r, mut y) = (Rng::new(13), 20);
    while y + 220 < page.h {
        let (lines, x) = (1 + r.next(6), [40, 300][r.next(2)]);
        page.fill(x..x + 540, y..y + lines * 26 + 24, [255; 3]);
        for line in 0..lines {
            page.text(x + 16, y + 14 + line * 26, 2, 40, &r.words(42));
        }
        y += lines * 26 + 50;
    }
    let mut wall = Sheet::new(W, H, 214);
    for i in 0..160 {
        let (x, y) = (noise(i, 0, 5) % (W - 40), noise(i, 1, 5) % (H - 30));
        wall.text(x, y, 3, 190, &Rng::new(i as u64).words(4));
    }
    let view = |past: &[usize]| {
        let mut out = page.part(past[past.len() - 1], H);
        for (p, behind) in out.px.iter_mut().zip(&wall.px) {
            if *p == CLEAR {
                *p = *behind;
            }
        }
        out
    };
    let lives = |x: usize, row: usize| page.px[row * W + x] == CLEAR;
    let mut site = Site::new(&page, &view);
    (site.columns, site.lives) = (40..840, &lives);
    site.check(&ways(H, page.h - H));
}

// At its end, a list without an end puts more entries where its footer was.
#[test]
fn a_footer_that_makes_room_for_more() {
    let page = article(W, 5000);
    let ends = [1900, 3300];
    let view = |past: &[usize]| {
        let top = past[past.len() - 1];
        let mut out = page.part(top, H);
        for end in ends {
            // It takes three views until there is more.
            let near = past.iter().filter(|&&p| p + H > end + 60).count();
            if near < 4 && top + H > end {
                let y = end.max(top) - top;
                out.fill(0..W, y..H, [40; 3]);
                for i in 0..6 {
                    let row = end + 40 + i * 50;
                    if row > top && row + 14 < top + H {
                        out.text(60, row - top, 2, 200, &Rng::new(i as u64).words(40));
                    }
                }
            }
        }
        out
    };
    let site = Site::new(&page, &view);
    site.check(&[
        ("down", steady(600, 25, 130)),
        ("fast", steady(600, 60, 60)),
    ]);
}

/// Fast through a document, until a gap between two pages is in sight again. All
/// of them look the same, so page 16 came right after page 2.
#[test]
fn a_jump_from_one_gap_between_pages_to_another() {
    let page = document();
    // The last view shows the end of page 2 and the empty top of page 3.
    let known = steady(280, 80, 11);
    let path = [&known[..], &[5050; 5], &[4460; 6], &[900]].concat();
    let views: Vec<_> = path.iter().map(|&top| page.part(top, H)).collect();
    let said = answers(&views);
    assert!(!said[..known.len()].contains(&Alignment::Seeking));
    assert_eq!(
        said[known.len()..known.len() + 11],
        [Alignment::Seeking; 11]
    );
    assert_eq!(said.last(), Some(&Alignment::Moved));
}

/// Two views with next to nothing in them are the same everywhere. A page that
/// was lost had come back as soon as there was an empty one.
#[test]
fn a_jump_from_one_empty_page_to_another() {
    let (page, text) = (document(), article(W, 2000));
    let known = steady(700, 40, 8);
    let mut views: Vec<_> = known.iter().map(|&top| page.part(top, H)).collect();
    views.extend([1000; 5].map(|top| text.part(top, H)));
    views.extend([4300; 6].map(|top| page.part(top, H)));
    views.push(page.part(860, H));
    let said = answers(&views);
    assert!(!said[..known.len()].contains(&Alignment::Seeking));
    assert_eq!(
        said[known.len()..known.len() + 11],
        [Alignment::Seeking; 11]
    );
    assert_ne!(said.last(), Some(&Alignment::Seeking));
}

// Too far to follow. It says so, keeps what it has, and goes on from any part
// of that.
#[test]
fn a_jump_too_far_and_back() {
    let page = article(W, 5000);
    let view = plain(&page, H);
    let site = Site::new(&page, &view);
    let (first, far) = (steady(500, 40, 10), vec![3500; 8]);
    let same = [&first[..], &far, &steady(900, 40, 20)].concat();
    // The last of these only has the end of the picture in common.
    let other = [&first[..], &far, &[520; 3], &steady(1180, 40, 20)].concat();
    site.check(&[("jump", same), ("another way back", other)]);
    let views = [500, 3500, 520].map(|top| page.part(top, H));
    let said = [Alignment::Still, Alignment::Seeking, Alignment::Moved];
    assert_eq!(answers(&views), said);
}

/// What it says to each view.
fn answers(views: &[Sheet]) -> Vec<Alignment> {
    let area = Area {
        x: 0,
        y: 0,
        w: W as u32,
        h: H as u32,
    };
    let mut page = Page::new(area, None).unwrap();
    let push = |view: &Sheet| {
        page.push(View {
            pixels: view.px.as_flattened(),
            pitch: W * 4,
            area,
        })
    };
    views.iter().map(push).collect()
}

/// A flick to the end of a page that never ends. It is empty there until more
/// has loaded. That was taken for the place where the page was last, and the
/// bar said that everything was kept.
#[test]
fn a_jump_to_where_nothing_has_loaded_yet() {
    let page = article(W, 5000);
    let part = |top: &usize| page.part(*top, H);
    let mut views: Vec<_> = steady(500, 60, 10).iter().map(part).collect();
    let known = views.len();
    views.extend([3000; 5].iter().map(part));
    views.extend((0..12).map(|_| Sheet::new(W, H, 255)));
    views.extend([4100; 12].iter().map(part));
    let lost = views.len();
    views.push(part(&1000));
    let said = answers(&views);
    assert!(!said[..known].contains(&Alignment::Seeking));
    assert_eq!(said[known..lost], vec![Alignment::Seeking; lost - known]);
    assert_eq!(said[lost], Alignment::Moved);
}
