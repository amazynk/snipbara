//! Everything of ours that floats on a Linux screen without our window: the
//! choice on the frozen screen, the bar between captures and while a recording
//! runs, the cards in the corner, their menu, the captures from before, a
//! bigger look at one and short news. Each has a surface of its own, and the
//! renderer of the window draws it.
use super::{
    corner::{Choice, Corner, card::Body, flight::Flight, toast::Toast},
    glance::Glance,
    recent::film::Film,
    *,
};
use crate::spring::Beat;
use crate::{
    draw::{Rect, Sheet},
    linux::{
        float::{Felt, Float, Floats, Stroke},
        taste::{self, Taste},
        veil::{Unseen, Veil},
    },
    theme::Theme,
};
use snipbara_engine::errors::Note;
use std::rc::Rc;

/// What floats, and what it needs from the desktop.
#[derive(Default)]
pub(super) struct Floating {
    /// Nothing inside means that this desktop can't.
    pub floats: Option<Option<Floats>>,
    pub veil: Option<Veil>,
    /// Where someone chooses.
    pub choice: Option<overlay::Overlay>,
    pub strip: Option<strip::Shown>,
    /// Around what is being captured.
    pub brackets: Option<brackets::Brackets>,
    /// The time until a capture starts.
    pub count: Option<Panel>,
    /// The list of times to wait, beside its button on a bar.
    pub delays: Option<corner::menu::Menu>,
    /// What someone writes about a mark.
    pub note: Option<noting::Noting>,
    /// The bar between captures.
    pub rest: Option<resting::Resting>,
    /// It waits on the screen, or someone came from it and one step back leads
    /// there.
    pub resting: Option<Rest>,
    /// The same bar was on the screen until now, with the choice.
    pub handed: bool,
    pub corners: Vec<Corner>,
    pub flights: Vec<Flight>,
    pub menu: Option<Choice>,
    /// Pictures above every other window.
    pub pinned: pinned::Boards,
    /// The captures from before.
    pub film: Option<Film>,
    /// A bigger look at one of them.
    pub glance: Option<Glance>,
    pub toast: Option<Toast>,
    /// Windows that stay out of the recording, by their names.
    pub hiding: Vec<String>,
    /// New cards that have no corner yet.
    pub dealt: Vec<Rc<Body>>,
}

/// One surface and what is on it.
pub(super) struct Panel {
    /// It has to go before the float does.
    pub sheet: Option<Sheet>,
    pub float: Float,
    pub ui: Controls,
    /// How much larger than usual its text and controls are.
    pub k: f32,
    /// Where it feels the pointer. Until someone has said so, that is
    /// everywhere, and nothing below it can be clicked.
    body: Option<Vec<Rect>>,
    /// Where the desktop blurs what is behind it.
    frost: Vec<(Rect, f32)>,
    /// It has to be drawn again.
    pub fresh: bool,
    taste: Taste,
    /// It moves, and the desktop says when the next picture is due.
    paced: Option<Instant>,
    beat: Beat,
}

/// What came of drawing a panel.
pub(super) struct Drawn {
    /// The parts that feel the pointer. Everywhere else clicks go to the app
    /// below.
    pub body: Vec<Rect>,
    /// It isn't there yet, so another picture follows.
    pub moves: bool,
}

/// The desktop says nothing for something that nobody sees.
const LOST: Duration = Duration::from_millis(100);

/// What happened to a panel since the last time.
#[derive(Default)]
pub(super) struct Heard {
    /// With what was under the pointer. For the end of a press only if the
    /// press began there as well.
    pub felt: Vec<(Felt, Option<Action>)>,
    /// Someone pressed this and let go of it there.
    pub clicked: Option<Action>,
}

impl Heard {
    pub fn closed(&self) -> bool {
        self.felt.iter().any(|(felt, _)| *felt == Felt::Closed)
    }
}

