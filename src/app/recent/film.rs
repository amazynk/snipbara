//! The strip with the captures from before on a Linux screen. What is on it
//! and what a press does come from `recent.rs`, where its pictures lie from
//! `reel.rs`. The Mac shows the same on its bar.
use super::super::{
    corner::{
        menu::{Menu, Said},
        seen,
    },
    floating::{Again, Drawn, Panel},
    typing::{Typed, Typing},
    *,
};
use crate::{
    bar::{Item, Picture, Press, Tap, Turn, View, deeds},
    caret::Caret,
    draw::{Rect, rect},
    editor::Point,
    linux::float::{Beside, Felt, Float, Floats, Stroke, Turn as Scroll},
    parcel::{Outcome, Parcel},
    reel::{self, NOTCH, SIDE, Wheel},
    spring::{Feel, Spring, State},
    ui::{REEL_ROOM, ReelView, reel_place},
};
use snipbara_engine::errors::Note as _;
use std::cell::{Cell, RefCell};

/// It comes from a little lower, and goes there again. Like the bar.
const BELOW: f64 = 46.;
const AWAY: f64 = 40.;
/// A press that moves this far is a drag.
const PULL: f32 = 4.;
/// Two clicks within this time open a capture.
const TWICE: Duration = Duration::from_millis(400);
/// The buttons on a picture fade in this fast.
const GLOW: f64 = 0.12;

pub(in crate::app) struct Film {
    panel: Panel,
    /// Never shows anything. It is as high as the panels leave the screen, and
    /// the strip stands on what is missing.
    free: Float,
    /// How high that is.
    under: f32,
    /// Stays while it goes away.
    view: View,
    /// The pictures on the surface, and where.
    loaded: Vec<(Picture, [f32; 4])>,
    /// How far it has moved on, across, and how far it will.
    from: Spring,
    to: Cell<f64>,
    wheel: Wheel,
    /// How much lower it is than its place, and how much of it shows.
    spring: Spring,
    clear: bool,
    /// The chosen one and its place, to bring it into sight once.
    chosen: Option<(String, usize)>,
    /// The picture that the pointer holds, and since where.
    held: Option<(usize, Point)>,
    clicked: Option<(usize, Instant)>,
    /// The picture under the pointer, and how much of its buttons shows.
    lit: Option<(usize, f64)>,
    /// The file behind a picture, before someone drags it out.
    parcel: RefCell<Option<(usize, Arc<Parcel>)>>,
    dragging: bool,
    outcome: Cell<Option<Outcome>>,
    /// It has the keyboard.
    keyed: bool,
    again: Again,
    menu: Option<Menu>,
    /// What to look for, while someone does.
    field: RefCell<Option<Typing>>,
    /// The pointer selects in it.
    selects: bool,
    /// Typed before there was a field for it.
    early: Option<Stroke>,
}

impl App {
    /// What shows the strip.
    pub(in crate::app) const fn film(&self) -> Option<&Film> {
        self.floating.film.as_ref()
    }

    /// Whether there is anything to show, and a way to do it.
    pub(in crate::app) fn may_show_past(&self) -> bool {
        self.floating.floats() && self.has_recents()
    }

    /// Show the captures from before, unless something else is going on.
    pub(in crate::app) fn show_past(&mut self) {
        self.prepare_floating();
        if self.floating.floats() && matches!(self.now, Now::Home | Now::Review(_)) {
            self.open_reel();
        }
    }

