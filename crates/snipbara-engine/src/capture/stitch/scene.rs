//! What stands around the page in a view.
use super::{
    ACROSS, ALONG, COLUMNS, INNER, LANES, Look, SAME,
    locate::{Fit, Vote},
    motion::Motion,
};
use std::ops::Range;

/// How often a cell of the picture has moved along with the page. It takes a
/// while until something that changed on its own counts again.
pub(super) const LIVELY: u8 = 0;
pub(super) const FRESH: u8 = 5;
pub(super) const SURE: u8 = 15;
/// It shows what is in front of the page.
pub(super) const HIDDEN: u8 = 255;

/// Whether a cell shows the page and hasn't changed on its own lately.
pub(super) fn known(trust: u8) -> bool {
    (FRESH..=SURE).contains(&trust)
}

/// A tile that is against the page this much more often than for it shows the
/// page through something, like the blur of a toolbar.
const VEILED: u8 = 4;

pub(super) struct Scene {
    /// Where something that stays in place has been seen lately.
    odd: Vec<Look>,
    /// How much more often each tile was against the page than for it.
    veil: Vec<u8>,
    /// 255 where something stays in place.
    front: Vec<Look>,
    /// 255 where one of both keeps the page from being seen.
    cover: Vec<Look>,
    /// How often each lane moved along with the page, and how often it
    /// showed something else.
    moved: [u32; LANES],
    other: [u32; LANES],
    /// The view right before, and how often each part of it has changed since
    /// the page moved.
    before: Vec<Look>,
    busy: Vec<Look>,
}

impl Scene {
    pub fn new(height: usize) -> Self {
        Self {
            odd: vec![[0; LANES]; height],
            veil: vec![0; height.div_ceil(ALONG) * COLUMNS],
            front: vec![[0; LANES]; height],
            cover: vec![[0; LANES]; height],
            moved: [0; LANES],
            other: [0; LANES],
            before: vec![[0; LANES]; height],
            busy: vec![[0; LANES]; height],
        }
    }

    /// Notice what changes from view to view.
    pub fn look(&mut self, now: &[Look]) {
        for ((before, now), busy) in self.before.iter_mut().zip(now).zip(&mut self.busy) {
            for i in 0..LANES {
                let changed = before[i].abs_diff(now[i]) > SAME;
                busy[i] = busy[i].saturating_add(u8::from(changed));
            }
            *before = *now;
        }
    }

