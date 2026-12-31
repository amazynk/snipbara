//! Find the row of the picture at which a view begins.
//!
//! Tiles of the view vote for the place that explains what changed in them.
//! A video and a list that stays next to the page have tiles too, but none of
//! them agree on a place. So the page wins, even where most of a view does
//! something else.
use super::{
    ACROSS, ALONG, COLUMNS, INNER, LANES, Look, SAME, Stitcher, least_overlap,
    scene::{FRESH, SURE, known},
};
use std::ops::{Range, RangeInclusive};

/// Text differs from what is this many lines above or below.
const REACH: usize = 8;
/// How much more a tile counts that has never changed on its own.
const SOLID: u32 = 16;
/// A photo looks almost the same a few lines further. Lists don't.
const NEXT: usize = 8;

pub(super) enum Found {
    /// It shows the same as before.
    Still,
    /// Nothing in it can tell. The next view may.
    Unclear,
    /// The page rests, and something in it is different. False if so much is
    /// that it could also be another part of the page.
    Changed(bool),
    /// The page rests, and all in it has gone or just appeared.
    Blank,
    Moved(Fit),
    Lost,
}

/// How a place is known.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Proof {
    /// The view connects to the last one.
    View,
    /// It connects to a part of the picture.
    Picture,
    /// Not at all. There is nothing to see that could tell.
    None,
}

/// Where a view is.
#[derive(Clone, Debug)]
pub(super) struct Fit {
    /// The row at its top.
    pub top: isize,
    /// The lines that moved.
    pub body: Range<usize>,
    /// What the tiles say about it, if anything.
    pub votes: Vec<Vote>,
    pub proof: Proof,
}

/// What a tile says about a place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Vote {
    /// Nothing. It is plain, or it isn't known what the page has there.
    None,
    /// The place explains what changed in it.
    Yes,
    /// It doesn't. A part of the page can also do what it wants.
    Other,
    /// It explains most exactly, but something the page has there is
    /// different. So this only looks alike, like another line of a list.
    Alike,
    /// Something that used to move along with the page is gone.
    No,
    /// It shows the same as before, and the page should have moved there.
    Stays,
    /// It is different, but it always changes on its own.
    Lives,
}

/// What all of them say.
#[derive(Clone, Debug)]
struct Poll {
    top: isize,
    /// The rows of tiles that can tell if it is wrong, and how many cells of
    /// each tile say so.
    tells: Range<usize>,
    odd: Vec<u32>,
    votes: Vec<Vote>,
    /// How much each of them counts.
    weights: Vec<u32>,
    /// The same with what is under a toolbar, which tells nothing.
    raw: Vec<Vote>,
    yes: u32,
    no: u32,
    /// The ones that agree and have more in them than lines from side to
    /// side, which look the same in every column and come back on every page.
    rich: u32,
    /// The same for every row of them.
    rows: Vec<(u32, u32, u32)>,
    /// Changed cells that the place explains, and how exactly.
    good: u32,
    /// The same in the tiles that agree, and by how much they are off.
    fits: u32,
    error: u32,
    score: i32,
    /// The tiles that no other place explains as well.
    sole: u32,
    doubts: Doubts,
    /// What speaks for it, less what speaks against it.
    rank: i32,
    /// The tiles in solid blocks that are different.
    films: Vec<bool>,
}

impl Stitcher {
    pub(super) fn locate(&mut self) -> Found {
        match self.look() {
            // Two views with next to nothing in them are the same everywhere.
            Found::Still | Found::Changed(_) | Found::Blank
                if self.astray() && !self.proven(self.held()) =>
            {
                Found::Lost
            }
            found => found,
        }
    }

