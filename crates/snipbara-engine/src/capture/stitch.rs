//! Join what someone scrolls past into one picture, by whole pixels.
//!
//! A window shows more than its page: a list beside it, a field to type in
//! over its end, a line that says "Working…". So a view is cut into lanes
//! along the way it scrolls, and only what changed between two views has a
//! say in how far the page moved.
//!
//! Rows come from the middle of what moved, far from bars, shadows and parts
//! that aren't painted yet. Both ends come from the views that reached
//! furthest, each in one piece.
//!
//! A page that scrolls sideways is the same problem with columns as rows.
use super::{Frame, MOST_PIXELS};
use anyhow::{Result, ensure};
use locate::{Fit, Found, Proof, Vote};
use motion::Motion;
use scene::Scene;
use std::{collections::VecDeque, ops::Range};
pub(super) use view::View;

mod locate;
mod motion;
mod scene;
mod view;

const LANES: usize = 128;
/// The first and the last lane can hold a scroll bar, so they have no say.
const INNER: Range<usize> = 1..LANES - 1;
/// How far the brightness of a lane may be off where it shows the same.
const SAME: u8 = 6;
/// The lanes and the lines of a tile.
const ACROSS: usize = 8;
const ALONG: usize = 32;
const COLUMNS: usize = LANES / ACROSS;
/// How many places to look at first.
const FIRST: usize = 12;
const MOST: usize = MOST_PIXELS as usize;

/// How many lines of a view have to be in the picture to tell where it is.
fn least_overlap(height: usize) -> usize {
    (height / 12).max(24)
}

/// The mean brightness of every lane in one line. Each pixel counts, or two
/// lines of a list that differ in a digit could look the same.
type Look = [u8; LANES];

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Alignment {
    /// The page rests.
    Still,
    /// It moved and connects to the picture.
    Moved,
    /// Nothing in view connects to the picture for certain. The last view that
    /// did is kept.
    Seeking,
    /// The next view would exceed the size limit.
    Full,
}

pub struct Stitcher {
    /// Lines are columns of the page.
    sideways: bool,
    width: usize,
    height: usize,
    /// The most rows that a picture can have.
    most: usize,
    /// Pixels of a line that each lane measures.
    lanes: Vec<Range<usize>>,
    /// The pixel and the line that someone pointed at.
    aim: (usize, usize),

    /// The picture. A row is empty until a view has shown it.
    rows: VecDeque<Vec<u8>>,
    looks: Vec<Look>,
    /// How sure it is that each part of the picture only moves with the page.
    trust: Vec<Look>,
    /// The columns of tiles in which each row has changed on its own, one bit
    /// for each.
    own: Vec<u16>,
    /// The picture has grown at its end last, not at its start.
    down: bool,

    /// The row at the top of the last view that fit, and what that showed.
    top: usize,
    last: Vec<Look>,
    now: Vec<Look>,
    /// How far the page moved then.
    step: isize,
    /// Views since it did, and how many of them in a row fit nowhere.
    rested: usize,
    lost: usize,
    /// The rows of the picture that are certain to be where they belong. The
    /// page could have gone anywhere while there was nothing to see.
    solid: Range<usize>,
    /// The last view isn't.
    adrift: bool,
    /// The line at which a view takes over from the ones before.
    seam: usize,
    /// The views in which the page has moved.
    moves: usize,
    scene: Scene,
    motion: Motion,
}

impl Stitcher {
    fn validate_size(width: u32, height: u32) -> Result<()> {
        ensure!(
            width >= 64 && height >= 96,
            "Select a larger part of the page (at least 64 × 96 px)"
        );
        let (width, height) = (width as usize, height as usize);
        ensure!(
            width <= 16384 && height <= 16384 && width * height <= MOST,
            "Select a smaller part of the page"
        );
        Ok(())
    }

    pub fn new(width: u32, height: u32) -> Result<Self> {
        Self::build(width, height, false)
    }

    /// For a page that scrolls to the left and right.
    pub fn sideways(width: u32, height: u32) -> Result<Self> {
        Self::build(height, width, true)
    }