    pub(in crate::app) fn sync_film(&mut self) -> Result<Option<Duration>> {
        if self.reel.is_some() && !matches!(self.now, Now::Home | Now::Review(_)) {
            // Something new begins, and that needs the room.
            self.reel = None;
        }
        let view = self.reel_view();
        let (k, unwatched) = (self.enlarged() as f32, self.unwatched());
        let floating = &mut self.floating;
        let Some(Some(floats)) = &mut floating.floats else {
            return Ok(None);
        };
        if floating.film.is_none()
            && let Some(view) = &view
        {
            let film = Film::new(floats, floating.veil.as_ref(), view.clone(), k)?;
            floating.film = Some(film);
        }
        let Some(film) = &mut floating.film else {
            return Ok(None);
        };
        let open = view.is_some();
        let mut wants = vec![];
        let mut presses = film.listen(&self.canvas, floats, &mut wants)?;
        if film.dragging
            && let Some(outcome) = floats.arrived()
        {
            film.dragging = false;
            film.outcome.set(Some(outcome));
            film.panel.fresh = true;
            (self.wake)();
        }
        if let Some((from, entries)) = film.ask(&mut presses) {
            let veil = floating.veil.as_ref();
            film.menu = None;
            film.menu = Some(Menu::new(
                floats,
                veil,
                &self.canvas,
                &film.panel,
                entries,
                from,
            )?);
        }
        if let Some(menu) = &mut film.menu {
            let proof = seen(floats, floating.veil.as_ref(), &menu.panel, unwatched);
            let said = menu.show(&mut self.canvas, floats, proof.as_ref())?;
            if let Said::Chose(press) = said {
                presses.push(press);
            }
            if said != Said::Nothing || !open {
                film.menu = None;
                film.panel.fresh = true;
            }
        }
        if let Some(view) = view
            && film.view != view
        {
            (film.view, film.panel.fresh) = (view, true);
        }
        film.follow();
        let proof = seen(floats, floating.veil.as_ref(), &film.panel, unwatched);
        let wait = film.show(&mut self.canvas, floats, open, proof.as_ref())?;
        if !open && !film.spring.moving() {
            floating.film = None;
        }
        for want in wants {
            self.carry_query(want)?;
        }
        if open && !presses.is_empty() {
            for press in presses {
                self.reel_press(press)?;
            }
            (self.wake)();
        }
        Ok(wait)
    }
}

impl Film {
    fn new(
        floats: &Floats,
        veil: Option<&crate::linux::veil::Veil>,
        view: View,
        k: f32,
    ) -> Result<Self> {
        let screen = floats.screen(None).context("No screen")?;
        let room = (reel::LONG.1 as f32 + 2. * REEL_ROOM.0, REEL_ROOM.1);
        let size = ((room.0 * k).min(screen.w).round(), (room.1 * k).round());
        let float = floats.open_low(screen, size, 0., true)?;
        Ok(Self {
            panel: Panel::new(float, k, veil),
            free: floats.open_over(screen)?,
            under: 0.,
            view,
            loaded: vec![],
            from: Spring::still(State::default()),
            to: Cell::new(0.),
            wheel: Wheel::default(),
            spring: Spring::still([0., BELOW, 0., 0., 0.]),
            clear: false,
            chosen: None,
            held: None,
            clicked: None,
            lit: None,
            parcel: RefCell::default(),
            dragging: false,
            outcome: Cell::new(None),
            keyed: false,
            again: Again::default(),
            menu: None,
            field: RefCell::default(),
            selects: false,
            early: None,
        })
    }

    /// What someone is looking for.
    pub fn query(&self) -> Option<String> {
        self.field.borrow().as_ref().map(|field| field.text.clone())
    }

    /// Select what is in the field, for something else.
    pub fn seek(&self) {
        if let Some(field) = &mut *self.field.borrow_mut() {
            field.caret = Caret::everything(&field.text);
        }
    }

    /// There is a field on it, or none any more. Whoever typed a letter gets
    /// it into the field.
    fn follow(&mut self) {
        let wanted = self.view.items.contains(&Item::Find);
        let field = self.field.get_mut();
        if wanted == field.is_some() {
            return;
        }
        *field = wanted.then(Typing::default);
        if let (Some(field), Some(stroke)) = (field, self.early.take()) {
            field.press(stroke);
        }
    }

