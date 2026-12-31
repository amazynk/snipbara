//! Drawing, selecting and typing on the capture. Marks live in the edit, so
//! undo and export treat them like a crop or a cut.
use super::{Drag, Editor, Gesture, Layout, Point, Tool};
use crate::{caret::Caret, draw::Rect, media::Edit};
use snipbara_engine::{
    backdrop::Backdrop,
    markup::{Inset, Kind, Markup, tie, unit},
};
use std::ops::Range;

pub const COLORS: [u32; 7] = [
    0xff383cff, 0xff8d28ff, 0xffcc00ff, 0x34c759ff, 0x0088ffff, 0x1d1d1fff, 0xffffffff,
];
/// What someone draws with if they never chose anything.
#[cfg(not(windows))]
pub const PEN: u32 = COLORS[0];
/// Small, medium and large for each kind, next to the size of the capture.
pub const fn sizes(kind: Kind) -> [f32; 3] {
    match kind {
        Kind::Arrow | Kind::Thin | Kind::Span => [1.2, 1.9, 3.1],
        Kind::Rectangle | Kind::Ellipse | Kind::Line => [1.05, 1.75, 2.8],
        Kind::Pen => [1.05, 2.1, 3.5],
        Kind::Highlight => [0.85, 1.3, 2.],
        Kind::Text => [1.1, 1.55, 2.3],
        Kind::Step => [1.6, 2.1, 3.],
        _ => [0.6, 1., 1.7],
    }
}

/// Where these three are on the way from the thinnest to the thickest.
const STOPS: [f32; 3] = [0.25, 0.5, 0.75];

/// How large a mark is at this place, next to the size of the capture. Every
/// step adds the same share, so small ones can be chosen as well as large ones.
fn grown(kind: Kind, at: f32) -> f32 {
    let [small, medium, large] = sizes(kind);
    if at < STOPS[1] {
        small * (medium / small).powf((at - STOPS[0]) / (STOPS[1] - STOPS[0]))
    } else {
        medium * (large / medium).powf((at - STOPS[1]) / (STOPS[2] - STOPS[1]))
    }
}

/// The place where a mark has this size.
fn place(kind: Kind, size: f32) -> f32 {
    let [small, medium, large] = sizes(kind);
    let (from, step) = if size < medium {
        (STOPS[0], (size / small).ln() / (medium / small).ln())
    } else {
        (STOPS[1], (size / medium).ln() / (large / medium).ln())
    };
    (from + step * (STOPS[1] - STOPS[0])).clamp(0., 1.)
}

/// Tools that share a button. It remembers the last one used.
pub const FAMILIES: [&[Kind]; 5] = [
    &[Kind::Arrow, Kind::Thin, Kind::Span],
    &[Kind::Rectangle, Kind::Ellipse, Kind::Line],
    &[Kind::Pen, Kind::Highlight],
    &[Kind::Blur, Kind::Pixelate, Kind::Redact],
    &[Kind::Spotlight, Kind::Magnify, Kind::Enlarge],
];

/// Kinds that a mark can turn into, itself included.
pub fn family(kind: Kind) -> &'static [Kind] {
    let mut all = FAMILIES.into_iter();
    all.find(|f| f.contains(&kind)).unwrap_or(&[])
}

/// What the next mark looks like. Stays the same between captures.
#[derive(Clone, Copy)]
pub struct Style {
    color: u32,
    highlight: u32,
    /// The last one that isn't among the usual ones.
    own: Option<u32>,
    /// A place on the way from the thinnest to the thickest. `STOPS` are the
    /// small, medium and large one.
    weight: f32,
    /// Letters somebody gave a size by hand.
    letters: Option<f32>,
    filled: bool,
    label: bool,
    /// The last magnifier.
    glass: Kind,
    /// The last one used of each family.
    members: [Kind; FAMILIES.len()],
    pub(super) backdrop: Backdrop,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            color: COLORS[0],
            highlight: COLORS[2],
            own: None,
            weight: STOPS[1],
            letters: None,
            filled: false,
            label: true,
            glass: Kind::Magnify,
            members: FAMILIES.map(|f| f[0]),
            backdrop: super::backdrop::DEFAULT,
        }
    }
}

#[derive(Clone, Copy)]
enum Written {
    Mark(usize),
    Caption(usize),
}

pub struct Typing {
    what: Written,
    text: String,
    pub caret: Caret,
    /// Its width was not chosen, so it follows the edge of the picture.
    loose: bool,
    /// Unfinished input from an input method, shown at the caret.
    preedit: String,
    before: Edit,
}