    /// Whether an area can scroll in at least one direction.
    pub fn fits(width: u32, height: u32) -> Result<()> {
        Self::validate_size(width, height).or_else(|e| {
            let other = Self::validate_size(height, width);
            other.map_err(|_| e)
        })
    }

    fn build(width: u32, height: u32, sideways: bool) -> Result<Self> {
        Self::validate_size(width, height)?;
        let (width, height) = (width as usize, height as usize);
        let margin = (width / 64).max(2);
        let edge = |i: usize| match i {
            0 => 0,
            LANES => width,
            _ => margin + (i - 1) * (width - 2 * margin) / INNER.len(),
        };
        let lanes = (0..LANES).map(|i| edge(i).min(width - 1)..edge(i + 1).max(edge(i) + 1));
        Ok(Self {
            sideways,
            width,
            height,
            lanes: lanes.collect(),
            most: MOST / width,
            aim: (width / 2, height / 2),
            rows: VecDeque::new(),
            looks: vec![],
            trust: vec![],
            own: vec![],
            down: true,
            top: 0,
            last: vec![[0; LANES]; height],
            now: vec![[0; LANES]; height],
            step: 0,
            rested: 0,
            lost: 0,
            solid: 0..height,
            adrift: false,
            seam: height / 2,
            moves: 0,
            scene: Scene::new(height),
            motion: Motion::new(height),
        })
    }

    /// Tell which part of a view should scroll. It is the middle otherwise.
    pub fn aim(&mut self, x: u32, y: u32) {
        let (x, y) = (x as usize, y as usize);
        self.aim = if self.sideways { (y, x) } else { (x, y) };
    }

    /// Width and height so far. Zero until the first view arrives.
    pub fn size(&self) -> (u32, u32) {
        let (across, along) = (self.width as u32, self.rows.len() as u32);
        match (along, self.sideways) {
            (0, _) => (0, 0),
            (_, true) => (along, across),
            (_, false) => (across, along),
        }
    }

    #[cfg(not(windows))]
    pub(super) fn is_sideways(&self) -> bool {
        self.sideways
    }

    /// How far the page moved last, less than zero towards its start.
    #[cfg(not(windows))]
    pub(super) fn step(&self) -> isize {
        self.step
    }

    /// Pixels added to the first view.
    #[cfg(not(windows))]
    pub(super) fn grown(&self) -> usize {
        self.rows.len().saturating_sub(self.height)
    }

    /// The views in which the page has moved, and by how much in all.
    #[cfg(not(windows))]
    pub(super) fn moves(&self) -> (usize, usize) {
        (self.moves, self.grown())
    }

    /// This is clearly the direction in which the page scrolls.
    #[cfg(not(windows))]
    pub(super) fn settled(&self) -> bool {
        self.grown() > self.height / 2
    }

    pub fn push(&mut self, frame: &Frame) -> Result<Alignment> {
        let (w, h) = if self.sideways {
            (self.height, self.width)
        } else {
            (self.width, self.height)
        };
        ensure!(
            (frame.width() as usize, frame.height() as usize) == (w, h),
            "Page dimensions changed"
        );
        Ok(self.push_view(View {
            pixels: frame.bgra(),
            pitch: w * 4,
            area: frame.rect(),
        }))
    }

    pub(super) fn push_view(&mut self, view: View) -> Alignment {
        view.look(self.sideways, &self.lanes, &mut self.now);
        self.scene.look(&self.now);
        if self.rows.is_empty() {
            let rows = &mut self.rows;
            view.read(self.sideways, 0..self.height, |_, line| {
                rows.push_back(line.to_vec());
            });
            self.looks.clone_from(&self.now);
            self.last.clone_from(&self.now);
            self.trust = vec![[scene::SURE; LANES]; self.height];
            self.own = vec![0; self.height];
            return Alignment::Still;
        }
        let found = self.locate();
        self.rested = if matches!(found, Found::Moved(_)) {
            0
        } else {
            self.rested + 1
        };
        self.lost = match found {
            // What can't tell doesn't bring back a page that was lost.
            Found::Unclear if self.lost == 0 => 0,
            Found::Unclear | Found::Lost => self.lost + 1,
            Found::Still | Found::Changed(_) | Found::Blank | Found::Moved(_) => 0,
        };
        let alignment = self.settle(found, &view);
        self.remember();
        alignment
    }

