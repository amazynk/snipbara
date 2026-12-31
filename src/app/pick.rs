//! On-screen selection on the Mac, from the shortcut to the first frame of a
//! recording. Nothing here activates Snipbara.
use super::*;
use crate::bar::{Phase, Unhidden};
use crate::{
    analysis,
    capture::Area,
    macos::{
        Target,
        bubble::Bubble,
        countdown::Countdown,
        frame::{Flash, Tone},
        select::{Picked, Selector},
    },
    plan::{Aim, Plan},
};
use capture::{Shot, Spot, Waiting};
use objc2_core_foundation::CGRect;
use record::Begin;

pub(super) struct Picking {
    pub selector: Selector,
    /// The camera, once there is an area to show it in.
    bubble: Option<Bubble>,
    /// Why the last window could not be hidden, for as long as the bar says it.
    pub answer: Option<(Unhidden, Instant)>,
}

/// A capture that starts when the time is up.
pub(super) struct Counting {
    until: Instant,
    panel: Countdown,
    session: Session,
    /// In case nothing on the screen changes until then.
    frame: Frame,
    area: Area,
    pub plan: Plan,
    pub shot: Shot,
}

impl Counting {
    /// Don't wait any longer.
    pub fn hurry(&mut self) {
        self.until = Instant::now();
    }
}

impl Picking {
    /// The key for that always does something, or people think that it is
    /// broken.
    pub fn hide(&mut self) {
        let why = self.selector.hide().err();
        self.answer = why.map(|why| (why, Instant::now() + Unhidden::SAID));
    }

    /// Show the camera in the selected area. It stays on while someone draws
    /// another one.
    fn show_bubble(&mut self, on: bool, area: Option<CGRect>) {
        use snipbara_engine::{camera, microphone::Access};
        match (area, &self.bubble) {
            _ if !on => self.bubble = None,
            (Some(area), Some(bubble)) => bubble.follow(area),
            // The question for permission would open behind the overlay. It
            // comes before the recording starts.
            (Some(area), None) if camera::access() == Access::Granted => {
                self.bubble = Bubble::show(area).ok();
            }
            _ => {}
        }
    }
}

impl App {
    pub(super) fn pick(&mut self) -> Result<()> {
        self.desk.rested |= self.desk.resting.is_some();
        // The app someone wants to show should look like it is in use.
        crate::macos::step_back(false);
        let inbox = self.inbox()?;
        let selector = Selector::open(
            &self.window,
            self.settings.plan,
            self.rate,
            self.settings.area,
            self.settings.adjust,
            self.settings.omit,
            self.enlarged(),
            inbox,
            &self.wake,
        )?;
        self.go(Now::Picking(Box::new(Picking {
            selector,
            bubble: None,
            answer: None,
        })));
        Ok(())
    }

    /// Go back from the countdown to what was chosen.
    pub(super) fn choose_again(&mut self) -> Result<()> {
        let Some(counting) = take!(self, Counting) else {
            return Ok(());
        };
        let (at, hidden) = (counting.shot.at(), counting.shot.hidden.clone());
        // It is on the screen that comes next.
        drop(counting);
        self.pick()?;
        if let (Some(at), Now::Picking(picking)) = (at, &self.now) {
            picking.selector.put(at, hidden);
        }
        Ok(())
    }

    /// The app from before is in front again, and macOS gave it the keyboard
    /// too. That can be after the selection opened over the editor.
    pub(super) fn keep_keys(&self) {
        if let Now::Picking(picking) = &self.now {
            picking.selector.listen();
        }
    }

    pub(super) fn poll_pick(&mut self) {
        let Now::Picking(picking) = &mut self.now else {
            return;
        };
        let selector = &mut picking.selector;
        let picked = selector.poll();
        let (phase, aim, spot) = (selector.phase(), selector.aim(), selector.spot());
        if phase != Phase::Drag && aim != self.settings.plan.aim {
            // A drag selected an area where a click would have taken a window.
            self.remember(|s| s.plan.aim(aim));
        }
        let picked = match picked {
            Ok(None) => {
                let plan = self.settings.plan;
                if let Now::Picking(picking) = &mut self.now {
                    let area = spot.filter(|_| phase == Phase::Set);
                    picking.show_bubble(plan.film && plan.camera, area);
                }
                return;
            }
            Ok(Some(picked)) => picked,
            Err(e) => return self.call_off(e),
        };
        let bubble = take!(self, Picking).and_then(|p| p.bubble);
        if let Err(e) = self.picked(picked, bubble) {
            self.call_off(e);
        }
    }

    fn picked(&mut self, picked: Picked, bubble: Option<Bubble>) -> Result<()> {
        let plan = self.settings.plan;
        match picked {
            Picked::Window { target, at } => {
                let mut shot = Shot::new(Source::Window(target), self.rate);
                (shot.spot, shot.bubble) = (Some(Spot { at, .. }), bubble);
                self.start_window(target, shot, plan)
            }
            Picked::Area {
                source,
                session,
                frame,
                area,
                on,
                at,
                hidden,
            } => {
                let mut shot = Shot::new(source, self.rate);
                shot.hidden = hidden;
                (shot.spot, shot.bubble) = (Some(Spot { at, on }), bubble);
                if let Some(t) = &mut shot.target {
                    (t.full, t.crop) = (frame.rect(), area);
                }
                if plan.aim == Aim::Area
                    && let Some(id) = shot.target.and_then(Target::display)
                {
                    self.chose(id, area);
                }
                self.start(shot, session, frame, area, plan)
            }
        }
    }