/// A key that stays down goes on, like in any app.
#[derive(Default)]
pub(super) struct Again(Option<(Stroke, Instant)>);

impl Again {
    const HOLD: Duration = Duration::from_millis(400);
    const NEXT: Duration = Duration::from_millis(33);

    /// Someone pressed this one. Only some keys go on.
    pub fn press(&mut self, stroke: Stroke, goes_on: bool) {
        if self.0.is_none_or(|(held, _)| held.key != stroke.key) {
            self.0 = goes_on.then(|| (stroke, Instant::now() + Self::HOLD));
        }
    }

    pub fn up(&mut self, key: u32) {
        self.0.take_if(|(held, _)| held.key == key);
    }

    pub fn stop(&mut self) {
        self.0 = None;
    }

    /// The same key once more, if it is time for that.
    pub fn due(&mut self) -> Option<Stroke> {
        let (stroke, due) = self.0.as_mut()?;
        if *due > Instant::now() {
            return None;
        }
        *due = Instant::now() + Self::NEXT;
        Some(*stroke)
    }

    pub fn next(&self) -> Option<Instant> {
        self.0.map(|(_, due)| due)
    }
}

impl Panel {
    /// Only lines and pictures in the points of the screen. Someone who wants
    /// larger text sees no difference.
    pub fn bare(float: Float, veil: Option<&Veil>) -> Self {
        Self::new(float, 1., veil)
    }

    /// `k` is how much larger someone wants our text and controls.
    pub fn new(float: Float, k: f32, veil: Option<&Veil>) -> Self {
        // KWin has to hide this one as well.
        if let Some(veil) = veil {
            veil.expect(float.at.w);
        }
        Self {
            sheet: None,
            float,
            ui: Controls::default(),
            k,
            body: None,
            frost: vec![],
            fresh: true,
            taste: taste::now(),
            paced: None,
            beat: Beat::default(),
        }
    }

