//! Pinned pictures on a Linux screen. All of one screen share a surface that
//! covers it and only feels the pointer where they are. A surface that moved
//! along with its pin would be told where the pointer is on a place that it
//! has already left.
use super::{
    corner::{
        card::Fade,
        menu::{Menu, Said},
        seen,
    },
    floating::{Drawn, Heard, Panel},
    *,
};
use crate::{
    bar::{Entry, Press, Tap},
    draw::{Rect, rect},
    editor::Point,
    linux::{
        float::{Beside, Felt, Floats, Turn},
        veil::{Unseen, Veil},
    },
    media::Wake,
    spring::{Feel, Spring},
    ui::PinView,
};
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    rc::Rc,
};

/// How wide it starts, and how far it can go.
const FIRST: f32 = 380.;
const LEAST: f32 = 120.;
const MOST: f32 = 900.;
/// The corner that resizes it.
const CORNER: f32 = 26.;
/// This much always stays on the screen.
const STAY: f32 = 48.;
const APART: f32 = 8.;
const FAINT: f32 = 0.2;
/// How many rows of pixels all pictures of a surface may have together.
const ROWS: u32 = 8192;
/// Two clicks within this time are one double-click.
const DOUBLE: Duration = Duration::from_millis(400);
/// A picture is loaded again at its new size after this long.
const SETTLED: Duration = Duration::from_millis(180);

/// What the app and the screen both know. Places are among all screens, in
/// points at 100 percent.
pub(super) struct Body {
    number: usize,
    k: f32,
    editable: bool,
    /// Where it comes from, and which pin it is.
    from: Cell<Option<Rect>>,
    screen: Option<(i32, i32)>,
    nth: usize,
    /// It has its first place.
    placed: Cell<bool>,
    /// What it looks like, and how often that changed.
    picture: RefCell<Frame>,
    version: Cell<u32>,
    /// Its height for a width of 1.
    shape: Cell<f32>,
    spring: Cell<Spring>,
    /// How much of it is visible.
    glass: Cell<f32>,
    locked: Cell<bool>,
    tools: Cell<Fade>,
    /// Where they are, and the slider in them.
    row: Cell<Rect>,
    dial: Cell<Rect>,
    dirty: Cell<bool>,
    leaving: Cell<bool>,
    /// Someone changed its size, so it has to be loaded again soon.
    sized: Cell<Option<Instant>>,
    taps: RefCell<VecDeque<Tap>>,
    wake: Wake,
}

impl Body {
    fn send(&self, tap: Tap) {
        self.taps.borrow_mut().push_back(tap);
        (self.wake)();
    }

    fn at(&self, now: bool) -> Rect {
        let spring = self.spring.get();
        let [x, y, w, h, _] = if now { spring.now() } else { spring.end() };
        rect(x as f32, y as f32, w as f32, h as f32)
    }

    fn put(&self, r: Rect) {
        let place = [r.x, r.y, r.w, r.h].map(f64::from);
        let [x, y, w, h] = place;
        self.spring.set(Spring::still([x, y, w, h, 1.]));
        self.dirty.set(true);
    }

    fn sized(&self, wide: f32) -> (f32, f32) {
        let wide = wide.clamp(LEAST, MOST).round();
        (wide, (wide * self.shape.get()).round())
    }

    /// Resize around the middle.
    fn scale(&self, by: f32, screen: Rect) {
        let old = self.at(false);
        let (w, h) = self.sized(old.w * by);
        let (x, y) = old.mid();
        self.put(keep(rect(x - w / 2., y - h / 2., w, h), screen));
        self.sized.set(Some(Instant::now() + SETTLED));
    }

    fn fade_to(&self, x: f32) {
        let dial = self.dial.get();
        let part = ((x - dial.x) / dial.w.max(1.)).clamp(0., 1.);
        self.glass.set(FAINT + part * (1. - FAINT));
        self.dirty.set(true);
    }

    fn show_tools(&self, on: bool) {
        let mut tools = self.tools.get();
        if tools.aim(if on { 1. } else { 0. }) {
            self.tools.set(tools);
            self.dirty.set(true);
        }
    }

    /// Whether the pointer is on it, with what belongs to it.
    fn holds(&self, at: Point) -> bool {
        let r = self.at(true);
        let row = self.row.get();
        let open = self.tools.get().now > 0.;
        // The gap between the two is part of them.
        r.contains(at) || open && row.inset(-APART).contains(at)
    }

