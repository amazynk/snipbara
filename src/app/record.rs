//! A recording, from the permissions it needs to its last frame.
use super::*;
#[cfg(target_os = "macos")]
use crate::macos::{Target, bubble::Bubble, frame::Tone, typing::Listener};
use crate::{capture::Area, feedback::Mark};
use capture::Shot;
#[cfg(not(windows))]
use live::Pen;
use snipbara_engine::AudioLevels;

/// What a recording starts with.
pub(super) struct Begin {
    pub shot: Shot,
    pub session: Session,
    pub area: Area,
}

/// The time of a recording. It stands still during a pause.
#[derive(Clone, Copy)]
pub(super) enum Clock {
    /// The first frame isn't there yet.
    Starting,
    Running(Instant),
    /// It began at the first and stands still since the second.
    Paused(Instant, Instant),
}

impl Clock {
    pub fn ready(self) -> bool {
        !matches!(self, Self::Starting)
    }

    pub fn paused(self) -> bool {
        matches!(self, Self::Paused(..))
    }

    pub fn elapsed(self) -> Option<Duration> {
        self.at(Instant::now())
    }

    /// How long the recording was at this moment.
    pub fn at(self, now: Instant) -> Option<Duration> {
        match self {
            Self::Starting => None,
            Self::Running(start) => Some(now.saturating_duration_since(start)),
            Self::Paused(start, since) => Some(now.min(since).saturating_duration_since(start)),
        }
    }

    /// What was paused doesn't count when it goes on.
    fn toggle(&mut self) {
        *self = match *self {
            Self::Starting => Self::Starting,
            Self::Running(start) => Self::Paused(start, Instant::now()),
            Self::Paused(start, since) => Self::Running(start + since.elapsed()),
        }
    }
}

/// A recording that runs.
pub(super) struct Live {
    pub recording: Recording,
    pub shot: Shot,
    /// The part of the source that is in it.
    pub area: Area,
    pub clock: Clock = Clock::Starting,
    /// These inputs are gone for the moment.
    pub offline: AudioSources,
    pub levels: AudioLevels,
    next_meter: Instant,
    last_second: Option<u64> = None,
    pub feedback: Feedback,
    /// What the desktop shares for it.
    #[cfg(target_os = "linux")]
    pub same: Option<crate::capture::Same>,
    /// It takes over from this one with its first picture.
    pub again: Option<Session> = None,
    /// Until then another press starts over.
    #[cfg(not(target_os = "macos"))]
    pub over: Option<Instant> = None,
    #[cfg(target_os = "macos")]
    listener: Option<Listener>,
    #[cfg(not(windows))]
    pub drawing: bool = false,
    #[cfg(target_os = "macos")]
    pub ink: Option<crate::macos::ink::Ink> = None,
    #[cfg(target_os = "linux")]
    pub ink: Option<ink::Ink> = None,
    #[cfg(not(windows))]
    pub strokes: Vec<Pen> = vec![],
    /// They become marks of the edit. Otherwise they are in the pictures.
    #[cfg(not(windows))]
    pub loose: bool,
    /// Someone writes about a mark.
    #[cfg(target_os = "macos")]
    pub note: Option<(usize, crate::macos::bar::Note)> = None,
    #[cfg(target_os = "linux")]
    pub note: Option<(usize, noting::Note)> = None,
    /// The bar asks whether to throw it away. Remembers whether it was paused
    /// before.
    #[cfg(not(windows))]
    pub asking: Option<bool> = None,
    /// Until then the bar says that it stays out of the recording.
    #[cfg(not(windows))]
    pub told: Instant,
}

/// The recorder writes the end. Nobody can change anything any more.
pub(super) struct Ending {
    pub recording: Recording,
    pub shot: Shot,
    pub feedback: Feedback,
    #[cfg(not(windows))]
    pub strokes: Vec<Pen>,
}

impl Live {
    fn end(#[cfg_attr(windows, expect(unused_mut))] mut self, wake: media::Wake) -> Ending {
        #[cfg(not(windows))]
        {
            self.close_note(&wake);
            // What is being drawn right now belongs to it as well.
            self.put_pen_down();
        }
        #[cfg(target_os = "macos")]
        {
            (self.shot.bubble, self.shot.brackets) = (None, None);
        }
        let mut feedback = self.feedback;
        feedback.add(wake);
        Ending {
            recording: self.recording,
            shot: self.shot,
            feedback,
            #[cfg(not(windows))]
            strokes: if self.loose { self.strokes } else { vec![] },
        }
    }

    /// Throw it away. What is left can be recorded again.
    pub fn forget(self) -> Shot {
        // Its notes hold on to the files.
        drop(self.feedback);
        self.recording.command(Control::Cancel);
        self.shot
    }