    fn start_window(
        &mut self,
        window: crate::capture::Window,
        shot: Shot,
        plan: Plan,
    ) -> Result<()> {
        let session = if plan.film {
            self.session(shot.source, shot.rate)?
        } else {
            Session::still(window)?
        };
        self.wait_for(Waiting {
            session,
            shot,
            armed: Some((plan, None)),
        });
        Ok(())
    }

    /// The last area once more, without choosing it. If there is none, or its
    /// display is gone, it is a normal choice.
    pub(super) fn same_area(&mut self) -> Result<()> {
        self.knows(crate::tips::Tip::Again);
        let last = self.settings.area.and_then(|(id, area)| {
            let (display, at) = crate::macos::select::whereabouts(&self.window, id, area)?;
            Some((Source::Display(display), area, at))
        });
        let Some((source, area, at)) = last else {
            return self.choose(|p| p.aim(Aim::Area));
        };
        self.clear_news();
        self.desk.rested |= self.desk.resting.is_some();
        crate::macos::step_back(false);
        let session = self.session(source, self.rate)?;
        let mut shot = Shot::new(source, self.rate);
        shot.spot = Some(Spot { at, .. });
        let plan = Plan {
            aim: Aim::Area,
            ..self.settings.plan
        };
        self.wait_for(Waiting {
            session,
            shot,
            armed: Some((plan, Some(area))),
        });
        Ok(())
    }

    /// The choice is made, so this is what happens with it.
    pub(super) fn start(
        &mut self,
        mut shot: Shot,
        session: Session,
        frame: Frame,
        area: Area,
        plan: Plan,
    ) -> Result<()> {
        // Scrolling waits for the user anyway.
        if plan.delay != 0 && plan.aim != Aim::Scroll {
            return self.wait(shot, session, frame, area, plan);
        }
        if plan.film {
            (shot.audio, shot.keys, shot.film) = (plan.audio, plan.keys, plan.camera);
            return self.record_area(Begin {
                shot,
                session,
                area,
            });
        }
        shot.bubble = None;
        match plan.aim {
            Aim::Scroll => {
                let on = shot.spot.and_then(|spot| spot.on);
                let begin = Begin {
                    shot,
                    session,
                    area,
                };
                self.scroll_area(begin, on)?;
            }
            Aim::Text => {
                drop((shot, session));
                self.home();
                self.read_text(analysis::copy_region(frame, area, self.wake.clone()));
            }
            Aim::Area | Aim::Window | Aim::Screen => {
                drop(session);
                let round = if shot.is_window() { 16. } else { 0. };
                self.desk.flash = shot.at().and_then(|at| Flash::show(at, round));
                self.still(shot, frame, area);
            }
        }
        Ok(())
    }

    pub(super) fn wait(
        &mut self,
        mut shot: Shot,
        session: Session,
        frame: Frame,
        area: Area,
        plan: Plan,
    ) -> Result<()> {
        let around = shot.at().or_else(crate::macos::main_screen);
        let around = around.context("No display available")?;
        let panel = Countdown::show(around, plan.delay, self.enlarged())?;
        shot.bracket(Tone::Waiting);
        self.go(Now::Counting(Box::new(Counting {
            until: Instant::now() + Duration::from_secs(plan.delay),
            panel,
            session,
            frame,
            area,
            plan: Plan { delay: 0, ..plan },
            shot,
        })));
        Ok(())
    }

    /// Returns when the next second begins.
    pub(super) fn poll_wait(&mut self) -> Option<Duration> {
        let Now::Counting(counting) = &self.now else {
            return None;
        };
        let left = counting.until.saturating_duration_since(Instant::now());
        if !left.is_zero() {
            // At least one, however little is left.
            let seconds = left.as_nanos().div_ceil(1_000_000_000) as u64;
            counting.panel.say(seconds);
            return Some(left - Duration::from_secs(seconds - 1));
        }
        let counting = take!(self, Counting)?;
        if let Err(e) = self.time_is_up(*counting) {
            self.call_off(e);
        }
        None
    }

    fn time_is_up(&mut self, counting: Counting) -> Result<()> {
        let Counting {
            panel,
            session,
            frame,
            area,
            plan,
            mut shot,
            ..
        } = counting;
        drop(panel);
        // The picture from before the wait is too old.
        if !plan.film
            && let Source::Window(window) = shot.source
        {
            drop(session);
            return self.start_window(window, shot, plan);
        }
        let frame = session.now()?.unwrap_or(frame);
        // A window can have another size by now.
        let window = shot.is_window();
        let area = if window { frame.rect() } else { area };
        if window && let Some(t) = &mut shot.target {
            (t.full, t.crop) = (area, area);
        }
        self.start(shot, session, frame, area, plan)
    }

    /// The window comes back in the middle of its display.
    pub(super) fn window_middle(&self) -> Option<(i32, i32)> {
        let at = self.window.outer_position().ok()?;
        let size = self.window.outer_size();
        Some((at.x + size.width as i32 / 2, at.y + size.height as i32 / 2))
    }

    /// Around this place, or in the middle of the screen. All of it stays on
    /// that screen.
    pub(super) fn place_window(&self, middle: Option<(i32, i32)>) {
        let Some(m) = self.window.current_monitor() else {
            return;
        };
        let (area, size) = (m.size(), self.window.outer_size());
        let origin = m.position();
        let start = |from: i32, room: u32, len: u32, middle: Option<i32>| {
            let last = room.saturating_sub(len) as i32;
            let at = middle.map_or(last / 2, |middle| middle - len as i32 / 2 - from);
            from + at.clamp(0, last)
        };
        self.window
            .set_outer_position(winit::dpi::PhysicalPosition::new(
                start(origin.x, area.width, size.width, middle.map(|m| m.0)),
                start(origin.y, area.height, size.height, middle.map(|m| m.1)),
            ));
    }
}