    /// What happened to it since the last time. Only a panel can ask, because
    /// the desktop also says here that the next picture of a motion is due.
    pub fn felt(&mut self, floats: &mut Floats) -> Vec<Felt> {
        #[expect(
            clippy::disallowed_methods,
            reason = "This is the one place that keeps the pace"
        )]
        let mut felt = floats.felt(&self.float);
        felt.retain(|felt| {
            let next = *felt == Felt::Next;
            if next {
                self.paced = None;
            }
            // That alone is no reason to draw.
            !next
        });
        self.fresh |= !felt.is_empty();
        // Dark or light, and that may change while it shows.
        let taste = taste::now();
        self.fresh |= std::mem::replace(&mut self.taste, taste) != taste;
        felt
    }

    /// Follow the pointer. Places are in our points, whatever their size.
    pub fn listen(&mut self, floats: &mut Floats) -> Heard {
        let mut heard = Heard::default();
        for mut felt in self.felt(floats) {
            let ui = &mut self.ui;
            let on = match &mut felt {
                Felt::At(at) => {
                    *at = (at.0 / self.k, at.1 / self.k);
                    ui.mouse = *at;
                    ui.moved();
                    floats.point_with(if ui.hit().is_some() {
                        CursorIcon::Pointer
                    } else {
                        CursorIcon::Default
                    });
                    ui.hit()
                }
                Felt::Left => {
                    ui.mouse = (-1., -1.);
                    ui.moved();
                    None
                }
                Felt::Pressed(true) => {
                    ui.pressed = ui.hit();
                    ui.pressed
                }
                Felt::Pressed(false) => {
                    let pressed = ui.pressed.take();
                    let on = pressed.filter(|p| ui.hit() == Some(*p));
                    heard.clicked = on.or(heard.clicked);
                    on
                }
                Felt::Asked => ui.hit(),
                Felt::Draw
                | Felt::Next
                | Felt::Key(_)
                | Felt::Up(_)
                | Felt::Held(_)
                | Felt::Turned(_)
                | Felt::Keyed(_)
                | Felt::Closed => None,
            };
            heard.felt.push((felt, on));
        }
        self.fresh |= self.ui.tip_due().is_some_and(|due| due <= Instant::now());
        heard
    }

    /// Returns when a tip is due.
    pub fn patience(&self) -> Option<Duration> {
        let due = self.ui.tip_due()?;
        Some(due.saturating_duration_since(Instant::now()))
    }

    /// How long until the next picture of a motion. Nothing if it is due.
    pub fn early(&self) -> Option<Duration> {
        LOST.checked_sub(self.paced?.elapsed())
    }

    /// How many seconds a motion goes on with the picture that comes now. Ask
    /// once for each one.
    pub fn step(&mut self, floats: &Floats) -> f64 {
        self.beat.step(Instant::now(), floats.picture())
    }

    /// How large it is in our points. Nothing until the desktop shows it.
    pub fn size(&self, floats: &Floats) -> Option<(f32, f32)> {
        floats.scale(&self.float)?;
        let (w, h) = floats.size(&self.float);
        Some((w / self.k, h / self.k))
    }

    /// Pixels in one of our points.
    pub fn density(&self, floats: &Floats) -> Option<f32> {
        floats.scale(&self.float).map(|scale| scale * self.k)
    }

    /// Get ready to draw, and to load pictures for that.
    pub fn sheet(&mut self, canvas: &Canvas, floats: &Floats) -> Result<Option<&mut Sheet>> {
        let Some(scale) = floats.scale(&self.float) else {
            return Ok(None);
        };
        if self.sheet.is_none() {
            let pixels = self.float.pixels(floats.size(&self.float), scale);
            self.sheet = Some(canvas.sheet(self.float.target()?, pixels)?);
        }
        Ok(self.sheet.as_mut())
    }

    /// Draw it. Whoever draws has to say whether it still moves, and only then
    /// there is a next picture.
    pub fn draw(
        &mut self,
        canvas: &mut Canvas,
        floats: &Floats,
        draw: impl FnOnce(&mut Canvas, &mut Controls) -> Drawn,
    ) -> Result<()> {
        let (Some(scale), true) = (
            floats.scale(&self.float),
            self.sheet(canvas, floats)?.is_some(),
        ) else {
            return Ok(());
        };
        let Some(sheet) = &mut self.sheet else {
            return Ok(());
        };
        let pixels = self.float.pixels(floats.size(&self.float), scale);
        canvas.theme = Theme::new(self.taste.dark, self.taste.contrast);
        let (mut body, mut moves) = (vec![], false);
        let ui = &mut self.ui;
        let (k, float, last) = (self.k, &self.float, &mut self.frost);
        let done = canvas.draw_on(sheet, pixels, scale * k, |c| {
            c.frost = floats.blurs().then(Vec::new);
            Drawn { body, moves } = draw(c, ui);
            if moves {
                // It has to know before this one is on its way.
                floats.go_on(float);
            }
            let frost = c.frost.take().unwrap_or_default();
            // It comes with the picture that is on its way now.
            if *last != frost {
                let wide = |(r, round): &(Rect, f32)| {
                    let r = crate::draw::rect(r.x * k, r.y * k, r.w * k, r.h * k);
                    (r, round * k)
                };
                floats.frost(float, &frost.iter().map(wide).collect::<Vec<_>>());
                *last = frost;
            }
        });
        if self.body.as_ref() != Some(&body) {
            let k = self.k;
            let wide = |r: &Rect| crate::draw::rect(r.x * k, r.y * k, r.w * k, r.h * k);
            floats.feel(&self.float, &body.iter().map(wide).collect::<Vec<_>>());
            self.body = Some(body);
        }
        self.paced = moves.then(Instant::now);
        if !moves {
            self.beat.rest();
        }
        self.fresh = !done || moves;
        Ok(())
    }
}