    fn menu(&self) -> Vec<Entry> {
        let one = |title, tap| Entry::Do(title, Press::Card(tap), "");
        let mut menu = vec![one("Copy", Tap::Copy)];
        menu.extend(self.editable.then(|| one("Edit", Tap::Edit)));
        menu.extend([
            one("Lock in Place", Tap::Lock),
            Entry::Line,
            one("Unpin", Tap::Close),
        ]);
        menu
    }
}

/// Nobody can lose it over an edge.
fn keep(r: Rect, screen: Rect) -> Rect {
    let x = r.x.clamp(screen.x + STAY - r.w, screen.right() - STAY);
    let y = r.y.clamp(screen.y, screen.bottom() - STAY);
    rect(x, y, r.w, r.h)
}

pub(super) struct Pin(Rc<Body>);

impl Pin {
    /// Comes from where the picture was on the screen. `nth` keeps several
    /// from covering each other.
    pub fn show(
        picture: &Frame,
        editable: bool,
        (from, screen): (Option<Rect>, Option<(i32, i32)>),
        nth: usize,
        k: f64,
        wake: Wake,
    ) -> Self {
        thread_local! {
            static COUNT: Cell<usize> = const { Cell::new(0) };
        }
        let number = COUNT.replace(COUNT.get() + 1);
        Self(Rc::new(Body {
            number,
            k: k as f32,
            editable,
            from: Cell::new(from),
            screen,
            nth,
            placed: Cell::new(false),
            picture: RefCell::new(picture.clone()),
            version: Cell::new(0),
            shape: Cell::new(picture.height() as f32 / picture.width() as f32),
            spring: Cell::new(Spring::still([0.; 5])),
            glass: Cell::new(1.),
            locked: Cell::new(false),
            tools: Cell::new(Fade::none()),
            row: Cell::default(),
            dial: Cell::default(),
            dirty: Cell::new(true),
            leaving: Cell::new(false),
            sized: Cell::new(None),
            taps: RefCell::default(),
            wake,
        }))
    }

    pub fn body(&self) -> Rc<Body> {
        self.0.clone()
    }

    /// The same capture after an edit.
    pub fn update(&self, picture: &Frame) -> Result<()> {
        let body = &self.0;
        *body.picture.borrow_mut() = picture.clone();
        body.version.set(body.version.get() + 1);
        body.shape
            .set(picture.height() as f32 / picture.width() as f32);
        let old = body.at(false);
        let (w, h) = body.sized(old.w);
        body.put(rect(old.x, old.y, w, h));
        (body.wake)();
        Ok(())
    }

    pub fn next(&self) -> Option<Tap> {
        self.0.taps.borrow_mut().pop_front()
    }

    /// The surface looks after the pointer.
    pub const fn tick(&self) -> Option<Duration> {
        None
    }

    /// Clicks go through to what is below from here on.
    pub fn lock(&self) {
        self.0.locked.set(true);
        self.0.show_tools(false);
        (self.0.wake)();
    }

    pub fn locked(&self) -> bool {
        self.0.locked.get()
    }

    pub fn unlock(&self) {
        self.0.locked.set(false);
        self.0.dirty.set(true);
        (self.0.wake)();
    }

    /// Fade away for good.
    pub fn leave(self) {
        let mut spring = self.0.spring.get();
        let [x, y, w, h, _] = spring.now();
        spring.aim([x, y, w, h, 0.], Feel::QUICK);
        self.0.spring.set(spring);
        self.0.show_tools(false);
        self.0.leaving.set(true);
        self.0.dirty.set(true);
        (self.0.wake)();
    }
}

/// What the pointer does with one of them.
#[derive(Clone, Copy, PartialEq)]
enum Grip {
    Move,
    Size,
    Dial,
}

struct Held {
    body: Rc<Body>,
    grip: Grip,
    from: Point,
    start: Rect,
}

/// Where one of them was loaded: which one, how often it had changed, how
/// large it was, and the place in the texture.
struct Place {
    number: usize,
    version: u32,
    wide: f32,
    at: [f32; 4],
}

/// The surface for one screen.
struct Board {
    screen: Rect,
    panel: Panel,
    places: Vec<Place>,
    clear: bool,
    had: usize,
}