    /// A film can rest and then go on, and a picture of a page can scroll like
    /// one. So what has changed on its own once is never as good a proof again
    /// as what never did.
    fn remember(&mut self) {
        let rows = self.top..self.top + self.height;
        for (trust, own) in self.trust[rows.clone()].iter().zip(&mut self.own[rows]) {
            for (i, lanes) in trust.as_chunks::<ACROSS>().0.iter().enumerate() {
                *own |= u16::from(lanes.contains(&scene::LIVELY)) << i;
            }
        }
    }

    fn settle(&mut self, found: Found, view: &View) -> Alignment {
        match found {
            Found::Unclear if self.lost > 0 => Alignment::Seeking,
            Found::Still | Found::Unclear => Alignment::Still,
            Found::Lost => Alignment::Seeking,
            Found::Changed(sure) => {
                let trust = &mut self.trust[self.top..];
                if sure {
                    self.scene.rest(&self.motion, trust);
                    self.take(view);
                    self.keep();
                } else {
                    self.scene.watch(&self.motion, trust, |_| true);
                }
                Alignment::Still
            }
            Found::Blank => {
                let rows = self.top..self.top + self.height;
                self.seam = self.end(rows.end == self.rows.len());
                self.take(view);
                self.trust[rows].fill([scene::LIVELY; LANES]);
                self.adrift = true;
                self.keep();
                Alignment::Still
            }
            Found::Moved(fit) => {
                if !self.follow(fit) {
                    return Alignment::Full;
                }
                self.take(view);
                self.keep();
                Alignment::Moved
            }
        }
    }

    /// The line from which on all of the page in a view counts, or up to which.
    fn end(&self, down: bool) -> usize {
        let open = self.open();
        if down { open.start } else { open.end }
    }

    /// Compare the next view with this one.
    fn keep(&mut self) {
        std::mem::swap(&mut self.last, &mut self.now);
    }

    /// Drop what turned out not to be there.
    fn cut(&mut self, rows: Range<usize>) {
        self.rows.truncate(rows.end);
        self.rows.drain(..rows.start);
        self.looks.truncate(rows.end);
        self.looks.drain(..rows.start);
        self.trust.truncate(rows.end);
        self.trust.drain(..rows.start);
        self.own.truncate(rows.end);
        self.own.drain(..rows.start);
        self.solid = 0..rows.len();
    }

    /// Make room for what the view shows. False if that is too much, and then
    /// the picture stays as it is.
    fn follow(&mut self, mut fit: Fit) -> bool {
        let mut top = self.top as isize;
        let mut kept = None;
        if fit.proof == Proof::Picture {
            let mut rows = self.solid.clone();
            // Since then, the page can have replaced all below a line.
            let line = fit.top + fit.body.end as isize;
            let later = &fit.votes[fit.body.end.div_ceil(ALONG) * COLUMNS..];
            if later.iter().filter(|&&v| v == Vote::No).count() >= 12 {
                rows.end = rows.end.min(line.max(0) as usize).max(rows.start);
            }
            fit.top -= rows.start as isize;
            top -= rows.start as isize;
            kept = Some(rows);
        }
        let above = (-fit.top).max(0) as usize;
        let end = (fit.top + (above + self.height) as isize) as usize;
        let rows = kept.as_ref().map_or(self.rows.len(), |rows| rows.len());
        let len = (rows + above).max(end);
        if len > self.most {
            return false;
        }
        if let Some(rows) = kept {
            self.cut(rows);
        }
        let picture = (&self.looks[..], &mut self.trust[..]);
        let views = (&self.now[..], &self.last[..]);
        if fit.proof != Proof::None {
            self.scene.learn(views, &fit, picture, &self.motion, top);
        }
        self.step = if fit.proof == Proof::Picture {
            0
        } else {
            fit.top - top
        };
        let rows = &self.trust[(fit.top.max(0) as usize).min(self.trust.len())..];
        let above = (-fit.top).max(0) as usize;
        let mut trust = vec![[scene::FRESH; LANES]; above.min(self.height)];
        trust.extend_from_slice(&rows[..rows.len().min(self.height - trust.len())]);
        // Nobody else has seen what is new.
        let below = len - self.rows.len() - above;
        let seam = match fit.proof {
            Proof::None => self.end(self.step > 0),
            Proof::View => self.scene.seam(&fit.body, self.open(), self.step, &trust),
            Proof::Picture => {
                // It can have come from anywhere to go on at one of the ends.
                let by = below as isize - above as isize;
                self.scene.seam(&fit.body, self.open(), by, &trust)
            }
        };
        self.seam = seam.min(self.height - below).max(above);
        self.top = fit.top.max(0) as usize;
        self.moves += 1;
        if len > self.rows.len() {
            self.down = above == 0;
        }
        for _ in 0..above {
            self.rows.push_front(vec![]);
        }
        let blank = std::iter::repeat_n([0; LANES], above);
        self.looks.splice(0..0, blank);
        let fresh = std::iter::repeat_n([scene::FRESH; LANES], above);
        self.trust.splice(0..0, fresh);
        self.own.splice(0..0, std::iter::repeat_n(0, above));
        self.rows.resize_with(len, Vec::new);
        self.looks.resize(len, [0; LANES]);
        self.trust.resize(len, [scene::FRESH; LANES]);
        self.own.resize(len, 0);
        self.adrift = fit.proof == Proof::None;
        self.solid = if self.adrift {
            self.solid.start + above..self.solid.end + above
        } else {
            0..len
        };
        true
    }

