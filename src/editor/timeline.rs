//! The timeline of a recording: a filmstrip with its sound, and a row for
//! whatever shows for a while. Cuts and other speeds lie on the strip.
use super::{Editor, Gesture, Point, rect};
use crate::draw::Rect;
use snipbara_engine::media::{Closeup, Edit, Speed};
use std::{
    ops::Range,
    time::{Duration, Instant},
};

/// How wide the handles at the ends of the strip are.
pub const TRIM: f32 = 14.;
const EDGE: f32 = 24.;
/// Buttons, times, strip, sound and rows from top to bottom.
pub const BUTTONS: f32 = 44.;
const RULER: f32 = 22.;
const STRIP: f32 = 50.;
const WAVE: f32 = 26.;
const ROW: f32 = 26.;
/// More rows than fit in here scroll.
const ROWS: f32 = 106.;
/// Below this the ends of a part lie outside of it.
const THIN: f32 = 44.;

/// Something with a start and an end on the timeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Cut(usize),
    Speed(usize),
    Zoom(usize),
    Mark(usize),
    Caption(usize),
}

pub struct Bar {
    pub part: Part,
    pub span: Range<u64>,
    row: usize,
}

/// Where a new part can go.
enum Room {
    Free(Range<u64>),
    Taken(usize),
}

fn span(edit: &Edit, part: Part, all: u64) -> Option<Range<u64>> {
    match part {
        Part::Cut(i) => edit.cuts().get(i).cloned(),
        Part::Speed(i) => edit.speeds().get(i).map(|s| s.from..s.until),
        Part::Zoom(i) => edit.closeups().get(i).map(|c| c.from..c.until),
        Part::Mark(i) => Some(edit.marks().get(i)?.span().cloned().unwrap_or(0..all)),
        Part::Caption(i) => edit.captions().get(i).map(|c| c.from..c.until),
    }
}

/// Things that happen at the same time get a row each, so none hides another.
fn arrange(edit: &Edit, all: u64) -> Vec<Bar> {
    let marks = (0..edit.marks().len()).map(Part::Mark);
    let zooms = (0..edit.closeups().len()).map(Part::Zoom);
    let shown = if edit.captioned {
        edit.captions().len()
    } else {
        0
    };
    let mut bars: Vec<Bar> = vec![];
    let mut first = 0;
    let mut group = |parts: &mut dyn Iterator<Item = Part>| {
        let mut rows: Vec<Vec<Range<u64>>> = vec![];
        for part in parts {
            let Some(span) = span(edit, part, all) else {
                continue;
            };
            let free = |row: &Vec<Range<u64>>| {
                row.iter()
                    .all(|r| r.end <= span.start || r.start >= span.end)
            };
            let row = rows.iter().position(free).unwrap_or(rows.len());
            if row == rows.len() {
                rows.push(vec![]);
            }
            rows[row].push(span.clone());
            let row = first + row;
            bars.push(Bar { part, span, row });
        }
        first += rows.len();
    };
    group(&mut { zooms });
    group(&mut { marks });
    group(&mut (0..shown).map(Part::Caption));
    bars
}

impl Editor {
    /// The edit from before a drag or before typing. Rows stay the way they
    /// are until that ends, so the picture above them keeps its size.
    fn steady(&self) -> &Edit {
        match (&self.drag, &self.typing) {
            (Some(drag), _) => &drag.before,
            (_, Some(typing)) => typing.before(),
            _ => &self.edit,
        }
    }

    fn row_count(&self) -> usize {
        let bars = arrange(self.steady(), self.source.until);
        bars.iter().map(|b| b.row + 1).max().unwrap_or(0)
    }

    /// How much of the window the timeline takes.
    pub(super) fn deck(&self) -> f32 {
        let wave = if self.tracks.enabled() { WAVE + 5. } else { 0. };
        let rows = (self.row_count() as f32 * ROW).min(ROWS);
        BUTTONS + RULER + STRIP + wave + rows + 14.
    }

    pub(super) fn strip(wide: f32, top: f32) -> Rect {
        rect(EDGE, top + BUTTONS + RULER, wide - 2. * EDGE, STRIP)
    }

    pub fn ruler(bar: Rect) -> Rect {
        rect(0., bar.y - RULER, bar.right() + EDGE, RULER)
    }

    /// The sound under the strip.
    pub fn wave(&self, bar: Rect) -> Option<Rect> {
        let r = rect(bar.x, bar.bottom() + 5., bar.w, WAVE);
        self.tracks.enabled().then_some(r)
    }