    /// The keys belong to the field while there is one, except for those that
    /// choose a picture or do something with it.
    fn typed(&mut self, stroke: Stroke, wants: &mut Vec<Typed>) -> Option<Press> {
        let Some(field) = self.field.get_mut() else {
            let press = key(stroke);
            if press.is_none() && stroke.writes() {
                self.early = Some(stroke);
                return Some(Press::Find);
            }
            return press;
        };
        self.panel.fresh = true;
        let ours = match key(stroke) {
            Some(Press::Turn(_) | Press::Card(Tap::Look)) => field.text.is_empty(),
            Some(Press::Card(Tap::Copy)) => field.caret.part().is_none(),
            Some(Press::Card(Tap::Trash)) => false,
            Some(_) => true,
            None => false,
        };
        if ours {
            return key(stroke);
        }
        match (stroke.key, field.press(stroke)) {
            (103, _) => Some(Press::Turn(Turn::Back)),
            (108, _) => Some(Press::Turn(Turn::On)),
            (_, Typed::Changed) => Some(Press::Typed),
            // `key` has these.
            (_, Typed::Nothing | Typed::Done(_)) => None,
            (_, want @ (Typed::Copy(_) | Typed::Paste)) => {
                let cut = matches!(want, Typed::Copy(_));
                wants.push(want);
                cut.then_some(Press::Typed)
            }
        }
    }

    /// Where the pointer is in the text.
    fn letter(&self, canvas: &Canvas) -> Option<usize> {
        let (place, mouse) = (self.panel.ui.field?, self.panel.ui.mouse);
        let field = self.field.borrow();
        Some(field.as_ref()?.written("").at(canvas, place, mouse.0))
    }

    fn over_field(&self) -> bool {
        let place = self.panel.ui.field;
        place.is_some_and(|r| r.contains(self.panel.ui.mouse))
    }

    pub fn paste(&mut self, text: &str) {
        if let Some(field) = self.field.get_mut() {
            field.insert(text);
            self.panel.fresh = true;
        }
    }

    pub const fn dragging(&self) -> bool {
        self.dragging
    }

    pub const fn has_keys(&self) -> bool {
        self.keyed || self.menu.is_some()
    }

    /// The keyboard goes to a bigger look, or comes back. KWin only hands it
    /// over to a surface that starts to want it.
    pub fn listens(&self, on: bool) {
        let float = &self.panel.float;
        let done = if on {
            float.take_keys()
        } else {
            float.leave_keys()
        };
        done.or_note("The strip and the keyboard");
    }

    /// How the last drag ended, once.
    pub fn dropped(&self) -> Option<Outcome> {
        self.outcome.take()
    }

    pub fn offer(&self, index: usize, parcel: &Arc<Parcel>) {
        self.parcel.replace(Some((index, parcel.clone())));
    }

    /// On by almost as much as fits.
    pub fn page(&self, on: bool) {
        let step = self.wide() - 120.;
        self.aim(self.to.get() + if on { step } else { -step });
    }

    fn aim(&self, to: f64) {
        self.to.set(to.clamp(0., self.most()));
    }

    /// How wide the strip is, in our points.
    fn wide(&self) -> f64 {
        let room = f64::from(self.panel.float.at.w / self.panel.k - 2. * REEL_ROOM.0);
        let all = self.view.reel.as_ref().map_or(0., reel::all);
        all.clamp(reel::LONG.0, reel::LONG.1).min(room)
    }

    /// How far it can be moved on.
    fn most(&self) -> f64 {
        let all = self.view.reel.as_ref().map_or(0., reel::all);
        (all - self.wide()).max(0.)
    }

    /// Where one of the pictures is among all screens, if it is in sight.
    pub fn picture(&self, index: usize) -> Option<Rect> {
        let (at, k) = (self.panel.float.at, self.panel.k);
        let strip = reel_place((at.w / k, at.h / k), self.wide() as f32);
        let (left, wide) = self.place(index);
        let x = strip.x + (left - self.from.now()[0]) as f32;
        let r = rect(
            x,
            strip.y + reel::ABOVE as f32,
            wide as f32,
            reel::HIGH as f32,
        );
        let there = r.x >= strip.x && r.right() <= strip.right();
        let (x, y) = (at.x + r.x * k, at.y - self.under + r.y * k);
        there.then(|| rect(x, y, r.w * k, r.h * k))
    }