impl App {
    /// The desktop needs a moment for this, so it starts before the first
    /// thing floats.
    pub(super) fn prepare_floating(&mut self) {
        if !wayland() {
            return;
        }
        let floating = &mut self.floating;
        if floating.floats.is_none() {
            let floats = Floats::new(self.wake.clone()).or_note("Nothing can float");
            floating.floats = Some(floats.flatten());
        }
        if floating.floats() && floating.veil.is_none() {
            let list = recovery_root().map(|root| root.with_file_name("hidden-windows"));
            let veil = list.and_then(|list| Veil::new(self.wake.clone(), list));
            floating.veil = veil.or_note("No veil");
        }
    }

    /// Ask where the windows are, and keep our own out of the next picture if
    /// it is on the screen. It can stay there, because something covers it.
    pub(super) fn look_around(&self, cover: bool) -> Option<impl FnOnce() + Send + 'static> {
        let able = self.floating.floats() && !self.reader.active();
        let veil = self.floating.veil.as_ref().filter(|_| able)?;
        veil.look(cover.then_some(true))
    }

    /// Where the windows on this screen are, the front one first, in our
    /// points from its corner. With what the desktop calls them.
    pub(super) fn windows(&self, place: Option<(i32, i32)>) -> Vec<(String, crate::shape::Span)> {
        let k = self.enlarged();
        let floating = &self.floating;
        let (Some(Some(floats)), Some(veil)) = (&floating.floats, &floating.veil) else {
            return vec![];
        };
        let Some(screen) = floats.screen(place) else {
            return vec![];
        };
        let own = |r: Rect| {
            let (x, y) = (r.x - screen.x, r.y - screen.y);
            [x, y, r.w, r.h].map(|v| f64::from(v) / k)
        };
        let all = veil.windows().into_iter();
        all.filter(|(_, r)| r.touches(screen))
            .map(|(name, r)| (name, own(r)))
            .collect()
    }

    /// Other apps may record the window again.
    pub(super) fn uncover_window(&self) {
        let veil = self.floating.veil.as_ref();
        if self.window.in_sight()
            && let Some(open) = veil.and_then(|veil| veil.look(Some(false)))
        {
            let task = move || {
                open();
                Ok(())
            };
            drop(jobs::run("window", task, drop).or_note("The window stays covered"));
        }
    }

    /// Nobody looks at the screen now, and no recording runs.
    pub(super) fn unwatched(&self) -> bool {
        match &self.now {
            Now::Waiting(_)
            | Now::Selecting(_)
            | Now::Choosing(_)
            | Now::Shooting(_)
            | Now::Scrolling(_)
            | Now::Recording(_) => false,
            Now::Counting(counting) => counting.runs(),
            Now::Home
            | Now::Opening(_)
            | Now::Recovering(_)
            | Now::Finishing(_)
            | Now::Review(_) => true,
        }
    }

    /// Someone chose it on the screen, and there is a corner for its card.
    pub(super) fn shelves(&self, shot: &capture::Shot) -> bool {
        shot.spot.is_some() && self.floating.floats()
    }

    /// The cards make room for a choice, and for the captures from before.
    pub(super) const fn cards_aside(&self) -> bool {
        matches!(
            self.now,
            Now::Waiting(_) | Now::Selecting(_) | Now::Choosing(_) | Now::Counting(_)
        ) || self.reel.is_some()
    }

    /// The window goes away if someone can get it back.
    pub(super) fn put_away(&mut self) {
        if self.window.away() && !self.desktop.tray() {
            self.window.uncover();
        }
    }

    /// Bring all of it up to date. Returns when something changes by itself.
    pub(super) fn sync_floating(&mut self) -> Option<Duration> {
        // It takes KWin a moment, so nobody should have to wait for it later.
        self.prepare_floating();
        if !self.floating.hiding.is_empty()
            && !matches!(
                self.now,
                Now::Choosing(_) | Now::Counting(_) | Now::Recording(_)
            )
        {
            self.floating.conceal(vec![]);
        }
        let told = self.forget_answer();
        let choice = self.sync_overlay().unwrap_or_else(|e| {
            self.call_off(e);
            None
        });
        let brackets = self.sync_brackets().unwrap_or_else(|e| {
            note!("No corners around the area: {e:#}");
            self.floating.brackets = None;
            None
        });
        let count = self.sync_count().unwrap_or_else(|e| {
            self.call_off(e);
            None
        });
        let strip = self.sync_strip();
        let ink = self.sync_ink().unwrap_or_else(|e| {
            note!("The pen is gone: {e:#}");
            if let Now::Recording(live) = &mut self.now {
                (live.ink, live.drawing) = (None, false);
            }
            None
        });
        let note = self.sync_note().unwrap_or_else(|e| {
            note!("No field for a note: {e:#}");
            self.floating.note = None;
            None
        });
        let rest = self.sync_rest();
        self.sync_delays();
        let corners = self.sync_corners().unwrap_or_else(|e| {
            note!("The cards are gone: {e:#}");
            self.floating.corners.clear();
            self.floating.flights.clear();
            self.floating.menu = None;
            None
        });
        let pins = self.sync_pins().unwrap_or_else(|e| {
            note!("The pinned pictures are gone: {e:#}");
            self.floating.pinned.clear();
            None
        });
        let toast = self.sync_toast().unwrap_or_else(|e| {
            note!("No news: {e:#}");
            self.floating.toast = None;
            None
        });
        let film = self.sync_film().unwrap_or_else(|e| {
            note!("No captures from before: {e:#}");
            self.floating.film = None;
            self.reel = None;
            None
        });
        let glance = self.sync_glance().unwrap_or_else(|e| {
            self.floating.glance = None;
            self.fail(e);
            None
        });
        let all = [
            told, choice, brackets, count, strip, note, rest, corners, pins, toast, film, glance,
            ink,
        ];
        all.into_iter().flatten().min()
    }
}