    fn look(&mut self) -> Found {
        if !self.motion.compare(&self.last, &self.now, &self.scene) {
            return Found::Still;
        }
        let last = (&self.last[..], self.top);
        let mut near = self.motion.vote(last, &self.last, &self.now);
        near.retain(|&place| place != self.top as isize);
        let rests = self.rest();
        let count = |vote| rests.iter().filter(|&&v| v == vote).count() as u32;
        let (rest, gone, new) = (count(Vote::Yes), count(Vote::No), count(Vote::Other));
        let doubts = Doubts::new(&rests, self.inner(), |_| true);
        let alike = doubts.alike;
        if let Some(best) = self.elect(&near) {
            // Tiles that stay where this place says they should have moved.
            let stays = best.votes.iter().zip(&rests);
            let stays = stays.filter(|(v, r)| (**v, **r) == (Vote::Stays, Vote::Yes));
            let (stays, yes) = (stays.count() as u32, best.yes);
            if gone + new + alike == 0 && stays > best.sole {
                // Nothing has left. New lines came in below the others, and they
                // look like them.
                return Found::Changed(true);
            }
            // A film can also go in one direction, but never as exactly.
            let against = [Vote::No, Vote::Other, Vote::Alike];
            let against = best.count(&against, self.inner());
            let exact = best.error * 4 <= best.fits;
            if !exact && self.astray() {
                return Found::Lost;
            }
            let clean = against * 4 <= yes && exact;
            // Moving a smooth photo down a little looks almost like moving it
            // to the side. The next view tells more.
            let near = best.top.abs_diff(self.top as isize) <= ALONG;
            if near && best.fits > 64 && best.error * 2 > best.fits {
                return Found::Unclear;
            }
            let weights = self.weights(self.top as isize);
            let held = best.votes.iter().zip(&rests).zip(weights);
            let held = held.filter(|((v, r), _)| (**v, **r) == (Vote::Stays, Vote::Yes));
            let held: u32 = held.map(|(_, weight)| weight).sum();
            let yes = best.weight();
            // The bars around a page aren't known before it has moved, and they
            // can have more in them than what shows between films.
            let part = match (clean, exact) {
                (true, _) => self.height / 12,
                (_, true) => self.height / 2,
                _ => self.height + 1,
            };
            // An ad that opens moves only the column below it.
            let clear = clean && (self.moves == 0 || self.points(&best));
            if yes >= held || clear && yes * 2 >= held || self.aimed(&best, part) {
                return Found::Moved(self.fit(&best, Proof::View));
            }
            // Something small moves in a page that doesn't.
            return Found::Changed(rest > (gone + new) * 2);
        }
        if count(Vote::Stays) > gone + new + alike + rest {
            // Like a photo that moved by less than can be told. The next view
            // tells more.
            return Found::Unclear;
        }
        if rest * 4 > gone + new + alike {
            // A list that went on by whole lines looks like one that rests, but
            // something in most lines is different. A film is in one place.
            let film = doubts.films > doubts.loose * 2 && doubts.lines.1 * 2 <= doubts.lines.0;
            if alike * COLUMNS as u32 <= rest || film {
                return Found::Changed(rest > (gone + new) * 2);
            }
            let (films, _) = blocks(&rests);
            let trust = &mut self.trust[self.top..];
            self.scene.watch(&self.motion, trust, |tile| films[tile]);
            return Found::Unclear;
        }
        if self.adrift || self.solid.len() > self.height {
            // Back to a part that was there before.
            let old = (&self.looks[self.solid.clone()], self.solid.start);
            let far = self.motion.vote(old, &self.last, &self.now);
            if let Some(best) = self.elect(&far) {
                return Found::Moved(self.fit(&best, Proof::Picture));
            }
        }
        // Once the page is lost, only something that connects brings it back. An
        // empty view is as good as any other, and what gets painted there next
        // can be from anywhere.
        if self.astray() {
            return Found::Lost;
        }
        // Nothing connects. That proves nothing if there isn't anything to see
        // or if all of it is new.
        let empty = self.empty();
        if let Some(fit) = self.passed() {
            return Found::Moved(fit);
        }
        /// So slow that it doesn't matter.
        const SLOW: usize = 8;
        let rests = self.rested > 2 || self.step.unsigned_abs() <= SLOW;
        if rests && (empty || gone + new <= 2) {
            return Found::Blank;
        }
        // It may only not be painted yet.
        if empty { Found::Unclear } else { Found::Lost }
    }

    /// Whether a place is certain with this many tiles that look like nothing
    /// else. A page that was lost can be anywhere, so then it takes more, and
    /// that goes for the place where it was last as well.
    fn proven(&self, rich: u32) -> bool {
        !self.astray() || rich >= self.many()
    }

    fn many(&self) -> u32 {
        (self.height / 24).min(12) as u32
    }

    /// The tiles that look like nothing else and show the same as before.
    fn held(&self) -> u32 {
        let mut held = 0;
        for start in (0..self.height).step_by(ALONG) {
            let mut fine = [0u8; LANES];
            for y in start..(start + ALONG).min(self.height) {
                let next = if y >= REACH { y - REACH } else { y + REACH };
                let (was, now, by) = (&self.last[y], &self.now[y], &self.now[next]);
                let (cover, aside) = (self.scene.cover(y), self.scene.cover(next));
                for i in INNER {
                    let detail = now[i].abs_diff(by[i]) > SAME;
                    let detail = detail & (now[i].abs_diff(now[i.saturating_sub(1)]) > SAME);
                    let same = now[i].abs_diff(was[i]) <= SAME;
                    fine[i] += u8::from(detail & same & (cover[i] | aside[i] == 0));
                }
            }
            held += tiles(&fine).filter(|n| *n >= 4).count() as u32;
        }
        held
    }

    /// Whether the page can be far away from where it was seen last.
    fn astray(&self) -> bool {
        self.lost > 3 || self.step.unsigned_abs() * self.lost * 4 > self.height
    }

    /// Whether there is nothing in the view except around the page.
    pub(super) fn empty(&self) -> bool {
        let inner = self.inner();
        self.ink(&self.now, inner.start * ALONG..inner.end * ALONG)
            .is_none()
    }

    /// The lines of the view between the bars at both ends.
    pub(super) fn open(&self) -> Range<usize> {
        let inner = self.inner();
        let covers = self.scene.covers();
        let covered = |&y: &usize| covers(y);
        let bar = (0..inner.start * ALONG).rev().find(covered);
        let first = bar.map_or(0, |bar| {
            (bar..self.height).find(|y| !covered(y)).unwrap_or(bar)
        });
        let bar = ((inner.end * ALONG).min(self.height)..self.height).find(covered);
        let last = bar.map_or(self.height, |bar| {
            (0..=bar).rev().find(|y| !covered(y)).unwrap_or(bar) + 1
        });
        first..last.max(first + 1)
    }

