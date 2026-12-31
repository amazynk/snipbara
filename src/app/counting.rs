//! A capture that starts when the time is up, on Linux. There is time to open
//! a menu or to point at something. The screen is live until then, and the
//! picture is taken from what is on it at the end.
use super::{
    corner::menu::{Menu, Said},
    floating::{Drawn, Panel},
    *,
};
use crate::{
    bar::{Face, Item, Press, Rest, delays, part},
    capture::Area,
    draw::{Rect, rect},
    icons::Icon,
    linux::{
        float::Beside,
        veil::{Unseen, Veil},
    },
    plan::Plan,
};
use capture::Shot;
use snipbara_engine::errors::Note;

/// How long the desktop needs until something that went is really gone.
const LEAVING: Duration = Duration::from_millis(150);

pub(super) struct Counting {
    until: Instant,
    long: Duration,
    session: Session,
    /// In case the screen has nothing newer.
    frame: Frame,
    area: Area,
    pub shot: Shot,
    /// What comes afterwards. The settings may say something else by then.
    pub plan: Plan,
    end: End,
}

/// What happens once the time is up.
#[derive(Clone, Copy, PartialEq, Eq)]
enum End {
    Later,
    /// What counted down has to be gone first.
    Clearing(Instant),
    /// The screen of now is on its way.
    Looking(Instant),
}

impl Counting {
    pub fn left(&self) -> Duration {
        self.until.saturating_duration_since(Instant::now())
    }

    /// Nothing looks at the screen yet.
    pub fn runs(&self) -> bool {
        self.end == End::Later
    }
}

/// What the bar says meanwhile.
pub(super) fn waiting() -> Vec<Item> {
    vec![
        Item::Words("Get ready".into()),
        Item::Part(part(Press::Now, Face::Plain, None, "Start Now", "")),
        Item::Part(part(
            Press::Step,
            Face::Round,
            Some(Icon::Close),
            "",
            "Cancel",
        )),
    ]
}

impl App {
    /// Begin to count.
    #[expect(clippy::unnecessary_wraps, reason = "On a Mac this can fail")]
    pub(super) fn wait(
        &mut self,
        shot: Shot,
        session: Session,
        frame: Frame,
        area: Area,
        plan: Plan,
    ) -> Result<()> {
        let long = Duration::from_secs(plan.delay);
        self.go(Now::Counting(Box::new(Counting {
            until: Instant::now() + long,
            long,
            session,
            frame,
            area,
            shot,
            plan,
            end: End::Later,
        })));
        Ok(())
    }

    pub(super) fn press_count(&mut self, press: Press) -> Result<()> {
        match press {
            Press::Now => {
                if let Now::Counting(counting) = &mut self.now {
                    counting.until = Instant::now();
                }
            }
            // Back to where someone chose it.
            Press::Step => {
                self.home();
                return self.select(false);
            }
            Press::Away => self.home(),
            Press::Film(_)
            | Press::Swap
            | Press::Aim(_)
            | Press::Size
            | Press::Hide
            | Press::Color(_)
            | Press::Elsewhere
            | Press::Flip(_)
            | Press::Delay
            | Press::Wait(_)
            | Press::Closed
            | Press::Go
            | Press::Shots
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
            | Press::Left => {}
        }
        Ok(())
    }

    /// Count on, and start once the time is up. Returns when to look again.
    pub(super) fn sync_count(&mut self) -> Result<Option<Duration>> {
        let Now::Counting(counting) = &mut self.now else {
            self.floating.count = None;
            return Ok(None);
        };
        let film = counting.plan.film;
        let floating = &mut self.floating;
        let now = Instant::now();
        match counting.end {
            End::Later if !counting.left().is_zero() => {
                let wait = self.show_count()?;
                return Ok(Some(wait));
            }
            End::Later => {
                floating.count = None;
                // The bar stays where the desktop hides it.
                let hides = floating.veil.as_ref().is_some_and(|veil| !veil.never());
                if !hides {
                    floating.strip = None;
                }
                counting.end = End::Clearing(now + if hides { Duration::ZERO } else { LEAVING });
            }
            End::Clearing(until) if until > now => return Ok(Some(until - now)),
            End::Clearing(_) if !film => {
                counting.session.renew();
                counting.end = End::Looking(now);
            }
            End::Clearing(_) => return self.time_is_up().map(|()| None),
            End::Looking(since) => match counting.session.latest()? {
                Some(frame) => {
                    counting.frame = frame;
                    return self.time_is_up().map(|()| None);
                }
                None if since.elapsed() > Duration::from_secs(2) => {
                    note!("The screen shows nothing new");
                    return self.time_is_up().map(|()| None);
                }
                None => return Ok(Some(Duration::from_millis(15))),
            },
        }
        Ok(Some(Duration::ZERO))
    }

