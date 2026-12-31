//! The card of a finished capture on Linux. The shelf tells it what to show and
//! asks what someone pressed. The corner of its screen moves and draws it.
use super::super::capture::Spot;
use crate::{
    bar::{Entry, Press, Tap, deeds},
    capture::Frame,
    media::Wake,
    parcel::Parcel,
    pile::{self, Fit, Foot, Pictures, Pose, fit},
    spring::{Feel, Spring, State},
    way::{MEETS, OVER},
};
use anyhow::Result;
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

/// What a new card shows and where it comes from.
pub struct News<'a> {
    pub pictures: Pictures,
    /// Of a recording.
    pub length: Option<&'a str>,
    pub spot: Spot,
}

/// Something that fades, from 0 to 1.
#[derive(Clone, Copy)]
pub struct Fade {
    pub now: f32,
    to: f32,
}

impl Fade {
    const TIME: f32 = 0.14;

    const fn full() -> Self {
        Self { now: 1., to: 1. }
    }

    pub const fn none() -> Self {
        Self { now: 0., to: 0. }
    }

    /// Returns whether that is somewhere else.
    pub fn aim(&mut self, to: f32) -> bool {
        std::mem::replace(&mut self.to, to) != to
    }

    /// Returns whether it still changes.
    pub fn advance(&mut self, step: f32) -> bool {
        let by = step / Self::TIME;
        self.now += (self.to - self.now).clamp(-by, by);
        self.now != self.to
    }
}

/// How far a card is on its way out.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Stay {
    Here,
    Leaving,
    /// Deleted, but Undo brings it back.
    Hidden,
}

/// What the shelf and the corner both know. Sizes are in points at 100
/// percent, and places count from the corner like in `pile.rs`.
pub struct Body {
    pub number: usize,
    /// How much larger everything is.
    pub k: f64,
    pub length: Option<String>,
    pub menu: Vec<Entry>,
    pub spot: Spot,
    pub fit: Fit,
    pub size: (f64, f64),
    /// What shows of the picture, sharp enough for the way here.
    pub picture: RefCell<Frame>,
    pub see_through: Cell<bool>,
    /// For its way here: all of what was on the screen, and sharp enough.
    pub large: RefCell<Option<Frame>>,
    /// How much of that still shows when it lands.
    pub part: f64,
    /// It has another picture than the one that was loaded.
    pub fresh: Cell<bool>,
    /// Something about it has to be drawn again.
    pub dirty: Cell<bool>,
    pub spring: Cell<Spring>,
    pub foot: Cell<Foot>,
    /// Everything on the plate, and the row at its lower edge.
    pub face: Cell<Fade>,
    pub row: Cell<Fade>,
    pub over: Cell<bool>,
    /// The pointer is on it or close by.
    pub near: Cell<bool>,
    /// Its menu is open.
    pub asked: Cell<bool>,
    /// Leaning. The first press only brings it back.
    pub asleep: Cell<bool>,
    /// It moves out of the screen with the pointer.
    pub pushing: Cell<bool>,
    pub dragging: Cell<bool>,
    pub parcel: RefCell<Option<Arc<Parcel>>>,
    /// Since when its picture has been flying here.
    pub flight: Cell<Option<Instant>>,
    taps: RefCell<VecDeque<Tap>>,
    stay: Cell<Stay>,
    wake: Wake,
}

impl Body {
    pub fn send(&self, tap: Tap) {
        self.taps.borrow_mut().push_back(tap);
        (self.wake)();
    }

    /// Whether it has left for good and nothing of it shows.
    pub fn gone(&self) -> bool {
        self.stay.get() == Stay::Leaving && !self.spring.get().moving()
    }

    pub fn leaving(&self) -> bool {
        self.stay.get() != Stay::Here
    }

    /// Some seconds pass. Returns whether anything still moves.
    pub fn advance(&self, step: f64) -> bool {
        let (mut spring, mut face, mut row) = (self.spring.get(), self.face.get(), self.row.get());
        let moves = spring.advance(step);
        let fades = face.advance(step as f32) | row.advance(step as f32);
        self.spring.set(spring);
        self.face.set(face);
        self.row.set(row);
        moves || fades
    }

    pub fn aim(&self, to: State, feel: Feel) {
        let mut spring = self.spring.get();
        if spring.end() != to {
            spring.aim(to, feel);
            self.spring.set(spring);
            self.dirty.set(true);
        }
    }

    fn fade(&self, fade: &Cell<Fade>, to: f32) {
        let before = fade.get();
        if before.to != to {
            fade.set(Fade { to, ..before });
            self.dirty.set(true);
        }
    }

    fn flying(&self) -> bool {
        self.flight.get().is_some_and(|at| at.elapsed() < MEETS)
    }
}

pub struct Card(Rc<Body>);

impl Card {
    /// Comes to the corner of the screen it was taken on. `arrange` places it.
    pub fn show(news: News<'_>, k: f64, wake: Wake) -> Result<Self> {
        thread_local! {
            static COUNT: Cell<usize> = const { Cell::new(0) };
        }
        let number = COUNT.replace(COUNT.get() + 1);
        let Pictures {
            size,
            small,
            large,
            part,
        } = news.pictures;
        let fit = fit(size, 1.);
        let size = fit.card(1.);
        let [x, y, wide, tall] = pile::first(size, 1.);
        let body = Body {
            number,
            k,
            length: news.length.map(str::to_owned),
            menu: deeds(news.length.is_some(), false, Press::Card),
            spot: news.spot,
            fit,
            size,
            see_through: Cell::new(small.translucent()),
            picture: RefCell::new(small),
            large: RefCell::new(news.spot.at.map(|_| large)),
            part: fit.part / part,
            fresh: Cell::new(true),
            dirty: Cell::new(true),
            // From a little lower, unless its picture flies here.
            spring: Cell::new(Spring::still([x, y - 14., wide, tall, 0.])),
            foot: Cell::default(),
            face: Cell::new(Fade::full()),
            row: Cell::new(Fade::full()),
            over: Cell::new(false),
            near: Cell::new(false),
            asked: Cell::new(false),
            asleep: Cell::new(false),
            pushing: Cell::new(false),
            dragging: Cell::new(false),
            parcel: RefCell::new(None),
            flight: Cell::new(None),
            taps: RefCell::default(),
            stay: Cell::new(Stay::Here),
            wake,
        };
        if news.spot.at.is_some() && !crate::linux::taste::now().calm {
            // It is already in its place when the picture lands.
            body.spring.set(Spring::still([x, y, wide, tall, 0.]));
            body.flight.set(Some(Instant::now()));
        }
        Ok(Self(Rc::new(body)))
    }