    /// The lines from the first to the last with something in them, in a part
    /// of a view.
    fn ink(&self, view: &[Look], part: Range<usize>) -> Option<Range<usize>> {
        let mut all: Option<Range<usize>> = None;
        for start in (part.start / ALONG * ALONG..part.end).step_by(ALONG) {
            let mut ink = [0u8; LANES];
            let mut lines: Option<Range<usize>> = None;
            for y in start.max(part.start)..(start + ALONG).min(part.end).min(self.height) {
                let next = if y >= REACH { y - REACH } else { y + REACH };
                let (cover, aside) = (self.scene.cover(y), self.scene.cover(next));
                let mut any = 0;
                for i in INNER {
                    let detail = view[y][i].abs_diff(view[next][i]) > SAME;
                    let detail = u8::from(detail && cover[i] | aside[i] == 0);
                    ink[i] += detail;
                    any |= detail;
                }
                if any > 0 {
                    lines = Some(lines.map_or(y, |l| l.start)..y + 1);
                }
            }
            if let Some(lines) = lines.filter(|_| tiles(&ink).any(|n| n >= 4)) {
                all = Some(all.map_or(lines.start, |a| a.start)..lines.end);
            }
        }
        all
    }

    /// On in the same direction, if all that was in the last view went out at
    /// one end since, and all there is now came in at the other.
    fn passed(&self) -> Option<Fit> {
        // Toolbars let some of what has left shine through.
        let (inner, body) = (self.inner(), self.open());
        let down = self.step > 0;
        let part = if down {
            body.start.max(inner.start * ALONG)..body.end
        } else {
            body.start..body.end.min(inner.end * ALONG)
        };
        let was = self.ink(&self.last, body.clone());
        let now = self.ink(&self.now, part);
        let above = |ink: Range<usize>| ink.end.saturating_sub(body.start);
        let below = |ink: Range<usize>| body.end.saturating_sub(ink.start);
        let by = if down {
            was.map_or(0, above).max(now.map_or(0, below))
        } else {
            was.map_or(0, below).max(now.map_or(0, above))
        };
        let usual = self.step.unsigned_abs();
        let likely = by <= usual * 2 + ALONG && by.max(usual) * 4 <= self.height;
        (by > 0 && usual > 0 && likely).then(|| Fit {
            top: self.top as isize + self.step.signum() * by.max(usual) as isize,
            body,
            votes: vec![Vote::None; self.height.div_ceil(ALONG) * COLUMNS],
            proof: Proof::None,
        })
    }

    /// The place where the page is for certain, out of a few it could be at.
    fn elect(&self, places: &[isize]) -> Option<Poll> {
        let mut polls: Vec<_> = places.iter().map(|&p| self.poll(p)).collect();
        for i in 0..polls.len() {
            let mut sole = 0;
            for (tile, _) in polls[i]
                .votes
                .iter()
                .enumerate()
                .filter(|(_, v)| **v == Vote::Yes)
            {
                let mut others = polls.iter().filter(|p| p.top.abs_diff(polls[i].top) > NEXT);
                sole += u32::from(!others.any(|p| p.votes[tile] == Vote::Yes));
            }
            polls[i].sole = sole;
        }
        let first = polls.iter().max_by_key(|p| (p.rank, p.score))?;
        let best = polls
            .iter()
            .fold(first, |best, p| if p.beats(best) { p } else { best });
        if !self.trusts(best) {
            return None;
        }
        // A line that comes more than once proves nothing. In a list, only the
        // digits do, and those of a wrong line don't fit.
        let Doubts {
            alike,
            films,
            gone,
            others,
            ..
        } = best.doubts;
        // For a moment, it goes on while nobody knows where it is.
        let usual = self.step.unsigned_abs();
        let lost = if self.lost > 8 || usual * 8 > self.height {
            0
        } else {
            self.lost
        };
        let by = best.top - self.top as isize;
        let change = (by - self.step * (lost as isize + 1)).unsigned_abs();
        let steady = change <= self.height / 32 + usual * lost / 4;
        let enough = if steady {
            // A link can lead somewhere else while a list next to it stays. A
            // film has something of the page above and below it.
            let on =
                best.sole >= gone * 2 || self.points(best) || self.framed(best) || best.goes_on();
            best.sole > alike * 3 && best.sole * 2 >= others && best.sole * 6 >= films && on
        } else {
            // With much that fits nowhere else, it doesn't matter what films do.
            let much = best.sole >= 48 && self.points(best);
            best.sole > alike * 12 && (much || best.sole >= (others + films) * 2)
        };
        if best.sole > 0 {
            return enough.then(|| best.clone());
        }
        if alike > 0 {
            return None;
        }
        // All that this place explains, others do as well. While the page moves
        // slowly, it is the nearest one.
        let next = self.top as isize + self.step;
        let like = || {
            let polls = polls.iter().filter(|p| p.sole == 0 && p.doubts.alike == 0);
            let most = |p: &&Poll| p.yes > p.doubts.films + p.doubts.others;
            polls.filter(most).filter(|p| self.trusts(p))
        };
        let near = like().min_by_key(|p| p.top.abs_diff(next))?;
        let gap = like().map(|p| p.top.abs_diff(near.top));
        let gap = gap.filter(|&d| d > NEXT).min().unwrap_or(self.height);
        let slow = |by: usize| by * 4 < gap;
        let away = near.top.abs_diff(self.top as isize);
        (slow(near.top.abs_diff(next)) && slow(away)).then(|| near.clone())
    }