    /// The rows below everything else, as far as they are in view.
    pub fn rows(&self, bar: Rect) -> Rect {
        let top = self.wave(bar).map_or(bar.bottom(), Rect::bottom);
        let tall = (self.row_count() as f32 * ROW).min(ROWS);
        rect(0., top, bar.right() + EDGE, tall)
    }

    /// Everything that answers to the pointer below the buttons.
    pub fn deck_area(&self, bar: Rect) -> Rect {
        let top = Self::ruler(bar).y;
        let rows = self.rows(bar);
        rect(0., top, rows.w, rows.bottom() + 14. - top)
    }

    pub fn scroll_rows(&mut self, points: f32) -> bool {
        let slack = self.row_count() as f32 * ROW - ROWS;
        if slack > 0. {
            self.rows_at = (self.rows_at + points).clamp(0., slack);
        }
        slack > 0.
    }

    fn rows_offset(&self) -> f32 {
        let slack = self.row_count() as f32 * ROW - ROWS;
        self.rows_at.clamp(0., slack.max(0.))
    }

    pub fn bars(&self) -> Vec<Bar> {
        let mut bars = arrange(&self.edit, self.source.until);
        let before = arrange(self.steady(), self.source.until);
        if before.len() == bars.len() {
            for (bar, old) in bars.iter_mut().zip(before) {
                bar.row = old.row;
            }
        }
        bars
    }

    /// Where one of the bars is. It can reach out of the window.
    pub fn bar_rect(&self, strip: Rect, bar: &Bar) -> Rect {
        let (x, end) = (
            self.time_x(strip, bar.span.start),
            self.time_x(strip, bar.span.end),
        );
        // Captions follow each other closely. Anything else can be grabbed
        // however short it is.
        let least = if matches!(bar.part, Part::Caption(_)) {
            3.
        } else {
            24.
        };
        let y = self.rows(strip).y + bar.row as f32 * ROW + 2. - self.rows_offset();
        rect(x, y, (end - x - 1.).max(least), ROW - 2.)
    }

    /// Where a cut or another speed lies on the strip.
    pub fn part_rect(&self, strip: Rect, span: &Range<u64>) -> Rect {
        let x = self.time_x(strip, span.start);
        rect(x, strip.y, self.time_x(strip, span.end) - x, strip.h)
    }

    /// The handles of a part of this size.
    pub fn grips(r: Rect) -> [Rect; 2] {
        let out = if r.w < THIN { TRIM } else { 0. };
        [r.x - out, r.right() + out - TRIM].map(|x| rect(x, r.y, TRIM, r.h))
    }

    /// The handles that trim the recording.
    pub fn trims(&self, strip: Rect) -> [Rect; 2] {
        let from = self.time_x(strip, self.edit.from) - TRIM;
        let until = self.time_x(strip, self.edit.until);
        [from, until].map(|x| rect(x, strip.y, TRIM, strip.h))
    }

    /// What is selected on the timeline.
    pub fn picked(&self) -> Option<Part> {
        self.selected.map(Part::Mark).or(self.part)
    }

    pub fn part_span(&self, part: Part) -> Option<Range<u64>> {
        span(&self.edit, part, self.source.until)
    }

    /// What a press at this place takes hold of.
    pub(super) fn touch(&self, p: Point, strip: Rect) -> Option<Gesture> {
        if !self.deck_area(strip).contains(p) {
            return None;
        }
        let nearest = |grips: [Rect; 2]| {
            let far = grips.map(|r| (p.0 - r.mid().0).abs());
            let edge = if far[0] <= far[1] { -1 } else { 1 };
            (far[0].min(far[1]) <= TRIM / 2. + 5.).then_some(edge)
        };
        if (strip.y..strip.bottom()).contains(&p.1) {
            let chosen = self.part.filter(|p| p.on_strip());
            if let Some(part) = chosen
                && let Some(span) = self.part_span(part)
                && let Some(edge) = nearest(Self::grips(self.part_rect(strip, &span)))
            {
                return Some(Gesture::Time(part, edge));
            }
            match nearest(self.trims(strip)) {
                Some(-1) => return Some(Gesture::In),
                Some(_) => return Some(Gesture::Out),
                None => {}
            }
            let cuts = (0..self.edit.cuts().len()).map(Part::Cut);
            let speeds = (0..self.edit.speeds().len()).map(Part::Speed);
            for part in cuts.chain(speeds) {
                let Some(span) = self.part_span(part) else {
                    continue;
                };
                let r = self.part_rect(strip, &span);
                if (p.0 - r.mid().0).abs() <= r.w.max(24.) / 2. {
                    return Some(Gesture::Time(part, 0));
                }
            }
        }
        if self.rows(strip).contains(p) {
            // Inside of one, or else just beside one.
            let mut beside = None;
            for bar in self.bars() {
                let r = self.bar_rect(strip, &bar);
                if !(r.y..r.bottom()).contains(&p.1) {
                    continue;
                }
                let (left, right) = (p.0 - r.x, r.right() - p.0);
                let edge = if left <= right { -1 } else { 1 };
                if left >= 0. && right >= 0. {
                    let near = left.min(right) <= (r.w / 4.).min(9.);
                    let edge = if near { edge } else { 0 };
                    return Some(Gesture::Time(bar.part, edge));
                }
                if left.min(right) > -8. {
                    beside = Some(Gesture::Time(bar.part, edge));
                }
            }
            if beside.is_some() {
                return beside;
            }
        }
        Some(Gesture::Scrub)
    }

