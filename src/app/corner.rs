//! The corner of a Linux screen where finished captures wait. All cards of one
//! screen share a surface, so they can pass over each other while they move.
//! What is on them comes from `pile.rs`, how they move from `spring.rs`.
use super::{
    floating::{Drawn, Heard, Panel},
    *,
};
use crate::{
    bar::{Press, Tap},
    draw::{Rect, rect},
    editor::Point,
    linux::{
        float::{Beside, Felt, Floats},
        veil::{Unseen, Veil},
    },
    parcel::Outcome,
    pile::{EDGE, OUT, Side},
    spring::{Feel, Spring},
    ui::{self, CardView},
};
use card::{Body, Card};
use menu::{Menu, Said};
use std::rc::Rc;

pub(super) mod card;
pub(super) mod flight;
pub(super) mod menu;
pub(super) mod toast;

/// Room for the cards, their shadow and the edge of the screen.
const ROOM: f32 = 320.;
/// So many of them are ready to be shown.
const READY: usize = 12;
/// A press that moves this far is a drag.
const PULL: f32 = 4.;
/// Far enough to put a card away.
const PUSHED: f64 = 40.;

pub(super) struct Corner {
    screen: Option<(i32, i32)>,
    side: Side,
    panel: Panel,
    /// The oldest first, with the place of its picture.
    cards: Vec<(Rc<Body>, Option<[f32; 4]>)>,
    /// What it drew then could be seen by nobody but the person here.
    clear: bool,
    held: Option<Held>,
}

/// The pointer holds this card since it was here.
struct Held {
    body: Rc<Body>,
    from: Point,
    start: Spring,
}

/// Everything to do with one of the cards.
pub(super) struct Choice {
    menu: Menu,
    body: Rc<Body>,
}

impl Drop for Choice {
    fn drop(&mut self) {
        self.body.asked.set(false);
    }
}

/// What someone wants from the corner.
enum Wish {
    /// The menu of this card, from there.
    Menu(Rc<Body>, Beside),
    Drag(Rc<Body>),
    /// Someone pressed something else than the menu that is open.
    Shut,
}

impl floating::Floating {
    /// A new card waits for its corner.
    pub fn deal(&mut self, card: &Card) {
        self.dealt.push(card.body());
    }

    /// Where a card is now, among all screens.
    pub fn whereabouts(&self, card: &Card) -> Option<Rect> {
        let (floats, body) = (self.floats.as_ref()?.as_ref()?, card.body());
        let mut corners = self.corners.iter();
        corners.find_map(|corner| corner.whereabouts(floats, &body))
    }
}