#[derive(Default)]
pub(super) struct Boards {
    /// The one on top is last.
    pins: Vec<Rc<Body>>,
    boards: Vec<Board>,
    /// All of them, also those without a pin.
    screens: Vec<Rect>,
    held: Option<Held>,
    menu: Option<(Menu, Rc<Body>)>,
    /// The last press, for a double-click.
    pressed: Option<(usize, Instant)>,
}

impl Boards {
    pub fn add(&mut self, pin: &Pin) {
        self.pins.push(pin.body());
    }

    pub fn clear(&mut self) {
        (self.boards, self.menu, self.held) = (vec![], None, None);
    }

    /// The one under the pointer that a click would reach.
    fn under(&self, at: Point) -> Option<&Rc<Body>> {
        let there = |b: &&Rc<Body>| !b.locked.get() && !b.leaving.get() && b.holds(at);
        self.pins.iter().rev().find(there)
    }

    /// Answer to the pointer. Returns the pin whose menu someone wants.
    fn feel(&mut self, which: usize, floats: &mut Floats) -> Result<Option<(Rc<Body>, Point)>> {
        let board = &mut self.boards[which];
        let screen = board.screen;
        let Heard { felt, .. } = board.panel.listen(floats);
        let mut asked = None;
        for (felt, on) in felt {
            let (x, y) = self.boards[which].panel.ui.mouse;
            let here = x >= 0. || self.held.is_some();
            let at = (x + screen.x, y + screen.y);
            match felt {
                Felt::At(_) => {
                    self.pull(at, screen);
                    let icon = match (&self.held, self.under(at)) {
                        (Some(held), _) => held.grip.icon(true),
                        (None, _) if on.is_some() => CursorIcon::Pointer,
                        (None, Some(body)) => grip(body, at).icon(false),
                        (None, None) => CursorIcon::Default,
                    };
                    floats.point_with(icon);
                }
                // That only closes the menu, like in every app.
                Felt::Pressed(true) if self.menu.take().is_some() => {
                    self.boards[which].panel.ui.pressed = None;
                }
                Felt::Pressed(true) => self.press(at, on),
                Felt::Pressed(false) => {
                    if let Some(held) = self.held.take()
                        && held.grip == Grip::Size
                    {
                        held.body.sized.set(Some(Instant::now()));
                    }
                    if let Some(Action::Bar(Press::On(number, tap))) = on
                        && let Some(body) = self.pins.iter().find(|b| b.number == number)
                    {
                        body.send(tap);
                    }
                }
                Felt::Asked => {
                    asked = self.under(at).cloned().map(|body| (body, (x, y)));
                }
                Felt::Turned(turn) => {
                    let by = match turn {
                        Turn::Wheel(notches) => -notches * 0.08,
                        Turn::Slide(points) => -points * 0.005,
                    };
                    if let Some(body) = self.under(at) {
                        body.scale(by.exp(), screen);
                    }
                }
                Felt::Closed => anyhow::bail!("The desktop has closed it"),
                Felt::Left
                | Felt::Draw
                | Felt::Next
                | Felt::Key(_)
                | Felt::Up(_)
                | Felt::Keyed(_)
                | Felt::Held(_) => {}
            }
            // What it can do shows up under the pointer.
            let over = match &self.held {
                Some(held) => Some(held.body.number),
                None => self.under(at).filter(|_| here).map(|b| b.number),
            };
            for body in &self.pins {
                body.show_tools(over == Some(body.number));
            }
        }
        Ok(asked)
    }

    fn press(&mut self, at: Point, on: Option<Action>) {
        let Some(body) = self.under(at).cloned() else {
            return;
        };
        let grip = grip(&body, at);
        if on.is_some() && grip != Grip::Dial {
            return;
        }
        if grip == Grip::Dial {
            body.fade_to(at.0);
        }
        let now = Instant::now();
        let twice = |(number, then): &(usize, Instant)| {
            *number == body.number && now.duration_since(*then) < DOUBLE
        };
        if grip == Grip::Move && self.pressed.take_if(|last| twice(last)).is_some() {
            if body.editable {
                body.send(Tap::Edit);
            }
            return;
        }
        self.pressed = (grip == Grip::Move).then_some((body.number, now));
        // Whatever someone takes comes to the front.
        if let Some(i) = self.pins.iter().position(|b| Rc::ptr_eq(b, &body)) {
            let body = self.pins.remove(i);
            self.pins.push(body);
        }
        body.dirty.set(true);
        self.held = Some(Held {
            start: body.at(true),
            from: at,
            grip,
            body,
        });
    }