    /// Show the picture of one moment.
    pub fn visit(&mut self, tick: u64) {
        self.finish_typing();
        self.frame = tick.clamp(self.edit.from, self.edit.until - 1);
        self.snap();
        self.follow(false);
    }

    /// Select something on the timeline and show it.
    pub fn pick(&mut self, part: Part) {
        self.finish_typing();
        let Some(span) = self.part_span(part) else {
            return;
        };
        self.clear_tools();
        let last = self.edit.until - 1;
        let soon = (span.start + u64::from(self.fps) / 8).min(span.end - 1);
        self.frame = match part {
            Part::Zoom(_) => span.start.midpoint(span.end),
            _ if span.contains(&self.frame) => self.frame,
            Part::Cut(_) | Part::Speed(_) => span.start,
            _ => soon,
        }
        .clamp(self.edit.from, last);
        match part {
            Part::Mark(index) => self.selected = Some(index),
            _ => self.part = Some(part),
        }
        if let Some(bar) = self.bars().into_iter().find(|b| b.part == part) {
            let y = bar.row as f32 * ROW;
            self.rows_at = self.rows_at.clamp((y + ROW - ROWS).max(0.), y);
        }
        self.snap();
        self.follow(false);
    }

    /// Follow a drag of a part or of one of its ends.
    pub(super) fn drag_time(&mut self, part: Part, edge: i8, by: i64) {
        if let Some(drag) = &self.drag {
            let before = drag.before.clone();
            self.move_part(&before, part, edge, by);
            self.snap();
        }
    }

    /// The same from the keyboard, in one undo step.
    pub fn push(&mut self, part: Part, edge: i8, by: i64) {
        self.finish_typing();
        let before = self.edit.clone();
        self.move_part(&before, part, edge, by);
        self.snap();
        self.follow(false);
        self.remember(before);
    }

    fn move_part(&mut self, before: &Edit, part: Part, edge: i8, by: i64) {
        let all = self.source.until;
        let Some(old) = span(before, part, all) else {
            return;
        };
        let (first, last, latest) = self.limits(before, part, &old);
        let short = if part.on_strip() { 10 } else { 4 };
        let least = u64::from(self.fps / short).max(1);
        let length = old.end - old.start;
        let new = match edge {
            0 => {
                let from = old.start.saturating_add_signed(by);
                let from = from.min(last.saturating_sub(length)).min(latest).max(first);
                from..from + length
            }
            1 => {
                let until = old.end.saturating_add_signed(by);
                old.start..until.clamp((old.start + least).min(last), last)
            }
            _ => {
                let from = old.start.saturating_add_signed(by);
                let most = old.end.saturating_sub(least).min(latest).max(first);
                from.clamp(first, most)..old.end
            }
        };
        if self.part_span(part).as_ref() == Some(&new) {
            return;
        }
        match part {
            Part::Cut(i) => {
                let mut cuts = before.cuts().to_vec();
                cuts[i] = new.clone();
                let mut edit = before.clone();
                edit.set_cuts(cuts);
                if left(&edit) < self.least_left() {
                    return;
                }
                self.edit = edit;
            }
            Part::Speed(i) => {
                let mut speeds = before.speeds().to_vec();
                (speeds[i].from, speeds[i].until) = (new.start, new.end);
                self.edit.set_speeds(speeds);
            }
            Part::Zoom(i) => {
                self.refocus(i, |c| (c.from, c.until) = (new.start, new.end));
            }
            Part::Mark(i) => self.change(i, |m| m.set_span(Some(new.clone()))),
            Part::Caption(i) => {
                let mut captions = before.captions().to_vec();
                (captions[i].from, captions[i].until) = (new.start, new.end);
                self.edit.set_captions(captions);
            }
        }
        // Show the picture at the edge that moves, like trimming does. Beside
        // a cut that is one that stays.
        let (from, until) = (self.edit.from, self.edit.until);
        self.frame = match part {
            Part::Cut(_) if edge <= 0 && new.start > from => new.start - 1,
            Part::Cut(_) if new.end < until => new.end,
            Part::Cut(_) => new.start.saturating_sub(1),
            _ if edge > 0 => new.end - 1,
            _ => new.start,
        }
        .clamp(from, until - 1);
    }