impl Floating {
    pub fn floats(&self) -> bool {
        matches!(self.floats, Some(Some(_)))
    }

    /// The lowest screen, and the pixels in one of its points.
    pub fn smallest(&self) -> Option<((f64, f64), f64)> {
        self.floats.as_ref()?.as_ref()?.smallest()
    }

    /// How much larger the bar can get and still fit every screen.
    pub fn largest(&self) -> f64 {
        let Some(Some(floats)) = &self.floats else {
            return f64::INFINITY;
        };
        let wide = floats.screens().into_iter().map(|s| f64::from(s.w));
        wide.fold(f64::INFINITY, f64::min) / f64::from(crate::ui::RESTS)
    }

    pub fn room(&self) -> Option<winit::dpi::LogicalSize<f64>> {
        self.smallest().map(|(size, _)| size.into())
    }

    /// Whether this desktop can keep a window out of a recording.
    pub fn may_hide(&self) -> bool {
        self.veil.as_ref().is_some_and(|veil| !veil.never())
    }

    /// Keep these windows out of what comes next, and let all others in.
    pub fn conceal(&mut self, names: Vec<String>) {
        if let Some(veil) = &self.veil {
            veil.conceal(names.clone());
        }
        self.hiding = names;
    }

    /// The desktop has hidden all that someone wanted to hide.
    pub fn concealed(&self) -> bool {
        self.hiding.is_empty() || self.veil.as_ref().is_some_and(Veil::concealed)
    }

    /// Proof that this one is not in what is being captured.
    pub fn unseen(&self, float: &Float, unwatched: bool) -> Option<Unseen> {
        if unwatched {
            return Some(Unseen::unwatched());
        }
        let Some(Some(floats)) = &self.floats else {
            return None;
        };
        self.veil.as_ref()?.covers(floats.size(float))
    }
}
