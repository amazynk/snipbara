//! What happened before anyone pressed Record. Whoever turns this on has the
//! screen recorded all the time, without sound, and all of it is deleted again.
//! One key turns the last minute into an ordinary recording.
use super::{capture::Spot, news::Offer, *};
use crate::icons::Icon;
use std::collections::VecDeque;

/// So much of it someone gets.
pub(super) const REACH: Duration = Duration::from_mins(1);
/// After this the next one takes over. Whoever needs more than a minute can
/// pull the start of the recording further back.
const LONGEST: Duration = Duration::from_mins(3);
/// How long it waits before it tries again, after the screen was gone.
const REST: Duration = Duration::from_secs(10);

#[derive(Default)]
pub(super) struct Hindsight {
    /// One for every screen it can see.
    eyes: Vec<Eye>,
    rests: Option<Instant>,
    /// What was set the last time, if this isn't the first look.
    on: Option<bool>,
    /// Someone has just turned it on, so the desktop may ask for a screen.
    #[cfg(target_os = "linux")]
    asked: bool,
}

impl Hindsight {
    /// Snipbara quits. Nothing of it stays on the disk, and whatever takes too
    /// long goes with the next start.
    pub fn end(&mut self) {
        const PATIENCE: Duration = Duration::from_secs(1);
        let takes = self.eyes.drain(..).flat_map(|eye| eye.takes);
        let mut last: Vec<_> = takes.map(|take| take.recording).collect();
        for recording in &last {
            recording.command(media::Control::Cancel);
        }
        let begun = Instant::now();
        while !last.is_empty() && begun.elapsed() < PATIENCE {
            last.retain_mut(|recording| {
                !matches!(
                    recording.poll(),
                    Some(RecordingEvent::Cancelled | RecordingEvent::Finished(_))
                )
            });
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

/// One screen.
struct Eye {
    source: Source,
    /// It has no picture yet.
    next: Option<Session>,
    /// The oldest one first. It goes once the one after it is long enough.
    takes: VecDeque<Take>,
    #[cfg(target_os = "macos")]
    spot: Spot,
    /// Where it is, as far as the desktop says.
    #[cfg(target_os = "linux")]
    place: Option<(i32, i32)>,
    /// What the desktop shares, so nobody is asked again.
    #[cfg(target_os = "linux")]
    same: Option<crate::capture::Same>,
}

struct Take {
    recording: Recording,
    /// The time of its first picture.
    began: Option<Instant>,
}

/// What a screen needs, by how long its takes have been running.
#[derive(Debug, PartialEq, Eq)]
enum Step {
    Begin,
    /// The next one is long enough.
    DropOldest,
    Wait(Duration),
    /// The next one says when it has started.
    Listen,
}

fn step(ages: &[Option<Duration>]) -> Step {
    let turn = LONGEST - REACH;
    match *ages {
        [] => Step::Begin,
        [None] | [_, None, ..] => Step::Listen,
        [Some(age)] if age >= turn => Step::Begin,
        [Some(age)] => Step::Wait(turn - age),
        [_, Some(age), ..] if age >= REACH => Step::DropOldest,
        [_, Some(age), ..] => Step::Wait(REACH - age),
    }
}

impl Eye {
    fn ages(&self) -> Vec<Option<Duration>> {
        let running = self.takes.iter().map(|t| t.began.map(|at| at.elapsed()));
        running.chain(self.next.iter().map(|_| None)).collect()
    }

    /// Take in what happened. Fails if the screen is gone.
    fn listen(&mut self, wake: &media::Wake) -> Result<()> {
        if let Some(session) = &self.next
            && let Some(frame) = session.latest()?
            && let Some(session) = self.next.take()
        {
            #[cfg(target_os = "linux")]
            {
                (self.same, self.place) = (session.same(), session.place());
            }
            let (root, wake) = (recovery_root()?, wake.clone());
            self.takes.push_back(Take {
                recording: Recording::start_passing(session, frame.rect(), root, wake)?,
                began: None,
            });
        }
        for take in &mut self.takes {
            while let Some(event) = take.recording.poll() {
                match event {
                    RecordingEvent::Started(at) => take.began = Some(at),
                    RecordingEvent::Finished(result) => {
                        // Nobody has asked for it.
                        take.recording.recovery().inspect(|take| take.discard());
                        let why = result?.warning().unwrap_or("The screen is gone").to_owned();
                        anyhow::bail!(why);
                    }
                    RecordingEvent::Cancelled => anyhow::bail!("The screen is gone"),
                    RecordingEvent::AudioOffline(_) | RecordingEvent::Preview(_) => {}
                }
            }
        }
        Ok(())
    }
}

impl App {
    /// A recording needs the encoder for itself, and has all of it anyway.
    fn looks_back(&self) -> bool {
        self.settings.hindsight
            && match &self.now {
                Now::Home
                | Now::Opening(_)
                | Now::Selecting(_)
                | Now::Shooting(_)
                | Now::Review(_) => true,
                #[cfg(target_os = "macos")]
                Now::Picking(_) => true,
                #[cfg(target_os = "linux")]
                Now::Choosing(_) => true,
                // Whatever comes next may be a recording.
                Now::Waiting(_) => !self.hindsight.eyes.is_empty(),
                Now::Counting(_) => !self.hindsight.eyes.is_empty(),
                #[cfg(target_os = "macos")]
                Now::Asking(_) => false,
                Now::Scrolling(_) | Now::Recovering(_) | Now::Recording(_) | Now::Finishing(_) => {
                    false
                }
            }
    }

    /// Returns when there is something to do next.
    pub(super) fn poll_hindsight(&mut self) -> Option<Duration> {
        let on = self.settings.hindsight;
        let before = self.hindsight.on.replace(on);
        if before != Some(on) {
            self.hindsight.rests = None;
            // Its shortcut is only taken while there is something to keep.
            self.sync_shortcuts(false);
            // The settings may be open and show it.
            self.window.request_redraw();
            #[cfg(target_os = "macos")]
            {
                self.menus.remembers(on);
                self.refresh_settings(None);
            }
            // Snipbara may start on its own. Nobody expects a question then.
            #[cfg(target_os = "linux")]
            {
                self.hindsight.asked = on && before.is_some();
            }
        }
        if !self.looks_back() {
            self.hindsight.eyes.clear();
            return None;
        }
        if let Some(until) = self.hindsight.rests {
            let left = until.saturating_duration_since(Instant::now());
            if !left.is_zero() {
                return Some(left);
            }
            self.hindsight.rests = None;
        }
        match self.look() {
            Ok(wait) => wait,
            Err(e) => {
                note!("Hindsight rests: {e:#}");
                self.hindsight.eyes.clear();
                let why = e.to_string();
                if [crate::capture::ENDED, crate::capture::CANCELLED].contains(&&*why) {
                    // Someone doesn't want it, and said so to the system.
                    self.remember(|s| s.hindsight = false);
                    if why == crate::capture::ENDED {
                        self.tell(
                            Icon::Past,
                            "Snipbara no longer remembers the last minute",
                            "",
                            Some(Offer::Remember),
                        );
                    }
                    return Some(Duration::ZERO);
                }
                self.hindsight.rests = Some(Instant::now() + REST);
                Some(REST)
            }
        }
    }

    fn look(&mut self) -> Result<Option<Duration>> {
        if self.hindsight.eyes.is_empty() {
            self.hindsight.eyes = self.open_eyes()?;
        }
        let mut wait = None;
        let mut eyes = std::mem::take(&mut self.hindsight.eyes);
        let result = eyes.iter_mut().try_for_each(|eye| {
            // What was allowed last is only good for one time.
            #[cfg(target_os = "linux")]
            if let Some(kept) = eye.next.as_ref().and_then(Session::kept) {
                self.remember(|s| s.screen = kept);
            }
            eye.listen(&self.wake)?;
            loop {
                match step(&eye.ages()) {
                    Step::Begin => {
                        let session = self.watch(eye)?;
                        let wake = self.wake.clone();
                        session.on_ready(move || wake());
                        eye.next = Some(session);
                    }
                    Step::DropOldest => drop(eye.takes.pop_front()),
                    Step::Wait(left) => {
                        wait = wait.into_iter().chain([left]).min();
                        return Ok(());
                    }
                    Step::Listen => return Ok(()),
                }
            }
        });
        self.hindsight.eyes = eyes;
        result.map(|()| wait)
    }

    #[cfg(target_os = "macos")]
    fn open_eyes(&self) -> Result<Vec<Eye>> {
        anyhow::ensure!(crate::macos::may_capture(), "macOS doesn’t allow it");
        let displays = crate::macos::select::displays(&self.window);
        let eye = |(display, at)| Eye {
            source: Source::Display(display),
            next: None,
            takes: VecDeque::new(),
            spot: Spot { at, .. },
        };
        Ok(displays.into_iter().map(eye).collect())
    }

    /// The desktop only gives us the screen that someone has chosen once. It
    /// must not ask for one out of nowhere.
    #[cfg(target_os = "linux")]
    fn open_eyes(&mut self) -> Result<Vec<Eye>> {
        let asked = std::mem::take(&mut self.hindsight.asked);
        if wayland() && self.settings.screen.is_none() && !asked {
            return Ok(vec![]);
        }
        Ok(vec![Eye {
            source: capture::source_for(self.pane())?,
            next: None,
            takes: VecDeque::new(),
            place: None,
            same: None,
        }])
    }

    #[cfg(target_os = "macos")]
    fn watch(&self, eye: &Eye) -> Result<Session> {
        self.session(eye.source, FrameRate::Fps30)
    }

    #[cfg(target_os = "linux")]
    fn watch(&self, eye: &Eye) -> Result<Session> {
        let (source, rate) = (eye.source, FrameRate::Fps30);
        let same = eye.same.as_ref();
        if let Some(session) = same.and_then(|same| Session::again(source, rate, same)) {
            return session;
        }
        let wish = crate::capture::Wish {
            app: Some(crate::linux::ID),
            kept: self.settings.screen.clone(),
            ask: crate::capture::Ask::Again,
        };
        Session::ask(source, rate, wish, false, || {})
    }

    /// The screen that someone is looking at.
    fn eye(&mut self) -> Option<&mut Eye> {
        let eyes = &mut self.hindsight.eyes;
        cfg_select! {
            target_os = "macos" => eyes
                .iter_mut()
                .find(|eye| crate::macos::select::points_at(eye.spot.at)),
            _ => eyes.first_mut(),
        }
    }

    /// Someone wants to keep what just happened.
    pub(super) fn keep_last(&mut self) -> Result<()> {
        if !self.settings.hindsight {
            self.tell(
                Icon::Past,
                "Snipbara can remember the last minute of your screen",
                "",
                Some(Offer::Remember),
            );
            return Ok(());
        }
        if self.eye().is_none() {
            // The display is new. Look for all of them again.
            self.hindsight.eyes.clear();
        }
        let ready = |eye: &&mut Eye| eye.takes.front().is_some_and(|take| take.began.is_some());
        let Some(eye) = self.eye().filter(ready) else {
            self.tell(
                Icon::Past,
                "Snipbara has only just begun to remember. Try again in a moment",
                "",
                None,
            );
            return Ok(());
        };
        #[cfg(target_os = "macos")]
        let spot = eye.spot;
        #[cfg(target_os = "linux")]
        let place = eye.place;
        if let Some(mut take) = eye.takes.pop_front() {
            #[cfg(target_os = "linux")]
            let spot = self.whole_screen(place);
            take.recording.rescue()?;
            self.await_last(take.recording, spot);
        }
        Ok(())
    }

    /// Someone pressed the button that offers it.
    pub(super) fn remember_last(&mut self) {
        self.remember(|s| s.hindsight = true);
        #[cfg(target_os = "macos")]
        let keys = self
            .settings
            .key(crate::settings::Global::Last)
            .map(crate::settings::label);
        #[cfg(target_os = "linux")]
        let keys = self.desktop.keys(crate::linux::Watch::Last);
        let keys = keys.unwrap_or_else(|| "Snipbara’s menu".into());
        self.tell(
            Icon::Past,
            &format!("From now on, {keys} keeps the last minute"),
            "",
            None,
        );
    }

    #[cfg(target_os = "linux")]
    fn whole_screen(&self, place: Option<(i32, i32)>) -> Spot {
        let floats = self.floating.floats.as_ref().and_then(Option::as_ref);
        let screen = floats.and_then(|floats| floats.screen(place));
        Spot {
            at: screen.map(|screen| crate::draw::rect(0., 0., screen.w, screen.h)),
            screen: place,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whenever someone asks, there is a minute, and nothing is older than it
    /// has to be.
    #[test]
    fn the_last_minute_is_always_there() {
        let second = Duration::from_secs(1);
        let mut ages: Vec<Option<Duration>> = vec![];
        for now in 0..3600 {
            loop {
                match step(&ages) {
                    Step::Begin => ages.push(None),
                    Step::DropOldest => drop(ages.remove(0)),
                    Step::Wait(left) => {
                        assert!(!left.is_zero());
                        break;
                    }
                    Step::Listen => break,
                }
            }
            assert!(ages.len() <= 2);
            let oldest = ages[0].unwrap_or_default();
            assert!(now <= 61 || oldest >= REACH, "{now}: {ages:?}");
            assert!(oldest <= LONGEST + 2 * second, "{now}: {ages:?}");
            for age in &mut ages {
                // The first picture takes a moment.
                *age = Some(age.map_or(Duration::ZERO, |age| age + second));
            }
        }
    }
}