    /// The presses since the last time, with one of `Tap::More` for a menu.
    fn listen(
        &mut self,
        canvas: &Canvas,
        floats: &mut Floats,
        wants: &mut Vec<Typed>,
    ) -> Result<Vec<Press>> {
        let heard = self.panel.listen(floats);
        let mut presses = vec![];
        for (felt, on) in heard.felt {
            match felt {
                Felt::At(_) if self.selects => {
                    if let (Some(at), Some(field)) = (self.letter(canvas), self.field.get_mut()) {
                        field.caret.reach(at);
                        self.panel.fresh = true;
                    }
                }
                Felt::At(_) if self.over_field() => floats.point_with(CursorIcon::Text),
                Felt::At(at) => {
                    if let Some((index, start)) = self.held
                        && (at.0 - start.0).hypot(at.1 - start.1) >= PULL
                        && let Some((of, parcel)) = &*self.parcel.borrow()
                        && *of == index
                    {
                        let density = self.panel.density(floats).unwrap_or(1.);
                        floats.drag(&self.panel.float, parcel, density)?;
                        (self.held, self.dragging) = (None, true);
                        presses.push(Press::Lift(index));
                    }
                }
                // That only closes the menu, like in every app.
                Felt::Pressed(true) if self.menu.take().is_some() => {
                    self.panel.ui.pressed = None;
                    self.panel.fresh = true;
                }
                Felt::Pressed(true) if self.over_field() => {
                    if let (Some(at), Some(field)) = (self.letter(canvas), self.field.get_mut()) {
                        field.caret = Caret::at(at);
                        self.selects = true;
                        self.panel.fresh = true;
                    }
                }
                Felt::Pressed(true) => {
                    if let Some(Action::Bar(Press::Grab(index))) = on {
                        presses.push(Press::Grab(index));
                        let now = Instant::now();
                        let twice = self.clicked.replace((index, now));
                        if twice.is_some_and(|(i, t)| i == index && now - t < TWICE) {
                            self.clicked = None;
                            presses.push(Press::Card(Tap::Edit));
                        } else {
                            self.held = Some((index, self.panel.ui.mouse));
                        }
                    }
                }
                Felt::Pressed(false) => {
                    self.held = None;
                    self.selects = false;
                    match on {
                        // That was the press.
                        Some(Action::Bar(Press::Grab(_))) | None => {}
                        Some(Action::Bar(press)) => presses.push(press),
                        Some(_) => {}
                    }
                }
                Felt::Asked => {
                    if let Some(Action::Bar(Press::Grab(index) | Press::On(index, _))) = on {
                        presses.push(Press::On(index, Tap::More));
                    }
                }
                Felt::Key(stroke) => {
                    let press = self.typed(stroke, wants);
                    let turns = matches!(press, Some(Press::Turn(Turn::Back | Turn::On)));
                    // A field also goes on writing and erasing.
                    self.again
                        .press(stroke, turns || self.field.get_mut().is_some());
                    presses.extend(press);
                }
                Felt::Up(key) => self.again.up(key),
                Felt::Turned(scroll) => self.scroll(scroll),
                Felt::Keyed(keyed) => {
                    self.keyed = keyed;
                    if !keyed {
                        self.again.stop();
                        presses.push(Press::Left);
                    }
                }
                Felt::Closed => anyhow::bail!("The desktop has closed it"),
                Felt::Left | Felt::Draw | Felt::Next | Felt::Held(_) => {}
            }
        }
        if let Some(stroke) = self.again.due() {
            presses.extend(self.typed(stroke, wants));
        }
        Ok(presses)
    }

    fn scroll(&mut self, scroll: Scroll) {
        match scroll {
            Scroll::Wheel(notches) => {
                let first = self.to.get() <= 1.;
                let on = self.wheel.turn(-f64::from(notches), first, Instant::now());
                self.aim(self.to.get() + on * NOTCH);
            }
            Scroll::Slide(by) => {
                self.aim(self.from.now()[0] + f64::from(by));
                self.from = Spring::still(across(self.to.get()));
            }
        }
    }

