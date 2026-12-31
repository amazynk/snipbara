//! What the bar shows right now and what its buttons do. The bar is derived
//! from the state of the app after every change, so it can't fall behind.
use super::*;
use crate::{
    bar::{
        Around, Face, Hint, Inbox, Item, Mood, Name, Phase, Picture, Press, STACK, View, choices,
        delays, hints, part, recovering, sizing,
    },
    icons::Icon,
    macos::{bar::Toast, frame::Flash, menu},
    plan::{Extra, Plan},
    shade::Shade,
};
use news::Offer;
use objc2_core_foundation::{CGRect, CGSize};
use record::Live;
use steer::question;

/// The capybara looks around for this long.
const PEEK: Duration = Duration::from_millis(1700);
/// How long the bar says that a recording is done.
const DONE: Duration = Duration::from_millis(950);
/// Text is usually there before the first one. After the second one someone
/// should know why it isn't. macOS prepares it once for each app.
const SLOW: [Duration; 2] = [Duration::from_millis(400), Duration::from_millis(2500)];

/// Title, last edit and small picture.
type Newest = (past::Version, Picture);

/// The bar says that a recording is done.
struct Done {
    length: String,
    /// It was here.
    at: CGRect,
    until: Instant,
}

#[derive(Default)]
pub(super) struct Desk {
    pub bar: Option<crate::macos::bar::Bar>,
    /// The bar waits by itself. Nothing on the screen changes.
    pub resting: Option<Rest>,
    /// It did before someone began to choose, so one step back leads there.
    pub rested: bool,
    /// The light over what was just captured.
    pub flash: Option<Flash>,
    peek: Option<Instant>,
    done: Option<Done>,
    news: Option<(Toast, Option<Offer>)>,
    newest: Option<Newest>,
    /// The main window was on the screen before.
    pub placed: bool,
    /// It has nothing to show any more.
    pub leaving: bool,
    /// In this step someone just turned on showing shortcuts.
    explaining: Option<Phase>,
}

/// How far the hint reaches over the bar.
const HINT: f64 = 44.;

impl Desk {
    /// Nothing is said there, and no sign shows that something ended.
    pub fn silent(&self) -> bool {
        self.news.is_none() && self.done.is_none()
    }
}

impl App {
    /// The bar by itself. Nothing dims, and the apps behind it still work.
    pub(super) fn rest(&mut self) {
        self.wait_as(Rest::Asked);
    }

    pub(super) fn wait_as(&mut self, rest: Rest) {
        if !matches!(self.now, Now::Home) {
            return;
        }
        if self.desk.resting.is_none() && self.desk.bar.as_ref().is_none_or(|b| b.shown().is_none())
        {
            self.desk.peek = Some(Instant::now() + PEEK);
            // It is where the bar goes.
            self.desk.news = None;
        }
        self.desk.resting = Some(rest);
        (self.wake)();
    }

    /// Someone chose it on the screen, so it ends on a card.
    pub(super) fn shelves(&self, shot: &capture::Shot) -> bool {
        shot.spot.is_some()
    }

    /// The cards make room for a choice, and for the captures from before.
    pub(super) fn cards_aside(&self) -> bool {
        matches!(self.now, Now::Picking(_) | Now::Counting(_)) || self.reel.is_some()
    }

    /// What shows the strip.
    pub(super) fn film(&self) -> Option<&crate::macos::bar::Bar> {
        self.desk.bar.as_ref()
    }

    /// The resting bar goes away.
    pub(super) fn put_away(&mut self) {
        self.desk.resting = None;
        self.desk.rested = false;
        crate::macos::step_back(self.in_sight());
    }

    pub(super) fn plan(&mut self, change: impl FnOnce(&mut Plan)) {
        self.remember(|s| change(&mut s.plan));
        if let Now::Picking(picking) = &self.now {
            picking.selector.adopt(self.settings.plan);
        }
    }

    pub(super) fn offered(&self) -> Option<&Offer> {
        self.desk.news.as_ref()?.1.as_ref()
    }

    /// Something new begins.
    pub(super) fn clear_news(&mut self) {
        self.desk.news = None;
        self.desk.done = None;
    }

