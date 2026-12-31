//! Selection, search and review state for one immutable edit snapshot.
use super::{
    scan::{Scan, scan},
    since::Since,
    *,
};
use crate::{
    draw::{Rect, rect},
    editor::{Editor, Layout, Point},
    jobs::{self, Job},
    media::{Clip, Edit, Still, Wake},
    typed::Typed,
};
use snipbara_engine::Original;
use std::time::{Duration, Instant, SystemTime};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Cursor(usize, usize);

pub struct Hit {
    pub tick: u64,
    pub area: Area,
    line: usize,
    byte: usize,
}

pub struct Panel {
    pub mode: Mode,
    pub query: String,
    pub replace: bool,
    pub message: String,
    pub masks: Vec<Suggestion>,
    pub current: usize,
    /// What the suggestions get covered with.
    pub cover: Kind,
    /// The earlier picture to compare with.
    pub since: Option<Since>,
    scan: Option<Scan>,
    deferred: Option<(Clip, Edit, u64)>,
    lines: Vec<Line>,
    hits: Vec<Hit>,
    checked: usize,
    selection: Option<(Cursor, Cursor)>,
    dragging: bool,
    wake: Wake,
    percent: u8,
    #[cfg(target_os = "macos")]
    opened: Instant,
    /// macOS is still preparing its model for the first scan.
    pub preparing: bool,
}

const HIT_LIMIT: usize = 5000;

impl Panel {
    pub fn open(clip: Clip, edit: Edit, frame: u64, mode: Mode, query: String, wake: Wake) -> Self {
        // Opening Find to switch to Speech shouldn't decode a single frame.
        let (scan, deferred) = if mode == Mode::Find && clip.rate().is_some() && query.is_empty() {
            (None, Some((clip, edit, frame)))
        } else {
            (Some(scan(clip, edit, frame, mode, wake.clone())), None)
        };
        Self {
            scan,
            deferred,
            ..Self::new(mode, query, wake)
        }
    }

    /// Look for an earlier picture among these, which begin with the newest.
    pub fn compare(clip: Clip, edit: Edit, older: Vec<(SystemTime, Still)>, wake: Wake) -> Self {
        Self {
            since: Some(Since::look(clip, edit, older, wake.clone())),
            ..Self::new(Mode::Changes, String::new(), wake)
        }
    }

    fn new(mode: Mode, query: String, wake: Wake) -> Self {
        Self {
            mode,
            query,
            replace: false,
            message: String::new(),
            masks: vec![],
            current: 0,
            cover: Kind::Redact,
            since: None,
            scan: None,
            deferred: None,
            lines: vec![],
            hits: vec![],
            checked: 0,
            selection: None,
            dragging: false,
            wake,
            percent: 0,
            #[cfg(target_os = "macos")]
            opened: Instant::now(),
            preparing: false,
        }
    }

    // A still image and its Find field can share the same in-flight scan.
    pub fn switch(&mut self, mode: Mode, still: bool) -> bool {
        if mode == self.mode {
            self.replace = mode.searching();
            return true;
        }
        if !still
            || !matches!(
                (self.mode, mode),
                (Mode::Text, Mode::Find) | (Mode::Find, Mode::Text)
            )
        {
            return false;
        }
        self.mode = mode;
        self.selection = None;
        self.dragging = false;
        self.replace = false;
        self.query.clear();
        self.current = 0;
        self.hits.clear();
        self.checked = 0;
        true
    }

    /// Time until a scan without any progress needs an explanation.
    #[cfg(target_os = "macos")]
    pub fn patience(&mut self) -> Option<Duration> {
        let waiting = self.scan.is_some() && self.percent == 0;
        let left = Duration::from_secs(2).saturating_sub(self.opened.elapsed());
        self.preparing = waiting && left.is_zero();
        (waiting && !left.is_zero()).then_some(left)
    }