impl App {
    /// Bring the cards up to date. Returns when something changes by itself.
    pub(super) fn sync_corners(&mut self) -> Result<Option<Duration>> {
        let unwatched = self.unwatched();
        let side = self.settings.side;
        let floating = &mut self.floating;
        let Some(Some(floats)) = &mut floating.floats else {
            return Ok(None);
        };
        // Someone wants them in the other corner. They come there anew, and
        // no menu outlives the surface it hangs on.
        if floating.corners.iter().any(|c| c.side != side) {
            floating.menu = None;
        }
        for corner in floating.corners.extract_if(.., |c| c.side != side) {
            for (body, _) in corner.cards {
                body.fresh.set(true);
                body.flight.set(None);
                floating.dealt.push(body);
            }
        }
        for body in floating.dealt.drain(..) {
            let screen = body.spot.screen;
            let corners = &mut floating.corners;
            let at = match corners.iter().position(|c| c.screen == screen) {
                Some(at) => at,
                None => {
                    let place = floats.screen(screen).context("No screen")?;
                    let k = body.k as f32;
                    let float = floats.open_beside(place, side, (ROOM * k).round())?;
                    corners.push(Corner {
                        screen,
                        side,
                        panel: Panel::new(float, k, floating.veil.as_ref()),
                        cards: vec![],
                        clear: false,
                        held: None,
                    });
                    corners.len() - 1
                }
            };
            if body.flight.get().is_some() {
                let place = floats.screen(screen).context("No screen")?;
                floating
                    .flights
                    .extend(flight::Flight::new(floats, place, &body)?);
            }
            let corner = &mut corners[at];
            corner.cards.push((body, None));
        }

        // How the last drag ended.
        if let Some(outcome) = floats.arrived() {
            let all = floating.corners.iter().flat_map(|c| &c.cards);
            for (body, _) in all.filter(|(body, _)| body.dragging.get()) {
                body.dragging.set(false);
                body.dirty.set(true);
                if outcome == Outcome::Dropped {
                    body.send(Tap::Dropped);
                }
            }
            (self.wake)();
        }

        let mut next = None;
        let mut wishes = vec![];
        for corner in &mut floating.corners {
            wishes.extend(corner.listen(floats, floating.menu.is_some())?);
            let proof = seen(floats, floating.veil.as_ref(), &corner.panel, unwatched);
            let wait = corner.show(&mut self.canvas, floats, proof.as_ref())?;
            next = [next, wait].into_iter().flatten().min();
        }
        for wish in wishes {
            match wish {
                Wish::Menu(body, part) => {
                    floating.menu = None;
                    let corner = floating
                        .corners
                        .iter()
                        .find(|c| c.cards.iter().any(|(b, _)| Rc::ptr_eq(b, &body)));
                    if let Some(corner) = corner {
                        let veil = floating.veil.as_ref();
                        let (panel, entries) = (&corner.panel, body.menu.clone());
                        let menu = Menu::new(floats, veil, &self.canvas, panel, entries, part)?;
                        body.asked.set(true);
                        body.dirty.set(true);
                        floating.menu = Some(Choice { menu, body });
                    }
                }
                Wish::Shut => {
                    floating.menu = None;
                    (self.wake)();
                }
                Wish::Drag(body) => {
                    let parcel = body.parcel.borrow().clone();
                    let corner = floating
                        .corners
                        .iter()
                        .find(|c| c.cards.iter().any(|(b, _)| Rc::ptr_eq(b, &body)));
                    if let (Some(parcel), Some(corner)) = (parcel, corner) {
                        let density = corner.panel.density(floats).unwrap_or(1.);
                        floats.drag(&corner.panel.float, &parcel, density)?;
                        body.dragging.set(true);
                        (self.wake)();
                    }
                }
            }
        }

        if let Some(Choice { menu, body }) = &mut floating.menu {
            let proof = seen(floats, floating.veil.as_ref(), &menu.panel, unwatched);
            let said = menu.show(&mut self.canvas, floats, proof.as_ref())?;
            if let Said::Chose(Press::Card(tap)) = said {
                body.send(tap);
            }
            // Its card can go while it is open.
            if said != Said::Nothing || body.leaving() {
                floating.menu = None;
                (self.wake)();
            }
        }
        for flight in &mut floating.flights {
            let to = floating
                .corners
                .iter()
                .find(|c| c.screen == flight.body.spot.screen)
                .and_then(|c| c.landing(floats, &flight.body));
            let proof = unwatched.then(Unseen::unwatched);
            let wait = flight.show(&mut self.canvas, floats, side, to, proof.as_ref())?;
            next = [next, wait].into_iter().flatten().min();
        }
        floating.flights.retain(|flight| !flight.over());
        floating.corners.retain(|c| !c.cards.is_empty());
        Ok(next)
    }
}

/// Proof that nobody records what is drawn on this one.
pub(super) fn seen(
    floats: &Floats,
    veil: Option<&Veil>,
    panel: &Panel,
    unwatched: bool,
) -> Option<Unseen> {
    if unwatched {
        return Some(Unseen::unwatched());
    }
    veil?.covers(floats.size(&panel.float))
}

/// Places count from the corner, like in `pile.rs`.
fn place(side: Side, size: (f32, f32), [x, y, w, h, _]: [f64; 5]) -> Rect {
    let left = side.mirror(x, w) as f32;
    let left = match side {
        Side::Right => size.0 + left,
        Side::Left => left,
    };
    let [y, w, h] = [y, w, h].map(|n| n as f32);
    rect(left, size.1 - y - h, w, h)
}

impl Corner {
    /// Where the plate of a card is on the surface.
    fn place(&self, size: (f32, f32), at: [f64; 5]) -> Rect {
        place(self.side, size, at)
    }

    /// Where the picture of a new card belongs, from the edge of the screen at
    /// this side.
    fn landing(&self, floats: &Floats, body: &Body) -> Option<Rect> {
        let size = self.panel.size(floats)?;
        let plate = self.place(size, body.spring.get().end());
        let [x, y, w, h] = body.fit.inner.map(|n| n as f32);
        let edge = EDGE as f32;
        let end = match self.side {
            Side::Right => size.0,
            Side::Left => 0.,
        };
        let left = plate.x + edge + x - end;
        Some(rect(left, plate.y + edge + y, w, h))
    }

