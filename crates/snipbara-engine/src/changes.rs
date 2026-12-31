//! What is different between two pictures of the same place. Nobody hits the
//! same area twice, and one new line moves everything below it. So this first
//! finds out how far things are from where they were. Whatever fits then only
//! moved, and the rest is new.
use crate::{
    Original,
    frame::{Area, Frame},
    jobs::Work,
};
use anyhow::Result;
use std::collections::HashMap;

/// Pixels in a side of the tiles that get compared.
const TILE: usize = 8;
/// Pixels in a side of what gets looked up in the older picture.
const PROBE: usize = 2 * TILE;
/// How many of those are enough to see how far things moved.
const PROBES: usize = 300;
/// Colors this close look the same.
const ALIKE: u8 = 6;
/// Tiles closer than this belong together, across and down.
const REACH: (usize, usize) = (3, 2);
/// More boxes than this explain nothing any more.
const MOST: usize = 24;
/// Things can move by this many different distances.
const MOVES: usize = 4;
/// A text cursor is this narrow and this high at most. It blinks.
const CARET: (u32, u32) = (4, 100);

/// From a pixel in one picture to the same thing in the other one.
type Way = (i32, i32);

pub struct Changes {
    /// What is new or looks different, in pixels of the newer picture.
    pub now: Vec<Area>,
    /// The same in the older one.
    pub then: Vec<Area>,
    /// Where something is missing that was between two others, in the newer
    /// picture. Its height is nothing.
    pub gone: Vec<Area>,
    /// Something is in another place and looks the same.
    pub moved: bool,
    /// Where the older picture begins in the newer one.
    pub at: Way,
}

impl Changes {
    pub fn count(&self) -> usize {
        self.now.len() + self.gone.len()
    }
}

/// Nothing if the two don't show the same place.
pub(crate) fn compare(now: &Frame, then: &Frame, work: &Work) -> Result<Option<Changes>> {
    let (new, old) = (Sheet::of(now), Sheet::of(then));
    let Some(ways) = new.ways(&old, work)? else {
        return Ok(None);
    };
    let back: Vec<Way> = ways.iter().map(|(x, y)| (-x, -y)).collect();
    let fresh = new.against(&old, &ways, work)?;
    let before = old.against(&new, &back, work)?;
    let (now, then) = (new.whole(fresh.boxes()), old.whole(before.boxes()));
    let mut gone: Vec<Area> = vec![];
    for area in &then {
        // It was right below something that may have moved itself.
        let (dx, dy) = before.way_above(*area).unwrap_or(back[0]);
        let left = (area.x as i32 + dx).max(0) as u32;
        let right = (area.x as i32 + dx + area.w as i32).clamp(0, new.w as i32) as u32;
        let (top, bottom) = (area.y as i32 + dy, area.y as i32 + dy + area.h as i32);
        let there = |a: &Area| {
            let across = a.x < right && left < a.x + a.w;
            across && (a.y as i32) < bottom && top < (a.y + a.h) as i32
        };
        if left < right && (0..=new.h as i32).contains(&top) && !now.iter().any(there) {
            gone.push(Area {
                x: left,
                y: top as u32,
                w: right - left,
                h: 0,
            });
        }
    }
    Ok(Some(Changes {
        now,
        then,
        gone,
        moved: ways.len() > 1,
        at: back[0],
    }))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Look {
    Same,
    Other,
    /// The other picture ends before.
    Beyond,
}

struct Sheet<'a> {
    w: usize,
    h: usize,
    pixels: &'a [[u8; 4]],
}

fn alike(a: &[[u8; 4]], b: &[[u8; 4]]) -> bool {
    let near = |(a, b): (&[u8; 4], &[u8; 4])| (0..3).all(|i| a[i].abs_diff(b[i]) <= ALIKE);
    a == b || a.iter().zip(b).all(near)
}

impl<'a> Sheet<'a> {
    fn of(frame: &'a Frame) -> Self {
        Self {
            w: frame.w as usize,
            h: frame.h as usize,
            pixels: frame.pixels.as_chunks::<4>().0,
        }
    }