    /// Compare a view that has moved from `top` with the picture and the view
    /// before.
    pub fn learn(
        &mut self,
        (now, last): (&[Look], &[Look]),
        fit: &Fit,
        (picture, trust): (&[Look], &mut [Look]),
        motion: &Motion,
        top: isize,
    ) {
        /// A scroll bar moves on, but a bar stays for good.
        const LATELY: u8 = 32;
        const REACH: usize = 16;
        for busy in &mut self.busy {
            busy.fill(0);
        }
        for (i, vote) in fit.votes.iter().enumerate() {
            // Either the page is under something now, or it was before. Bars are
            // at the ends of a view, so it is the one that is closer to them.
            let row = i / COLUMNS * ALONG + ALONG / 2;
            let before = row as isize + fit.top - top;
            if !(0..now.len() as isize).contains(&before) || row >= now.len() {
                continue;
            }
            let end = |row: usize| row.min(now.len() - row);
            let before = before as usize;
            let row = if end(before) < end(row) { before } else { row };
            let veil = &mut self.veil[row / ALONG * COLUMNS + i % COLUMNS];
            *veil = match vote {
                Vote::Yes => veil.saturating_sub(1),
                Vote::No | Vote::Other | Vote::Alike => (*veil + 2).min(VEILED * 2),
                _ => *veil,
            };
        }
        for (y, is) in now.iter().enumerate() {
            let row = fit.top + y as isize;
            let Some(was) = usize::try_from(row).ok().and_then(|r| picture.get(r)) else {
                continue;
            };
            let line = usize::try_from(row - top).ok();
            let seen = line.and_then(|y| last.get(y)).unwrap_or(was);
            let above = &now[y.saturating_sub(REACH)];
            let below = &now[(y + REACH).min(now.len() - 1)];
            let count = u32::from(fit.body.contains(&y));
            for i in 0..LANES {
                let differs = |other: u8| other.abs_diff(is[i]) > SAME;
                let stays = motion.changes[y][i] == 0;
                if stays && last[y][i].abs_diff(is[i]) > 1 {
                    // Too faint to tell. What stays is the same to the last bit.
                    continue;
                }
                let odd = &mut self.odd[y][i];
                let tile = y / ALONG * COLUMNS + i / ACROSS;
                let sides = [is[i.saturating_sub(1)], is[(i + 1).min(LANES - 1)]];
                let ends = [above[i], below[i]];
                let shows = ends.into_iter().chain(sides).any(differs);
                // An edge along the way looks the same however far it moves.
                let off = was[i].abs_diff(is[i]).max(seen[i].abs_diff(is[i]));
                if stays && shows && off > 1 && fit.votes[tile] == Vote::Stays {
                    *odd = LATELY;
                    self.other[i] += count;
                    continue;
                }
                if !differs(was[i]) || !differs(seen[i]) {
                    if stays {
                        *odd = odd.saturating_sub(1);
                        continue;
                    }
                    *odd = 0;
                    // A small picture of the page moves by something else.
                    self.moved[i] += count * u32::from(fit.votes[tile] == Vote::Yes);
                    let trust = &mut trust[row as usize][i];
                    *trust = match *trust {
                        HIDDEN => FRESH,
                        n => (n + 1).min(SURE),
                    };
                    continue;
                }
                if !stays {
                    if self.veil[tile] < VEILED {
                        trust[row as usize][i] = LIVELY;
                    }
                    continue;
                }
                // It is in front of the page if it shows something.
                if shows {
                    *odd = LATELY;
                    self.other[i] += count;
                }
            }
        }
        let covers = self.front.iter_mut().zip(&mut self.cover);
        for (y, (odd, (front, cover))) in self.odd.iter().zip(covers).enumerate() {
            let veil = &self.veil[y / ALONG * COLUMNS..];
            for i in 0..LANES {
                front[i] = if odd[i] > 0 { 255 } else { 0 };
                let veiled = veil[i / ACROSS] >= VEILED;
                cover[i] = if veiled { 255 } else { front[i] };
            }
        }
    }

    /// The page rests. What keeps on changing in some of its tiles does so on
    /// its own.
    pub fn watch(&self, motion: &Motion, trust: &mut [Look], tiles: impl Fn(usize) -> bool) {
        /// A link to another part of the page changes it once.
        const OFTEN: u8 = 3;
        let views = motion.changes.iter().zip(&self.busy);
        for (y, ((changes, busy), trust)) in views.zip(trust).enumerate() {
            for i in 0..LANES {
                let often = changes[i] > 0 && busy[i] >= OFTEN;
                if often && tiles(y / ALONG * COLUMNS + i / ACROSS) {
                    trust[i] = LIVELY;
                }
            }
        }
    }

    /// The page certainly rests. So all that changes does so on its own.
    pub fn rest(&self, motion: &Motion, trust: &mut [Look]) {
        for (changes, trust) in motion.changes.iter().zip(trust) {
            for i in 0..LANES {
                if changes[i] > 0 {
                    trust[i] = LIVELY;
                }
            }
        }
    }

    /// A lane with a list or a panel in it.
    pub fn beside(&self, i: usize) -> bool {
        self.other[i] > 64 && self.other[i] > self.moved[i] * 2
    }

    /// The lanes in which the page has moved. That can be something small in
    /// front of a background that stays.
    pub fn page(&self) -> Range<usize> {
        let page = |i: &usize| self.moved[*i] > 8 && self.moved[*i] * 4 > self.other[*i];
        match (INNER.clone().find(page), INNER.rev().find(page)) {
            (Some(first), Some(last)) => first..last + 1,
            _ => 0..LANES,
        }
    }

    /// Whether something stands in these lanes along most of the view. A
    /// button that floats over the margin of a page is not as tall.
    pub fn panel(&self, lanes: Range<usize>) -> bool {
        const PART: usize = 64;
        let odd = |look: &Look| look[lanes.clone()].iter().any(|&n| n > 0);
        let parts = self.odd.chunks(PART);
        parts.clone().filter(|p| p.iter().any(odd)).count() * 2 > parts.len()
    }