    fn pull(&mut self, at: Point, screen: Rect) {
        let Some(held) = &self.held else {
            return;
        };
        let (dx, dy) = (at.0 - held.from.0, at.1 - held.from.1);
        let (start, body) = (held.start, &held.body);
        if dx.hypot(dy) > 3. {
            self.pressed = None;
        }
        match held.grip {
            Grip::Dial => body.fade_to(at.0),
            Grip::Size => {
                // Along whichever way the pointer went further.
                let more = if dx.abs() > dy.abs() {
                    dx
                } else {
                    dy / body.shape.get()
                };
                let (w, h) = body.sized(start.w + more);
                body.put(rect(start.x, start.y, w, h));
            }
            Grip::Move => {
                // Onto whichever screen the pointer is on.
                let on = self.screens.iter().find(|s| s.contains(at));
                let to = rect(start.x + dx, start.y + dy, start.w, start.h);
                body.put(keep(to, on.copied().unwrap_or(screen)));
            }
        }
    }
}

impl Grip {
    const fn icon(self, held: bool) -> CursorIcon {
        match self {
            Self::Move if held => CursorIcon::Grabbing,
            Self::Move => CursorIcon::Grab,
            Self::Size => CursorIcon::NwseResize,
            Self::Dial => CursorIcon::Pointer,
        }
    }
}

/// What a press at this point takes hold of.
fn grip(body: &Body, at: Point) -> Grip {
    let r = body.at(true);
    if body.tools.get().now > 0. && body.dial.get().inset(-6.).contains(at) {
        return Grip::Dial;
    }
    let corner = rect(r.right() - CORNER, r.bottom() - CORNER, CORNER, CORNER);
    if corner.contains(at) {
        Grip::Size
    } else {
        Grip::Move
    }
}

impl Board {
    fn new(floats: &Floats, screen: Rect, k: f32, veil: Option<&Veil>) -> Result<Self> {
        let float = floats.open_cover(screen)?;
        Ok(Self {
            screen: rect(screen.x / k, screen.y / k, screen.w / k, screen.h / k),
            panel: Panel::new(float, k, veil),
            places: vec![],
            clear: false,
            had: 0,
        })
    }

    /// Move everything on and draw it, if anything has changed.
    fn show(
        &mut self,
        canvas: &mut Canvas,
        floats: &Floats,
        pins: &[Rc<Body>],
        proof: Option<&Unseen>,
        held: bool,
    ) -> Result<Option<Duration>> {
        if self.panel.size(floats).is_none() {
            return Ok(None);
        }
        let mine: Vec<_> = pins
            .iter()
            .filter(|b| self.screen.touches(b.at(true)) || self.screen.touches(b.at(false)))
            .collect();
        let clear = proof.is_some();
        self.panel.fresh |= std::mem::replace(&mut self.clear, clear) != clear;
        self.panel.fresh |= std::mem::replace(&mut self.had, mine.len()) != mine.len();
        self.panel.fresh |= mine.iter().any(|b| b.dirty.get());
        let now = Instant::now();
        let sized = mine.iter().filter_map(|b| b.sized.get()).min();
        if sized.is_some_and(|due| due <= now) && !held {
            self.panel.fresh = true;
        }
        let later = |panel: &Panel| {
            let sized = sized.map(|due| due.saturating_duration_since(now));
            [panel.patience(), sized].into_iter().flatten().min()
        };
        if !self.panel.fresh {
            return Ok(later(&self.panel));
        }
        if let Some(early) = self.panel.early() {
            return Ok(Some(early));
        }
        self.load(canvas, floats, &mine, held)?;
        let step = self.panel.step(floats);
        let mut moves = false;
        for body in &mine {
            let (mut spring, mut tools) = (body.spring.get(), body.tools.get());
            moves |= spring.advance(step) | tools.advance(step as f32);
            body.spring.set(spring);
            body.tools.set(tools);
            body.dirty.set(false);
        }
        let (places, screen) = (&self.places, self.screen);
        let on = |r: Rect| rect(r.x - screen.x, r.y - screen.y, r.w, r.h);
        let off = |r: Rect| rect(r.x + screen.x, r.y + screen.y, r.w, r.h);
        self.panel.draw(canvas, floats, |c, ui| {
            let Some(proof) = proof else {
                // Nothing at all, and clicks go to the app below.
                return Drawn {
                    body: vec![],
                    moves,
                };
            };
            ui.corner();
            let mut parts = vec![];
            for body in &mine {
                let place = places.iter().find(|p| p.number == body.number);
                let view = PinView {
                    number: body.number,
                    at: on(body.at(true)),
                    picture: place.map(|p| p.at),
                    see_through: body.picture.borrow().translucent(),
                    seen: body.spring.get().now()[4] as f32,
                    glass: body.glass.get(),
                    tools: body.tools.get().now,
                    editable: body.editable,
                    still: !body.spring.get().moving(),
                };
                ui.pin(c, &view, proof);
                let feels = !body.locked.get() && !body.leaving.get();
                if feels {
                    parts.push(on(body.at(false)));
                }
                if view.tools > 0. {
                    let (row, dial) = ui.pin_tools(c, &view, proof);
                    body.row.set(off(row));
                    body.dial.set(off(dial));
                    if feels {
                        parts.push(row.inset(-APART));
                    }
                }
            }
            ui.finish(c);
            Drawn { body: parts, moves }
        })?;
        Ok(later(&self.panel))
    }