    /// A mark at this moment.
    pub fn mark(&self) -> Option<Mark> {
        Some(Mark::at(self.clock.elapsed()?, self.shot.rate))
    }

    /// Pass shortcuts on to the recording, except for our own.
    #[cfg(target_os = "macos")]
    fn pass_keys(&self, own: &crate::settings::Shortcuts) {
        let Some(listener) = &self.listener else {
            return;
        };
        for (at, key) in listener.drain() {
            if own.find(key.id()).is_none() {
                self.recording.press(at, crate::settings::label(key));
            }
        }
    }
}

#[cfg(target_os = "macos")]
impl Shot {
    /// The camera for a recording and where the face goes.
    fn camera(
        &mut self,
    ) -> Result<
        Option<(
            snipbara_engine::camera::Camera,
            snipbara_engine::camera::Face,
        )>,
    > {
        use snipbara_engine::camera::{Camera, Face};
        if !self.film {
            return Ok(None);
        }
        if self.sample() {
            return Ok(Some((Camera::sample(|_| {})?, Face::default())));
        }
        // A window can be covered or somewhere else by now.
        let area = self.target.and_then(Target::bounds).or(self.at());
        let bubble = match &self.bubble {
            Some(bubble) => bubble,
            None => {
                let around = area.or_else(crate::macos::main_screen);
                let around = around.context("No display available")?;
                self.bubble.insert(Bubble::show(around)?)
            }
        };
        if let Some(error) = bubble.camera.error() {
            anyhow::bail!(error);
        }
        bubble.settle();
        let face = area.map_or_else(Face::default, |area| bubble.face(area));
        Ok(Some((bubble.camera.clone(), face)))
    }
}

impl App {
    pub(super) fn record_area(&mut self, begin: Begin) -> Result<()> {
        #[cfg(target_os = "macos")]
        self.stay_behind();
        #[cfg(target_os = "macos")]
        let Some(begin) = self
            .clear_keys(begin)
            .and_then(|begin| self.clear_microphone(begin))
            .and_then(|begin| self.clear_camera(begin))
        else {
            return Ok(());
        };
        #[cfg_attr(not(target_os = "macos"), expect(unused_mut))]
        let Begin {
            mut shot,
            mut session,
            area,
        } = begin;
        #[cfg(target_os = "macos")]
        let camera = {
            if let Some(t) = &mut shot.target {
                t.crop = area;
            }
            // Every recording begins here, also one that starts over.
            session.hide(shot.hidden.clone());
            session.listen_to(self.settings.microphone.clone());
            shot.camera()?
        };
        #[cfg(not(target_os = "macos"))]
        let camera = None;
        #[cfg(target_os = "linux")]
        let same = session.same();
        let recording = Recording::start_recoverable(
            session,
            area,
            recovery_root()?,
            shot.audio,
            camera,
            self.wake.clone(),
        )?;
        #[cfg(target_os = "macos")]
        shot.bracket(Tone::Live);
        #[cfg(target_os = "macos")]
        let listens = shot.keys && !shot.sample();
        let hides = shot.hides_window();
        let live = Live {
            recording,
            shot,
            area,
            #[cfg(target_os = "linux")]
            same,
            offline: AudioSources::default(),
            levels: AudioLevels::default(),
            next_meter: Instant::now(),
            feedback: Feedback::default(),
            #[cfg(target_os = "macos")]
            listener: listens
                .then(|| Listener::start(self.wake.clone()))
                .flatten(),
            #[cfg(not(windows))]
            loose: self.settings.loose,
            #[cfg(not(windows))]
            told: Instant::now() + Duration::from_millis(2600),
            ..
        };
        #[cfg(not(windows))]
        live.tell_quiet();
        self.canvas.clear_picture();
        self.go(Now::Recording(Box::new(live)));
        if hides {
            self.minimize();
        }
        Ok(())
    }

    /// Showing shortcuts needs a permission that only System Settings gives.
    #[cfg(target_os = "macos")]
    fn clear_keys(&mut self, mut begin: Begin) -> Option<Begin> {
        use crate::macos::{Refusal, grant::Need, refused, typing};
        if !begin.shot.keys || begin.shot.sample() || typing::allowed() {
            return Some(begin);
        }
        let answer = refused(
            "Record without showing shortcuts?",
            "macOS needs your permission to show them. Snipbara never keeps what you type.",
            Need::Shortcuts.pane(),
            Some("Record Without Them"),
        );
        if answer == Refusal::Without {
            begin.shot.keys = false;
            return Some(begin);
        }
        drop(begin);
        if answer == Refusal::Settings {
            self.show_guide(Need::Shortcuts);
        }
        self.home();
        None
    }