    /// Start choosing.
    pub(super) fn choose(&mut self, change: impl FnOnce(&mut Plan)) -> Result<()> {
        if !matches!(self.now, Now::Home) {
            return Ok(());
        }
        self.end_welcome();
        self.plan(change);
        self.clear_news();
        self.desk.peek = Some(Instant::now() + PEEK);
        self.pick()
    }

    /// Short news. The words in quotes are someone else's.
    pub(super) fn tell(&mut self, icon: Icon, text: &str, quote: &str, offer: Option<Offer>) {
        let (items, time) = news::line(icon, text, quote, offer.as_ref());
        self.desk.news = None;
        let size = self.enlarged();
        if let Some(bar) = self.the_bar(size) {
            let toast = Toast::show(&items, time, size, bar.frame(), &bar.inbox);
            self.desk.news = toast.map(|t| (t, offer));
        }
    }

    fn the_bar(&mut self, size: f64) -> Option<&crate::macos::bar::Bar> {
        if self.desk.bar.as_ref().is_some_and(|b| b.size != size) {
            self.desk.bar = None;
        }
        if self.desk.bar.is_none() {
            self.desk.bar = crate::macos::bar::Bar::new(size, self.wake.clone());
        }
        self.desk.bar.as_ref()
    }

    /// The news still offers to bring something back.
    pub(super) fn may_undo(&self) -> bool {
        let news = self.desk.news.as_ref();
        news.is_some_and(|(_, offer)| *offer == Some(Offer::Undo))
    }

    pub(super) fn inbox(&mut self) -> Result<std::rc::Rc<Inbox>> {
        let size = self.enlarged();
        let bar = self.the_bar(size).context("No display available")?;
        Ok(bar.inbox.clone())
    }

    // ------------------------------------------------------------- showing

    /// The newest capture. The old one stays until its picture was read.
    fn sync_newest(&mut self) {
        let Some(version) = self.newest_version() else {
            self.desk.newest = None;
            return;
        };
        let same = |(v, _): &Newest| *v == version;
        if !self.desk.newest.as_ref().is_some_and(same)
            && let Some((version, picture)) = self.newest()
            && let Some(image) = crate::macos::look::picture(picture, CGSize::new(STACK.0, STACK.1))
        {
            self.desk.newest = Some((version, image));
        }
    }

    /// Whether there are captures from before, and what the newest looks like.
    fn around(&self) -> Around {
        let newest = self.desk.newest.as_ref().map(|(_, image)| image.clone());
        Around {
            past: self.has_recents().then_some(newest),
            more: false,
            floats: true,
        }
    }

    fn bar_view(&self) -> Option<View> {
        if matches!(self.now, Now::Home | Now::Review(_)) && self.reel.is_some() {
            return self.reel_view();
        }
        let peek = self.desk.peek.is_some_and(|until| until > Instant::now());
        let watch = if peek { Mood::Watch } else { Mood::Away };
        let avoid = self.now.shot().and_then(|shot| shot.at());
        let cancel = || Item::Part(part(Press::Step, Face::Bare, None, "Cancel", ""));
        Some(match &self.now {
            Now::Home => return self.home_view(watch),
            Now::Picking(picking) => {
                let selector = &picking.selector;
                let (phase, last) = (selector.phase(), selector.remembers());
                let plan = self.settings.plan;
                let set = phase == Phase::Set;
                View {
                    hint: if let Some((why, _)) = picking.answer {
                        why.hint()
                    } else if selector.typing() {
                        sizing()
                    } else {
                        hints(plan, phase, true, last, self.desk.explaining)
                    },
                    avoid: selector.spot().filter(|_| set),
                    mood: if set && plan.film { Mood::Watch } else { watch },
                    above: true,
                    aside: phase == Phase::Drag,
                    ..View::new(Name::Pick, choices(plan, Some(phase), self.around()))
                }
            }
            Now::Counting(counting) => View {
                avoid,
                mood: if counting.plan.film {
                    Mood::Watch
                } else {
                    Mood::Away
                },
                above: true,
                ..View::new(
                    Name::Count,
                    vec![
                        Item::Words("Get ready".into()),
                        Item::Part(part(Press::Now, Face::Plain, None, "Start Now", "")),
                        cancel(),
                    ],
                )
            },
            Now::Asking(_) => View {
                avoid,
                ..View::new(
                    Name::Count,
                    vec![
                        Item::Words("Waiting for your answer to macOS".into()),
                        cancel(),
                    ],
                )
            },
            Now::Recording(live) => return Some(self.live_view(live)),
            Now::Scrolling(scroll) => {
                let keys = self.stop_keys();
                View {
                    hint: vec![scroll.hint()],
                    avoid,
                    mood: watch,
                    warn: scroll.strayed(),
                    ..View::new(Name::Scroll, scroll.items(keys.as_deref()))
                }
            }
            Now::Recovering(now) => {
                View::new(Name::Count, recovering(now.again, now.job.percent()))
            }
            Now::Opening(_)
            | Now::Waiting(_)
            | Now::Selecting(_)
            | Now::Shooting(_)
            | Now::Finishing(_)
            | Now::Review(_) => return None,
        })
    }