    /// Whether there is enough proof for a place by itself.
    fn trusts(&self, poll: &Poll) -> bool {
        let by = poll.top - self.top as isize;
        let change = (by - self.step).unsigned_abs();
        // Right where it should be, a single letter is enough.
        if poll.yes == 0 || poll.good < if change <= NEXT { 12 } else { 24 } {
            return false;
        }
        if poll.rich == 0 {
            // Lines from side to side come back on every page. Toolbars fade
            // out what goes under them.
            let no = poll.count(&[Vote::No], self.told(poll.top));
            let near = change * 16 <= self.height && !self.astray();
            return near && no * 8 <= poll.yes;
        }
        // Fingers speed up and slow down within a few views. A jump can also
        // go too far to follow, and then something that only looks alike is
        // the best there is. The same goes for a page that was lost: the gaps
        // between the pages of a document all have the same corners.
        let by = by.unsigned_abs();
        let sudden = by * 8 > self.height && by.max(change * 4) * 2 > self.height;
        !sudden && self.proven(poll.rich) || poll.rich >= self.many()
    }

    /// The rows of tiles that can tell if a place is wrong. Toolbars change
    /// what goes under them, but a short overlap can be all there is.
    fn told(&self, top: isize) -> Range<usize> {
        if self.overlap(top).len() * 3 < self.height {
            0..self.height.div_ceil(ALONG)
        } else {
            self.inner()
        }
    }

    /// The rows of tiles without both ends of a view, where toolbars are.
    pub(super) fn inner(&self) -> Range<usize> {
        let edge = (self.height / 10).div_ceil(ALONG);
        edge..self.height.div_ceil(ALONG) - edge
    }

    /// What the tiles say about a page that rests. No is for what moved along
    /// for long, and Other for what is new. Stays is for a tile that is a little
    /// different all over. What is known to stay in front of the page has no
    /// say.
    fn rest(&self) -> Vec<Vote> {
        let mut votes = vec![];
        let inner = self.inner();
        for start in (0..self.height).step_by(ALONG) {
            let (mut held, mut changed) = ([0u8; LANES], [0u8; LANES]);
            let (mut gone, mut fresh) = ([0u8; LANES], [0u8; LANES]);
            let (mut told, mut drift) = ([0u8; LANES], [0u8; LANES]);
            let mut lives = [0u8; LANES];
            for y in start..(start + ALONG).min(self.height) {
                let next = if y >= REACH { y - REACH } else { y + REACH };
                let (was, near) = (&self.last[y], &self.last[next]);
                let (now, by) = (&self.now[y], &self.now[next]);
                let (changes, beside) = (&self.motion.changes[y], &self.motion.changes[next]);
                let (cover, aside) = (self.scene.cover(y), self.scene.cover(next));
                let trust = &self.trust[self.top + y];
                for i in INNER {
                    let open = u8::from(cover[i] | aside[i] == 0);
                    let detail = u8::from(was[i].abs_diff(near[i]) > SAME) & open;
                    held[i] += detail & !changes[i] & !beside[i];
                    // What rests is the same to the last bit.
                    drift[i] += detail & !changes[i] & u8::from(was[i].abs_diff(now[i]) > 1);
                    changed[i] += changes[i] & 1;
                    told[i] += detail & changes[i] & u8::from(known(trust[i]));
                    lives[i] += detail & changes[i] & u8::from(trust[i] < FRESH);
                    let faded = u8::from(vanished((was[i], near[i]), (now[i], by[i])));
                    let faded = faded & detail & changes[i];
                    gone[i] += faded & u8::from(trust[i] == SURE);
                    fresh[i] += faded & u8::from(known(trust[i]) && trust[i] < SURE);
                }
            }
            let inner = inner.contains(&(start / ALONG));
            let cells = tiles(&held).zip(tiles(&changed)).zip(tiles(&gone));
            let cells = cells
                .zip(tiles(&fresh))
                .zip(tiles(&told))
                .zip(tiles(&drift));
            let cells = cells.zip(tiles(&lives));
            for ((((((held, changed), gone), fresh), told), drift), lives) in cells {
                votes.push(if gone >= 4 && gone * 4 > held {
                    Vote::No
                } else if fresh >= 4 && fresh * 4 > held {
                    Vote::Other
                } else if inner && told >= 4 && held > told {
                    Vote::Alike
                } else if inner && held >= 4 && drift * 4 > held {
                    Vote::Stays
                } else if inner && held >= 4 && changed * 6 <= held {
                    Vote::Yes
                } else if lives >= 4 {
                    Vote::Lives
                } else {
                    Vote::None
                });
            }
        }
        votes
    }