    /// Bring the pictures over, as large as they are drawn. While someone
    /// changes a size, the one from before has to do.
    fn load(
        &mut self,
        canvas: &Canvas,
        floats: &Floats,
        mine: &[&Rc<Body>],
        held: bool,
    ) -> Result<()> {
        let now = Instant::now();
        let same = |body: &&&Rc<Body>| {
            let settles = held || body.sized.get().is_some_and(|due| due > now);
            let wide = body.at(false).w;
            self.places.iter().any(|p| {
                p.number == body.number
                    && p.version == body.version.get()
                    && (settles || p.wide == wide)
            })
        };
        if mine.iter().filter(same).count() == mine.len() {
            return Ok(());
        }
        let Some(density) = self.panel.density(floats) else {
            return Ok(());
        };
        let Some(sheet) = self.panel.sheet(canvas, floats)? else {
            return Ok(());
        };
        let rows: f32 = mine.iter().map(|b| b.at(false).h * density).sum();
        let less = (ROWS as f32 / rows.max(1.)).min(1.);
        let pictures: Vec<_> = mine
            .iter()
            .map(|body| {
                let r = body.at(false);
                let most = (r.w.max(r.h) * density * less).round() as u32;
                body.sized.set(None);
                body.picture.borrow().shrink(most.max(1))
            })
            .collect();
        let places = canvas.load(sheet, &pictures.iter().collect::<Vec<_>>());
        self.places = mine
            .iter()
            .zip(places)
            .map(|(body, at)| Place {
                number: body.number,
                version: body.version.get(),
                wide: body.at(false).w,
                at,
            })
            .collect();
        Ok(())
    }
}