impl Typing {
    pub fn name(&self) -> &'static str {
        match self.what {
            Written::Mark(_) => "Label",
            Written::Caption(_) => "Caption",
        }
    }
    pub fn text(&self) -> &str {
        &self.text
    }
    pub(super) fn before(&self) -> &Edit {
        &self.before
    }
    /// Which caption is being corrected.
    pub fn caption(&self) -> Option<usize> {
        match self.what {
            Written::Mark(_) => None,
            Written::Caption(index) => Some(index),
        }
    }
}

impl Editor {
    /// Edit a capture. Selecting an area has no tools.
    pub fn marking(mut self, style: Style, inspector: bool) -> Self {
        self.tools = true;
        self.tool = Tool::Select;
        self.style = style;
        self.inspector = inspector;
        self
    }

    /// The tool behind the button of a family.
    pub fn member(&self, family: usize) -> Kind {
        self.style.members[family]
    }

    pub fn to_source(&self, image: Rect, p: Point) -> Point {
        let size = self.full();
        (
            (p.0 - image.x) * size.w as f32 / image.w,
            (p.1 - image.y) * size.h as f32 / image.h,
        )
    }

    pub fn to_screen(&self, image: Rect, p: Point) -> Point {
        let size = self.full();
        (
            image.x + p.0 * image.w / size.w as f32,
            image.y + p.1 * image.h / size.h as f32,
        )
    }

    /// A mark where it is on the current frame.
    fn placed(&self, index: usize) -> Option<Markup> {
        self.edit.marks().get(index).map(|m| m.at(self.frame))
    }

    /// The selected mark while it is on screen.
    pub fn selection_mark(&self) -> Option<Markup> {
        self.placed(self.selected?).filter(|m| m.active(self.frame))
    }

    /// Replace a mark in one undo step.
    pub fn set_mark(&mut self, index: usize, mark: Markup) {
        let before = self.edit.clone();
        self.change(index, |m| *m = mark);
        self.remember(before);
    }

    /// The kind that color, size and fill apply to.
    pub fn target(&self) -> Option<Kind> {
        match (self.selected, self.tool) {
            (Some(i), _) => self.edit.marks().get(i).map(Markup::kind),
            (None, Tool::Mark(kind)) => Some(kind),
            _ => None,
        }
    }

    pub(super) fn unit(&self) -> f32 {
        unit(self.full())
    }

    pub fn color(&self) -> u32 {
        match (
            self.selected.and_then(|i| self.edit.marks().get(i)),
            self.tool,
        ) {
            (Some(mark), _) => mark.color(),
            (None, Tool::Mark(Kind::Highlight)) => self.style.highlight,
            _ => self.style.color,
        }
    }

    /// The color and the width of the boxes around what changed.
    #[cfg(not(windows))]
    pub fn outlines(&self) -> (u32, f32) {
        (self.style.color, self.unit())
    }

    /// Which of the three sizes this is. One made by hand is none of them.
    pub fn weight(&self) -> Option<usize> {
        let Some(mark) = self.selected.and_then(|i| self.edit.marks().get(i)) else {
            let own = self.tool == Tool::Mark(Kind::Text) && self.style.letters.is_some();
            let near = |s: &f32| (s - self.style.weight).abs() < 0.01;
            return STOPS.iter().position(near).filter(|_| !own);
        };
        let size = mark.size() / self.unit();
        let near = |s: &f32| (s - size).abs() < s * 0.05;
        sizes(mark.kind()).iter().position(near)
    }

    /// The same between the thinnest and the thickest.
    pub(super) fn thickness(&self) -> f32 {
        let mark = self.selected.and_then(|i| self.edit.marks().get(i));
        if let Some(mark) = mark {
            return place(mark.kind(), mark.size() / self.unit());
        }
        let own = self.style.letters;
        let own = own.filter(|_| self.tool == Tool::Mark(Kind::Text));
        own.map_or(self.style.weight, |size| place(Kind::Text, size))
    }

    /// The size of the next mark of this kind.
    fn size(&self, kind: Kind) -> f32 {
        let own = self.style.letters.filter(|_| kind == Kind::Text);
        self.unit() * own.unwrap_or_else(|| grown(kind, self.style.weight))
    }

    pub fn filled(&self) -> bool {
        match (
            self.selected.and_then(|i| self.edit.marks().get(i)),
            self.tool,
        ) {
            (Some(mark), _) => mark.filled(),
            (None, Tool::Mark(Kind::Text)) => self.style.label,
            _ => self.style.filled,
        }
    }

    /// The magnifier that somebody used last.
    pub fn glass(&self) -> Kind {
        self.style.glass
    }