    fn home_view(&self, watch: Mood) -> Option<View> {
        if let Some((time, done)) = self.reading().filter(|(time, _)| *time >= SLOW[0]) {
            let mut items = vec![Item::Words("Reading text…".into())];
            if done > 0 {
                items.push(Item::Size(format!("{done}%")));
            }
            items.push(Item::Part(part(
                Press::Step,
                Face::Bare,
                None,
                "Cancel",
                "",
            )));
            let once = Hint::Say("macOS prepares this once. It can take half a minute.");
            return Some(View {
                hint: if time >= SLOW[1] && done == 0 {
                    vec![once]
                } else {
                    vec![]
                },
                ..View::new(Name::Count, items)
            });
        }
        if let Some(done) = &self.desk.done {
            return Some(View {
                avoid: Some(done.at),
                mood: Mood::Happy,
                ..View::new(
                    Name::Done,
                    vec![
                        Item::Icon(Icon::Check, Shade::AccentInk),
                        Item::Words(format!("Recorded {}", done.length)),
                    ],
                )
            });
        }
        self.desk.resting.map(|rest| View {
            mood: watch,
            keyed: rest == Rest::Asked,
            ..View::new(Name::Rest, choices(self.settings.plan, None, self.around()))
        })
    }

    fn live_view(&self, live: &Live) -> View {
        let (avoid, paused) = (live.shot.at(), live.clock.paused());
        if live.asking.is_some() {
            return View {
                avoid,
                mood: Mood::Nap,
                keyed: true,
                ..View::new(Name::Ask, question(live))
            };
        }
        let noting = live.note.is_some();
        View {
            hint: steer::hint(live, live.shot.hidden.len()),
            avoid,
            mood: if paused { Mood::Nap } else { Mood::Live },
            keyed: live.drawing && !noting,
            ..View::new(Name::Live, self.running(live))
        }
    }

    /// Bring the bar up to date. Returns when it changes by itself.
    pub(super) fn sync_bar(&mut self) -> Option<Duration> {
        let now = Instant::now();
        self.desk.peek = self.desk.peek.filter(|t| *t > now);
        let mut answered = None;
        if let Now::Picking(picking) = &mut self.now {
            picking.answer = picking.answer.filter(|(_, until)| *until > now);
            answered = picking.answer.map(|(_, until)| until);
        }
        if self.desk.done.take_if(|done| done.until <= now).is_some() {
            self.put_away();
        }
        let news = self.desk.news.as_ref().map(|(t, _)| t.left());
        if news == Some(None) {
            self.desk.news = None;
        }
        // Between a choice and its first picture the bar stays as it is, and
        // from Stop until the recording is complete.
        let stays = matches!(
            self.now,
            Now::Opening(_) | Now::Waiting(_) | Now::Finishing(_)
        );
        if !stays {
            self.sync_newest();
            let mut view = self.bar_view();
            if !self.settings.capybara
                && let Some(view) = &mut view
            {
                view.mood = Mood::Away;
            }
            if view.is_some() || self.desk.bar.is_some() {
                let size = self.enlarged();
                if let Some(bar) = self.the_bar(size) {
                    bar.sync(view);
                }
                if let Some((news, _)) = &self.desk.news {
                    news.follow(self.bar_frame());
                }
                if let Now::Picking(picking) = &self.now {
                    let over = |bar: CGRect| {
                        let tall = bar.size.height + HINT * size;
                        CGRect::new(bar.origin, CGSize::new(bar.size.width, tall))
                    };
                    picking.selector.clear(self.bar_frame().map(over));
                }
            }
        }
        let left = |t: Instant| t.saturating_duration_since(now) + Duration::from_millis(1);
        let reading = self.reading().map_or(SLOW[1], |r| r.0);
        let told = self.now.live().map(|live| live.told);
        [
            SLOW.iter().find(|t| **t > reading).map(|t| *t - reading),
            self.desk.peek.map(left),
            answered.map(left),
            told.filter(|t| *t > now).map(left),
            self.desk.done.as_ref().map(|done| left(done.until)),
            news.flatten(),
        ]
        .into_iter()
        .flatten()
        .min()
    }