    /// The columns of tiles around what someone pointed at.
    fn pointed(&self) -> RangeInclusive<usize> {
        let lane = self
            .lanes
            .iter()
            .position(|lane| lane.contains(&self.aim.0));
        let column = lane.unwrap_or(LANES / 2) / ACROSS;
        column.saturating_sub(1)..=(column + 1).min(COLUMNS - 1)
    }

    /// Whether all that is gone there is in one place, with the page above and
    /// below it.
    fn framed(&self, poll: &Poll) -> bool {
        let columns = self.pointed();
        let rows = poll.votes.chunks(COLUMNS).map(|row| &row[columns.clone()]);
        let gone = |row: &[Vote]| row.contains(&Vote::No);
        let (first, last) = (rows.clone().position(gone), rows.clone().rposition(gone));
        let (Some(first), Some(last)) = (first, last) else {
            return true;
        };
        let page = rows.enumerate().filter(|(_, row)| row.contains(&Vote::Yes));
        let (mut above, mut below) = (false, false);
        for (y, _) in page {
            if (first..=last).contains(&y) {
                return false;
            }
            above |= y < first;
            below |= y > last;
        }
        above && below
    }

    /// Whether what someone pointed at moves too, and not only a list next to
    /// it.
    fn points(&self, poll: &Poll) -> bool {
        let columns = self.pointed();
        let votes = poll.votes.iter().enumerate();
        let near = votes.filter(|(i, _)| columns.contains(&(i % COLUMNS)));
        let (mut yes, mut against) = (0, 0);
        for (_, vote) in near {
            match vote {
                Vote::Yes => yes += 1,
                Vote::No | Vote::Other | Vote::Alike => against += 1,
                Vote::None | Vote::Stays | Vote::Lives => {}
            }
        }
        yes >= 4 && yes * 2 >= against
    }

    /// Whether what moves is what someone pointed at, and more than a picture
    /// in the page: at least this many lines of the whole width, or as much in
    /// another shape. Once the page has moved, that doesn't matter any more.
    fn aimed(&self, poll: &Poll, part: usize) -> bool {
        if self.moves > 0 {
            return false;
        }
        let yes = poll
            .votes
            .iter()
            .enumerate()
            .filter(|(_, v)| **v == Vote::Yes);
        let (mut left, mut right) = (COLUMNS, 0);
        let (mut start, mut end) = (usize::MAX, 0);
        for (i, _) in yes {
            let (row, column) = (i / COLUMNS, i % COLUMNS);
            (left, right) = (left.min(column), right.max(column + 1));
            (start, end) = (start.min(row), end.max(row + 1));
        }
        if left >= right {
            return false;
        }
        if (right - left) * 2 >= COLUMNS {
            // Films say nothing, so the page can go on through them up to
            // something that stays.
            let open = |row: &usize| {
                let row = &poll.votes[row * COLUMNS..][left..right];
                row.iter().filter(|v| **v == Vote::Stays).count() * 8 <= right - left
            };
            let all = poll.votes.len() / COLUMNS;
            start -= (0..start).rev().take_while(open).count();
            end += (end..all).take_while(open).count();
        }
        let inside = |i: usize| {
            (start..end).contains(&(i / COLUMNS)) && (left..right).contains(&(i % COLUMNS))
        };
        let votes = poll.votes.iter().enumerate();
        let rest = votes.filter(|(i, v)| **v == Vote::Stays && inside(*i));
        let across = self.lanes[left * ACROSS].start..self.lanes[right * ACROSS - 1].end;
        let along = start * ALONG..(end * ALONG).min(self.height);
        across.contains(&self.aim.0)
            && along.contains(&self.aim.1)
            && across.len() * along.len() >= self.width * part
            && rest.count() < poll.yes as usize
    }

    /// The lines of the view that are in the picture if it begins at this row.
    fn overlap(&self, top: isize) -> Range<usize> {
        let end = (self.rows.len() as isize - top).clamp(0, self.height as isize);
        (-top).max(0) as usize..end as usize
    }

    fn fit(&self, poll: &Poll, proof: Proof) -> Fit {
        let (rows, span) = (poll.stretch(), self.overlap(poll.top));
        Fit {
            top: poll.top,
            body: (rows.start * ALONG).max(span.start)..(rows.end * ALONG).min(span.end),
            votes: poll.raw.clone(),
            proof,
        }
    }

    /// How much the tiles of a view count if it begins at this row.
    fn weights(&self, top: isize) -> Vec<u32> {
        let mut weights = vec![];
        for start in (0..self.height).step_by(ALONG) {
            let mut own = [0; COLUMNS];
            for y in start..(start + ALONG).min(self.height) {
                let row = usize::try_from(top + y as isize).ok();
                let bits = row.and_then(|row| self.own.get(row)).unwrap_or(&0);
                for (i, own) in own.iter_mut().enumerate() {
                    *own += bits >> i & 1;
                }
            }
            weights.extend(own.map(|own| if own as usize * 4 > ALONG { 1 } else { SOLID }));
        }
        weights
    }