    /// The last color that isn't among the usual ones.
    #[cfg(target_os = "macos")]
    pub fn own(&self) -> Option<u32> {
        self.style.own
    }

    /// From the colors of the system, which change with every small move. All
    /// of it is one step to undo.
    #[cfg(target_os = "macos")]
    pub fn tint(&mut self, color: u32) {
        if self.target().is_some_and(|k| !k.colored()) {
            return;
        }
        let steps = self.undo.len();
        let now = |ed: &Self| Some((ed.selected, ed.color(), ed.undo.len()));
        let on = self.tinted.is_some() && self.tinted == now(self);
        self.set_color(color);
        let added = self.undo.len() > steps;
        if on && added {
            self.undo.pop();
        }
        self.tinted = now(self).filter(|_| on || added);
    }

    pub fn set_color(&mut self, color: u32) {
        if !COLORS.contains(&color) {
            self.style.own = Some(color);
        }
        if self.target() == Some(Kind::Highlight) {
            self.style.highlight = color;
        } else {
            self.style.color = color;
        }
        self.restyle(|m| m.set_color(color));
    }

    pub fn set_weight(&mut self, weight: usize) {
        let before = self.edit.clone();
        self.thicken(STOPS[weight.min(2)]);
        if self.typing.is_none() {
            self.remember(before);
        }
    }

    pub(super) fn thicken(&mut self, to: f32) {
        self.style.weight = to;
        self.style.letters = None;
        let unit = self.unit();
        let Some(index) = self.selected else { return };
        self.change(index, |m| {
            let size = unit * grown(m.kind(), to);
            m.set_wide(m.wide().map(|w| w * size / m.size()));
            m.set_size(size);
        });
    }

    pub fn toggle_fill(&mut self) {
        let filled = !self.filled();
        match self.target() {
            Some(Kind::Text) => self.style.label = filled,
            Some(Kind::Rectangle | Kind::Ellipse) => self.style.filled = filled,
            _ => return,
        }
        self.restyle(|m| m.set_filled(filled));
    }

    /// Change the selected mark in one undo step.
    fn restyle(&mut self, change: impl FnOnce(&mut Markup)) {
        let Some(index) = self.selected else { return };
        let before = self.edit.clone();
        self.change(index, change);
        if self.typing.is_none() {
            self.remember(before);
        }
    }

    /// Every change of a mark goes through here, because what hides something
    /// on a picture has to go along with it.
    pub(super) fn change(&mut self, index: usize, change: impl FnOnce(&mut Markup)) {
        let mut marks = self.edit.marks().to_vec();
        let Some(mark) = marks.get_mut(index) else {
            return;
        };
        change(mark);
        if mark.kind() == Kind::Picture {
            let (mark, tick) = (mark.clone(), self.frame);
            // A drag always starts over from where it began.
            marks = match &self.drag {
                Some(d) if d.copied => tie::copy(d.before.marks(), index - 1, mark, tick),
                Some(d) => tie::carry(d.before.marks(), index, mark, tick),
                None => tie::carry(self.edit.marks(), index, mark, tick),
            };
        } else {
            tie::tie(&mut marks, index, self.frame);
        }
        self.edit.set_marks(marks);
    }

    pub fn delete_mark(&mut self) -> bool {
        self.finish_typing();
        let Some(index) = self.selected.take() else {
            return false;
        };
        let before = self.edit.clone();
        if index < before.marks().len() {
            let marks = tie::remove(before.marks(), index);
            self.edit.set_marks(marks);
        }
        self.remember(before);
        true
    }

    pub fn duplicate_mark(&mut self) {
        self.finish_typing();
        let before = self.edit.clone();
        let Some(index) = self.selected.filter(|i| *i < before.marks().len()) else {
            return;
        };
        let mut copy = before.marks()[index].clone();
        let by = self.unit() * 5.;
        copy.shift(by, by);
        let mut marks = tie::copy(before.marks(), index, copy, self.frame);
        tie::tie(&mut marks, index + 1, self.frame);
        self.selected = Some(index + 1);
        self.edit.set_marks(marks);
        self.remember(before);
    }

    /// Leave a copy where a moving mark started, once per drag.
    pub(super) fn leave_copy(&mut self) {
        if let Some(Drag {
            kind:
                Gesture::Shape {
                    index,
                    handle: None,
                    fresh: false,
                },
            before,
            moved: true,
            copied,
            ..
        }) = &mut self.drag
            && !*copied
            && let Some(mark) = self.edit.marks().get(*index)
        {
            let mut marks = tie::copy(before.marks(), *index, mark.clone(), self.frame);
            *index += 1;
            *copied = true;
            tie::tie(&mut marks, *index, self.frame);
            self.selected = Some(*index);
            self.edit.set_marks(marks);
        }
    }

