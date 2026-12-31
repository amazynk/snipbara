//! Choosing on the frozen screen. It knows nothing of windows or drawing, so
//! every system can use it. Points count from the top left corner.
use crate::{
    bar::Phase,
    capture::Area,
    plan::{Aim, Plan},
    shape::{Point, Span, grow, line_beside, stretch},
    sized,
};

/// Anything smaller was a click or a slip of the hand.
const LEAST: f64 = 8.;
/// How close to an edge someone has to be to take it.
const REACH: f64 = 10.;
/// A dragged edge jumps to the edge of a window this close.
const SNAP: f64 = 6.;

#[derive(Clone, Copy)]
enum Gesture {
    /// On something that a click takes. It can still become a drag.
    Press(Point),
    Draw(Point),
    Move(Point, Span),
    /// The first number is -1 for the left edge and 1 for the right one, the
    /// second does the same for the upper and the lower one.
    Resize(i8, i8, Span),
}

/// What the pointer is on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum On {
    Nothing,
    Inside,
    Edge(i8, i8),
}

/// Keys that change how a drag works.
#[derive(Clone, Copy, Default)]
pub struct Held {
    /// Keep it in proportion.
    pub even: bool,
    pub center: bool,
    /// Don't jump to the edges of windows.
    pub free: bool,
}

/// A key while someone types a size.
#[derive(Clone, Copy)]
pub enum Key {
    Enter,
    Escape,
    Back,
    Sign(char),
}

pub struct Chooser {
    all: Point,
    /// Where the windows are, the front one first. Only some desktops tell.
    windows: Vec<Span>,
    /// Places in that list, of the ones that stay out of the recording.
    hidden: Vec<usize>,
    span: Option<Span>,
    /// Chosen, and can still be changed.
    set: bool,
    /// The area of a picture waits as well, and doesn't start right away.
    pub adjust: bool,
    /// What the drag has replaced, in case it comes to nothing.
    before: Option<(Option<Span>, bool)>,
    /// What someone was after before they drew an area instead.
    meant: Option<Aim>,
    drag: Option<Gesture>,
    pointer: Point,
    /// Where a key has sent the pointer. The desktop still has to move it.
    steered: Option<Point>,
    /// It selects words, which end anywhere, and one line of them is thin.
    words: bool,
    /// A drag moves what was drawn so far.
    carrying: bool,
    /// The edges of windows that it has jumped to.
    guides: (Option<f64>, Option<f64>),
    /// A size that someone types, and whether it was none so far.
    typed: Option<String>,
    wrong: bool,
    /// What was captured the last time, as parts of the screen.
    last: Option<Span>,
    /// The color of the pixel under the pointer is on the clipboard.
    copied: bool,
    /// Where a click chose something, not a drag.
    clicked: Option<Point>,
}

impl Chooser {
    pub fn new() -> Self {
        Self {
            all: (0., 0.),
            windows: vec![],
            hidden: vec![],
            span: None,
            set: false,
            before: None,
            meant: None,
            drag: None,
            pointer: (0., 0.),
            steered: None,
            words: false,
            carrying: false,
            guides: (None, None),
            typed: None,
            wrong: false,
            last: None,
            copied: false,
            clicked: None,
            adjust: false,
        }
    }

    /// How large the screen is. What is chosen stays on the same pixels.
    pub fn fit(&mut self, all: Point) {
        let old = std::mem::replace(&mut self.all, all);
        if old == all || old.0 <= 0. || old.1 <= 0. {
            return;
        }
        self.drag = None;
        for [x, y, w, h] in self.span.iter_mut().chain(&mut self.windows) {
            let (across, down) = (all.0 / old.0, all.1 / old.1);
            (*x, *w, *y, *h) = (*x * across, *w * across, *y * down, *h * down);
        }
    }

    /// The windows on this screen, the front one first. Windows could tell us
    /// too, but nobody asks it yet.
    #[cfg(any(target_os = "linux", test))]
    pub fn show_windows(&mut self, windows: Vec<Span>) {
        self.windows = windows;
    }

    pub fn sees_windows(&self) -> bool {
        !self.windows.is_empty()
    }

    /// The window under the pointer.
    fn under(&self) -> Option<usize> {
        let (px, py) = self.pointer;
        let on = |[x, y, w, h]: &Span| (*x..x + w).contains(&px) && (*y..y + h).contains(&py);
        self.windows.iter().position(on)
    }