    pub fn body(&self) -> Rc<Body> {
        self.0.clone()
    }

    /// Replace the picture with one of the same shape.
    pub fn update(&self, picture: &Frame) -> Result<()> {
        *self.0.picture.borrow_mut() = Pictures::of(picture, None)?.small;
        self.0.see_through.set(picture.translucent());
        self.0.fresh.set(true);
        (self.0.wake)();
        Ok(())
    }

    pub fn next(&self) -> Option<Tap> {
        self.0.taps.borrow_mut().pop_front()
    }

    pub fn hovered(&self) -> bool {
        self.0.over.get() || self.0.asked.get()
    }

    pub fn dragging(&self) -> bool {
        let parcel = self.0.parcel.borrow();
        // Another app can still wait for the file after the drop.
        let writing = parcel.as_ref().is_some_and(|parcel| parcel.writing());
        writing || self.0.dragging.get() || self.0.pushing.get()
    }

    /// What a drag takes along. Nothing while the picture changes.
    pub fn offer(&self, parcel: Option<Arc<Parcel>>) {
        *self.0.parcel.borrow_mut() = parcel;
    }

    /// Bring the row under the picture up to date.
    pub fn foot(&self, now: Foot) {
        if self.0.foot.replace(now) != now {
            self.0.dirty.set(true);
        }
    }

    /// Returns when something about its way here changes.
    pub fn tick(&self) -> Option<Duration> {
        let gone = self.0.flight.get()?.elapsed();
        if gone >= OVER {
            self.0.flight.set(None);
            return None;
        }
        Some(MEETS.checked_sub(gone).unwrap_or(OVER - gone))
    }

    /// Cards on different screens wait in separate piles.
    pub fn display(&self) -> (i64, i64) {
        let (x, y) = self.0.spot.screen.unwrap_or_default();
        (x.into(), y.into())
    }

    pub fn send(&self, tap: Tap) {
        self.0.send(tap);
    }

    /// Leave, to the side or where it is.
    pub fn leave(&self, aside: bool) {
        let mut to = self.0.spring.get().now();
        self.0.flight.set(None);
        self.0.pushing.set(false);
        self.0
            .stay
            .set(if aside { Stay::Leaving } else { Stay::Hidden });
        if aside {
            to[0] = 40.;
            self.0.aim(to, Feel::SOFT);
        } else {
            to[4] = 0.;
            self.0.aim(to, Feel::QUICK);
        }
        (self.0.wake)();
    }

    /// Back from Undo.
    pub fn back(&self) {
        self.0.stay.set(Stay::Here);
        self.0.dirty.set(true);
    }
}

impl Drop for Card {
    /// Nobody can bring it back any more.
    fn drop(&mut self) {
        if self.0.stay.get() == Stay::Here {
            let mut to = self.0.spring.get().now();
            to[4] = 0.;
            self.0.aim(to, Feel::QUICK);
        }
        self.0.stay.set(Stay::Leaving);
    }
}

/// Put the cards of one screen in their places, the newest first. All of them
/// are out of sight while someone chooses what to capture.
pub fn arrange(cards: &[&Card], pose: Pose, hidden: bool) {
    let Some(first) = cards.first() else {
        return;
    };
    // The others stay as they are until the new one covers them.
    if cards.len() > 1 && first.0.flying() {
        arrange(&cards[1..], pose, hidden);
        return arrange(&cards[..1], pose, hidden);
    }
    let sizes: Vec<_> = cards.iter().map(|card| card.0.size).collect();
    let seats = pile::seats(&sizes, pose, 1., HIGH.get());
    for (Card(body), seat) in cards.iter().zip(seats) {
        let seen = seat.seen && !hidden && !body.flying();
        body.asleep.set(pose == Pose::Lean);
        body.fade(&body.face, if seat.behind { 0. } else { 1. });
        body.fade(&body.row, if pose == Pose::Lean { 0. } else { 1. });
        if body.pushing.get() {
            continue;
        }
        let seen = match (seen, body.dragging.get()) {
            (false, _) => 0.,
            // The file is under the pointer now.
            (_, true) => 0.35,
            _ => 1.,
        };
        let feel = match pose {
            Pose::Lean => Feel::SOFT,
            _ if hidden || body.flight.get().is_some() => Feel::QUICK,
            Pose::Pile | Pose::Fan => Feel::SETTLE,
        };
        let [x, y, w, h] = seat.at;
        body.aim([x, y, w, h, seen], feel);
    }
}

thread_local! {
    /// How much room there is above the corner. The desktop tells the corner.
    pub static HIGH: Cell<f64> = const { Cell::new(720.) };
}

/// Whether the pointer is close enough to keep the cards apart.
pub fn near(cards: &[&Card]) -> bool {
    cards
        .iter()
        .any(|card| card.0.near.get() || card.0.asked.get())
}