    /// How far a part can go: its earliest start, its latest end and its
    /// latest start.
    fn limits(&self, edit: &Edit, part: Part, now: &Range<u64>) -> (u64, u64, u64) {
        let all = self.source.until;
        let trim = |before: u64, after: u64| {
            let first = now.start.min(edit.from).max(before);
            let last = now.end.max(edit.until).min(after);
            (first, last, last)
        };
        let near = |i: usize| (i.checked_sub(1), i + 1);
        match part {
            // Something always stays between two cuts.
            Part::Cut(i) => {
                let ((before, after), cuts) = (near(i), edit.cuts());
                trim(
                    before.map_or(0, |b| cuts[b].end + 1),
                    cuts.get(after).map_or(all, |c| c.start - 1),
                )
            }
            Part::Speed(i) => {
                let ((before, after), speeds) = (near(i), edit.speeds());
                trim(
                    before.map_or(0, |b| speeds[b].until),
                    speeds.get(after).map_or(all, |s| s.from),
                )
            }
            Part::Zoom(i) => {
                let ((before, after), zooms) = (near(i), edit.closeups());
                let last = zooms.get(after).map_or(all, |c| c.from);
                (before.map_or(0, |b| zooms[b].until), last, last)
            }
            Part::Mark(_) => (0, all, all),
            // They stay in their order.
            Part::Caption(i) => {
                let ((before, after), captions) = (near(i), edit.captions());
                (
                    before.map_or(0, |b| captions[b].from),
                    all,
                    captions.get(after).map_or(all, |c| c.from),
                )
            }
        }
    }

    /// Some of a recording always has to stay.
    fn least_left(&self) -> u64 {
        u64::from(self.fps * 3 / 10).clamp(1, self.source.until)
    }

    /// Where a new part goes: at the playhead, or in the middle while the
    /// playhead waits at either end. If one is there already, that one.
    fn room(&self, taken: &[Range<u64>], least: u64, strip: Rect) -> Room {
        let (from, until) = (self.edit.from, self.edit.until);
        let near = u64::from(self.fps) / 16;
        let wide = (self.visible() * f64::from(120. / strip.w)) as u64;
        let length = ((until - from) / 2).min(least.max(wide)).max(1);
        let at = if self.frame <= from + near || self.frame + 1 + near >= until {
            from + (until - from - length) / 2
        } else {
            self.frame
        };
        // The playhead can't be in a cut, but right beside one.
        let here = |r: &Range<u64>| at + 1 >= r.start && at <= r.end;
        if let Some(i) = taken.iter().position(here) {
            return Room::Taken(i);
        }
        let next = taken.iter().map(|r| r.start).find(|s| *s > at);
        let last = taken.iter().map(|r| r.end).rfind(|e| *e < at);
        let end = until.min(at + length).min(next.unwrap_or(until));
        let start = at.min(end.saturating_sub(length));
        Room::Free(start.max(from).max(last.unwrap_or(from))..end)
    }

    /// Pressing the button again while its part is still chosen lets go of
    /// it, as if to say done.
    fn done(&mut self, same: fn(Part) -> bool) -> bool {
        let Some(part) = self.part.filter(|p| same(*p)) else {
            return false;
        };
        let here = |s: Range<u64>| self.frame + 1 >= s.start && self.frame <= s.end;
        if !self.part_span(part).is_some_and(here) {
            return false;
        }
        let fresh = |at: Instant| at.elapsed() < Duration::from_millis(500);
        if !self.made.is_some_and(fresh) {
            self.part = None;
        }
        true
    }