    /// At both ends the picture shows the last view that got this far.
    fn take(&mut self, view: &View) {
        let mut lines = vec![];
        if self.top == 0 {
            lines.push(0..self.seam);
        }
        if self.top + self.height == self.rows.len() {
            lines.push(self.seam..self.height);
        }
        let (hides, empty, open) = (self.scene.hides(), self.empty(), self.open());
        for lines in lines {
            view.read(self.sideways, lines, |y, line| {
                let row = self.top + y;
                let to = &mut self.rows[row];
                // An empty view may only not be painted yet. But it can show
                // that a bar isn't part of the page.
                let page = !self.trust[row].contains(&scene::HIDDEN);
                if empty && page && self.solid.contains(&row) && !to.is_empty() {
                    return;
                }
                to.clear();
                to.extend_from_slice(line);
                self.looks[row] = self.now[y];
                if !open.contains(&y) {
                    self.trust[row] = [scene::HIDDEN; LANES];
                    return;
                }
                let hides = &hides[y / ALONG * COLUMNS..];
                for (trust, hidden) in self.trust[row]
                    .as_chunks_mut::<ACROSS>()
                    .0
                    .iter_mut()
                    .zip(hides)
                {
                    if *hidden {
                        trust.fill(scene::HIDDEN);
                    } else if trust.contains(&scene::HIDDEN) {
                        trust.fill(scene::FRESH);
                    }
                }
            });
        }
    }

    pub fn finish(mut self) -> Result<Frame> {
        ensure!(!self.rows.is_empty(), "No page was captured");
        let plain = |look: &Look| look[INNER].windows(2).all(|w| w[0].abs_diff(w[1]) <= SAME);
        let Range { start, end } = self.solid;
        let mut aside = self.looks[..start].iter().chain(&self.looks[end..]);
        if !self.adrift {
            self.trim_bounce();
        } else if aside.all(plain) {
            self.cut(start..end);
        }
        debug_assert!(self.rows.iter().all(|row| !row.is_empty()));
        self.rows.retain(|row| !row.is_empty());
        let pane = self.pane();
        let rows: Vec<_> = self.rows.into();
        let (across, along) = (pane.len(), rows.len());
        if !self.sideways {
            let mut pixels = Vec::with_capacity(across * along * 4);
            for row in rows {
                pixels.extend_from_slice(&row[pane.start * 4..pane.end * 4]);
            }
            return Frame::from_bgra(across as u32, along as u32, pixels);
        }
        // Turn the columns back into rows, a few at a time.
        let mut pixels = vec![0; across * along * 4];
        for (group, columns) in rows.chunks(16).enumerate() {
            for (y, line) in pixels.chunks_exact_mut(along * 4).enumerate() {
                let y = (pane.start + y) * 4;
                for (i, column) in columns.iter().enumerate() {
                    let x = (group * 16 + i) * 4;
                    line[x..x + 4].copy_from_slice(&column[y..y + 4]);
                }
            }
        }
        Frame::from_bgra(along as u32, across as u32, pixels)
    }