    pub fn progress(&self) -> Option<u8> {
        self.scan.as_ref().map(|_| self.percent)
    }
    pub fn count(&self) -> usize {
        match self.mode {
            Mode::Privacy => self.masks.len(),
            Mode::Text => self.lines.len(),
            Mode::Changes => self.since.as_ref().map_or(0, Since::count),
            _ => self.hits.len(),
        }
    }
    pub fn counter(&self) -> String {
        let extra = if self.hits.len() == HIT_LIMIT {
            "+"
        } else {
            ""
        };
        match self.count() {
            0 if self.scan.is_some() => "Reading…".into(),
            0 => "Nothing found".into(),
            n => format!("{} of {n}{extra}", self.current + 1),
        }
    }
    pub fn hit(&self) -> Option<&Hit> {
        self.hits.get(self.current)
    }
    /// The matches around the current one: a number, when it is and what it
    /// says there.
    pub fn rows(&self, limit: usize) -> impl Iterator<Item = (usize, u64, &str)> {
        let last = self.hits.len().saturating_sub(limit);
        let from = self.current.saturating_sub(limit / 2).min(last);
        let shown = self.hits.iter().enumerate().skip(from).take(limit);
        shown.map(|(i, hit)| (i, hit.tick, self.snippet(hit)))
    }
    fn snippet(&self, hit: &Hit) -> &str {
        let text = &self.lines[hit.line].text;
        let near = text[..hit.byte].char_indices().rev().nth(16);
        // Begin with a whole word.
        let start = near.map_or(0, |(i, _)| {
            let gap = text[i..hit.byte].find(' ');
            gap.map_or(hit.byte, |gap| i + gap + 1)
        });
        &text[start..]
    }
    /// The picture that shows instead of the capture.
    pub fn shown(&self) -> Option<&Original> {
        self.since.as_ref()?.shown()
    }