    /// Keep the window under the pointer out of the recording, or let it in
    /// again. Returns false if there is none.
    #[cfg(any(target_os = "linux", test))]
    pub fn hide(&mut self) -> bool {
        let Some(window) = self.under().filter(|_| self.drag.is_none()) else {
            return false;
        };
        match self.hidden.iter().position(|i| *i == window) {
            Some(at) => drop(self.hidden.remove(at)),
            None => self.hidden.push(window),
        }
        true
    }

    /// Where the button for that goes, and whether the window under the
    /// pointer stays out already.
    #[cfg(target_os = "linux")]
    pub fn tag(&self, size: Point) -> Option<(Point, bool)> {
        if self.drag.is_some() || self.typed.is_some() {
            return None;
        }
        let window = self.under()?;
        let all = [0., 0., self.all.0, self.all.1];
        let within = self.span.filter(|_| self.set).unwrap_or(all);
        let at = crate::shape::tag(&self.windows, window, within, size)?;
        Some((at, self.hidden.contains(&window)))
    }

    /// The hidden ones, as places in the list of windows.
    #[cfg(target_os = "linux")]
    pub fn hidden(&self) -> &[usize] {
        &self.hidden
    }

    /// What someone sees of the hidden ones, each in pieces that no other
    /// window covers.
    #[cfg(any(target_os = "linux", test))]
    pub fn concealed(&self) -> Vec<Vec<Span>> {
        let shown = |window: &usize| crate::shape::seen(&self.windows, *window);
        self.hidden.iter().map(shown).collect()
    }

    /// The part of the window under the pointer that is on this screen.
    fn window(&self) -> Option<Span> {
        self.seen(&self.windows[self.under()?])
    }

    fn seen(&self, &[x, y, w, h]: &Span) -> Option<Span> {
        let (left, top) = (x.max(0.), y.max(0.));
        let (right, low) = ((x + w).min(self.all.0), (y + h).min(self.all.1));
        Some([left, top, right - left, low - top])
    }

    pub fn phase(&self) -> Phase {
        match (self.drag, self.set) {
            (Some(Gesture::Draw(_)), _) => Phase::Drag,
            (_, true) => Phase::Set,
            _ => Phase::Aim,
        }
    }

    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    pub fn pointer(&self) -> Point {
        self.pointer
    }

    /// Where the pointer has to go for an arrow key, if someone is after an
    /// exact corner.
    pub fn beside(&mut self, (across, down): Point, full: Area) -> Option<Point> {
        let (w, h) = self.all;
        // The magnifier has to show the pixel after the line although the
        // desktop rounds it, and one further would be on the next screen.
        let side = |at: f64, by: f64, long: f64, pixels: u32| {
            let (scale, end) = (f64::from(pixels) / long, f64::from(pixels));
            let line = line_beside(at, by, scale, end);
            (line + 0.02).min(end - 0.04) / scale
        };
        // An edge that has jumped to a window goes on from there.
        // The desktop may still be busy with the key before this one.
        let from = self.steered.unwrap_or(self.pointer);
        let x = self.guides.0.unwrap_or(from.0);
        let y = self.guides.1.unwrap_or(from.1);
        if self.precise() && w > 0. && h > 0. {
            self.steered = Some((side(x, across, w, full.w), side(y, down, h, full.h)));
            self.steered
        } else {
            None
        }
    }

    /// Someone draws or looks for the first corner, so every pixel counts.
    pub fn precise(&self) -> bool {
        let draws = match self.drag {
            Some(Gesture::Draw(_) | Gesture::Resize(..)) => true,
            Some(Gesture::Press(_) | Gesture::Move(..)) => false,
            None => !self.set,
        };
        draws && !self.carrying && self.typed.is_none()
    }

    /// Lines at the edges of windows, across and down.
    pub fn guides(&self) -> (Option<f64>, Option<f64>) {
        self.guides
    }

    /// What was captured the last time, in the pixels of the picture.
    #[cfg(any(not(target_os = "macos"), test))]
    pub fn remember(&mut self, area: Area, full: Area) {
        let fits = area.checked(full.w, full.h).is_ok();
        let (wide, tall) = (f64::from(full.w), f64::from(full.h));
        self.last = fits.then(|| {
            let Area { x, y, w, h } = area;
            let [x, y, w, h] = [x, y, w, h].map(f64::from);
            [x / wide, y / tall, w / wide, h / tall]
        });
    }