    /// Returns false without a selection, so the crop can move instead.
    pub(super) fn nudge_mark(&mut self, dx: i32, dy: i32, size: bool) -> bool {
        let Some(mark) = self.selection_mark() else {
            return false;
        };
        let (dx, dy) = (dx as f32, dy as f32);
        // The corner on the lower right, or the end of a line.
        let handle = match mark.kind() {
            kind if kind.straight() => Some(1),
            kind if kind.boxed() || kind == Kind::Text => Some(2),
            _ => None,
        };
        self.restyle(|m| {
            if !size {
                m.shift(dx, dy);
            } else if matches!(m.kind(), Kind::Magnify | Kind::Picture) {
                let (x, y) = m.handles()[2];
                m.drag(2, (x + dx + dy, y + dx + dy), true);
            } else if let Some(handle) = handle
                && let Some((x, y)) = m.handles().get(handle).copied()
            {
                m.drag(handle, (x + dx, y + dy), false);
            }
        });
        true
    }

    /// Pick a tool. Another one of the same family changes the mark that is
    /// selected instead.
    pub fn choose(&mut self, kind: Kind) {
        self.finish_typing();
        let family = family(kind);
        if let Some(i) = FAMILIES.iter().position(|f| f.contains(&kind)) {
            self.style.members[i] = kind;
        }
        if kind.magnifies() {
            self.style.glass = kind;
        }
        let turned = self.target().filter(|k| *k != kind && family.contains(k));
        if let (Some(from), Some(_)) = (turned, self.selected)
            && from.boxed() == kind.boxed()
            && from.straight() == kind.straight()
        {
            self.restyle(|m| m.set_kind(kind));
            if matches!(self.tool, Tool::Mark(_)) {
                self.tool = Tool::Mark(kind);
            }
            return;
        }
        let same = self.tool == Tool::Mark(kind);
        self.clear_tools();
        if !same {
            self.tool = Tool::Mark(kind);
        }
    }

    /// In front of every other mark, or behind them.
    pub fn restack(&mut self, front: bool) {
        self.finish_typing();
        let Some(index) = self.selected else { return };
        let before = self.edit.clone();
        if index >= before.marks().len() {
            return;
        }
        let (marks, to) = tie::restack(before.marks(), index, front, self.frame);
        self.selected = Some(to);
        self.edit.set_marks(marks);
        self.remember(before);
    }

    fn mark_at(&self, p: Point, reach: f32, only: Option<Kind>) -> Option<usize> {
        let find = |picture: bool| {
            self.edit.marks().iter().rposition(|m| {
                m.active(self.frame)
                    && (m.kind() == Kind::Picture) == picture
                    && only.is_none_or(|k| m.kind() == k)
                    && m.at(self.frame).hit(p, reach)
            })
        };
        // Pictures lie below everything else.
        find(false).or_else(|| find(true))
    }

    /// Where to draw the handles of the selected mark. The ends of a line
    /// sit a little beyond it, so an arrow never hides what it points at.
    pub fn handles(&self, image: Rect) -> Vec<Point> {
        let Some(mark) = self.selection_mark() else {
            return vec![];
        };
        let mut spots: Vec<Point> = mark
            .handles()
            .into_iter()
            .map(|p| self.to_screen(image, p))
            .collect();
        if mark.kind() == Kind::Text {
            // Around the frame, so they leave the letters alone.
            for (i, spot) in spots.iter_mut().enumerate() {
                spot.0 += if matches!(i, 0 | 3 | 5) { -4. } else { 4. };
                spot.1 += [-4., -4., 4., 4., 0., 0.][i];
            }
            if spots[2].1 - spots[1].1 < 34. {
                spots.truncate(4);
            }
        }
        if let ([a, b, rest @ ..], true) = (&mut spots[..], mark.kind().straight()) {
            let length = (b.0 - a.0).hypot(b.1 - a.1);
            // A curve leaves its ends in the direction of the point that
            // pulls it.
            let pull = match rest {
                [bend] if mark.bent() => (
                    2. * bend.0 - (a.0 + b.0) / 2.,
                    2. * bend.1 - (a.1 + b.1) / 2.,
                ),
                _ => ((a.0 + b.0) / 2., (a.1 + b.1) / 2.),
            };
            for end in [a, b] {
                let (dx, dy) = (end.0 - pull.0, end.1 - pull.1);
                let by = 10. / dx.hypot(dy).max(0.01);
                *end = (end.0 + dx * by, end.1 + dy * by);
            }
            // On a short one the middle is for moving it.
            if length < 44. && !mark.bent() {
                spots.truncate(2);
            }
        }
        spots
    }