    pub(super) fn show_levels(&self) {
        let Some(live) = self.now.live() else {
            return;
        };
        if let Some(bar) = &self.desk.bar {
            bar.levels(live.heard());
        }
    }

    /// A button on the bar, to open a menu from.
    pub(super) fn bar_button(
        &self,
        press: Press,
    ) -> Option<objc2::rc::Retained<objc2_app_kit::NSView>> {
        self.desk.bar.as_ref()?.button(press)
    }

    pub(super) fn bar_frame(&self) -> Option<objc2_core_foundation::CGRect> {
        self.desk.bar.as_ref()?.frame()
    }

    /// The bar still has something to say about the last capture.
    pub(super) fn capture_shows(&self) -> bool {
        self.desk.done.is_some() || self.reel.is_some()
    }

    pub(super) fn recorded(&mut self, length: String, at: CGRect) {
        let until = Instant::now() + DONE;
        self.desk.done = Some(Done { length, at, until });
    }

    // ------------------------------------------------------------- pressing

    pub(super) fn poll_bar(&mut self) {
        while let Some(press) = self.desk.bar.as_ref().and_then(|b| b.inbox.next()) {
            if let Err(e) = self.press(press) {
                self.stumble(e);
            }
        }
    }

    fn press(&mut self, press: Press) -> Result<()> {
        let film = self.settings.plan.film;
        self.desk.explaining = None;
        // Someone uses the bar and it stays, so its letters work from now on.
        if let Some(rest) = &mut self.desk.resting
            && matches!(press, Press::Film(_) | Press::Swap | Press::Flip(_))
        {
            *rest = Rest::Asked;
        }
        match (press, &self.now) {
            (Press::News, _) => {
                let offer = self.desk.news.take().and_then(|(_, offer)| offer);
                if let Some(offer) = offer {
                    self.take_up(offer)?;
                }
            }
            (Press::Closed, now) => {
                if let Some(bar) = &self.desk.bar {
                    bar.menu_closed();
                }
                if let Now::Picking(picking) = now {
                    picking.selector.listen();
                }
                self.reel_listens();
            }
            (_, Now::Picking(_)) => self.pick_press(press)?,
            (Press::Film(film), Now::Home) => self.plan(|p| p.film(film)),
            (Press::Swap, Now::Home) => self.plan(|p| p.film(!film)),
            (Press::Aim(aim), Now::Home) if !(film && aim.still()) => {
                if !self.screen_refused() {
                    self.choose(|p| p.aim(aim))?;
                }
            }
            (Press::Flip(extra), Now::Home) if film => self.plan(|p| p.flip(extra)),
            (Press::Delay, Now::Home) => self.choose_delay(),
            (Press::Wait(wait), Now::Home) => self.plan(|p| p.delay = wait),
            (Press::Shots, Now::Home | Now::Review(_)) => self.open_reel(),
            (_, Now::Home | Now::Review(_)) if self.reel.is_some() => self.reel_press(press)?,
            (Press::Step, Now::Home) if self.reading.is_some() => {
                self.end_tools();
            }
            (Press::Now, Now::Counting(_)) => {
                if let Now::Counting(counting) = &mut self.now {
                    counting.hurry();
                }
            }
            (Press::Step, Now::Counting(_)) => self.choose_again()?,
            (Press::Step, Now::Asking(_)) => self.home(),
            (Press::Step, Now::Recovering(_)) => self.close(Leave::Editor),
            (Press::Away, Now::Home) => self.put_away(),
            (Press::Away, Now::Counting(_) | Now::Scrolling(_)) => {
                self.home();
                self.put_away();
            }
            (_, Now::Recording(_)) => self.steer(press)?,
            (Press::Roll, Now::Scrolling(_)) => self.act(AutoScroll),
            (Press::Finish, Now::Scrolling(_)) => self.act(Stop),
            // All of them by name. A new one doesn't compile until it is
            // here or has something to do.
            (
                Press::Shots
                | Press::Film(_)
                | Press::Swap
                | Press::Aim(_)
                | Press::Flip(_)
                | Press::Delay
                | Press::Wait(_)
                | Press::Go
                | Press::Hide
                | Press::Color(_)
                | Press::Elsewhere
                | Press::Step
                | Press::Away
                | Press::Now
                | Press::Pause
                | Press::Mark
                | Press::Draw
                | Press::Again
                | Press::Discard
                | Press::Keep
                | Press::Stop
                | Press::Roll
                | Press::Finish
                | Press::Card(_)
                | Press::On(..)
                | Press::Empty
                | Press::Page(_)
                | Press::Choose(_)
                | Press::Grab(_)
                | Press::Lift(_)
                | Press::Turn(_)
                | Press::Find
                | Press::Typed
                | Press::Left,
                now,
            ) => {
                if cfg!(debug_assertions) {
                    note!("{press:?} does nothing now: {:?}", now.stage());
                }
            }
        }
        self.window.request_redraw();
        Ok(())
    }