    /// The last area, until something else is chosen.
    pub fn last(&self, aim: Aim) -> Option<Span> {
        let free = self.phase() == Phase::Aim && aim == Aim::Area && self.typed.is_none();
        let [x, y, w, h] = self.last.filter(|_| free)?;
        let (wide, tall) = self.all;
        Some([x * wide, y * tall, w * wide, h * tall])
    }

    /// The pixel under the pointer, from the top left corner.
    pub fn pixel(&self, full: Area) -> (u32, u32) {
        self.pixel_at(self.pointer, full)
    }

    fn pixel_at(&self, (x, y): Point, full: Area) -> (u32, u32) {
        let pixel = |at: f64, all: f64, full: u32| {
            let at = at / all.max(1.) * f64::from(full);
            (at.max(0.) as u32).min(full.saturating_sub(1))
        };
        (pixel(x, self.all.0, full.w), pixel(y, self.all.1, full.h))
    }

    /// The pixel in the area that a click was on.
    #[cfg(any(target_os = "linux", test))]
    pub fn on_pixel(&self, area: Area, full: Area) -> Option<(u32, u32)> {
        let (x, y) = self.pixel_at(self.clicked?, full);
        Some((x.saturating_sub(area.x), y.saturating_sub(area.y)))
    }

    /// The color under the pointer was copied. That is true until it moves.
    pub fn note_color(&mut self) {
        self.copied = true;
    }

    pub fn has_color(&self) -> bool {
        self.copied
    }

    /// Move what was drawn so far with the pointer, or go on drawing.
    pub fn carry(&mut self, on: bool) {
        self.carrying = on && self.drag.is_some();
    }

    /// The size that someone types, and whether it was none.
    pub fn typed(&self) -> Option<(&str, bool)> {
        self.typed.as_deref().map(|typed| (typed, self.wrong))
    }

    /// Someone wants to type the size.
    pub fn ask_size(&mut self) {
        (self.typed, self.wrong) = (Some(String::new()), false);
    }

    /// Returns whether the key was part of a size.
    pub fn type_size(&mut self, key: Key, aim: Aim, full: Area) -> bool {
        if self.drag.is_some() || aim.still() {
            return false;
        }
        let wrong = std::mem::take(&mut self.wrong);
        match (&mut self.typed, key) {
            (Some(_), Key::Escape) => self.typed = None,
            (Some(typed), Key::Enter) => match sized::parse(typed) {
                Some(size) => self.take(size, full),
                None => self.wrong = true,
            },
            (Some(typed), Key::Back) => {
                typed.pop();
            }
            (Some(typed), Key::Sign(sign)) => sized::push(typed, sign),
            (None, Key::Sign(sign @ '1'..='9')) => self.typed = Some(sign.into()),
            (None, _) => {
                self.wrong = wrong;
                return false;
            }
        }
        true
    }

    /// Change what is chosen to a typed size, around its middle.
    fn take(&mut self, size: sized::Typed, full: Area) {
        let part = 0.6;
        let start = (1. - part) / 2.;
        let (wide, tall) = self.all;
        let usual = [wide * start, tall * start, wide * part, tall * part];
        let most = (f64::from(full.w), f64::from(full.h));
        let (across, down) = (most.0 / wide, most.1 / tall);
        let [x, y, w, h] = self.span.unwrap_or(usual);
        let area = size.around([x * across, y * down, w * across, h * down], most);
        self.span = Some(self.points(area, full));
        (self.before, self.meant, self.typed) = (None, None, None);
        // Nobody saw it yet, so it can always be adjusted.
        self.set = true;
    }

    fn points(&self, area: Area, full: Area) -> Span {
        let across = self.all.0 / f64::from(full.w.max(1));
        let down = self.all.1 / f64::from(full.h.max(1));
        [
            f64::from(area.x) * across,
            f64::from(area.y) * down,
            f64::from(area.w) * across,
            f64::from(area.h) * down,
        ]
    }