    fn made(&mut self, before: Edit, part: Part) {
        self.remember(before);
        self.made = Some(Instant::now());
        self.pick(part);
    }

    /// Take a part out at the playhead. Its ends are dragged to fit. Returns
    /// false if nothing would be left.
    pub fn cut(&mut self, strip: Rect) -> bool {
        self.finish_typing();
        if self.done(|p| matches!(p, Part::Cut(_))) {
            return true;
        }
        let fps = u64::from(self.fps);
        let mut range = match self.room(self.edit.cuts(), fps * 6 / 10, strip) {
            Room::Free(range) => range,
            Room::Taken(index) => {
                self.pick(Part::Cut(index));
                return true;
            }
        };
        let before = self.edit.clone();
        loop {
            let mut edit = before.clone();
            if edit.remove(range.clone()).is_ok() && left(&edit) >= self.least_left() {
                self.edit = edit;
                break;
            }
            if range.end - range.start <= (fps / 8).max(1) {
                return false;
            }
            range.end = range.start.midpoint(range.end);
        }
        let mut cuts = self.edit.cuts().iter();
        let index = cuts.position(|c| c.contains(&range.start)).unwrap_or(0);
        self.made(before, Part::Cut(index));
        true
    }

    /// Cut out what was dragged over, as long as something stays.
    pub(super) fn cut_range(&mut self, before: Edit, range: Range<u64>) {
        let mut edit = before;
        if edit.remove(range.clone()).is_ok() && left(&edit) >= self.least_left() {
            let mut cuts = edit.cuts().iter();
            self.part = cuts.position(|c| c.contains(&range.start)).map(Part::Cut);
            self.edit = edit;
        }
    }

    /// Cut out all of these at once. Returns how many it were, and how many
    /// seconds shorter that made it.
    pub fn cut_all(&mut self, ranges: &[Range<u64>]) -> (usize, f64) {
        self.end(false);
        let before = self.edit.clone();
        let mut count = 0;
        for range in ranges {
            let mut edit = self.edit.clone();
            // The ends may have been trimmed since someone looked for them.
            let range = range.start.max(edit.from)..range.end.min(edit.until);
            if edit.remove(range).is_ok() && left(&edit) >= self.least_left() {
                self.edit = edit;
                count += 1;
            }
        }
        let long = |edit: &Edit| edit.length().seconds(self.fps);
        let less = long(&before) - long(&self.edit);
        if count > 0 {
            self.part = None;
            self.remember(before);
        }
        (count, less)
    }

    /// Play a part at the playhead faster.
    pub fn hurry(&mut self, strip: Rect) {
        self.finish_typing();
        if self.done(|p| matches!(p, Part::Speed(_))) {
            return;
        }
        let mut speeds = self.edit.speeds().to_vec();
        let taken: Vec<_> = speeds.iter().map(|s| s.from..s.until).collect();
        let index = match self.room(&taken, self.fps.into(), strip) {
            Room::Taken(index) => {
                self.pick(Part::Speed(index));
                return;
            }
            Room::Free(range) => {
                let index = speeds.partition_point(|s| s.from < range.start);
                let speed = Speed {
                    from: range.start,
                    until: range.end,
                    percent: 200,
                };
                speeds.insert(index, speed);
                index
            }
        };
        let before = self.edit.clone();
        self.edit.set_speeds(speeds);
        self.made(before, Part::Speed(index));
    }

    /// Look closer at the pointer for a while.
    pub fn zoom_in(&mut self, strip: Rect) {
        self.finish_typing();
        if self.done(|p| matches!(p, Part::Zoom(_))) {
            return;
        }
        let fps = u64::from(self.fps);
        let mut zooms = self.edit.closeups().to_vec();
        let taken: Vec<_> = zooms.iter().map(|c| c.from..c.until).collect();
        let index = match self.room(&taken, fps * 9 / 5, strip) {
            Room::Taken(index) => {
                self.pick(Part::Zoom(index));
                return;
            }
            Room::Free(range) => {
                let crop = self.edit.crop;
                let middle = (
                    crop.x as f32 + crop.w as f32 / 2.,
                    crop.y as f32 + crop.h as f32 / 2.,
                );
                let tick = range.start.midpoint(range.end);
                let index = zooms.partition_point(|c| c.from < range.start);
                let zoom = Closeup {
                    from: range.start,
                    until: range.end,
                    at: self
                        .edit
                        .trail()
                        .and_then(|t| t.position(tick))
                        .unwrap_or(middle),
                    scale: 2.,
                    ease: fps / 2,
                    follow: self.edit.trail().is_some_and(|t| t.located()),
                };
                zooms.insert(index, zoom);
                index
            }
        };
        let before = self.edit.clone();
        self.edit.set_closeups(zooms);
        self.made(before, Part::Zoom(index));
    }