    /// Ask every tile about a place.
    fn poll(&self, top: isize) -> Poll {
        let span = self.overlap(top);
        let mut votes = Vec::with_capacity(self.height.div_ceil(ALONG) * COLUMNS);
        let (mut raw, mut odd) = (votes.clone(), vec![]);
        let (mut all, mut fits, mut error, mut score) = (0, 0, 0, 0);
        let mut rows = Vec::with_capacity(self.height.div_ceil(ALONG));
        if span.len() < least_overlap(self.height) {
            return Poll {
                top,
                tells: 0..0,
                odd: vec![],
                votes: vec![Vote::None; self.height.div_ceil(ALONG) * COLUMNS],
                weights: vec![],
                raw: vec![],
                yes: 0,
                no: 0,
                rich: 0,
                rows: vec![(0, 0, 0); self.height.div_ceil(ALONG)],
                good: 0,
                fits: 0,
                error: 0,
                score: 0,
                sole: 0,
                doubts: Doubts::default(),
                rank: 0,
                films: vec![],
            };
        }
        // Neither a scroll bar nor a list next to the page can tell where that is.
        let aside = |&i: &usize| !INNER.contains(&i) || self.scene.beside(i);
        let aside: Vec<_> = (0..LANES).filter(aside).collect();
        for start in (0..self.height).step_by(ALONG) {
            let lines = start.max(span.start)..(start + ALONG).min(span.end);
            let (mut good, mut gone) = ([0u8; LANES], [0u8; LANES]);
            let (mut miss, mut fine) = ([0u8; LANES], [0u8; LANES]);
            let (mut stay, mut told) = ([0u8; LANES], [0u8; LANES]);
            let (mut off, mut lives) = ([0u8; LANES], [0u8; LANES]);
            for y in lines {
                let row = (top + y as isize) as usize;
                // The picture can be older than the last view.
                let line = row.checked_sub(self.top).filter(|&l| l < self.height);
                let was = &self.looks[row];
                let seen = line.map_or(was, |l| &self.last[l]);
                let from = line.map_or(&[255; LANES], |l| &self.motion.changes[l]);
                let (now, to) = (&self.now[y], &self.motion.changes[y]);
                let before = &self.last[y];
                // The lines a little above and below, in both.
                let up = if y < REACH || row < REACH { 0 } else { REACH };
                let ends = y + REACH >= self.height || row + REACH >= self.looks.len();
                let down = if ends { 0 } else { REACH };
                let over = (&self.looks[row - up], &self.now[y - up]);
                let under = (&self.looks[row + down], &self.now[y + down]);
                let (near_was, by) = if up > 0 { over } else { under };
                let (trust, front) = (&self.trust[row], self.scene.front(y));
                for i in 0..LANES {
                    let far = now[i].abs_diff(was[i]).min(now[i].abs_diff(seen[i]));
                    let near = if far <= SAME { 255 } else { 0u8 };
                    let edge = |(a, b): (&Look, &Look)| {
                        (was[i].abs_diff(a[i]) > SAME) & (now[i].abs_diff(b[i]) > SAME)
                    };
                    let open = !front[i] & 1;
                    let hit = near & to[i] & open & u8::from(edge(over) | edge(under));
                    good[i] += hit;
                    let side = now[i].abs_diff(now[i.saturating_sub(1)]);
                    fine[i] += hit & u8::from(side > SAME);
                    off[i] += far * hit;
                    let other = !near & (to[i] | from[i]) & open;
                    miss[i] += other;
                    // A blank part may only not have been painted before. What
                    // is still in its old place never moves, and where nothing
                    // changes, something can be in front.
                    let ink = u8::from(was[i].abs_diff(near_was[i]) > SAME);
                    let ink = ink & from[i] & to[i];
                    told[i] += other & ink & u8::from(known(trust[i]));
                    lives[i] += other & ink & u8::from(trust[i] < FRESH);
                    let same = u8::from(now[i].abs_diff(before[i]) <= 1);
                    stay[i] += !near & !to[i] & open & same;
                    let sure = u8::from(trust[i] == SURE);
                    let faded = u8::from(vanished((was[i], near_was[i]), (now[i], by[i])));
                    gone[i] += other & to[i] & from[i] & sure & faded;
                }
            }
            for &i in &aside {
                (good[i], miss[i], gone[i], off[i]) = (0, 0, 0, 0);
                (stay[i], told[i]) = (0, 0);
            }
            let (mut yes, mut no, mut rich) = (0, 0, 0);
            let cells = tiles(&good).zip(tiles(&miss)).zip(tiles(&gone));
            let cells = cells.zip(tiles(&fine)).zip(tiles(&stay));
            let cells = cells.zip(tiles(&told)).zip(tiles(&off)).zip(tiles(&lives));
            for (((((((good, miss), gone), fine), stay), told), off), lives) in cells {
                let vote = if gone >= 4 && gone * 4 > good {
                    Vote::No
                } else if good >= 4 && miss * 8 <= good && told < 4 && off <= good {
                    Vote::Yes
                } else if stay >= 4 && stay > good && stay * 2 > miss {
                    Vote::Stays
                } else if told >= 4 && good > told && off <= good {
                    Vote::Alike
                } else if told >= 4 {
                    Vote::Other
                } else if lives >= 4 {
                    Vote::Lives
                } else {
                    Vote::None
                };
                raw.push(vote);
                odd.push(told);
                if self.scene.veiled(votes.len()) {
                    votes.push(Vote::None);
                    continue;
                }
                votes.push(vote);
                all += good;
                no += u32::from(vote == Vote::No);
                if vote == Vote::Yes {
                    yes += 1;
                    // Where the page moves by a line, not much of it changes.
                    // What doesn't, but should, tells one line from two.
                    score += (good as i32 - stay as i32) * 8 - off as i32;
                    fits += good;
                    error += off;
                    rich += u32::from(fine >= 4);
                }
            }
            rows.push((yes, no, rich));
        }
        let weights = self.weights(top);
        let (films, _) = blocks(&votes);
        let mut poll = Poll {
            top,
            tells: self.told(top),
            odd,
            doubts: Doubts::new(&votes, self.told(top), |tile| weights[tile] == SOLID),
            votes,
            weights,
            raw,
            yes: 0,
            no: 0,
            rich: 0,
            good: all,
            fits,
            error,
            score,
            sole: 0,
            rank: 0,
            films,
            rows,
        };
        poll.rank = poll.rank();
        (poll.yes, poll.no, poll.rich) = poll.sum(0..poll.rows.len());
        poll
    }
}