    fn row(&self, x: usize, y: usize, wide: usize) -> &[[u8; 4]] {
        &self.pixels[y * self.w + x..][..wide]
    }

    fn tiles(&self) -> (usize, usize) {
        (self.w.div_ceil(TILE), self.h.div_ceil(TILE))
    }

    /// Where a tile begins, and how large it is. The last ones are smaller.
    fn tile(&self, (x, y): (usize, usize)) -> (usize, usize, usize, usize) {
        let (x, y) = (x * TILE, y * TILE);
        (x, y, TILE.min(self.w - x), TILE.min(self.h - y))
    }

    /// Something is drawn there, so it can be recognized.
    fn busy(&self, tile: (usize, usize)) -> bool {
        let (x, y, w, h) = self.tile(tile);
        let first = self.row(x, y, 1)[0];
        let differs = |p: &[u8; 4]| (0..3).any(|i| p[i].abs_diff(first[i]) > 24);
        (y..y + h).any(|y| self.row(x, y, w).iter().any(differs))
    }

    fn look(&self, other: &Sheet<'_>, tile: (usize, usize), way: Way) -> Look {
        let (x, y, w, h) = self.tile(tile);
        let Some((ox, oy)) = other.place(x, y, way) else {
            return Look::Beyond;
        };
        if ox + w > other.w || oy + h > other.h {
            return Look::Beyond;
        }
        let same = |i| alike(self.row(x, y + i, w), other.row(ox, oy + i, w));
        if (0..h).all(same) {
            Look::Same
        } else {
            Look::Other
        }
    }

    /// The same place in this picture. Nothing if it isn't in it.
    fn place(&self, x: usize, y: usize, (dx, dy): Way) -> Option<(usize, usize)> {
        let x = x.checked_add_signed(dx as isize)?;
        let y = y.checked_add_signed(dy as isize)?;
        (x < self.w && y < self.h).then_some((x, y))
    }

    /// How far things are from where they were, the frame around them first.
    fn ways(&self, old: &Sheet<'_>, work: &Work) -> Result<Option<Vec<Way>>> {
        let (across, down) = self.tiles();
        let all = (0..down).flat_map(|y| (0..across).map(move |x| (x, y)));
        let mut open: Vec<_> = all.filter(|t| self.busy(*t)).collect();
        let busy = open.len();
        // Someone who took the same area again gets the same frame.
        let mut ways: Vec<Way> = vec![];
        if (self.w, self.h) == (old.w, old.h) {
            let rest = self.unlike(old, &open, (0, 0));
            if busy == 0 || (busy - rest.len()) * 20 >= busy.max(20 * 6) {
                ways.push((0, 0));
                open = rest;
            }
        }
        while ways.len() <= MOVES && open.len() * 50 > busy {
            let Some(way) = self.vote(old, &open, work)? else {
                break;
            };
            let rest = self.unlike(old, &open, way);
            // A few words that also stood elsewhere didn't move there.
            let few = (open.len() - rest.len()) * 100 < busy.max(100 * 8) * 8;
            let slant = ways.first().is_some_and(|w| w.0 != way.0 && w.1 != way.1);
            if few || slant {
                break;
            }
            ways.push(way);
            open = rest;
        }
        // Someone aims at the same place, so the shortest way is how far the
        // two pictures are apart. Everything else moved in between.
        ways.sort_by_key(|(x, y)| x.unsigned_abs() + y.unsigned_abs());
        let known = busy - open.len();
        Ok((!ways.is_empty() && known * 4 >= busy).then_some(ways))
    }

    /// Those of these tiles that something else is at.
    fn unlike(&self, old: &Sheet<'_>, tiles: &[(usize, usize)], way: Way) -> Vec<(usize, usize)> {
        let other = |t: &&(usize, usize)| self.look(old, **t, way) == Look::Other;
        tiles.iter().filter(other).copied().collect()
    }