    /// A handle or body under the pointer. With a drawing tool only the
    /// selected mark moves, so new ones can start on top of others.
    pub(super) fn hit_handle(&self, p: Point, layout: Layout) -> Option<Gesture> {
        let index = self.selected?;
        if self.beyond(p, layout.image) {
            return None;
        }
        let near = |h: &(usize, Point)| (h.1.0 - p.0).hypot(h.1.1 - p.1);
        // With a drawing tool in hand it is only the circle that shows.
        let reach = match self.tool {
            Tool::Mark(_) => 6.,
            _ => 10.,
        };
        self.handles(layout.image)
            .into_iter()
            .enumerate()
            .filter(|h| near(h) < reach)
            .min_by(|a, b| near(a).total_cmp(&near(b)))
            .map(|(handle, _)| Gesture::Shape {
                index,
                handle: Some(handle),
                fresh: false,
            })
    }

    /// Someone covers one line after the other. The next one begins right
    /// beside the last, and must not pull at its handles.
    fn beyond(&self, p: Point, image: Rect) -> bool {
        let Some(mark) = self.selection_mark() else {
            return false;
        };
        let [l, t, r, b] = mark.outline();
        let (from, to) = (self.to_screen(image, (l, t)), self.to_screen(image, (r, b)));
        let out = (from.0 - p.0)
            .max(p.0 - to.0)
            .max(from.1 - p.1)
            .max(p.1 - to.1);
        let line = matches!(
            self.tool,
            Tool::Mark(Kind::Redact | Kind::Blur | Kind::Pixelate)
        );
        line && out > 2.
    }

    pub(super) fn hit_body(&self, p: Point, layout: Layout) -> Option<Gesture> {
        let image = layout.image;
        if self.beyond(p, image) {
            return None;
        }
        let at = self.to_source(image, p);
        let points = self.full().w as f32 / image.w;
        let index = match self.tool {
            Tool::Mark(Kind::Text) => self
                .mark_at(at, 4. * points, Some(Kind::Text))
                .or_else(|| self.grabbed(at, points)),
            Tool::Mark(_) => self.grabbed(at, points),
            _ => self.mark_at(at, 5. * points, None),
        }?;
        Some(Gesture::Shape {
            index,
            handle: None,
            fresh: false,
        })
    }

    /// The selection, if the pointer is on its visible edge. The inside of a
    /// large shape stays free for the next drawing.
    fn grabbed(&self, at: Point, points: f32) -> Option<usize> {
        let mark = self.selection_mark()?;
        let hit = mark.hit(at, 4. * points)
            && (!mark.kind().boxed() || {
                let [l, t, r, b] = mark.outline();
                let edge = (at.0 - l).min(r - at.0).min(at.1 - t).min(b - at.1);
                edge < 8. * points
            });
        self.selected.filter(|_| hit)
    }

    /// Three seconds from the playhead on a recording. What hides something
    /// stays until told otherwise. A blur once ended after three seconds, and
    /// whoever had not watched the rest shared what was under it.
    fn fresh_span(&self, kind: Kind) -> Option<Range<u64>> {
        let second = u64::from(self.fps);
        (second > 0 && !kind.hides()).then(|| {
            let until = self.edit.until;
            let from = self
                .frame
                .min(until.saturating_sub(second))
                .max(self.edit.from);
            from..(from + 3 * second).min(until).max(from + 1)
        })
    }

    /// Put another picture on this one, ready to be moved.
    pub fn lay(&mut self, picture: Inset) {
        self.finish_typing();
        self.clear_tools();
        let before = self.edit.clone();
        let mut marks = before.marks().to_vec();
        let mut mark = Markup::inset(picture, before.crop, self.unit());
        mark.set_span(self.fresh_span(mark.kind()));
        mark.set_tie(Some(tie::number(&marks)));
        marks.push(mark);
        self.selected = Some(marks.len() - 1);
        self.edit.set_marks(marks);
        self.remember(before);
    }