    /// The speed of the chosen part, in percent.
    pub fn set_pace(&mut self, percent: u16) {
        self.finish_typing();
        if let Some(Part::Speed(index)) = self.part {
            let before = self.edit.clone();
            let mut speeds = before.speeds().to_vec();
            speeds[index].percent = percent;
            self.edit.set_speeds(speeds);
            self.snap();
            self.remember(before);
        }
    }

    /// Take back what is chosen on the timeline. What was cut out returns.
    pub fn drop_part(&mut self) {
        self.finish_typing();
        let Some(part) = self.part.take() else {
            return;
        };
        let before = self.edit.clone();
        if let Some(span) = self.part_span(part).filter(|_| part.on_strip()) {
            self.frame = span.start.clamp(before.from, before.until - 1);
        }
        match part {
            Part::Cut(i) => self.edit.set_cuts(without(before.cuts(), i)),
            Part::Speed(i) => self.edit.set_speeds(without(before.speeds(), i)),
            Part::Zoom(i) => self.edit.set_closeups(without(before.closeups(), i)),
            Part::Caption(i) => {
                self.edit.set_captions(without(before.captions(), i));
                self.edit.captioned &= !self.edit.captions().is_empty();
            }
            Part::Mark(_) => {}
        }
        self.snap();
        self.follow(false);
        self.remember(before);
    }

    /// What a drag changes, and the moment on the timeline to show it at.
    pub fn telling(&self) -> Option<(u64, String)> {
        let left = || {
            let left = self.edit.length().seconds(self.fps);
            format!("{} left", crate::ui::clock(left))
        };
        match self.drag.as_ref()?.kind {
            Gesture::In => Some((self.edit.from, left())),
            Gesture::Out => Some((self.edit.until, left())),
            Gesture::Time(part, edge) if part.on_strip() => {
                let span = self.part_span(part)?;
                let at = match edge {
                    0 => span.start.midpoint(span.end),
                    1 => span.end,
                    _ => span.start,
                };
                Some((at, self.length(&span)))
            }
            _ => None,
        }
    }

    /// How long something in the recording is, as it was recorded.
    pub fn length(&self, span: &Range<u64>) -> String {
        let ticks = span.end - span.start;
        format!("{:.1} s", ticks as f64 / f64::from(self.fps))
    }

    fn closest(&self) -> f64 {
        (self.source.until as f64 / 30.).max(1.)
    }

    /// Where the timeline's zoom is between everything and half a second.
    pub(super) fn zoom_part(&self) -> f32 {
        let most = self.closest().ln();
        if most > 0. {
            (self.zoom.ln() / most) as f32
        } else {
            0.
        }
    }

    pub(super) fn set_zoom_part(&mut self, part: f32) {
        let (start, end) = self.window();
        let at = self.frame as f64;
        let place = if (start..end).contains(&at) {
            (at - start) / (end - start)
        } else {
            0.5
        };
        let kept = start + place * (end - start);
        self.zoom = self.closest().powf(f64::from(part.clamp(0., 1.)));
        self.scroll_to(kept - place * self.visible());
    }

    /// Keep the moment under `x` in place. The closest view spans half a
    /// second at 60 fps, which leaves room to hit a single frame.
    pub fn magnify(&mut self, bar: Rect, factor: f64, x: f32) {
        if self.dragging() {
            return;
        }
        let x = x.clamp(bar.x, bar.right());
        let at = self.time_at(bar, x);
        self.zoom = (self.zoom * factor).clamp(1., self.closest());
        self.scroll_to(at - f64::from((x - bar.x) / bar.w) * self.visible());
    }
}

impl Part {
    /// Cuts and speeds lie on the filmstrip. Everything else has a row.
    pub const fn on_strip(self) -> bool {
        matches!(self, Self::Cut(_) | Self::Speed(_))
    }
}

/// How much of the recording stays, whatever its speed.
fn left(edit: &Edit) -> u64 {
    edit.kept().map(|r| r.end - r.start).sum()
}

fn without<T: Clone>(list: &[T], index: usize) -> Vec<T> {
    let mut list = list.to_vec();
    if index < list.len() {
        list.remove(index);
    }
    list
}