    /// The way that most of these tiles went.
    fn vote(&self, old: &Sheet<'_>, tiles: &[(usize, usize)], work: &Work) -> Result<Option<Way>> {
        if old.w < PROBE || old.h < PROBE {
            return Ok(None);
        }
        let there: std::collections::HashSet<_> = tiles.iter().copied().collect();
        let whole = |&&(x, y): &&(usize, usize)| {
            let rest = [(x + 1, y), (x, y + 1), (x + 1, y + 1)];
            (x + 2) * TILE <= self.w
                && (y + 2) * TILE <= self.h
                && rest.iter().all(|t| there.contains(t))
        };
        let probes: Vec<_> = tiles.iter().filter(whole).collect();
        let step = probes.len().div_ceil(PROBES).max(1);
        // Where each one is. Nothing for what is there more than once.
        let mut known: HashMap<u64, Option<(usize, usize)>> = HashMap::new();
        for (x, y) in probes.into_iter().step_by(step) {
            let at = (x * TILE, y * TILE);
            let place = known.entry(self.print(at)).or_insert(Some(at));
            place.take_if(|p| *p != at);
        }
        known.retain(|_, place| place.is_some());
        if known.is_empty() {
            return Ok(None);
        }
        let mut found: HashMap<u64, Vec<(usize, usize)>> = HashMap::new();
        old.prints(work, |print, at| {
            if known.contains_key(&print) {
                found.entry(print).or_default().push(at);
            }
        })?;
        let mut votes: HashMap<Way, usize> = HashMap::new();
        for (print, places) in found {
            // The same button in every row says little.
            if let Some(Some((x, y))) = known.get(&print)
                && places.len() <= 4
            {
                for (ox, oy) in places {
                    let way = (ox as i32 - *x as i32, oy as i32 - *y as i32);
                    *votes.entry(way).or_default() += 1;
                }
            }
        }
        // The shorter way if two have as many.
        let far = |(x, y): Way| x.unsigned_abs() + y.unsigned_abs();
        let best = votes.into_iter().max_by_key(|(way, n)| {
            let (x, y) = *way;
            (*n, std::cmp::Reverse((far(*way), x, y)))
        });
        Ok(best.and_then(|(way, n)| (n >= 3).then_some(way)))
    }

    /// A number for what is in the square that begins here.
    fn print(&self, (x, y): (usize, usize)) -> u64 {
        (y..y + PROBE).fold(0u64, |sum, y| {
            let row = self.row(x, y, PROBE).iter();
            let row = row.fold(0u64, |sum, p| roll(sum, ACROSS, p));
            sum.wrapping_mul(DOWN).wrapping_add(row)
        })
    }

    /// The number of every square there is. It takes as long for large squares
    /// as for small ones, because each number follows from the one before.
    fn prints(&self, work: &Work, mut each: impl FnMut(u64, (usize, usize))) -> Result<()> {
        let power = |base: u64| (0..PROBE).fold(1u64, |n, _| n.wrapping_mul(base));
        let (first, last) = (power(ACROSS), power(DOWN));
        let wide = self.w - PROBE + 1;
        // The rows of a square, one after the other.
        let mut rows = vec![vec![0u64; wide]; PROBE];
        let mut sums = vec![0u64; wide];
        for y in 0..self.h {
            if y % 64 == 0 {
                work.check()?;
            }
            let row = self.row(0, y, self.w);
            let mut sum = row[..PROBE - 1]
                .iter()
                .fold(0, |sum, p| roll(sum, ACROSS, p));
            let old = &mut rows[y % PROBE];
            for (x, (total, old)) in sums.iter_mut().zip(old.iter_mut()).enumerate() {
                sum = roll(sum, ACROSS, &row[x + PROBE - 1]);
                if x > 0 {
                    sum = sum.wrapping_sub(number(&row[x - 1]).wrapping_mul(first));
                }
                let before = std::mem::replace(old, sum);
                *total = total
                    .wrapping_mul(DOWN)
                    .wrapping_add(sum)
                    .wrapping_sub(before.wrapping_mul(last));
                if y + 1 >= PROBE {
                    each(*total, (x, y + 1 - PROBE));
                }
            }
        }
        Ok(())
    }