    pub(super) fn begin_mark(&mut self, kind: Kind, p: Point, layout: Layout) {
        let size = self.full();
        let at = self.to_source(layout.image, p);
        let at = (at.0.clamp(0., size.w as f32), at.1.clamp(0., size.h as f32));
        let before = self.edit.clone();
        self.selected = None;
        self.part = None;
        let mut mark = Markup::new(kind, at, self.color(), self.size(kind));
        mark.set_span(self.fresh_span(kind));
        if kind.fillable() {
            mark.set_filled(self.filled());
        }
        if kind == Kind::Step {
            let last = before
                .marks()
                .iter()
                .filter(|m| m.kind() == Kind::Step)
                .filter_map(|m| m.text().parse::<u32>().ok())
                .max();
            mark.set_text(&(last.unwrap_or(0) + 1).to_string());
        }
        if kind == Kind::Text {
            // Put the middle of the first line under the pointer.
            mark.shift(0., -mark.caret(0).1 / 2.);
        }
        let mut marks = before.marks().to_vec();
        marks.push(mark.clone());
        let index = marks.len() - 1;
        self.edit.set_marks(marks);
        self.selected = Some(index);
        if kind == Kind::Text {
            self.typing = Some(Typing {
                what: Written::Mark(index),
                text: String::new(),
                caret: Caret::default(),
                loose: true,
                preedit: String::new(),
                before,
            });
            return;
        }
        let handle = (kind.boxed() || kind.straight()).then_some(if kind.boxed() { 2 } else { 1 });
        self.drag = Some(Drag {
            kind: Gesture::Shape {
                index,
                handle,
                fresh: true,
            },
            start: p,
            source: at,
            grabbed: 0.,
            before,
            frame: self.frame,
            origin: Some(mark),
            origin_view: None,
            moved: false,
            again: false,
            copied: false,
        });
    }

    pub(super) fn reshape(&mut self, p: Point, layout: Layout, regular: bool) {
        let Some(Drag {
            kind:
                Gesture::Shape {
                    index,
                    handle,
                    fresh,
                },
            start,
            origin: Some(origin),
            moved,
            ..
        }) = &mut self.drag
        else {
            return;
        };
        // A click that selects shouldn't also nudge.
        if !*moved && !*fresh && (p.0 - start.0).hypot(p.1 - start.1) < 3. {
            return;
        }
        *moved = true;
        let (index, handle, start) = (*index, *handle, *start);
        let mut mark = origin.clone();
        // Work where the mark is now, then store where it was drawn.
        let (ox, oy) = mark.offset(self.frame);
        mark.shift(ox, oy);
        let size = self.full();
        let to = self.to_source(layout.image, p);
        let from = self.to_source(layout.image, start);
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        let inside = |p: Point| (p.0.clamp(0., size.w as f32), p.1.clamp(0., size.h as f32));
        if let Some(handle) = handle {
            let at = mark.handles()[handle];
            mark.drag(handle, inside((at.0 + dx, at.1 + dy)), regular);
        } else if mark.kind() == Kind::Pen && self.drawing_pen() {
            if !mark.extend(inside(to)) {
                return;
            }
            if let Some(drag) = &mut self.drag {
                drag.origin = Some(mark.clone());
            }
        } else {
            // Keep the middle on the picture so it can always be reached.
            let [l, t, r, b] = mark.outline();
            let mid = ((l + r) / 2., (t + b) / 2.);
            let to = inside((mid.0 + dx, mid.1 + dy));
            mark.shift(to.0 - mid.0, to.1 - mid.1);
        }
        mark.shift(-ox, -oy);
        self.change(index, |m| *m = mark);
    }

    fn drawing_pen(&self) -> bool {
        matches!(
            self.drag,
            Some(Drag {
                kind: Gesture::Shape { fresh: true, .. },
                ..
            })
        )
    }

    /// Finish a drag that did not get cancelled.
    pub(super) fn end_shape(&mut self, d: Drag) {
        let Gesture::Shape {
            index,
            handle,
            fresh,
        } = d.kind
        else {
            return;
        };
        let Some(mark) = self.edit.marks().get(index) else {
            return;
        };
        if fresh && mark.trivial() {
            self.edit = d.before;
            self.selected = None;
            return;
        }
        if mark.kind() == Kind::Text && handle.is_some() {
            let (unit, size) = (self.unit(), mark.size());
            if handle.is_some_and(|h| h < 4) {
                self.style.letters = Some(size / unit);
            } else {
                self.settle(index, handle == Some(5));
            }
        }
        let Some(mark) = self.edit.marks().get(index) else {
            return;
        };
        let edits = handle.is_none()
            && !d.moved
            && !fresh
            && mark.kind() == Kind::Text
            && (d.again || self.tool == Tool::Mark(Kind::Text));
        if edits {
            // Right where the click was, or the word there.
            let at = mark.at(self.frame).text_index(d.source);
            let text = mark.text().to_owned();
            self.typing = Some(Typing {
                what: Written::Mark(index),
                caret: if self.clicks == 2 {
                    Caret::word(&text, at)
                } else {
                    Caret::at(at)
                },
                loose: mark.wide().is_none(),
                text,
                preedit: String::new(),
                before: d.before,
            });
            return;
        }
        self.remember(d.before);
    }