    /// The lanes between the panels.
    pub fn open(&self) -> Range<usize> {
        let page = self.page();
        let left = self.panel(INNER.start..page.start.max(INNER.start));
        let right = self.panel(page.end.min(INNER.end)..INNER.end);
        let start = if left { page.start } else { 0 };
        start..if right { page.end } else { LANES }
    }

    /// Whether a tile shows the page through something.
    pub fn veiled(&self, tile: usize) -> bool {
        self.veil[tile] >= VEILED
    }

    /// Where something stays in place: 255, or 0.
    pub fn front(&self, y: usize) -> &Look {
        &self.front[y]
    }

    /// Where something may cover the page: 255, or 0.
    pub fn cover(&self, y: usize) -> &Look {
        &self.cover[y]
    }

    /// The tiles in which something does.
    pub fn hides(&self) -> Vec<bool> {
        let mut hides = vec![];
        for lines in self.cover.chunks(ALONG) {
            for lanes in 0..COLUMNS {
                let part = |look: &Look| {
                    let cells = &look[lanes * ACROSS..][..ACROSS];
                    cells.iter().filter(|&&n| n > 0).count()
                };
                hides.push(lines.iter().map(part).sum::<usize>() >= 8);
            }
        }
        hides
    }

    /// Whether something covers the page in a line.
    pub fn covers(&self) -> impl Fn(usize) -> bool {
        let open = self.open();
        move |y| self.cover[y][open.clone()].iter().any(|&n| n > 0)
    }

    /// The line at which a view takes over. Everything ahead of it gets
    /// replaced once more, so it is in the first long stretch with nothing
    /// over the page, and what covered the last view is ahead of it.
    ///
    /// It is close to where the page leaves, as parts of it can take a while to
    /// appear. If a video is there, it is next to that. So each comes from one
    /// view, and not a strip from every one that it went by in.
    ///
    /// It is never in the bars at both ends of the `view`, even if the page can
    /// be seen through them.
    pub fn seam(
        &self,
        body: &Range<usize>,
        view: Range<usize>,
        step: isize,
        trust: &[Look],
    ) -> usize {
        /// Hairlines and shadows are too faint to be noticed.
        const EDGE: usize = 8;
        /// A video can have lines in it that don't change.
        const GAP: usize = 24;
        let (open, covered) = (self.open(), self.covers());
        let body = body.start.max(view.start)..body.end.min(view.end);
        let (mut parts, mut start) = (vec![], body.start);
        for y in body.start..=body.end {
            if y == body.end || covered(y) {
                parts.push(start..y);
                start = y + 1;
            }
        }
        let long = parts.iter().map(Range::len).max().unwrap_or(0) / 4;
        let mut parts = parts.into_iter().filter(|p| p.len() >= long.max(16));
        let down = step > 0;
        let part = if down {
            parts.next()
        } else {
            parts.next_back()
        };
        let part = part.unwrap_or(view);
        let part = if part.len() > 4 * EDGE {
            part.start + EDGE..part.end - EDGE
        } else {
            part
        };
        let (late, step) = (part.len() / 8, step.unsigned_abs());
        let (part, best) = if down {
            let end = part.end.saturating_sub(step).max(part.start);
            (part.start..end, (part.start + late).min(end))
        } else {
            let start = (part.start + step).min(part.end);
            (start..part.end, (part.end - late).max(start))
        };
        let lively = |y: usize| {
            let look = trust.get(y).map_or(&[SURE; LANES], |look| look);
            look[open.clone()].iter().filter(|&&n| n < FRESH).count() > 1
        };
        let mut calm = vec![];
        let mut from = part.start;
        for y in part.clone() {
            if lively(y) {
                calm.push(from..y);
                from = y + 1;
            }
        }
        calm.push(from..part.end);
        let calm = calm.into_iter().filter(|c| c.len() >= GAP);
        let lines = calm.map(|c| best.clamp(c.start + GAP / 2, c.end - GAP / 2));
        lines.min_by_key(|y| y.abs_diff(best)).unwrap_or(best)
    }
}