    /// Edges of windows next to the pointer.
    fn snapped(&self, (x, y): Point) -> (Option<f64>, Option<f64>) {
        if self.words {
            return (None, None);
        }
        let closest = |at: f64, edges: &mut dyn Iterator<Item = f64>| {
            let near = edges.filter(|edge| (edge - at).abs() < SNAP);
            near.min_by(|a, b| (a - at).abs().total_cmp(&(b - at).abs()))
        };
        let mut across = self.windows.iter().flat_map(|[x, _, w, _]| [*x, x + w]);
        let mut down = self.windows.iter().flat_map(|[_, y, _, h]| [*y, y + h]);
        (closest(x, &mut across), closest(y, &mut down))
    }

    /// What stays bright. Without a choice it is what a click would take.
    pub fn lit(&self, aim: Aim) -> Option<Span> {
        if self.span.is_some() || self.phase() != Phase::Aim {
            return self.span;
        }
        match aim {
            Aim::Screen => Some([0., 0., self.all.0, self.all.1]),
            Aim::Window | Aim::Scroll => self.window(),
            Aim::Area | Aim::Text => None,
        }
    }

    pub fn on(&self, (px, py): Point) -> On {
        let Some([x, y, w, h]) = self.span.filter(|_| self.set) else {
            return On::Nothing;
        };
        let within =
            |at: f64, low: f64, long: f64| (low - REACH..=low + long + REACH).contains(&at);
        if !within(px, x, w) || !within(py, y, h) {
            return On::Nothing;
        }
        let side = |at: f64, low: f64, high: f64| {
            if (at - low).abs() <= REACH {
                -1
            } else if (at - high).abs() <= REACH {
                1
            } else {
                0
            }
        };
        match (side(px, x, x + w), side(py, y, y + h)) {
            (0, 0) => On::Inside,
            (across, down) => On::Edge(across, down),
        }
    }

    pub fn begin(&mut self, p: Point, aim: Aim) {
        self.clicked = None;
        self.pointer = p;
        self.words = aim == Aim::Text;
        if self.typed.take().is_some() && !self.set {
            // That click only closed the field.
            return;
        }
        let old = self.span.unwrap_or_default();
        self.drag = Some(match self.on(p) {
            On::Edge(x, y) => Gesture::Resize(x, y, old),
            On::Inside => Gesture::Move(p, old),
            On::Nothing => match aim {
                Aim::Area | Aim::Text => return self.draw(p),
                Aim::Window | Aim::Screen | Aim::Scroll => Gesture::Press(p),
            },
        });
    }

    fn draw(&mut self, from: Point) {
        if std::mem::take(&mut self.set) {
            self.before = Some((self.span, true));
        }
        self.span = None;
        let (x, y) = self.snapped(from);
        let from = (x.unwrap_or(from.0), y.unwrap_or(from.1));
        self.drag = Some(Gesture::Draw(from));
    }

    pub fn update(&mut self, (x, y): Point, mut held: Held, plan: &mut Plan) {
        let p = (x.clamp(0., self.all.0), y.clamp(0., self.all.1));
        self.steered = self
            .steered
            .filter(|to| (p.0 - to.0).hypot(p.1 - to.1) < 0.05);
        if self.steered.is_some() {
            // Whoever steers by keys wants that line and no other. Shift only
            // makes the steps larger then.
            (held.free, held.even) = (true, false);
        }
        let from = std::mem::replace(&mut self.pointer, p);
        self.copied &= from == p;
        if let Some(Gesture::Press(start)) = self.drag {
            if (p.0 - start.0).hypot(p.1 - start.1) < 5. {
                return;
            }
            match plan.aim {
                // Part of the screen is an area.
                Aim::Area | Aim::Window | Aim::Screen => {
                    self.meant = Some(plan.aim);
                    plan.aim(Aim::Area);
                }
                // Any part of it can scroll or have words in it.
                Aim::Scroll | Aim::Text => {}
            }
            self.draw(start);
        }
        if self.carrying {
            self.shift((p.0 - from.0, p.1 - from.1));
        }
        self.guides = (None, None);
        let draws = matches!(self.drag, Some(Gesture::Draw(_) | Gesture::Resize(..)));
        let jumps = draws && !(held.free || held.even || held.center || self.carrying);
        let mut to = p;
        if jumps {
            self.guides = self.snapped(p);
            to = (self.guides.0.unwrap_or(p.0), self.guides.1.unwrap_or(p.1));
        }
        self.span = Some(match self.drag {
            None => return,
            Some(Gesture::Press(from) | Gesture::Draw(from)) => {
                grow(from, to, self.all, held.even.then_some(1.), held.center)
            }
            Some(Gesture::Move(from, [x, y, w, h])) => [
                (x + p.0 - from.0).clamp(0., self.all.0 - w),
                (y + p.1 - from.1).clamp(0., self.all.1 - h),
                w,
                h,
            ],
            Some(Gesture::Resize(x, y, old)) => {
                let ratio = held.even.then_some(old[2] / old[3].max(1.));
                stretch(old, (x, y), to, self.all, ratio, held.center)
            }
        });
    }