    /// What scrolled, from side to side. Lists and panels next to the page
    /// stay in place, so there is nothing to show of them further down.
    pub(super) fn pane(&self) -> Range<usize> {
        let (page, lanes) = (self.scene.page(), &self.lanes);
        let (left, right) = (INNER.start..page.start, page.end..INNER.end);
        // Without a line in between, stay clear of both.
        let middle = |a: usize, b: usize| lanes[a].end.midpoint(lanes[b].start);
        let mut pane = 0..self.width;
        if !left.is_empty() && self.scene.panel(left.clone()) {
            let near = left.clone().rev().find(|&i| self.scene.beside(i));
            let gap = lanes[left.start].start..lanes[page.start].end;
            let middle = middle(near.unwrap_or(0), page.start);
            pane.start = self.borders(gap).max().unwrap_or(middle);
        }
        if !right.is_empty() && self.scene.panel(right.clone()) {
            let near = right.clone().find(|&i| self.scene.beside(i));
            let gap = lanes[page.end - 1].start..lanes[right.end - 1].end;
            let middle = middle(page.end - 1, near.unwrap_or(LANES - 1));
            pane.end = self.borders(gap).min().unwrap_or(middle);
        }
        pane
    }

    /// Where a line or another background runs along the whole page.
    fn borders(&self, across: Range<usize>) -> impl Iterator<Item = usize> {
        const CHECKS: usize = 200;
        let rows = self.rows.iter().step_by((self.rows.len() / CHECKS).max(1));
        let rows = rows.filter(|row| !row.is_empty());
        across.filter(move |&x| {
            let differs = |row: &&Vec<u8>| {
                let (a, b) = (&row[(x - 1) * 4..][..3], &row[x * 4..][..3]);
                let far = a.iter().zip(b).map(|(a, b)| u32::from(a.abs_diff(*b)));
                far.sum::<u32>() > 5
            };
            rows.clone().filter(differs).count() * 10 >= rows.clone().count() * 9
        })
    }