    /// Everything that none of these ways explains.
    fn against(&self, other: &Sheet<'_>, ways: &[Way], work: &Work) -> Result<Rest> {
        let (across, down) = self.tiles();
        let tiles = || (0..down).flat_map(|y| (0..across).map(move |x| (x, y)));
        // Which way each tile went.
        let mut went: Vec<Option<u8>> = Vec::with_capacity(across * down);
        for tile in tiles() {
            if tile.0 == 0 {
                work.check()?;
            }
            let fits = |(i, way): (usize, &Way)| {
                let look = self.look(other, tile, *way);
                // What moved up or to the left makes room for something that
                // was outside before. Nobody knows whether that changed.
                let new = look == Look::Beyond && (i == 0 || way.0 > 0 || way.1 > 0);
                (look == Look::Same || new).then_some(i as u8)
            };
            went.push(ways.iter().enumerate().find_map(fits));
        }
        let mut rest: Vec<Option<Area>> = vec![None; went.len()];
        for (x, y) in tiles() {
            let at = y * across + x;
            if went[at].is_some() {
                continue;
            }
            // Where two parts meet, a tile can hold something of both.
            let mut near = vec![0u8];
            for (nx, ny) in around(x, y, across, down) {
                near.extend(went[ny * across + nx].filter(|way| !near.contains(way)));
            }
            let near: Vec<Way> = near.into_iter().map(|i| ways[i as usize]).collect();
            rest[at] = self.unknown(other, (x, y), &near);
        }
        let busy: Vec<bool> = tiles().map(|t| self.busy(t)).collect();
        let doubts = tiles().zip(&went).zip(&busy).map(|((tile, went), busy)| {
            let way = went.filter(|_| *busy && ways.len() > 1)?;
            self.twice(other, tile, ways, way as usize)
        });
        Ok(Rest {
            across,
            down,
            doubts: doubts.collect(),
            busy,
            ways: ways.to_vec(),
            went,
            rest,
        })
    }

    /// A tile, if something else in this picture is the same thing in the
    /// other one too. Only one of them can be. In a new row that is what every
    /// row has, like the sign after a price.
    fn twice(
        &self,
        other: &Sheet<'_>,
        tile: (usize, usize),
        ways: &[Way],
        went: usize,
    ) -> Option<Area> {
        let (x, y, w, h) = self.tile(tile);
        let way = ways[went];
        let there = other.place(x, y, way)?;
        let also = |(i, (dx, dy)): (usize, &Way)| {
            let from = self.place(x, y, (way.0 - dx, way.1 - dy));
            let from = from.filter(|(x, y)| x + w <= self.w && y + h <= self.h);
            let same = |(fx, fy): (usize, usize)| {
                (0..h).all(|i| alike(self.row(fx, fy + i, w), other.row(there.0, there.1 + i, w)))
            };
            let fits = there.0 + w <= other.w && there.1 + h <= other.h;
            i != went && fits && from.is_some_and(same)
        };
        ways.iter().enumerate().any(also).then_some(Area {
            x: x as u32,
            y: y as u32,
            w: w as u32,
            h: h as u32,
        })
    }

    /// The same boxes around whole words. Often only a digit of a number is
    /// different, and a box through the middle of it is hard to read.
    fn whole(&self, boxes: Vec<Area>) -> Vec<Area> {
        let mut done: Vec<Area> = vec![];
        for area in boxes {
            let mut area = self.whole_word(area);
            // Two digits of the same number.
            while let Some(i) = done.iter().position(|other| touch(*other, area)) {
                area = union(area, done.swap_remove(i));
            }
            done.push(area);
        }
        done.sort_by_key(|a| (a.y, a.x));
        done
    }