    fn time_is_up(&mut self) -> Result<()> {
        let Some(counting) = take!(self, Counting) else {
            return Ok(());
        };
        let Counting {
            session,
            frame,
            area,
            shot,
            plan,
            ..
        } = *counting;
        self.start(shot, session, frame, area, plan)
    }

    /// The number in the middle of what comes.
    fn show_count(&mut self) -> Result<Duration> {
        let second = Duration::from_millis(250);
        let k = self.enlarged() as f32;
        let Now::Counting(counting) = &self.now else {
            return Ok(second);
        };
        let floating = &mut self.floating;
        let Some(Some(floats)) = &mut floating.floats else {
            return Ok(second);
        };
        let panel = match &mut floating.count {
            Some(panel) => panel,
            None => {
                let spot = counting.shot.spot;
                let screen = floats.screen(spot.and_then(|s| s.screen));
                let screen = screen.context("No screen")?;
                let all = rect(0., 0., screen.w, screen.h);
                let (x, y) = spot.and_then(|s| s.at).unwrap_or(all).mid();
                let side = (crate::ui::COUNT * k).round();
                let place = rect(
                    (x - side / 2.).round().clamp(0., screen.w - side),
                    (y - side / 2.).round().clamp(0., screen.h - side),
                    side,
                    side,
                );
                let float = floats.open(screen, place, false)?;
                let panel = Panel::new(float, k, floating.veil.as_ref());
                floating.count.insert(panel)
            }
        };
        let heard = panel.listen(floats);
        anyhow::ensure!(!heard.closed(), "The desktop has closed it");
        if let Some(early) = panel.early() {
            return Ok(early);
        }
        let (left, long) = (counting.left().as_secs_f64(), counting.long.as_secs_f64());
        panel.draw(&mut self.canvas, floats, |c, ui| {
            // Nothing takes a picture until it is gone.
            ui.countdown(c, left, long, &Unseen::unwatched());
            Drawn {
                // Clicks go to what is below.
                body: vec![Rect::default()],
                moves: true,
            }
        })?;
        Ok(Duration::from_millis(100))
    }

    // ----------------------------------------------------- how long to wait

    /// Whether something can count here.
    pub(super) fn waits(&self) -> bool {
        self.floating.floats()
    }

    /// Open the list beside its button on the bar.
    pub(super) fn choose_delay(&mut self) -> Result<()> {
        let entries = delays(self.settings.plan.delay);
        let floating = &mut self.floating;
        let Some(Some(floats)) = &floating.floats else {
            return Ok(());
        };
        let (panel, ui) = match (&floating.choice, &floating.rest) {
            // It has lent its buttons to the app for as long as it is asked.
            (Some(choice), _) => (&choice.panel, &self.controls),
            (None, Some(rest)) => (&rest.panel, &rest.panel.ui),
            (None, None) => return Ok(()),
        };
        let part = ui.place_of(Action::Bar(Press::Delay));
        let part = part.context("The bar has no button for that")?;
        let veil: Option<&Veil> = floating.veil.as_ref();
        let menu = Menu::new(
            floats,
            veil,
            &self.canvas,
            panel,
            entries,
            Beside::Part(part),
        )?;
        floating.delays = Some(menu);
        Ok(())
    }

    /// A key goes to the next one, because it shows right on the button.
    pub(super) fn next_delay(&mut self) {
        self.plan(|p| p.delay = Plan::after(p.delay));
        self.freshen_choice();
    }

    pub(super) fn sync_delays(&mut self) {
        let floating = &mut self.floating;
        // It belongs to a bar, so it goes with that.
        if floating.choice.is_none() && floating.rest.is_none() {
            floating.delays = None;
        }
        let (Some(Some(floats)), Some(menu)) = (&mut floating.floats, &mut floating.delays) else {
            return;
        };
        let proof = Unseen::unwatched();
        let said = menu.show(&mut self.canvas, floats, Some(&proof));
        match said.or_note("No list of delays") {
            Some(Said::Nothing) => {}
            Some(Said::Chose(Press::Wait(wait))) => {
                self.floating.delays = None;
                self.plan(|p| p.delay = wait);
                self.freshen_choice();
                (self.wake)();
            }
            Some(Said::Chose(_) | Said::Never) | None => {
                self.floating.delays = None;
                (self.wake)();
            }
        }
        if self.floating.resting == Some(Rest::Back) {
            self.floating.resting = Some(Rest::Asked);
        }
    }
}