    /// Settle the microphone permission before the first frame counts.
    /// Returns nothing if the recording has to wait or was called off.
    #[cfg(target_os = "macos")]
    fn clear_microphone(&mut self, mut begin: Begin) -> Option<Begin> {
        use snipbara_engine::microphone::{Access, access, request};
        if !begin.shot.audio.microphone || begin.shot.sample() {
            return Some(begin);
        }
        match access() {
            Access::Granted => Some(begin),
            Access::Open => {
                self.ask(begin, request);
                None
            }
            Access::Refused => {
                let answer = crate::macos::refused(
                    "Record without your microphone?",
                    "Snipbara isn’t allowed to use it. You can change that in System Settings.",
                    "Privacy_Microphone",
                    Some("Record Without It"),
                );
                if answer == crate::macos::Refusal::Without {
                    begin.shot.audio.microphone = false;
                    return Some(begin);
                }
                drop(begin);
                self.home();
                None
            }
        }
    }

    /// The same for the camera.
    #[cfg(target_os = "macos")]
    fn clear_camera(&mut self, mut begin: Begin) -> Option<Begin> {
        use snipbara_engine::{
            camera::{access, request},
            microphone::Access,
        };
        if !begin.shot.film || begin.shot.sample() {
            return Some(begin);
        }
        match access() {
            Access::Granted => Some(begin),
            Access::Open => {
                self.ask(begin, request);
                None
            }
            Access::Refused => {
                let answer = crate::macos::refused(
                    "Record without your camera?",
                    "Snipbara isn’t allowed to use it. You can change that in System Settings.",
                    "Privacy_Camera",
                    Some("Record Without It"),
                );
                if answer == crate::macos::Refusal::Without {
                    begin.shot.film = false;
                    return Some(begin);
                }
                drop(begin);
                self.home();
                None
            }
        }
    }

    /// The recording waits until someone has answered macOS.
    #[cfg(target_os = "macos")]
    fn ask(&mut self, begin: Begin, request: fn(&Work) -> Result<bool>) {
        let answer = jobs::work(self.wake.clone(), request);
        self.canvas.clear_picture();
        self.go(Now::Asking(answer.with(Box::new(begin))));
    }

    #[cfg(target_os = "macos")]
    pub(super) fn poll_asking(&mut self) {
        let Some(job) = take!(self, Asking) else {
            return;
        };
        match job.finish() {
            // After a refusal this asks how to go on.
            Ok((answer, begin)) => {
                if let Err(e) = answer.and_then(|_| self.record_area(*begin)) {
                    self.call_off(e);
                }
            }
            Err(job) => self.now = Now::Asking(job),
        }
    }

    pub(super) fn pause(&mut self) {
        let Now::Recording(live) = &mut self.now else {
            return;
        };
        if !live.clock.ready() {
            return;
        }
        live.clock.toggle();
        let paused = live.clock.paused();
        live.recording.command(if paused {
            Control::Pause
        } else {
            Control::Resume
        });
        #[cfg(target_os = "macos")]
        live.shot
            .bracket(if paused { Tone::Paused } else { Tone::Live });
    }

    /// Keep what there is, of a recording or of a scrolled page.
    pub(super) fn stop(&mut self) {
        match &mut self.now {
            #[cfg(not(windows))]
            Now::Scrolling(scroll) => scroll.finish(),
            #[cfg(target_os = "macos")]
            Now::Asking(_) => self.home(),
            Now::Recording(_) => {
                if let Some(live) = take!(self, Recording) {
                    let ending = live.end(self.wake.clone());
                    ending.recording.command(Control::Stop);
                    self.go(Now::Finishing(Box::new(ending)));
                }
            }
            #[cfg(target_os = "macos")]
            Now::Picking(_) | Now::Counting(_) => {}
            Now::Home
            | Now::Opening(_)
            | Now::Waiting(_)
            | Now::Selecting(_)
            | Now::Shooting(_)
            | Now::Recovering(_)
            | Now::Finishing(_)
            | Now::Review(_) => {}
            #[cfg(not(target_os = "macos"))]
            Now::Choosing(_) => {}
            #[cfg(target_os = "linux")]
            Now::Counting(_) => {}
        }
    }

    pub fn restored(&mut self) {
        #[cfg(not(target_os = "macos"))]
        self.window.focused();
        let live = self.now.live();
        if live.is_some_and(|l| l.shot.hides_window() && l.clock.ready()) {
            self.stop();
        }
    }