    /// Where the plate of this one is among all screens. Nothing if it isn't
    /// here.
    fn whereabouts(&self, floats: &Floats, card: &Rc<Body>) -> Option<Rect> {
        self.cards.iter().find(|(body, _)| Rc::ptr_eq(body, card))?;
        let (size, k) = (self.panel.size(floats)?, self.panel.k);
        let r = self.place(size, card.spring.get().now());
        let (at, wide) = (self.panel.float.at, size.0 * k);
        let left = match self.side {
            Side::Right => at.right() - wide,
            Side::Left => at.x,
        };
        Some(rect(left + r.x * k, at.y + r.y * k, r.w * k, r.h * k))
    }

    /// The card under this point.
    fn under(&self, size: (f32, f32), at: Point) -> Option<&Rc<Body>> {
        let out = -(OUT as f32);
        let on = |body: &Rc<Body>| {
            let now = body.spring.get().now();
            now[4] > 0.5 && !body.leaving() && self.place(size, now).inset(out).contains(at)
        };
        self.cards
            .iter()
            .rev()
            .map(|(body, _)| body)
            .find(|b| on(b))
    }

    fn listen(&mut self, floats: &mut Floats, menu: bool) -> Result<Vec<Wish>> {
        let Heard { felt, .. } = self.panel.listen(floats);
        let Some(size) = self.panel.size(floats) else {
            return Ok(vec![]);
        };
        let mut wishes = vec![];
        for (felt, on) in felt {
            match felt {
                Felt::At(at) => {
                    if let Some(body) = self.pull(at) {
                        wishes.push(Wish::Drag(body));
                    }
                }
                // That only closes the menu, like in every app.
                Felt::Pressed(true) if menu => {
                    self.panel.ui.pressed = None;
                    wishes.push(Wish::Shut);
                }
                Felt::Pressed(true) => {
                    let number = match on {
                        Some(Action::Bar(Press::Grab(number))) => number,
                        _ => continue,
                    };
                    let card = self.cards.iter().find(|(b, _)| b.number == number);
                    // The first press on a card that leans only brings it back.
                    self.held = card.filter(|(b, _)| !b.asleep.get()).map(|(b, _)| Held {
                        body: b.clone(),
                        from: self.panel.ui.mouse,
                        start: b.spring.get(),
                    });
                }
                Felt::Pressed(false) => self.let_go(),
                Felt::Asked => {
                    let at = self.panel.ui.mouse;
                    if let Some(body) = self.under(size, at) {
                        wishes.push(Wish::Menu(body.clone(), Beside::Pointer(at)));
                    }
                }
                Felt::Closed => anyhow::bail!("The desktop has closed it"),
                Felt::Left
                | Felt::Draw
                | Felt::Next
                | Felt::Key(_)
                | Felt::Up(_)
                | Felt::Turned(_)
                | Felt::Keyed(_)
                | Felt::Held(_) => {}
            }
            if felt == Felt::Pressed(false)
                && let Some(Action::Bar(Press::On(number, tap))) = on
                && let Some((body, _)) = self.cards.iter().find(|(b, _)| b.number == number)
            {
                if tap == Tap::More {
                    let part = self.panel.ui.spot().unwrap_or_default();
                    wishes.push(Wish::Menu(body.clone(), Beside::Part(part)));
                } else {
                    body.send(tap);
                }
            }
        }
        let mouse = self.panel.ui.mouse;
        let here = mouse.0 >= 0. || self.held.is_some();
        let over = self.under(size, mouse).filter(|_| mouse.0 >= 0.).cloned();
        for (body, _) in &self.cards {
            body.near.set(here);
            let on = over.as_ref().is_some_and(|b| Rc::ptr_eq(b, body));
            if body.over.replace(on) != on {
                body.dirty.set(true);
            }
        }
        Ok(wishes)
    }