    fn whole_word(&self, area: Area) -> Area {
        // Letters are closer to each other than words are.
        let gap = (area.h * 2 / 9).max(2) as usize;
        let most = area.h as usize * 12;
        // A bit more than the word, or a straight letter would look like ground.
        let (top, bottom) = (area.y as usize, (area.y + area.h) as usize);
        let (top, bottom) = (top.saturating_sub(2), (bottom + 2).min(self.h));
        let (left, right) = (area.x as usize, (area.x + area.w) as usize);
        let empty = |x: usize| {
            let first = self.row(x, top, 1);
            (top..bottom).all(|y| alike(self.row(x, y, 1), first))
        };
        // How far something goes on in these columns. What has no end is no
        // word, like a line or a photo.
        let reach = |columns: &mut dyn Iterator<Item = usize>| {
            let (mut far, mut blank) = (0, 0);
            for (i, x) in columns.enumerate() {
                if empty(x) {
                    blank += 1;
                    if blank > gap {
                        return far;
                    }
                } else {
                    (far, blank) = (i + 1, 0);
                }
                if i > most {
                    break;
                }
            }
            0
        };
        let before = reach(&mut (0..left).rev());
        let after = reach(&mut (right..self.w));
        Area {
            x: (left - before) as u32,
            w: (right + after - left + before) as u32,
            ..area
        }
    }

    /// The part of a tile that is nowhere in the other picture.
    fn unknown(&self, other: &Sheet<'_>, tile: (usize, usize), ways: &[Way]) -> Option<Area> {
        let (left, top, w, h) = self.tile(tile);
        let mut part: Option<Area> = None;
        for (x, y) in (top..top + h).flat_map(|y| (left..left + w).map(move |x| (x, y))) {
            let pixel = self.row(x, y, 1);
            let there = |way: &Way| {
                let place = other.place(x, y, *way);
                place.is_some_and(|(ox, oy)| alike(pixel, other.row(ox, oy, 1)))
            };
            if !ways.iter().any(there) {
                let one = Area {
                    x: x as u32,
                    y: y as u32,
                    w: 1,
                    h: 1,
                };
                part = Some(part.map_or(one, |part| union(part, one)));
            }
        }
        part
    }
}

const ACROSS: u64 = 0x0100_0000_01b3;
const DOWN: u64 = 0x9e37_79b9_7f4a_7c15;

/// A color as a number, without alpha. It has no meaning in most pictures.
fn number(&[b, g, r, _]: &[u8; 4]) -> u64 {
    // Never nothing, or black would be as good as no pixel at all.
    u64::from(u32::from_le_bytes([b, g, r, 1]))
}

fn roll(sum: u64, base: u64, pixel: &[u8; 4]) -> u64 {
    sum.wrapping_mul(base).wrapping_add(number(pixel))
}

fn around(x: usize, y: usize, w: usize, h: usize) -> impl Iterator<Item = (usize, usize)> {
    let rows = y.saturating_sub(1)..(y + 2).min(h);
    rows.flat_map(move |y| (x.saturating_sub(1)..(x + 2).min(w)).map(move |x| (x, y)))
}

fn union(a: Area, b: Area) -> Area {
    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
    Area {
        x,
        y,
        w: (a.x + a.w).max(b.x + b.w) - x,
        h: (a.y + a.h).max(b.y + b.h) - y,
    }
}

/// What is left of a picture without everything that is in the other one.
struct Rest {
    across: usize,
    down: usize,
    busy: Vec<bool>,
    ways: Vec<Way>,
    went: Vec<Option<u8>>,
    rest: Vec<Option<Area>>,
    /// What only belongs to the rest if it is right beside something of it.
    doubts: Vec<Option<Area>>,
}

impl Rest {
    /// A box around everything that belongs together.
    fn boxes(&self) -> Vec<Area> {
        let mut reach = REACH;
        loop {
            let boxes = self.grouped(reach);
            if boxes.len() <= MOST {
                return boxes;
            }
            reach = (reach.0 * 2, reach.1 * 2);
        }
    }