    /// Returns when the clock or the levels change next.
    pub(super) fn poll_recording(&mut self) -> Option<Duration> {
        let live = self.now.live_mut()?;
        let Clock::Running(start) = live.clock else {
            return None;
        };
        let (now, heard) = (Instant::now(), live.shot.audio.enabled());
        if heard && now >= live.next_meter {
            live.next_meter = now + Duration::from_millis(50);
            let mut levels = live.recording.take_levels();
            let decay =
                |current: f32, previous: f32| current.max((previous * 0.68 - 0.002).max(0.));
            levels.microphone = decay(levels.microphone, live.levels.microphone);
            levels.system = decay(levels.system, live.levels.system);
            if levels != live.levels {
                live.levels = levels;
                #[cfg(target_os = "macos")]
                self.show_levels();
                #[cfg(not(target_os = "macos"))]
                self.window.request_redraw();
            }
        }
        let live = self.now.live_mut()?;
        let passed = now.saturating_duration_since(start);
        if live.last_second != Some(passed.as_secs()) {
            live.last_second = Some(passed.as_secs());
            self.window.request_redraw();
        }
        let second = Duration::from_secs(passed.as_secs() + 1) - passed;
        Some(if heard {
            second.min(live.next_meter.saturating_duration_since(now))
        } else {
            second
        })
    }

    /// Take in what the recorder says, also after its first picture went to
    /// the editor.
    pub(super) fn recording_update(&mut self) {
        #[cfg(target_os = "macos")]
        if let Now::Recording(live) = &self.now {
            live.pass_keys(&self.shortcuts);
        }
        while let Some(event) = self.now.recorder().and_then(Recording::poll) {
            self.window.request_redraw();
            match event {
                RecordingEvent::Started(time) => {
                    if let Now::Recording(live) = &mut self.now {
                        live.clock = Clock::Running(time);
                    }
                    // Someone can have pressed Stop before that.
                    if let Some((recording, feedback)) = self.now.noted()
                        && let Some(take) = recording.recovery()
                    {
                        feedback.session.start(take.clone());
                    }
                }
                RecordingEvent::AudioOffline(sources) => {
                    if let Now::Recording(live) = &mut self.now {
                        live.offline = sources;
                    }
                }
                RecordingEvent::Preview(preview) => self.preview(preview),
                RecordingEvent::Finished(result) => self.written(result),
                RecordingEvent::Cancelled => self.home(),
            }
        }
    }

    /// The recording is over, and its first picture is here.
    fn preview(&mut self, preview: media::Preview) {
        let ending = match std::mem::take(&mut self.now) {
            // The recorder stopped by itself.
            Now::Recording(live) => live.end(self.wake.clone()),
            Now::Finishing(ending) => *ending,
            other => {
                self.now = other;
                return;
            }
        };
        #[cfg(not(windows))]
        let Some(ending) = self.shelve_recording(ending, &preview) else {
            return;
        };
        let media::Preview {
            poster,
            frames,
            rate,
            thumbnails,
        } = preview;
        let edit = Edit::new(poster.rect(), frames);
        #[cfg_attr(windows, expect(unused_mut))]
        let mut editor = Editor::new(edit.clone(), rate.fps(), ending.shot.audio);
        #[cfg(not(windows))]
        if let Some(drawn) = live::with_strokes(edit, frames, ending.strokes) {
            editor.resume(drawn);
        }
        let editor = editor.marking(self.style, self.settings.inspector);
        let media = Media::Writing {
            recording: ending.recording,
            queued: None,
        };
        let mut open = Open::new(editor, media, String::new(), ending.feedback);
        open.strip = markup::Strip::new(thumbnails);
        open.show(&mut self.canvas, poster.into(), 0);
        self.unminimize();
        self.go(Now::Review(Box::new(open)));
        self.notice = Notice::Work("Finishing video…");
    }

    /// The recorder has written the end.
    fn written(&mut self, result: Result<Clip>) {
        self.unminimize();
        let clip = match result {
            Ok(clip) => clip,
            Err(e) => return self.call_off(e),
        };
        let title = capture::title(&clip);
        let Now::Review(open) = &mut self.now else {
            return self.review(clip, title, vec![]);
        };
        open.title = title;
        let queued = open.complete(clip, &self.wake);
        if open.editor.frame != 0 {
            open.seek(&mut self.canvas);
        }
        self.notice = open.warning();
        if let Some(action) = queued {
            self.act(action);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two loose times could say that a recording was paused before it began.
    #[test]
    fn a_pause_does_not_count() {
        let mut clock = Clock::Starting;
        clock.toggle();
        assert!(!clock.paused() && clock.elapsed().is_none());
        let start = Instant::now() - Duration::from_secs(10);
        let stood = start + Duration::from_secs(4);
        clock = Clock::Paused(start, stood);
        assert_eq!(clock.elapsed(), Some(Duration::from_secs(4)));
        // What someone drew before the pause belongs to the time before it.
        let drawn = start + Duration::from_secs(3);
        assert_eq!(clock.at(drawn), Some(Duration::from_secs(3)));
        clock.toggle();
        assert!(!clock.paused());
        assert_eq!(clock.elapsed().unwrap().as_secs(), 4);
    }
}