impl Poll {
    fn rank(&self) -> i32 {
        let votes = self.votes.iter().zip(&self.weights).zip(&self.films);
        votes.fold(0, |rank, ((vote, &weight), film)| match vote {
            Vote::Yes => rank + weight as i32,
            vote if vote.against() && !*film => rank - weight as i32 * 2,
            _ => rank,
        })
    }

    /// Whether the page still shows in most of the columns in which something
    /// is gone. A film that starts to play is a part of a page. When a link
    /// leads somewhere else, nothing is left there.
    fn goes_on(&self) -> bool {
        let column = |i: usize| self.votes.iter().skip(i).step_by(COLUMNS);
        let count = |i: usize, vote| column(i).filter(|v| **v == vote).count();
        let gone = (0..COLUMNS).filter(|&i| count(i, Vote::No) > 0);
        // One can be an accident.
        let there = gone.clone().filter(|&i| count(i, Vote::Yes) > 1);
        there.count() * 3 >= gone.count() * 2
    }

    /// How much the tiles count that agree.
    fn weight(&self) -> u32 {
        let votes = self.votes.iter().zip(&self.weights);
        votes
            .filter(|(v, _)| **v == Vote::Yes)
            .map(|(_, w)| w)
            .sum()
    }

    /// The cells that say that this place is wrong, in tiles that agree with
    /// another one. Digits are here and there. A film that scrolls is one block,
    /// and it agrees with a place of its own.
    fn wrong(&self, other: &Self) -> u32 {
        let tiles = self.tells.start * COLUMNS..self.tells.end * COLUMNS;
        let odd = self
            .odd
            .iter()
            .zip(&self.weights)
            .zip(self.films.iter().zip(&other.votes))
            .take(tiles.end)
            .skip(tiles.start);
        odd.filter(|(_, (film, vote))| !**film && **vote == Vote::Yes)
            .map(|((n, weight), _)| n * weight)
            .sum()
    }

    /// Whether this place explains more than another. A digit in every line can
    /// be all that is different.
    fn beats(&self, other: &Self) -> bool {
        /// Fewer than these are an accident.
        const SOME: u32 = 4 * SOLID;
        let (rank, rival) = (self.rank, other.rank);
        if self.top.abs_diff(other.top) <= NEXT {
            // A few lines more or less can look the same to most tiles.
            let clear = rank.abs_diff(rival) * 4 > self.weight().max(other.weight());
            return if clear {
                rank > rival
            } else {
                self.score > other.score
            };
        }
        let (mine, theirs) = (self.wrong(other), other.wrong(self));
        if mine.max(theirs) >= SOME && mine.max(theirs) > mine.min(theirs) * 2 {
            mine < theirs
        } else {
            rank > rival
        }
    }

    /// The tiles in some rows that say one of these.
    fn count(&self, votes: &[Vote], rows: Range<usize>) -> u32 {
        let tiles = &self.votes[rows.start * COLUMNS..rows.end * COLUMNS];
        tiles.iter().filter(|v| votes.contains(v)).count() as u32
    }

    /// The tiles in some rows that agree and that don't, and the rich ones.
    fn sum(&self, rows: Range<usize>) -> (u32, u32, u32) {
        let rows = &self.rows[rows];
        rows.iter().fold((0, 0, 0), |sum, row| {
            (sum.0 + row.0, sum.1 + row.1, sum.2 + row.2)
        })
    }

    /// The rows of tiles in which the place holds, from the first that agrees
    /// to the last.
    fn stretch(&self) -> Range<usize> {
        let (mut sum, mut start, mut most, mut best) = (0, 0, 0, 0..0);
        for (i, &(yes, no, _)) in self.rows.iter().enumerate() {
            if sum <= 0 {
                (sum, start) = (0, i);
            }
            sum += yes as i32 - no as i32 * 2;
            if sum > most {
                (most, best) = (sum, start..i + 1);
            }
        }
        best
    }
}