    /// Move what is drawn by so much, as far as there is room.
    fn shift(&mut self, (across, down): Point) {
        let Some([x, y, w, h]) = self.span else {
            return;
        };
        let across = across.clamp(-x, (self.all.0 - x - w).max(0.));
        let down = down.clamp(-y, (self.all.1 - y - h).max(0.));
        match &mut self.drag {
            Some(Gesture::Draw(from)) => (from.0, from.1) = (from.0 + across, from.1 + down),
            Some(Gesture::Resize(_, _, old)) => (old[0], old[1]) = (old[0] + across, old[1] + down),
            Some(Gesture::Press(_) | Gesture::Move(..)) | None => {}
        }
    }

    /// Returns true if the capture starts right away. A recording can be
    /// adjusted first.
    pub fn end(&mut self, plan: &mut Plan) -> bool {
        (self.carrying, self.guides) = (false, (None, None));
        match self.drag.take() {
            None => false,
            Some(Gesture::Move(..) | Gesture::Resize(..)) => false,
            Some(Gesture::Press(_)) => self.click(plan),
            Some(Gesture::Draw(_)) => {
                if let Some([_, y, w, h]) = &mut self.span
                    && self.words
                    && *w >= LEAST
                    && *h < LEAST
                {
                    // Straight across a line, the way text is selected
                    // elsewhere.
                    *y = (*y + *h / 2. - LEAST / 2.).clamp(0., self.all.1 - LEAST);
                    *h = LEAST;
                }
                if self
                    .span
                    .is_some_and(|[_, _, w, h]| w >= LEAST && h >= LEAST)
                {
                    let starts = self.chosen(plan);
                    return starts && !(self.adjust && plan.aim == Aim::Area);
                }
                self.undraw(plan);
                // A hand that isn't steady meant to click.
                !self.set && self.click(plan)
            }
        }
    }

    fn click(&mut self, plan: &Plan) -> bool {
        match plan.aim {
            Aim::Screen => self.whole(plan),
            Aim::Window | Aim::Scroll => {
                self.span = self.window();
                self.clicked = self.span.map(|_| self.pointer);
                self.span.is_some() && self.chosen(plan)
            }
            Aim::Area | Aim::Text => false,
        }
    }

    /// Take what someone most likely means: the last area, the window under
    /// the pointer or in front, or the whole screen.
    pub fn accept(&mut self, plan: &Plan) -> bool {
        let window = || self.window().or_else(|| self.seen(self.windows.first()?));
        let meant = match plan.aim {
            Aim::Window | Aim::Scroll => window(),
            Aim::Area | Aim::Screen | Aim::Text => self.last(plan.aim),
        };
        if let Some(span) = meant {
            self.span = Some(span);
            return self.chosen(plan);
        }
        self.whole(plan)
    }

    /// Take the whole screen.
    pub fn whole(&mut self, plan: &Plan) -> bool {
        self.span = Some([0., 0., self.all.0, self.all.1]);
        self.chosen(plan)
    }

    fn chosen(&mut self, plan: &Plan) -> bool {
        (self.before, self.meant) = (None, None);
        self.set = true;
        !plan.film
    }

    /// The drag came to nothing. Everything is as it was before.
    fn undraw(&mut self, plan: &mut Plan) {
        (self.span, self.set) = self.before.take().unwrap_or_default();
        if let Some(aim) = self.meant.take() {
            plan.aim(aim);
        }
    }

    /// Go back exactly one step. Returns false if there is none.
    pub fn step(&mut self, plan: &mut Plan) -> bool {
        (self.carrying, self.guides) = (false, (None, None));
        match self.drag.take() {
            Some(Gesture::Press(_)) => {}
            Some(Gesture::Draw(_)) => self.undraw(plan),
            Some(Gesture::Move(_, old) | Gesture::Resize(_, _, old)) => self.span = Some(old),
            None if self.set => self.clear(),
            None => return false,
        }
        true
    }