    pub fn target(&self) -> Option<Area> {
        if let Some(since) = &self.since {
            // They all have a box, so the first look is at all of them.
            let one = since.areas().get(self.current).copied();
            return one.or_else(|| since.around());
        }
        self.masks
            .get(self.current)
            .map(|s| s.area)
            .or_else(|| self.hit().map(|h| h.area))
    }
    pub fn navigate(&mut self, back: bool) {
        if self.mode == Mode::Text {
            return;
        }
        let n = self.count();
        if n > 0 {
            self.current = (self.current + if back { n - 1 } else { 1 }) % n;
        }
    }
    /// Show the earlier picture, or the capture again.
    pub fn turn(&mut self, back: bool) {
        if let Some(since) = &mut self.since {
            since.back = back && since.found.is_some();
        }
    }
    pub fn toggle(&mut self) {
        if let Some(back) = self.since.as_ref().map(|since| since.back) {
            return self.turn(!back);
        }
        if let Some(s) = self.masks.get_mut(self.current) {
            s.selected = !s.selected;
        }
    }
    pub fn pick(&mut self, index: usize) {
        self.current = index.min(self.count().saturating_sub(1));
        if self.mode == Mode::Privacy {
            self.toggle();
        }
    }
    pub fn selected(&self) -> impl Iterator<Item = Area> + '_ {
        self.masks.iter().filter(|s| s.selected).map(|s| s.area)
    }

    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        if let Some(result) = self.since.as_mut().and_then(Since::poll) {
            if let Err(e) = result {
                self.message = e.to_string();
            }
            changed = true;
        }
        let percent = self.scan.as_ref().map_or(self.percent, Job::percent);
        if self.percent != percent {
            self.percent = percent;
            changed = true;
        }
        let done = jobs::finished_with(&mut self.scan);
        let running = self.scan.as_ref().map(|scan| &scan.with);
        // The last ones can arrive together with the end.
        let batches = done.as_ref().map(|(_, batches)| batches).or(running);
        for batch in batches.into_iter().flat_map(|b| b.try_iter()) {
            self.lines.extend(batch.lines);
            self.masks.extend(batch.masks);
            changed = true;
        }
        if let Some((result, _)) = done {
            if let Err(e) = result {
                self.message = e.to_string();
            }
            changed = true;
        }
        // Bound the work of re-filtering a large index after each keystroke.
        if self.mode.searching()
            && !self.query.is_empty()
            && self.checked < self.lines.len()
            && self.hits.len() < HIT_LIMIT
        {
            let start = Instant::now();
            let query = Typed::new(&self.query);
            let before = self.hits.len();
            while self.checked < self.lines.len() && self.hits.len() < HIT_LIMIT {
                self.match_line(&query);
                self.checked += 1;
                if start.elapsed() >= Duration::from_micros(750) {
                    (self.wake)();
                    break;
                }
            }
            #[cfg(target_os = "macos")]
            if self.mode == Mode::Speech && self.hits.len() > before {
                // Both tracks arrive together, each with its own timestamps.
                self.hits.sort_by_key(|hit| hit.tick);
            }
            changed |= self.hits.len() != before || self.checked == self.lines.len();
        }
        changed
    }

    fn match_line(&mut self, query: &Typed) {
        let line = &self.lines[self.checked];
        let lower = Typed::new(&line.text);
        // This can change a character's byte length. Compare ranges in the
        // same space, retaining original byte offsets for copy.
        let mut words = line.words.iter().peekable();
        for start in lower.places(query) {
            let end = start + query.len();
            let index = |i| {
                if line.text.is_ascii() {
                    i
                } else {
                    Typed::new(&line.text[..i]).len()
                }
            };
            while words.peek().is_some_and(|w| index(w.bytes.end) <= start) {
                words.next();
            }
            let Some(&first) = words.peek() else { break };
            let area = words
                .clone()
                .take_while(|w| index(w.bytes.start) < end)
                .map(|w| w.area)
                .reduce(union);
            if let Some(area) = area
                && first.tick < line.until
            {
                self.hits.push(Hit {
                    tick: first.tick,
                    area,
                    line: self.checked,
                    byte: first.bytes.start,
                });
                if self.hits.len() >= HIT_LIMIT {
                    break;
                }
            }
        }
    }

    pub fn type_text(&mut self, input: &str, delete: bool) {
        if !self.mode.searching() {
            return;
        }
        if self.replace {
            self.query.clear();
            self.replace = false;
        } else if delete {
            self.query.pop();
        }
        let room = 128usize.saturating_sub(self.query.chars().count());
        self.query
            .extend(input.chars().filter(|c| !c.is_control()).take(room));
        if !self.query.is_empty()
            && let Some((clip, edit, frame)) = self.deferred.take()
        {
            self.scan = Some(scan(clip, edit, frame, self.mode, self.wake.clone()));
        }
        self.checked = 0;
        self.hits.clear();
        self.current = 0;
        (self.wake)();
    }

    pub fn select_all(&mut self) {
        match self.mode {
            Mode::Text if self.scan.is_none() => {
                if let Some((i, l)) = self.lines.iter().enumerate().next_back() {
                    self.selection =
                        Some((Cursor(0, 0), Cursor(i, l.words.len().saturating_sub(1))));
                }
            }
            Mode::Privacy => {
                let enable = self.masks.iter().any(|s| !s.selected);
                for s in &mut self.masks {
                    s.selected = enable;
                }
            }
            Mode::Text | Mode::Changes => {}
            _ => self.replace = true,
        }
    }

    fn range(&self) -> Option<(Cursor, Cursor)> {
        self.selection.map(|(a, b)| (a.min(b), a.max(b)))
    }

    /// Some of the text is selected.
    pub fn chosen(&self) -> bool {
        self.selection.is_some()
    }

    pub fn copy_label(&self) -> &'static str {
        if self.selection.is_some() {
            "Copy Selection"
        } else {
            "Copy All"
        }
    }

    pub fn can_copy(&self) -> bool {
        self.selection.is_some() || (!self.lines.is_empty() && self.scan.is_none())
    }

    pub fn copy_text(&self) -> String {
        let Some((a, b)) = self.range() else {
            return self
                .lines
                .iter()
                .map(|l| l.text.as_str())
                .collect::<Vec<_>>()
                .join("\n");
        };
        let mut out = String::new();
        for (i, l) in self.lines.iter().enumerate().take(b.0 + 1).skip(a.0) {
            if i > a.0 {
                out.push('\n');
            }
            let start = if i == a.0 {
                l.words[a.1].bytes.start
            } else {
                0
            };
            let end = if i == b.0 {
                l.words[b.1].bytes.end
            } else {
                l.text.len()
            };
            out.push_str(&l.text[start..end]);
        }
        out
    }

    fn visible(&self, ed: &Editor, layout: Layout) -> Range<usize> {
        let scale = ed.full().h as f32 / layout.image.h;
        let cut = |y: f32| {
            let limit = ((y - layout.image.y) * scale).max(0.) as u32;
            self.lines
                .partition_point(|l| l.area.y + l.area.h / 2 < limit)
        };
        cut(layout.view.y - 80.)..cut(layout.view.bottom() + 80.)
    }

    pub fn highlights(&self, ed: &Editor, layout: Layout, mut draw: impl FnMut(Rect, bool)) {
        let range = self.range();
        for i in self.visible(ed, layout) {
            let line = &self.lines[i];
            if let Some((a, b)) = range
                && (a.0..=b.0).contains(&i)
            {
                // One run per line, as tall as the line and without gaps.
                let whole = ed.image_rect(layout.image, line.area);
                let run = line
                    .words
                    .iter()
                    .enumerate()
                    .filter(|(j, _)| (a..=b).contains(&Cursor(i, *j)))
                    .map(|(_, w)| ed.image_rect(layout.image, w.area))
                    .reduce(|run, w| {
                        let (x, right) = (run.x.min(w.x), run.right().max(w.right()));
                        rect(x, run.y, right - x, run.h)
                    });
                if let Some(run) = run {
                    draw(rect(run.x, whole.y, run.w, whole.h), true);
                }
            } else {
                draw(ed.image_rect(layout.image, line.area), false);
            }
        }
    }

    pub fn pointer(
        &mut self,
        ed: &Editor,
        layout: Layout,
        pos: Point,
        press: Option<bool>,
    ) -> bool {
        if press == Some(false) {
            self.dragging = false;
            return false;
        }
        if press.is_none() && !self.dragging {
            return false;
        }
        if !layout.view.contains(pos) {
            return false;
        }
        if self.mode == Mode::Changes {
            // One look at each, on the same spot.
            let click = press == Some(true) && self.count() > 0;
            if click {
                self.toggle();
            }
            return click;
        }
        if self.mode == Mode::Privacy {
            if let Some(i) = self
                .masks
                .iter()
                .position(|s| ed.image_rect(layout.image, s.area).contains(pos))
            {
                self.current = i;
                self.toggle();
                return true;
            }
            return false;
        }
        if self.mode != Mode::Text {
            return false;
        }
        let mut closest = None;
        let mut distance = f32::MAX;
        for i in self.visible(ed, layout) {
            for (j, w) in self.lines[i].words.iter().enumerate() {
                let r = ed.image_rect(layout.image, w.area);
                let dx = pos.0 - pos.0.clamp(r.x, r.right());
                let dy = pos.1 - pos.1.clamp(r.y, r.bottom());
                let d = dx * dx + dy * dy * 4.;
                if d < distance {
                    closest = Some(Cursor(i, j));
                    distance = d;
                }
            }
        }
        let before = self.selection;
        if press == Some(true) {
            self.dragging = closest.is_some();
            self.selection = closest.filter(|_| distance <= 100.).map(|c| (c, c));
        } else if let Some(c) = closest {
            self.selection = Some((self.selection.map_or(c, |s| s.0), c));
        }
        before != self.selection
    }
}