    /// The width of a label ends where its rows do.
    fn settle(&mut self, index: usize, right: bool) {
        self.change(index, |m| {
            let edge = |m: &Markup| m.outline()[if right { 2 } else { 0 }];
            let was = edge(m);
            m.settle();
            m.shift(was - edge(m), 0.);
        });
    }

    /// What is selected in the label being typed.
    pub fn typed_part(&self) -> Option<String> {
        let typing = self.typing.as_ref()?;
        Some(typing.text[typing.caret.part()?].to_owned())
    }

    /// Type in the selected label, from its end on.
    pub fn type_selected(&mut self) -> bool {
        let label = self.selection_mark().filter(|m| m.kind() == Kind::Text);
        let (Some(index), Some(mark), None) = (self.selected, label, &self.typing) else {
            return false;
        };
        let text = mark.text().to_owned();
        self.typing = Some(Typing {
            what: Written::Mark(index),
            caret: Caret::end(&text),
            loose: mark.wide().is_none(),
            text,
            preedit: String::new(),
            before: self.edit.clone(),
        });
        true
    }

    /// The label or caption being typed, where it is right now.
    pub fn typed(&self) -> Option<Markup> {
        match self.typing.as_ref()?.what {
            Written::Mark(index) => self.placed(index),
            Written::Caption(index) => {
                let mut all = self.edit.captions_at(self.frame).into_iter();
                all.find(|(i, _)| *i == index).map(|(_, mark)| mark)
            }
        }
    }

    /// Correct a caption, with the caret somewhere or everything selected.
    pub(super) fn type_caption(&mut self, index: usize, at: Option<usize>) {
        let text = self.edit.caption_text(index).into_owned();
        self.typing = Some(Typing {
            what: Written::Caption(index),
            caret: Caret::at(at.unwrap_or(text.len())),
            loose: false,
            text,
            preedit: String::new(),
            before: self.edit.clone(),
        });
    }

    fn finish_caption(&mut self, index: usize, typing: &Typing) {
        let text = typing.text.replace('\n', " ");
        let mut captions = typing.before.captions().to_vec();
        if text.trim().is_empty() {
            captions.remove(index);
        } else {
            let heard = typing.before.heard();
            captions[index] = captions[index].rewrite(&heard, text.trim());
        }
        self.edit.set_captions(captions);
    }

    /// Place the caret with a click inside the label being typed.
    pub(super) fn click_text(&mut self, p: Point, layout: Layout) -> bool {
        let at = self.to_source(layout.image, p);
        let mark = self.typed();
        if let Some(typing) = &mut self.typing
            && typing.preedit.is_empty()
            && let Some(mark) = mark
            && mark.hit(at, 0.)
        {
            let at = mark.text_index(at);
            typing.caret = match self.clicks {
                2 => Caret::word(&typing.text, at),
                3.. => Caret::everything(&typing.text),
                _ => Caret::at(at),
            };
            self.drag = Some(Drag {
                kind: Gesture::Letters(at),
                start: p,
                source: (0., 0.),
                grabbed: 0.,
                before: self.edit.clone(),
                frame: self.frame,
                origin: None,
                origin_view: None,
                moved: false,
                again: false,
                copied: false,
            });
            return true;
        }
        false
    }

    /// The pointer went on from there with the button down.
    pub(super) fn select_text(&mut self, from: usize, p: Point, layout: Layout) {
        let at = self.to_source(layout.image, p);
        if let Some(mark) = self.typed()
            && let Some(typing) = &mut self.typing
        {
            let at = mark.text_index(at);
            // The small move of a double click doesn't take its word away.
            if at != from || typing.caret.part().is_none() {
                typing.caret = Caret::at(from);
                typing.caret.reach(at);
            }
        }
    }

    /// Change the label being typed.
    pub fn type_with(&mut self, change: impl FnOnce(&mut String, &mut Caret)) {
        if let Some(typing) = &mut self.typing {
            typing.preedit.clear();
            change(&mut typing.text, &mut typing.caret);
            self.show_typing();
        }
    }

    pub fn compose(&mut self, preedit: &str) {
        if let Some(typing) = &mut self.typing {
            if !preedit.is_empty() {
                typing.caret.cut(&mut typing.text);
            }
            preedit.clone_into(&mut typing.preedit);
            self.show_typing();
        }
    }