    /// Whether one of them asks for a menu: where, and what is in it. All that
    /// is left of it is the choice.
    fn ask(&self, presses: &mut [Press]) -> Option<(Beside, Vec<crate::bar::Entry>)> {
        let reel = self.view.reel.as_ref()?;
        let (at, index, whole) = presses.iter().enumerate().find_map(|(at, press)| {
            Some(match press {
                Press::On(index, Tap::More) => (at, *index, false),
                Press::Card(Tap::More) => (at, reel.chosen, true),
                _ => return None,
            })
        })?;
        presses[at] = Press::Choose(index);
        let movie = reel.stills.get(index)?.movie;
        let entries = deeds(movie, true, |tap| Press::On(index, tap));
        // Beside the dots, or where the other button was pressed.
        let part = self.panel.ui.spot().filter(|r| whole || r.w < 60.);
        let at = Beside::Pointer(self.panel.ui.mouse);
        Some((part.map_or(at, Beside::Part), entries))
    }

    fn show(
        &mut self,
        canvas: &mut Canvas,
        floats: &Floats,
        open: bool,
        proof: Option<&crate::linux::veil::Unseen>,
    ) -> Result<Option<Duration>> {
        if self.panel.size(floats).is_none() {
            return Ok(None);
        }
        self.under = (self.free.at.h - floats.size(&self.free).1).max(0.);
        self.reveal();
        // Out of the way of what someone wants to drop a file on.
        let up = open && !self.view.aside;
        let (to, feel) = if up {
            ([0., 0., 0., 0., 1.], Feel::SOFT)
        } else {
            ([0., AWAY, 0., 0., 0.], Feel::QUICK)
        };
        if self.spring.end() != to {
            self.spring.aim(to, feel);
            self.panel.fresh = true;
        }
        self.aim(self.to.get());
        let to = across(self.to.get());
        if self.from.end() != to {
            self.from.aim(to, Feel::SCROLL);
            self.panel.fresh = true;
        }
        let over = self.under();
        let glow = over.filter(|_| self.menu.is_none());
        self.panel.fresh |= self.clear != proof.is_some() || self.lit.map(|(i, _)| i) != glow;
        self.clear = proof.is_some();
        let again = self
            .again
            .next()
            .map(|due| due.saturating_duration_since(Instant::now()));
        if !self.panel.fresh {
            return Ok([self.panel.patience(), again].into_iter().flatten().min());
        }
        if let Some(early) = self.panel.early() {
            return Ok(Some(early));
        }
        // Before the first step, or it would wait for that.
        self.load(canvas, floats)?;
        let step = self.panel.step(floats);
        let moves = self.spring.advance(step) | self.from.advance(step);
        self.lit = glow.map(|index| {
            let was = self.lit.filter(|(i, _)| *i == index).map_or(0., |(_, g)| g);
            (index, (was + step / GLOW).min(1.))
        });
        let moves = moves || self.lit.is_some_and(|(_, glow)| glow < 1.);
        let wide = self.wide() as f32;
        let Some(reel) = &self.view.reel else {
            return Ok(None);
        };
        let field = self.field.borrow();
        let find = |still: &crate::bar::Still| {
            let picture = still.picture.as_ref()?;
            let known = self.loaded.iter().find(|(p, _)| p == picture)?;
            Some(known.1)
        };
        let view = ReelView {
            reel,
            items: &self.view.items,
            pictures: &reel.stills.iter().map(find).collect::<Vec<_>>(),
            from: self.from.now()[0].round() as f32,
            wide,
            at: self.spring.now(),
            lit: self.lit.map(|(index, glow)| (index, glow as f32)),
            field: field
                .as_ref()
                .map(|field| field.written("Names, or words inside")),
        };
        let asked = self.menu.is_some();
        self.panel.draw(canvas, floats, |c, ui| {
            let Some(proof) = proof else {
                return Drawn {
                    body: vec![],
                    moves,
                };
            };
            let body = ui.reel(c, &view, proof);
            // A tip would look out from under the menu.
            if !asked {
                ui.finish(c);
            }
            Drawn {
                body: if up { vec![body] } else { vec![] },
                moves,
            }
        })?;
        Ok([self.panel.patience(), again].into_iter().flatten().min())
    }

    /// The picture that the pointer is on.
    fn under(&self) -> Option<usize> {
        match self.panel.ui.hit()? {
            Action::Bar(Press::Grab(index) | Press::On(index, _)) => Some(index),
            _ => None,
        }
    }