    /// Someone uses the bar while they choose, or a key that does the same.
    fn pick_press(&mut self, press: Press) -> Result<()> {
        let film = self.settings.plan.film;
        match press {
            Press::Film(film) => self.plan(|p| p.film(film)),
            Press::Swap => self.plan(|p| p.film(!film)),
            Press::Aim(aim) => self.plan(|p| p.aim(aim)),
            Press::Flip(extra) if film => {
                self.plan(|p| p.flip(extra));
                if extra == Extra::Keys
                    && self.settings.plan.keys
                    && let Now::Picking(picking) = &self.now
                {
                    self.desk.explaining = Some(picking.selector.phase());
                }
            }
            // The letters of a recording, while it is a picture.
            Press::Flip(_) => {}
            Press::Delay => self.choose_delay(),
            Press::Wait(wait) => self.plan(|p| p.delay = wait),
            Press::Hide => {
                if let Now::Picking(picking) = &mut self.now {
                    picking.hide();
                }
            }
            Press::Color(color) => self.overwrite()?.set_text(format!("#{color:06X}"))?,
            Press::Go => {
                if let Now::Picking(picking) = &self.now {
                    picking.selector.go();
                }
            }
            // Back to where someone started.
            Press::Step => {
                self.home();
                if std::mem::take(&mut self.desk.rested) {
                    self.rest();
                } else {
                    self.put_away();
                }
            }
            Press::Away => {
                self.home();
                self.put_away();
            }
            Press::Shots => {
                self.home();
                // Closing them leads back to the bar if it was there before.
                let rested = std::mem::take(&mut self.desk.rested);
                self.desk.resting = rested.then_some(Rest::Asked);
                self.open_reel();
            }
            // The bar shows none of them now.
            Press::Closed
            | Press::Elsewhere
            | Press::Now
            | Press::Pause
            | Press::Mark
            | Press::Draw
            | Press::Again
            | Press::Discard
            | Press::Keep
            | Press::Stop
            | Press::Roll
            | Press::Finish
            | Press::News
            | Press::Card(_)
            | Press::On(..)
            | Press::Empty
            | Press::Page(_)
            | Press::Choose(_)
            | Press::Grab(_)
            | Press::Lift(_)
            | Press::Turn(_)
            | Press::Find
            | Press::Typed
            | Press::Left => {
                if cfg!(debug_assertions) {
                    note!("{press:?} does nothing while choosing");
                }
            }
        }
        Ok(())
    }

    /// Asked for with a key. A click opens the menu by itself.
    fn choose_delay(&mut self) {
        if let Some(bar) = &self.desk.bar
            && let Some(button) = bar.button(Press::Delay)
        {
            menu::open(&button, &delays(self.settings.plan.delay), &bar.inbox);
        }
    }
}

impl App {
    /// The resting bar makes way for whatever comes next.
    pub(super) fn desk_leaves_home(&mut self) {
        self.desk.resting = None;
        self.desk.done = None;
        self.reel = None;
    }
}