    fn grouped(&self, (rx, ry): (usize, usize)) -> Vec<Area> {
        let mut left = self.rest.clone();
        let mut doubts = self.doubts.clone();
        let mut boxes: Vec<Area> = vec![];
        for start in 0..left.len() {
            let Some(mut area) = left[start].take() else {
                continue;
            };
            let mut next = vec![start];
            while let Some(at) = next.pop() {
                let (x, y) = (at % self.across, at / self.across);
                for y in y.saturating_sub(ry)..(y + ry + 1).min(self.down) {
                    for x in x.saturating_sub(rx)..(x + rx + 1).min(self.across) {
                        let to = y * self.across + x;
                        let near = y.abs_diff(at / self.across) <= 1;
                        let doubt = || doubts[to].take_if(|_| near);
                        if let Some(part) = left[to].take().or_else(doubt) {
                            area = union(area, part);
                            next.push(to);
                        }
                    }
                }
            }
            boxes.push(area);
        }
        boxes.retain(|a| a.w > CARET.0 || a.h > CARET.1);
        // The words of a new row are far from each other and still one thing.
        let added = |a: &Area| {
            let ways = self.way_above(*a).zip(self.way_below(*a));
            ways.is_some_and(|(above, below)| above != below)
        };
        let added: Vec<bool> = boxes.iter().map(added).collect();
        // One can also lie in the bend of another one.
        let mut done: Vec<(Area, bool)> = vec![];
        for (mut area, mut row) in boxes.into_iter().zip(added) {
            let together =
                |(a, r): &(Area, bool), area, row| touch(*a, area) || *r && row && level(*a, area);
            while let Some(i) = done.iter().position(|other| together(other, area, row)) {
                let (other, also) = done.swap_remove(i);
                (area, row) = (union(area, other), row || also);
            }
            done.push((area, row));
        }
        let mut done: Vec<Area> = done.into_iter().map(|(area, _)| area).collect();
        done.sort_by_key(|a| (a.y, a.x));
        done
    }

    /// Which way the thing right above this went.
    fn way_above(&self, area: Area) -> Option<Way> {
        self.way_next(area, (0..area.y as usize / TILE).rev())
    }

    fn way_below(&self, area: Area) -> Option<Way> {
        self.way_next(area, (area.y + area.h) as usize / TILE..self.down)
    }

    /// The way of the first thing in these rows that didn't change.
    fn way_next(&self, area: Area, mut rows: impl Iterator<Item = usize>) -> Option<Way> {
        let columns = area.x as usize / TILE..(area.x + area.w).div_ceil(TILE as u32) as usize;
        let sure = |at: usize| self.busy[at] && self.doubts[at].is_none();
        rows.find_map(|y| {
            let mut row = columns.clone().map(|x| y * self.across + x);
            let way = row.find_map(|at| self.went[at].filter(|_| sure(at)))?;
            Some(self.ways[way as usize])
        })
    }
}

fn touch(a: Area, b: Area) -> bool {
    a.x <= b.x + b.w && b.x <= a.x + a.w && a.y <= b.y + b.h && b.y <= a.y + a.h
}

/// In the same row.
fn level(a: Area, b: Area) -> bool {
    let both = (a.y + a.h).min(b.y + b.h).saturating_sub(a.y.max(b.y));
    both * 2 > a.h.min(b.h)
}

/// The two of them without what someone covered or cut off.
pub(crate) fn between(
    now: (&Original, Area),
    then: (&Original, Area),
    work: &Work,
) -> Result<Option<Changes>> {
    let part = |(picture, crop): (&Original, Area)| picture.uncovered().crop(crop);
    let Some(changes) = compare(&part(now)?, &part(then)?, work)? else {
        return Ok(None);
    };
    let (x, y) = (now.1.x, now.1.y);
    let moved = |a: Area| Area {
        x: a.x + x,
        y: a.y + y,
        ..a
    };
    Ok(Some(Changes {
        now: changes.now.into_iter().map(moved).collect(),
        gone: changes.gone.into_iter().map(moved).collect(),
        at: (changes.at.0 + x as i32, changes.at.1 + y as i32),
        ..changes
    }))
}

#[cfg(test)]
mod tests;