    /// A page bounces past its end and shows the background there for a
    /// moment. Drop that once it has come to rest a little before.
    fn trim_bounce(&mut self) {
        let open = self.scene.open();
        let empty = |look: &Look| {
            let lanes = &look[open.clone()];
            lanes.iter().all(|v| v.abs_diff(lanes[0]) <= 2)
        };
        let end = self.top + self.height;
        // A bar at the end belongs there.
        let covers = self.scene.covers();
        let before = (0..self.seam).any(&covers);
        let after = (self.seam..self.height).any(&covers);
        if self.down && !after && self.looks[end..].iter().all(empty) {
            self.rows.truncate(end);
        }
        let start = &self.looks[..self.top];
        if !self.down && !before && start.iter().all(empty) {
            self.rows.drain(..self.top);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // The last part had been a guess, and got cut off before anyone noticed that
    // there is no more room. Then the whole capture was gone.
    #[test]
    fn a_picture_that_is_full_stays_as_it_is() {
        let mut stitch = Stitcher::new(192, 240).unwrap();
        for start in [0, 30, 60, 90] {
            stitch.push(&table(start, 240)).unwrap();
        }
        let rows = stitch.rows.len();
        assert_eq!(rows, 330);
        (stitch.most, stitch.solid, stitch.adrift) = (rows, 0..rows - 50, true);
        let fit = Fit {
            top: 150,
            body: 0..240,
            votes: vec![Vote::None; 240_usize.div_ceil(ALONG) * COLUMNS],
            proof: Proof::Picture,
        };
        assert!(!stitch.follow(fit));
        stitch.remember();
        assert_eq!(stitch.finish().unwrap().height(), rows as u32);
    }

    // Each entry repeats the same pattern except for a small changing
    // field. Blindly aligning the repeated part can silently omit entries.
    fn table(start: usize, height: usize) -> Frame {
        let mut pixels = Vec::new();
        for y in 0..height {
            let line = (start + y) / 24;
            let row = (start + y) % 24;
            for x in 0..192 {
                let value = if y < 10 || y >= height - 12 {
                    80
                } else if row < 16
                    && (x * 13 + row * 17 + if x < 32 { line * line * 7 } else { 0 }) % 29 < 9
                {
                    0
                } else {
                    255
                };
                pixels.extend([value, value, value, 255]);
            }
        }
        Frame::from_bgra(192, height as u32, pixels).unwrap()
    }

    #[test]
    fn a_late_page_paint_replaces_the_blank_edge_even_after_motion_stops() {
        let source = table(0, 300);
        let view = |top: usize, drawn: usize| {
            let stride = 192 * 4;
            let mut pixels = source.bgra()[top * stride..(top + 240) * stride].to_vec();
            pixels[drawn * stride..].fill(255);
            Frame::from_bgra(192, 240, pixels).unwrap()
        };
        let mut page = Stitcher::new(192, 240).unwrap();
        let views = [
            view(0, 164),
            view(20, 144),
            view(40, 194),
            view(60, 174),
            view(60, 240),
        ];
        for frame in views {
            assert_ne!(page.push(&frame).unwrap(), Alignment::Seeking);
        }
        assert!(page.finish().unwrap().bgra() == source.bgra());
    }

    // A chat window. Most of it never moves, so comparing whole lines asked for
    // slower scrolling at any speed.
    #[test]
    fn a_page_between_a_list_and_a_field_follows_slow_scrolling() {
        const W: usize = 512;
        const H: usize = 320;
        const LIST: usize = 160;
        let text = |x: usize, y: usize| {
            let (line, row) = (y / 20, y % 20);
            let ink = x / 5 * 31 + line * 57 + line * line * 7 + row / 4 * 13;
            if row < 12 && ink % 17 < 6 { 40 } else { 255 }
        };
        // Some rows of the page, with the field over the last ones.
        let draw = |from: usize, top: usize, end: usize| {
            let line = |y: usize| {
                (from..W).map(move |x| match (x, end - y) {
                    (..LIST, _) => text(x + 900, y - top),
                    (LIST, _) | (_, 48) => 200,
                    (_, ..48) => text(x + 500, end - y),
                    _ => text(x, y),
                })
            };
            let pixels = (top..end).flat_map(line).flat_map(|v| [v, v, v, 255]);
            Frame::from_bgra((W - from) as u32, (end - top) as u32, pixels.collect()).unwrap()
        };
        let mut page = Stitcher::new(W as u32, H as u32).unwrap();
        for top in (0..=90).rev().step_by(3) {
            let view = draw(0, top, top + H);
            assert_ne!(page.push(&view).unwrap(), Alignment::Seeking);
        }
        let out = page.finish().unwrap();
        assert!(out.bgra() == draw(W - out.width() as usize, 0, 90 + H).bgra());
        assert!((W - LIST - 1..=W - LIST).contains(&(out.width() as usize)));
    }

    #[test]
    fn a_short_exact_overlap_beats_a_long_one_that_differs_between_the_samples() {
        // Every line is the same except for a mark as wide as one digit.
        let (w, all) = (1152, 2400);
        let mut page = vec![255; w * all * 4];
        for y in 0..all {
            let (line, row) = (y / 48, y % 48);
            for x in 0..w {
                let word = (8..32).contains(&row) && x > 200 && (x / 6 + row / 5) % 3 == 0;
                let digit = (8..32).contains(&row) && (64..70).contains(&x);
                if word || digit && (line * 37) >> ((row - 8) / 3) & 1 == 1 {
                    page[(y * w + x) * 4..][..3].fill(30);
                }
            }
        }
        let view = |top: usize| {
            let part = page[top * w * 4..(top + 848) * w * 4].to_vec();
            Frame::from_bgra(w as u32, 848, part).unwrap()
        };
        let mut pages = Stitcher::new(w as u32, 848).unwrap();
        for top in (0..=600).step_by(60) {
            assert_ne!(pages.push(&view(top)).unwrap(), Alignment::Seeking);
        }
        let out = pages.finish().unwrap();
        assert!(out.bgra() == &page[..1448 * w * 4]);
    }
}