    /// Bring the chosen one into sight, once.
    fn reveal(&mut self) {
        let Some(reel) = &self.view.reel else { return };
        let chosen = reel.stills.get(reel.chosen);
        let chosen = chosen.map(|still| (still.name.clone(), reel.chosen));
        if chosen.is_none() || self.chosen == chosen {
            return;
        }
        let first = std::mem::replace(&mut self.chosen, chosen).is_none();
        let (left, wide) = self.place(self.view.reel.as_ref().map_or(0, |r| r.chosen));
        if let Some(to) = reel::reveal((left, wide), self.to.get(), self.wide(), 12.) {
            self.aim(to);
            if first {
                self.from = Spring::still(across(self.to.get()));
            }
        }
    }

    /// Where one of them starts, and how wide it is.
    fn place(&self, index: usize) -> (f64, f64) {
        let stills = self.view.reel.as_ref().map_or(&[][..], |r| &r.stills);
        let before = stills.iter().take(index);
        let left: f64 = before.map(|s| reel::wide(s) + reel::APART).sum();
        (SIDE + left, stills.get(index).map_or(0., reel::wide))
    }

    /// Bring over the pictures that are in sight, or soon will be.
    fn load(&mut self, canvas: &Canvas, floats: &Floats) -> Result<()> {
        let Some(reel) = &self.view.reel else {
            return Ok(());
        };
        let more = 1.5 * NOTCH;
        let from = self.from.now()[0];
        let (first, last) = (from - more, from + self.wide() + more);
        let wanted: Vec<_> = (0..reel.stills.len())
            .filter(|index| {
                let (left, wide) = self.place(*index);
                left < last && left + wide > first
            })
            .filter_map(|index| reel.stills[index].picture.clone())
            .collect();
        if wanted
            .iter()
            .all(|p| self.loaded.iter().any(|(l, _)| l == p))
        {
            return Ok(());
        }
        let density = self.panel.density(floats).unwrap_or(1.);
        let Some(sheet) = self.panel.sheet(canvas, floats)? else {
            return Ok(());
        };
        // Nothing is made smaller here. All that moves would wait for it.
        let high = reel::HIGH as f32 * density;
        let pictures: Vec<_> = wanted.iter().map(|p| p.for_height(high)).collect();
        let places = canvas.load(sheet, &pictures);
        self.loaded = wanted.into_iter().zip(places).collect();
        Ok(())
    }
}

/// How far it has moved on, the way a spring wants it.
const fn across(x: f64) -> State {
    [x, 0., 0., 0., 0.]
}

/// What the keys do here, by their numbers on every keyboard.
fn key(stroke: Stroke) -> Option<Press> {
    let letter = stroke.letter.map(|letter| letter.to_ascii_lowercase());
    if stroke.held.command() {
        return Some(match letter? {
            'c' => Press::Card(Tap::Copy),
            's' => Press::Card(Tap::Save),
            'e' => Press::Card(Tap::Edit),
            'f' => Press::Find,
            'w' => Press::Step,
            _ => return None,
        });
    }
    if !stroke.held.none() {
        return None;
    }
    Some(match stroke.key {
        1 => Press::Step,
        105 => Press::Turn(Turn::Back),
        106 => Press::Turn(Turn::On),
        102 => Press::Turn(Turn::First),
        107 => Press::Turn(Turn::Last),
        28 | 96 => Press::Card(Tap::Edit),
        57 => Press::Card(Tap::Look),
        14 | 111 => Press::Card(Tap::Trash),
        _ => return None,
    })
}

/// Bring text to another app, or take some from there.
impl App {
    fn carry_query(&mut self, want: Typed) -> Result<()> {
        match want {
            Typed::Nothing | Typed::Changed | Typed::Done(_) => {}
            Typed::Copy(part) => self.overwrite()?.set_text(part)?,
            Typed::Paste => {
                // There can be a picture or nothing at all.
                let paste = self.clipboard()?.get_text().or_note("Nothing to paste");
                if let (Some(paste), Some(film)) = (paste, &mut self.floating.film) {
                    film.paste(&paste);
                    self.reel_press(Press::Typed)?;
                }
            }
        }
        Ok(())
    }
}