impl App {
    /// Bring the pinned pictures up to date. Returns when something changes by
    /// itself.
    pub(super) fn sync_pins(&mut self) -> Result<Option<Duration>> {
        let unwatched = self.unwatched();
        let floating = &mut self.floating;
        let (Some(Some(floats)), veil) = (&mut floating.floats, floating.veil.as_ref()) else {
            return Ok(None);
        };
        let all = &mut floating.pinned;
        all.pins
            .retain(|b| !b.leaving.get() || b.spring.get().moving());
        if all.pins.is_empty() {
            all.clear();
            return Ok(None);
        }
        let k = all.pins[0].k;
        let small = |s: Rect| rect(s.x / k, s.y / k, s.w / k, s.h / k);
        all.screens = floats.screens().into_iter().map(small).collect();
        for body in all.pins.iter().filter(|b| !b.placed.replace(true)) {
            let screen = floats.screen(body.screen).context("No screen")?;
            let sharp = floats.smallest().map_or(1., |(_, scale)| scale);
            body.settle(small(screen), sharp as f32);
        }
        // One for each screen that a pin is on, so it can go from one to the
        // other. The one that the pointer has pressed stays until it lets go.
        let used = |s: Rect| {
            let on = |b: &Rc<Body>| s.touches(b.at(true)) || s.touches(b.at(false));
            all.pins.iter().any(on)
        };
        if all.held.is_none() {
            all.boards.retain(|b| used(b.screen));
        }
        for (screen, own) in floats.screens().into_iter().zip(&all.screens) {
            if used(*own) && !all.boards.iter().any(|b| b.screen == *own) {
                all.boards.push(Board::new(floats, screen, k, veil)?);
            }
        }
        let mut asked = None;
        for i in 0..all.boards.len() {
            asked = all.feel(i, floats)?.map(|it| (i, it)).or(asked);
        }
        if let Some((i, (body, at))) = asked {
            all.menu = None;
            let panel = &all.boards[i].panel;
            let from = Beside::Pointer(at);
            let menu = Menu::new(floats, veil, &self.canvas, panel, body.menu(), from)?;
            all.menu = Some((menu, body));
        }
        if let Some((menu, body)) = &mut all.menu {
            let proof = seen(floats, veil, &menu.panel, unwatched);
            let said = menu.show(&mut self.canvas, floats, proof.as_ref())?;
            if let Said::Chose(Press::Card(tap)) = said {
                body.send(tap);
            }
            if said != Said::Nothing || body.leaving.get() {
                all.menu = None;
                (self.wake)();
            }
        }
        let (mut next, held) = (None, all.held.is_some());
        for board in &mut all.boards {
            let proof = seen(floats, veil, &board.panel, unwatched);
            let wait = board.show(&mut self.canvas, floats, &all.pins, proof.as_ref(), held)?;
            next = [next, wait].into_iter().flatten().min();
        }
        Ok(next)
    }
}

impl Body {
    /// Find its first place, in the middle at the top of a screen.
    fn settle(&self, screen: Rect, sharp: f32) {
        let picture = self.picture.borrow();
        let shape = self.shape.get();
        let wide = (picture.width() as f32 / (sharp * self.k))
            .min(FIRST)
            .min(screen.h * 0.6 / shape)
            .max(LEAST)
            .round();
        let tall = (wide * shape).round();
        let off = 24. * (self.nth % 6) as f32;
        let x = (screen.mid().0 - wide / 2. + off).round();
        let y = (screen.y + 72. + off).round();
        let end = [x, y, wide, tall].map(f64::from);
        let start = self.from.take().map_or(end, |r| {
            let k = self.k;
            [r.x / k, r.y / k, r.w / k, r.h / k].map(f64::from)
        });
        let state = |[x, y, w, h]: [f64; 4], seen| [x, y, w, h, seen];
        // It was there already, so only its place changes.
        let shown = if start == end { 0. } else { 1. };
        let mut spring = Spring::still(state(start, shown));
        spring.aim(state(end, 1.), Feel::SOFT);
        self.spring.set(spring);
        self.dirty.set(true);
    }
}

#[test]
fn a_pin_never_leaves_the_screen_and_keeps_its_shape() {
    let screen = rect(1000., 0., 1920., 1080.);
    let far = keep(rect(9000., -500., 400., 300.), screen);
    assert_eq!((far.x, far.y), (2872., 0.));
    let near = keep(rect(-900., 5000., 400., 300.), screen);
    assert_eq!((near.x, near.y), (648., 1032.));

    let picture = Frame::from_bgra(800, 400, vec![0; 800 * 400 * 4]).unwrap();
    let pin = Pin::show(
        &picture,
        true,
        (None, None),
        0,
        1.,
        std::sync::Arc::new(|| {}),
    );
    let body = pin.body();
    body.settle(screen, 1.);
    let r = body.at(false);
    assert_eq!((r.w, r.h, r.mid().0), (380., 190., 1960.));
    body.scale(100., screen);
    assert_eq!((body.at(false).w, body.at(false).h), (900., 450.));
    body.scale(0.001, screen);
    assert_eq!((body.at(false).w, body.at(false).h), (120., 60.));
    // A locked one lets every click through.
    let mut all = Boards::default();
    all.add(&pin);
    let at = body.at(false).mid();
    assert!(all.under(at).is_some());
    pin.lock();
    assert!(all.under(at).is_none());
}