    /// Nothing is chosen yet.
    pub fn clear(&mut self) {
        let (all, pointer) = (self.all, self.pointer);
        let windows = std::mem::take(&mut self.windows);
        let hidden = std::mem::take(&mut self.hidden);
        let last = self.last;
        *self = Self {
            all,
            windows,
            hidden,
            pointer,
            last,
            ..Self::new()
        };
    }

    /// Move or grow it by single points, like the arrow keys do.
    pub fn nudge(&mut self, (across, down): Point, grows: bool) {
        let Some([x, y, w, h]) = self.span.as_mut().filter(|_| self.set) else {
            return;
        };
        if grows {
            *w = (*w + across).clamp(LEAST, self.all.0 - *x);
            *h = (*h + down).clamp(LEAST, self.all.1 - *y);
        } else {
            *x = (*x + across).clamp(0., self.all.0 - *w);
            *y = (*y + down).clamp(0., self.all.1 - *h);
        }
    }

    /// The same in the pixels of the picture.
    pub fn area(&self, full: Area) -> Option<Area> {
        let [x, y, w, h] = self.span?;
        if self.all.0 <= 0. || self.all.1 <= 0. {
            return None;
        }
        let pixel = |at: f64, all: f64, most: u32| {
            (at / all * f64::from(most))
                .round()
                .clamp(0., f64::from(most)) as u32
        };
        let (left, top) = (pixel(x, self.all.0, full.w), pixel(y, self.all.1, full.h));
        let (right, bottom) = (
            pixel(x + w, self.all.0, full.w),
            pixel(y + h, self.all.1, full.h),
        );
        (right > left && bottom > top).then(|| Area {
            x: full.x + left,
            y: full.y + top,
            w: right - left,
            h: bottom - top,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FULL: Area = Area {
        x: 0,
        y: 0,
        w: 2560,
        h: 1600,
    };

    fn screen(film: bool, aim: Aim) -> (Chooser, Plan) {
        let mut chooser = Chooser::new();
        chooser.fit((1280., 800.));
        let mut plan = Plan::default();
        plan.film(film);
        plan.aim(aim);
        (chooser, plan)
    }

    fn drag(it: &mut Chooser, plan: &mut Plan, from: Point, to: Point) -> bool {
        it.begin(from, plan.aim);
        it.update(to, Held::default(), plan);
        it.end(plan)
    }

    #[test]
    fn a_picture_is_taken_when_the_drag_ends() {
        let (mut it, mut plan) = screen(false, Aim::Area);
        assert!(drag(&mut it, &mut plan, (100., 100.), (300., 250.)));
        let area = it.area(FULL).unwrap();
        // The screen has two pixels for each point.
        assert_eq!((area.x, area.y, area.w, area.h), (200, 200, 400, 300));
    }

    #[test]
    fn a_recording_can_be_adjusted_first() {
        let (mut it, mut plan) = screen(true, Aim::Area);
        assert!(!drag(&mut it, &mut plan, (100., 100.), (300., 250.)));
        assert_eq!(it.phase(), Phase::Set);
        assert_eq!(it.on((300., 250.)), On::Edge(1, 1));
        assert!(!drag(&mut it, &mut plan, (200., 150.), (210., 160.)));
        assert_eq!(it.span, Some([110., 110., 200., 150.]));
        assert!(!drag(&mut it, &mut plan, (310., 260.), (410., 360.)));
        assert_eq!(it.span, Some([110., 110., 300., 250.]));
    }

    /// Someone who changes their mind loses one step at a time, never all.
    #[test]
    fn each_step_back_is_one_step() {
        let (mut it, mut plan) = screen(true, Aim::Area);
        drag(&mut it, &mut plan, (100., 100.), (300., 250.));
        // A sliver outside leaves the area as it was.
        assert!(!drag(&mut it, &mut plan, (600., 600.), (603., 602.)));
        assert_eq!(it.span, Some([100., 100., 200., 150.]));
        it.begin((200., 150.), plan.aim);
        it.update((400., 400.), Held::default(), &mut plan);
        assert!(it.step(&mut plan));
        assert_eq!(it.span, Some([100., 100., 200., 150.]));
        assert!(it.step(&mut plan));
        assert_eq!(it.phase(), Phase::Aim);
        assert!(!it.step(&mut plan));
    }

    #[test]
    fn a_click_takes_the_screen_and_a_drag_takes_a_part_of_it() {
        let (mut it, mut plan) = screen(false, Aim::Screen);
        assert!(drag(&mut it, &mut plan, (100., 100.), (101., 101.)));
        assert_eq!(it.area(FULL), Some(FULL));

        let (mut it, mut plan) = screen(false, Aim::Screen);
        assert!(drag(&mut it, &mut plan, (0., 0.), (640., 400.)));
        assert_eq!(it.area(FULL).unwrap().w, 1280);
        assert_eq!(plan.aim, Aim::Area);
    }

    #[test]
    fn a_click_takes_the_front_window_as_far_as_it_is_on_the_screen() {
        let (mut it, mut plan) = screen(false, Aim::Window);
        let front = [1000., 100., 400., 300.];
        it.show_windows(vec![front, [900., 50., 300., 600.]]);
        it.update((950., 80.), Held::default(), &mut plan);
        assert_eq!(it.lit(plan.aim), Some([900., 50., 300., 600.]));
        it.update((1100., 200.), Held::default(), &mut plan);
        assert_eq!(it.lit(plan.aim), Some([1000., 100., 280., 300.]));
        // The way back doesn't forget where they are.
        it.clear();
        assert!(drag(&mut it, &mut plan, (1100., 200.), (1101., 200.)));
        assert_eq!(it.area(FULL).map(|a| (a.x, a.w)), Some((2000, 560)));
        // Beside all of them there is nothing to take.
        it.clear();
        assert!(!drag(&mut it, &mut plan, (10., 10.), (10., 10.)));
        assert_eq!(it.phase(), Phase::Aim);
    }

    #[test]
    fn a_hidden_window_is_marked_only_where_it_shows() {
        let (mut it, mut plan) = screen(true, Aim::Area);
        it.show_windows(vec![[100., 100., 200., 200.], [0., 0., 400., 250.]]);
        it.update((350., 50.), Held::default(), &mut plan);
        assert!(it.hide());
        let pieces = it.concealed().concat();
        let size: f64 = pieces.iter().map(|[_, _, w, h]| w * h).sum();
        assert_eq!(size, 400. * 250. - 200. * 150.);
        assert!(
            !pieces
                .iter()
                .any(|[x, y, w, h]| { (*x..x + w).contains(&200.) && (*y..y + h).contains(&200.) })
        );
        // A second time lets it in again. Beside all of them is nothing.
        assert!(it.hide() && it.concealed().is_empty());
        it.update((900., 700.), Held::default(), &mut plan);
        assert!(!it.hide());
    }

    #[test]
    fn an_edge_jumps_to_a_window_and_space_moves_what_is_drawn() {
        let (mut it, mut plan) = screen(true, Aim::Area);
        it.show_windows(vec![[200., 100., 400., 300.]]);
        it.begin((203., 98.), plan.aim);
        it.update((596., 402.), Held::default(), &mut plan);
        assert_eq!(it.lit(plan.aim), Some([200., 100., 400., 300.]));
        assert_eq!(it.guides(), (Some(600.), Some(400.)));
        let free = Held {
            free: true,
            ..Held::default()
        };
        it.update((597., 402.), free, &mut plan);
        assert_eq!(it.lit(plan.aim), Some([200., 100., 397., 302.]));
        it.carry(true);
        it.update((647., 452.), free, &mut plan);
        assert_eq!(it.lit(plan.aim), Some([250., 150., 397., 302.]));
        it.carry(false);
        it.update((700., 500.), free, &mut plan);
        assert_eq!(it.lit(plan.aim), Some([250., 150., 450., 350.]));
    }

    #[test]
    fn an_arrow_key_moves_a_corner_by_a_pixel_and_past_a_window() {
        let (mut it, mut plan) = screen(false, Aim::Area);
        it.show_windows(vec![[100., 100., 400., 300.]]);
        let shift = Held {
            even: true,
            ..Held::default()
        };
        it.begin((200., 150.), plan.aim);
        it.update((498., 300.), Held::default(), &mut plan);
        assert_eq!(it.area(FULL).unwrap().w, 600);
        let right = it.beside((1., 0.), FULL).unwrap();
        it.update(right, Held::default(), &mut plan);
        assert_eq!((it.area(FULL).unwrap().w, it.guides().0), (601, None));
        let below = it.beside((0., 10.), FULL).unwrap();
        it.update(below, shift, &mut plan);
        let area = it.area(FULL).unwrap();
        assert_eq!((area.w, area.h), (601, 310));
        // The mouse takes over again.
        it.update((499., 305.), Held::default(), &mut plan);
        assert_eq!(it.area(FULL).unwrap().w, 600);
        // Someone who adjusts it moves all of it.
        it.adjust = true;
        assert!(!it.end(&mut plan) && it.beside((1., 0.), FULL).is_none());
    }

    #[test]
    fn a_size_can_be_typed_and_enter_takes_the_last_area() {
        let (mut it, plan) = screen(false, Aim::Area);
        let last = Area {
            x: 20,
            y: 40,
            w: 600,
            h: 400,
        };
        it.remember(last, FULL);
        assert!(it.accept(&plan));
        assert_eq!(it.area(FULL), Some(last));
        it.clear();
        let mut key = |key| it.type_size(key, plan.aim, FULL);
        // A letter or Enter alone is not the beginning of a size.
        assert!(!key(Key::Sign('w')) && !key(Key::Enter) && !key(Key::Escape));
        assert!("1280x720".chars().all(|c| key(Key::Sign(c))));
        assert!(key(Key::Enter));
        let area = it.area(FULL).unwrap();
        assert_eq!((area.x, area.y, area.w, area.h), (640, 440, 1280, 720));
        assert_eq!(it.phase(), Phase::Set);
        // One that makes no sense stays in the field.
        assert!(it.type_size(Key::Sign('9'), plan.aim, FULL));
        assert!(it.type_size(Key::Sign('x'), plan.aim, FULL));
        assert!(it.type_size(Key::Back, plan.aim, FULL));
        assert!(it.type_size(Key::Back, plan.aim, FULL));
        assert!(it.type_size(Key::Enter, plan.aim, FULL));
        assert_eq!(it.typed(), Some(("", true)));
        assert!(it.type_size(Key::Escape, plan.aim, FULL));
        assert_eq!(it.phase(), Phase::Set);
        // On a screen with less room the last area is gone.
        it.remember(FULL, last);
        it.clear();
        assert!(it.last(plan.aim).is_none());
    }

    #[test]
    fn a_click_takes_the_window_that_scrolls_and_knows_where_it_was() {
        let (mut it, mut plan) = screen(false, Aim::Scroll);
        it.windows = vec![[100., 100., 400., 300.]];
        assert!(drag(&mut it, &mut plan, (300., 200.), (300., 200.)));
        let area = it.area(FULL).unwrap();
        assert_eq!((area.x, area.y, area.w, area.h), (200, 200, 800, 600));
        assert_eq!(it.on_pixel(area, FULL), Some((400, 200)));
        // Part of a window can scroll as well, and a drag means no pixel.
        let (mut it, mut plan) = screen(false, Aim::Scroll);
        assert!(drag(&mut it, &mut plan, (10., 10.), (210., 110.)));
        assert_eq!(plan.aim, Aim::Scroll);
        let area = it.area(FULL).unwrap();
        assert_eq!(it.on_pixel(area, FULL), None);
    }

    /// A drag always meant a picture of an area, so nobody got the words.
    #[test]
    fn a_drag_over_words_stays_about_words() {
        let (mut it, mut plan) = screen(false, Aim::Text);
        it.windows = vec![[96., 96., 400., 300.]];
        assert!(drag(&mut it, &mut plan, (100., 100.), (300., 160.)));
        assert_eq!(plan.aim, Aim::Text);
        // It doesn't jump to the window, which would take in its frame.
        assert_eq!(it.area(FULL).unwrap().x, 200);
        // Straight across one line is enough.
        let (mut it, mut plan) = screen(false, Aim::Text);
        assert!(drag(&mut it, &mut plan, (100., 120.), (300., 121.)));
        let area = it.area(FULL).unwrap();
        assert_eq!((area.y, area.h), (233, 16));
        assert!(!drag(&mut it, &mut plan, (500., 500.), (500., 500.)));
    }

    #[test]
    fn a_click_without_a_drag_takes_no_area() {
        let (mut it, mut plan) = screen(false, Aim::Area);
        assert!(!drag(&mut it, &mut plan, (100., 100.), (100., 100.)));
        assert_eq!(it.phase(), Phase::Aim);
        assert_eq!(it.area(FULL), None);
    }
}