    fn show_typing(&mut self) {
        if let Some(typing) = &self.typing {
            let mut text = typing.text.clone();
            text.insert_str(typing.caret.at, &typing.preedit);
            match typing.what {
                Written::Mark(index) => {
                    let (loose, crop) = (typing.loose, self.edit.crop);
                    self.change(index, |m| {
                        m.set_text(&text);
                        if loose {
                            // Go on in another row before the picture ends.
                            let edge = (crop.x + crop.w) as f32 - m.size() * 3.;
                            let left = m.outline()[0] + m.size() * 2.;
                            m.set_wide(Some((edge - left).max(m.size() * 20.)));
                        }
                    });
                }
                Written::Caption(index) => {
                    let heard = typing.before.heard();
                    let mut captions = typing.before.captions().to_vec();
                    captions[index] = captions[index].rewrite(&heard, &text.replace('\n', " "));
                    self.edit.set_captions(captions);
                }
            }
        }
    }

    /// Move the caret a line up or down.
    pub fn type_row(&mut self, down: bool, select: bool) {
        let mark = self.typed();
        if let Some(typing) = &mut self.typing
            && let Some(mark) = mark
        {
            let ((x, y), line) = mark.caret(typing.caret.at);
            let y = y + line * if down { 1.5 } else { -0.5 };
            let at = if y < mark.outline()[1] && !down {
                0
            } else {
                mark.text_index((x, y))
            };
            if select {
                typing.caret.reach(at);
            } else {
                typing.caret = Caret::at(at);
            }
        }
    }

    /// Top of the caret and its height in source pixels.
    pub fn typing_caret(&self) -> Option<(Point, f32)> {
        let typing = self.typing.as_ref()?;
        let mark = self.typed()?;
        Some(mark.caret(typing.caret.at + typing.preedit.len()))
    }

    /// Commit the label. An empty one disappears. Reports whether there was
    /// one to finish.
    pub fn finish_typing(&mut self) -> bool {
        let Some(typing) = self.typing.take() else {
            return false;
        };
        let index = match typing.what {
            Written::Mark(index) => index,
            Written::Caption(index) => {
                self.finish_caption(index, &typing);
                self.remember(typing.before);
                return true;
            }
        };
        if typing.text.trim().is_empty() {
            let mut marks = self.edit.marks().to_vec();
            if index < marks.len() {
                marks.remove(index);
                self.edit.set_marks(marks);
            }
            self.selected = None;
        } else {
            self.change(index, |m| m.set_text(typing.text.trim_end()));
            self.settle(index, false);
            if self.tool == Tool::Mark(Kind::Text) {
                // The next click is for this one, not for a new one.
                self.tool = Tool::Select;
            }
        }
        self.remember(typing.before);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use snipbara_engine::{AudioSources, capture::Area};

    /// Someone blurred a part of a video, and after three seconds everybody
    /// could read it.
    #[test]
    fn whatever_hides_something_stays_for_the_whole_recording() {
        let size = (1000., 700.);
        let source = Edit::new(Area::full(1600, 900), 900);
        let mut ed = Editor::new(source, 30, AudioSources::default());
        ed.frame = 300;
        for tool in FAMILIES.iter().copied().flatten() {
            if matches!(tool, Kind::Picture | Kind::Text) {
                continue;
            }
            ed.choose(*tool);
            ed.begin((300., 200.), ed.layout(size), false);
            ed.update((500., 400.), ed.layout(size), false, false);
            ed.end(false);
            let mark = ed.edit.marks().last().unwrap();
            assert_eq!(mark.kind(), *tool);
            let always = [0, 300, 899].iter().all(|&tick| mark.active(tick));
            assert_eq!(always, tool.hides(), "{tool:?}");
            assert!(mark.active(300), "{tool:?}");
            ed.clear_tools();
        }
    }

    /// Covering a list, the second line pulled at the box over the first one.
    #[test]
    fn the_next_line_gets_a_cover_of_its_own() {
        let size = (1000., 700.);
        let source = Edit::new(Area::full(1600, 900), 1);
        let mut ed = Editor::new(source, 0, AudioSources::default());
        for kind in [Kind::Redact, Kind::Blur, Kind::Pixelate, Kind::Highlight] {
            let before = ed.edit.marks().len();
            ed.choose(kind);
            for line in 0..3 {
                let top = 200. + line as f32 * 20.;
                ed.begin((300., top), ed.layout(size), false);
                ed.update((500., top + 16.), ed.layout(size), false, false);
                ed.end(false);
            }
            assert_eq!(ed.edit.marks().len(), before + 3, "{kind:?}");
            // Its own handles still work.
            let layout = ed.layout(size);
            let corner = ed.handles(layout.image)[1];
            assert!(ed.hit_handle(corner, layout).is_some(), "{kind:?}");
            ed.choose(kind);
        }
    }
}