    /// The pointer moves with a card. Out of the screen puts it away. Any other
    /// way takes the file along.
    fn pull(&mut self, at: Point) -> Option<Rc<Body>> {
        let held = self.held.as_ref()?;
        let dx = self.side.out((at.0 - held.from.0).into()) as f32;
        let dy = at.1 - held.from.1;
        if held.body.pushing.get() {
            let mut to = held.start.end();
            to[0] += f64::from(dx.max(-8.));
            held.body.spring.set(Spring::still(to));
            held.body.dirty.set(true);
            return None;
        }
        if dx.hypot(dy) < PULL {
            return None;
        }
        if dx > dy.abs() * 1.5 {
            held.body.pushing.set(true);
            return None;
        }
        // Without a file yet, it can be tried again.
        held.body.parcel.borrow().as_ref()?;
        self.held.take().map(|held| held.body)
    }

    fn let_go(&mut self) {
        let Some(held) = self.held.take() else {
            return;
        };
        let body = held.body;
        if !body.pushing.take() {
            body.send(Tap::Edit);
        } else if self.side.out((self.panel.ui.mouse.0 - held.from.0).into()) > PUSHED {
            body.send(Tap::Close);
        } else {
            body.aim(held.start.end(), Feel::SETTLE);
        }
    }

    /// Move everything on and draw it, if anything has changed.
    fn show(
        &mut self,
        canvas: &mut Canvas,
        floats: &Floats,
        proof: Option<&Unseen>,
    ) -> Result<Option<Duration>> {
        let Some(size) = self.panel.size(floats) else {
            return Ok(None);
        };
        card::HIGH.set(f64::from(size.1));
        if self.clear != proof.is_some() {
            self.clear = proof.is_some();
            self.panel.fresh = true;
        }
        for (body, _) in &self.cards {
            self.panel.fresh |= body.dirty.replace(false) | body.fresh.get();
        }
        let before = self.cards.len();
        self.cards.retain(|(body, _)| !body.gone());
        let gone = before != self.cards.len();
        self.panel.fresh |= gone;
        if self.panel.fresh
            && let Some(wait) = self.panel.early()
        {
            return Ok(Some(wait));
        }
        if !self.panel.fresh {
            return Ok(self.panel.patience());
        }
        // Pictures take a while to load, and that is not part of the motion.
        if gone || self.cards.iter().any(|(body, _)| body.fresh.get()) {
            self.load(canvas, floats)?;
        }
        let step = self.panel.step(floats);
        let mut moves = false;
        for (body, _) in &self.cards {
            moves |= body.advance(step) | body.foot.get().busy;
        }
        let (cards, side) = (&self.cards, self.side);
        let time = ui::seconds();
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
            for (body, picture) in cards {
                let spring = body.spring.get();
                let at = place(side, size, spring.now());
                let seen = spring.now()[4] as f32;
                let view = CardView {
                    number: body.number,
                    length: body.length.as_deref(),
                    at,
                    fit: body.fit,
                    picture: *picture,
                    see_through: body.see_through.get(),
                    foot: body.foot.get(),
                    seen,
                    face: body.face.get().now,
                    row: body.row.get().now,
                    over: body.over.get() || body.asked.get(),
                    still: !spring.moving() && !body.pushing.get(),
                    time,
                };
                ui.card(c, &view, proof);
                if spring.end()[4] > 0.5 && !body.leaving() {
                    // The gaps between them are part of it, or they would
                    // close while the pointer is on its way.
                    parts.push(place(side, size, spring.end()).inset(-(OUT as f32)));
                }
            }
            // A tip would look out from under the menu.
            if !cards.iter().any(|(body, _)| body.asked.get()) {
                ui.finish(c);
            }
            Drawn { body: parts, moves }
        })?;
        Ok(self.panel.patience())
    }

    /// Bring the pictures over, as large as they are drawn.
    fn load(&mut self, canvas: &Canvas, floats: &Floats) -> Result<()> {
        let Some(density) = self.panel.density(floats) else {
            return Ok(());
        };
        let Some(sheet) = self.panel.sheet(canvas, floats)? else {
            return Ok(());
        };
        let skip = self.cards.len().saturating_sub(READY);
        let shown = &mut self.cards[skip..];
        let pictures: Vec<_> = shown
            .iter()
            .map(|(body, _)| {
                body.fresh.set(false);
                let [_, _, w, h] = body.fit.inner;
                let most = (w.max(h) * f64::from(density)).round() as u32;
                body.picture.borrow().shrink(most.max(1))
            })
            .collect();
        let places = canvas.load(sheet, &pictures.iter().collect::<Vec<_>>());
        for ((_, place), at) in shown.iter_mut().zip(places) {
            *place = Some(at);
        }
        Ok(())
    }
}