/// What speaks against a place, or against a page that rests.
#[derive(Clone, Debug, Default)]
struct Doubts {
    /// Everything that is different, except for what is in solid blocks. A film
    /// is different all over.
    loose: u32,
    /// Tiles that are different right next to others that agree, like a number
    /// in a line of text.
    alike: u32,
    /// The ones in such blocks.
    films: u32,
    /// Those of them that moved along with the page for long.
    gone: u32,
    /// All others, and those that should have moved but didn't.
    others: u32,
    /// The rows with something that agrees, and those that also have something
    /// alike.
    lines: (u32, u32),
}

/// The tiles in solid blocks that are different, and those with the ones that
/// touch them, which can show a part of the same.
fn blocks(votes: &[Vote]) -> (Vec<bool>, Vec<bool>) {
    /// Three by three tiles, and hardly one of them without an opinion.
    const SIDE: usize = 3;
    const FULL: usize = 7;
    let all = votes.len() / COLUMNS;
    let mut films = vec![false; votes.len()];
    let mut touched = films.clone();
    let tops =
        (0..(all + 1).saturating_sub(SIDE)).flat_map(|r| (0..=COLUMNS - SIDE).map(move |c| (r, c)));
    for (row, column) in tops {
        let tiles = (row..row + SIDE).flat_map(|r| &votes[r * COLUMNS + column..][..SIDE]);
        let odd = tiles
            .clone()
            .filter(|v| v.against() || **v == Vote::Lives)
            .count();
        if odd < FULL || tiles.clone().any(|v| *v == Vote::Yes) {
            continue;
        }
        for r in row..row + SIDE {
            films[r * COLUMNS..][column..column + SIDE].fill(true);
        }
        for r in row.saturating_sub(1)..(row + SIDE + 1).min(all) {
            let columns = column.saturating_sub(1)..(column + SIDE + 1).min(COLUMNS);
            touched[r * COLUMNS..][columns].fill(true);
        }
    }
    (films, touched)
}

impl Vote {
    /// Whether it says that a place is wrong.
    fn against(self) -> bool {
        matches!(self, Self::No | Self::Other | Self::Alike)
    }
}

impl Doubts {
    /// What isn't `solid` changes on its own, so it proves nothing.
    fn new(votes: &[Vote], rows: Range<usize>, solid: impl Fn(usize) -> bool) -> Self {
        let all = votes.len() / COLUMNS;
        let at = |row: usize, column: usize| votes[row * COLUMNS + column];
        let (films, touched) = blocks(votes);
        // Around everything that agrees.
        let yes = votes.iter().enumerate().filter(|(_, v)| **v == Vote::Yes);
        let (mut tall, mut wide) = ((all, 0), (COLUMNS, 0));
        for (i, _) in yes {
            let (row, column) = (i / COLUMNS, i % COLUMNS);
            tall = (tall.0.min(row), tall.1.max(row + 1));
            wide = (wide.0.min(column), wide.1.max(column + 1));
        }
        let mut doubts = Self::default();
        let loose = votes
            .iter()
            .zip(&films)
            .filter(|(v, film)| v.against() && !**film);
        doubts.loose = loose.count() as u32;
        for row in rows {
            let before = doubts.alike;
            for column in 0..COLUMNS {
                let (vote, i) = (at(row, column), row * COLUMNS + column);
                let left = column > 0 && at(row, column - 1) == Vote::Yes;
                let right = column + 1 < COLUMNS && at(row, column + 1) == Vote::Yes;
                let word = vote == Vote::Alike || vote.against() && (left || right);
                let inside = (tall.0..tall.1).contains(&row) && (wide.0..wide.1).contains(&column);
                let loose = vote.against() && !films[i];
                doubts.alike += u32::from(word && !touched[i]);
                if solid(i) {
                    doubts.films += u32::from(vote.against() && films[i]);
                    doubts.gone += u32::from(vote == Vote::No && films[i]);
                    doubts.others += u32::from(loose || vote == Vote::Stays && inside);
                }
            }
            if votes[row * COLUMNS..][..COLUMNS].contains(&Vote::Yes) {
                doubts.lines.0 += 1;
                doubts.lines.1 += u32::from(doubts.alike > before);
            }
        }
        doubts
    }
}

/// Whether an edge isn't there any more. One that gets stronger or a little
/// weaker, like in a picture that fades in, still is.
fn vanished(was: (u8, u8), now: (u8, u8)) -> bool {
    let edge = |(a, b): (u8, u8), by: u8| (a > b.saturating_add(by), b > a.saturating_add(by));
    let (was, now) = (edge(was, SAME), edge(now, SAME / 2));
    was.0 & !now.0 | was.1 & !now.1
}

/// The sums of the lanes of every tile.
fn tiles(cells: &[u8; LANES]) -> impl Iterator<Item = u32> {
    let tiles = cells.as_chunks::<ACROSS>().0.iter();
    tiles.map(|t| t.iter().map(|&n| u32::from(n)).sum())
}
