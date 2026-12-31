//! Pictures and what they come from, up to the file.
use super::*;
#[cfg(target_os = "linux")]
use crate::capture::{Ask, Wish};
use crate::{capture::Area, pile::Pictures};
#[cfg(target_os = "macos")]
use crate::{
    macos::{
        Target,
        bubble::Bubble,
        frame::{Brackets, Tone},
    },
    plan::Plan,
};
use snipbara_engine::errors::Note as _;

/// One capture, from the choice to its card or the editor.
pub(super) struct Shot {
    pub source: Source,
    /// Someone can already choose another one for the next recording.
    pub rate: FrameRate,
    pub audio: AudioSources,
    /// Show pressed shortcuts in the recording.
    #[cfg(target_os = "macos")]
    pub keys: bool = false,
    /// Record the camera.
    #[cfg(target_os = "macos")]
    pub film: bool = false,
    /// What someone switched off for now. It stays off after starting over.
    #[cfg(not(windows))]
    pub off: crate::plan::Off,
    #[cfg(target_os = "macos")]
    pub target: Option<Target>,
    /// Windows that the recording leaves out, also after starting over.
    #[cfg(target_os = "macos")]
    pub hidden: Vec<crate::capture::Window> = Vec::new(),
    /// It was chosen on the screen, so it can end on a card and not in the
    /// editor.
    #[cfg(not(windows))]
    pub spot: Option<Spot> = None,
    /// The camera on the screen.
    #[cfg(target_os = "macos")]
    pub bubble: Option<Bubble> = None,
    #[cfg(target_os = "macos")]
    pub brackets: Option<Brackets> = None,
}

/// Where on the screen a capture comes from.
#[cfg(target_os = "linux")]
#[derive(Clone, Copy)]
pub(super) struct Spot {
    /// In points, from the corner of its screen. Nothing for a window from the
    /// desktop’s own list, whose place it keeps to itself.
    pub at: Option<crate::draw::Rect>,
    /// Where that screen is among the others.
    pub screen: Option<(i32, i32)>,
}

/// Where on the screen a capture comes from.
#[cfg(target_os = "macos")]
#[derive(Clone, Copy)]
pub(super) struct Spot {
    pub at: objc2_core_foundation::CGRect,
    /// The pixel in it that a click was on.
    pub on: Option<(u32, u32)> = None,
}

#[cfg(not(windows))]
impl Spot {
    /// How wide and tall it was on the screen, if anybody knows.
    pub fn size(self) -> Option<(f64, f64)> {
        cfg_select! {
            target_os = "macos" => Some((self.at.size.width, self.at.size.height)),
            _ => self.at.map(|at| (at.w.into(), at.h.into())),
        }
    }
}

/// A source that has no picture yet.
pub(super) struct Waiting {
    pub session: Session,
    pub shot: Shot,
    /// The choice is made. Start this with all of the picture or a part of it.
    #[cfg(target_os = "macos")]
    pub armed: Option<(Plan, Option<Area>)> = None,
    /// Snipbara waited in the tray before, so it goes back there.
    #[cfg(target_os = "linux")]
    pub quiet: bool = false,
    #[cfg(target_os = "linux")]
    pub since: Instant,
    /// The window says what it waits for.
    #[cfg(target_os = "linux")]
    pub told: bool = false,
    /// Start with the area from last time, if this screen has one.
    #[cfg(target_os = "linux")]
    pub again: bool = false,
}

#[cfg(target_os = "linux")]
impl Waiting {
    /// Most of the time the picture is there before anybody could read that
    /// it is on its way.
    pub fn brief(&self) -> Option<Duration> {
        const TOLD: Duration = Duration::from_secs(1);
        TOLD.checked_sub(self.since.elapsed())
    }
}

/// Choosing an area in the window. On the Mac only the sample does that.
pub(super) struct Selecting {
    session: Session,
    pub frame: Frame,
    pub editor: Editor,
    pub shot: Shot,
}

impl Shot {
    pub fn new(source: Source, rate: FrameRate) -> Self {
        Self {
            source,
            rate,
            audio: AudioSources::default(),
            #[cfg(not(windows))]
            off: Default::default(),
            #[cfg(target_os = "macos")]
            target: Target::new(source),
            ..
        }
    }

    pub fn sample(&self) -> bool {
        matches!(self.source, Source::Sample)
    }

    /// Not every desktop there can keep our window out of the picture.
    pub fn hides_window(&self) -> bool {
        cfg!(target_os = "linux") && !self.sample()
    }

    #[cfg(target_os = "macos")]
    pub fn at(&self) -> Option<objc2_core_foundation::CGRect> {
        self.spot.map(|spot| spot.at)
    }

    /// It can move, and its corners are round.
    #[cfg(target_os = "macos")]
    pub fn is_window(&self) -> bool {
        self.target.is_some_and(|t| t.display().is_none())
    }

    /// Corners around the area. A window has none.
    #[cfg(target_os = "macos")]
    pub fn bracket(&mut self, tone: Tone) {
        let fixed = self.target.is_some() && !self.is_window();
        let at = self.at().filter(|_| fixed);
        if self.brackets.as_ref().map(|b| b.area) != at {
            self.brackets = at.and_then(Brackets::show);
        }
        if let Some(brackets) = &self.brackets {
            brackets.set(tone);
        }
    }
}

pub(super) fn source_for(window: Option<&Window>) -> Result<Source> {
    let monitor = window.and_then(Window::current_monitor);
    // Its own dialog asks for the display, and there may be no window.
    #[cfg(target_os = "linux")]
    if wayland() && monitor.is_none() {
        let display = Display {
            x: 0,
            y: 0,
            w: 0,
            h: 0,
        };
        return Ok(Source::Display(display));
    }
    let monitor = monitor.context("No display available")?;
    #[cfg(target_os = "macos")]
    let display = {
        use winit::platform::macos::MonitorHandleExtMacOS;
        let s = monitor.size();
        Display {
            id: monitor.native_id(),
            width: s.width,
            height: s.height,
        }
    };
    #[cfg(target_os = "linux")]
    let display = {
        let p = monitor.position();
        let s = monitor.size();
        Display {
            x: p.x,
            y: p.y,
            w: s.width,
            h: s.height,
        }
    };
    #[cfg(windows)]
    let display = {
        use winit::platform::windows::MonitorHandleExtWindows;
        Display {
            hmonitor: monitor.hmonitor() as usize,
        }
    };
    Ok(Source::Display(display))
}

/// A name that still means something in a chat or a downloads folder.
#[cfg(not(windows))]
pub(super) fn name_for(still: bool, at: std::time::SystemTime) -> String {
    cfg_select! {
        target_os = "macos" => crate::macos::capture_title(still, at),
        _ => crate::linux::files::capture_title(still, at),
    }
}

/// What a new capture is called.
pub(super) fn title(clip: &Clip) -> String {
    cfg_select! {
        windows => clip.name(),
        _ => {
            let at = clip.recovery().and_then(Recovery::recorded_at);
            name_for(
                clip.rate().is_none(),
                at.unwrap_or_else(std::time::SystemTime::now),
            )
        }
    }
}

impl App {
    /// The screen is off limits. Help to change that in System Settings.
    #[cfg(target_os = "macos")]
    pub(super) fn screen_refused(&mut self) -> bool {
        use crate::macos::grant::{self, Need};
        if crate::macos::may_capture() {
            return false;
        }
        if !grant::packaged() {
            // macOS asks on behalf of the terminal that started this build.
            return false;
        }
        // The first time, macOS shows its own question and offers to open
        // System Settings. After that it only does what we ask.
        let asked = self.settings.asked;
        self.remember(|s| s.asked = true);
        if asked {
            grant::open_settings(Need::Screen.pane());
        }
        self.show_guide(Need::Screen);
        true
    }

    /// Get on the list and say what to turn on, beside System Settings.
    #[cfg(target_os = "macos")]
    pub(super) fn show_guide(&mut self, need: crate::macos::grant::Need) {
        use crate::macos::grant::Guide;
        need.ask();
        if self.guide.as_ref().is_some_and(|g| g.need() == need) {
            return;
        }
        match Guide::show(need, self.enlarged(), self.wake.clone()) {
            Ok(guide) => self.guide = Some(guide),
            Err(e) => self.fail(e),
        }
    }

    #[cfg(target_os = "macos")]
    pub(super) fn poll_guide(&mut self) -> Option<Duration> {
        use crate::macos::grant::{self, Need, Step};
        let guide = self.guide.as_ref()?;
        let need = guide.need();
        match guide.poll() {
            Step::Waiting(wait) => return Some(wait),
            Step::Closed => {}
            Step::Allowed if need == Need::Scroll => {
                self.notice = Notice::news("Allowed. Start scrolling again");
                self.window.request_redraw();
            }
            Step::Allowed if let Some(welcome) = &self.welcome => {
                welcome.refresh();
                welcome.front();
            }
            Step::Allowed => self.rest(),
            Step::Reopen => match grant::reopen() {
                Ok(()) => self.act(Quit),
                Err(e) => self.fail(e),
            },
        }
        self.guide = None;
        None
    }

    pub(super) fn select(&mut self, demo: bool) -> Result<()> {
        cfg_select! {
            target_os = "linux" => self.open_source(demo, Ask::Again, None),
            _ => self.open_source(demo),
        }
    }

    /// The area from last time, without choosing it again.
    #[cfg(target_os = "linux")]
    pub(super) fn same_area(&mut self) -> Result<()> {
        self.knows(crate::tips::Tip::Again);
        // Whatever can't be taken again is chosen like any other area.
        self.plan(|p| p.aim(crate::plan::Aim::Area));
        self.select(false)?;
        if let Now::Waiting(waiting) = &mut self.now {
            waiting.again = true;
        }
        Ok(())
    }

    /// `quiet` is known if this goes on with another source.
    pub(super) fn open_source(
        &mut self,
        demo: bool,
        #[cfg(target_os = "linux")] ask: Ask,
        #[cfg(target_os = "linux")] quiet: Option<bool>,
    ) -> Result<()> {
        let source = if demo {
            Source::Sample
        } else {
            source_for(self.pane())?
        };
        let shot = Shot::new(source, self.rate);
        // The bar that waited is no part of the picture either.
        #[cfg(target_os = "linux")]
        let cleared = shot.hides_window() && self.clear_bar();
        #[cfg(target_os = "linux")]
        let mut leaving = shot.hides_window() && self.window.in_sight();
        #[cfg(target_os = "linux")]
        let quiet = quiet.unwrap_or_else(|| self.window.away());
        // Where the desktop keeps the window out of the picture, it can stay
        // until something covers it.
        #[cfg(target_os = "linux")]
        let first = self.look_around(leaving).filter(|_| !shot.sample());
        #[cfg(target_os = "linux")]
        let stays = std::mem::take(&mut leaving) && first.is_some();
        #[cfg(target_os = "linux")]
        {
            leaving = cleared || shot.hides_window() && self.window.in_sight() && !stays;
        }
        #[cfg(not(target_os = "linux"))]
        let stays = false;
        if shot.hides_window() && !stays {
            self.minimize();
        }
        #[cfg(target_os = "linux")]
        let wish = Wish {
            app: Some(crate::linux::ID),
            kept: self.settings.screen.clone(),
            ask,
        };
        let session = cfg_select! {
            target_os = "linux" => Session::ask(source, self.rate, wish, leaving, move || {
                if let Some(first) = first {
                    first();
                }
            })?,
            _ => self.session(source, self.rate)?,
        };
        self.wait_for(Waiting {
            session,
            shot,
            #[cfg(target_os = "linux")]
            quiet,
            #[cfg(target_os = "linux")]
            since: Instant::now(),
            ..
        });
        Ok(())
    }

    pub(super) fn session(&self, source: Source, rate: FrameRate) -> Result<Session> {
        cfg_select! {
            target_os = "macos" => Session::start_without(source, rate, self.settings.omit),
            _ => Session::start(source, rate),
        }
    }

    pub(super) fn wait_for(&mut self, waiting: Waiting) {
        let wake = self.wake.clone();
        waiting.session.on_ready(move || wake());
        self.go(Now::Waiting(Box::new(waiting)));
    }

    pub(super) fn poll_waiting(&mut self) {
        let Now::Waiting(waiting) = &self.now else {
            return;
        };
        let latest = waiting.session.latest();
        #[cfg(target_os = "linux")]
        if !matches!(latest, Ok(None))
            && let Some(kept) = waiting.session.kept()
        {
            self.remember(|s| s.screen = kept);
        }
        let result = match latest {
            Ok(None) => return,
            Ok(Some(frame)) => match take!(self, Waiting) {
                Some(waiting) => self.prepare(*waiting, frame),
                None => return,
            },
            Err(e) => Err(e),
        };
        if let Err(e) = result {
            self.call_off(e);
        }
    }

    fn prepare(&mut self, waiting: Waiting, frame: Frame) -> Result<()> {
        #[cfg_attr(windows, expect(unused_mut))]
        let Waiting {
            session,
            mut shot,
            #[cfg(target_os = "macos")]
            armed,
            #[cfg(target_os = "linux")]
            quiet,
            #[cfg(target_os = "linux")]
            again,
            ..
        } = waiting;
        // There is nothing left to choose.
        #[cfg(target_os = "linux")]
        if session.one_window() {
            let area = frame.rect();
            shot.spot = Some(Spot {
                at: None,
                screen: None,
            });
            return self.start(shot, session, frame, area, self.settings.plan);
        }
        #[cfg(target_os = "linux")]
        if again && let Some((area, spot)) = self.last_area(&session, &frame) {
            shot.spot = Some(spot);
            let plan = crate::plan::Plan {
                aim: crate::plan::Aim::Area,
                ..self.settings.plan
            };
            self.clear_news();
            if plan.delay != 0 && self.waits() {
                return self.wait(shot, session, frame, area, plan);
            }
            return self.start(shot, session, frame, area, plan);
        }
        #[cfg(not(target_os = "macos"))]
        if !shot.sample() {
            self.freeze(
                session,
                shot,
                frame,
                #[cfg(target_os = "linux")]
                quiet,
            );
            return Ok(());
        }
        #[cfg(target_os = "macos")]
        {
            let part = armed.and_then(|(_, part)| part);
            let area = part.unwrap_or(frame.rect());
            if let Some(t) = &mut shot.target {
                (t.full, t.crop) = (frame.rect(), area);
            }
            if let Some((plan, _)) = armed {
                return self.start(shot, session, frame, area, plan);
            }
        }
        self.canvas.set_picture(&frame);
        if shot.hides_window() {
            self.unminimize();
        }
        let editor = Editor::new(Edit::new(frame.rect(), 1), 0, AudioSources::default());
        self.go(Now::Selecting(Box::new(Selecting {
            session,
            frame,
            editor,
            shot,
        })));
        Ok(())
    }

    /// Turn something on or off for the recording that starts in the window.
    pub(super) fn flip(&mut self, switch: impl FnOnce(&mut Shot) -> &mut bool) -> Result<()> {
        if let Now::Selecting(selecting) = &mut self.now {
            let switch = switch(&mut selecting.shot);
            *switch = !*switch;
        }
        Ok(())
    }

    /// Someone chose the area in the window.
    pub(super) fn record(&mut self, video: bool) -> Result<()> {
        let Some(selecting) = take!(self, Selecting) else {
            return Ok(());
        };
        let Selecting {
            session,
            frame,
            editor,
            shot,
        } = *selecting;
        let area = editor.edit.crop;
        if video {
            return self.record_area(record::Begin {
                shot,
                session,
                area,
            });
        }
        drop(session);
        self.still(shot, frame, area);
        Ok(())
    }

    /// Where Save puts a capture.
    #[cfg(not(windows))]
    pub(super) fn save_folder(&self, _still: bool) -> Option<PathBuf> {
        let chosen = self.settings.folder.clone().filter(|f| f.is_dir());
        chosen.or_else(|| {
            cfg_select! {
                target_os = "macos" => crate::macos::screenshot_folder(),
                _ => crate::linux::files::captures(_still),
            }
        })
    }

    pub(super) fn still(&mut self, shot: Shot, frame: Frame, area: Area) {
        let place = self.image_place(&shot);
        #[cfg(target_os = "macos")]
        let window = shot.is_window();
        self.canvas.clear_picture();
        #[cfg(not(windows))]
        if self.settings.plan.aim == crate::plan::Aim::Area {
            self.compare(&frame, area);
        }
        self.shoot(shot, move |work| {
            let image = frame.crop(area)?;
            #[cfg(target_os = "macos")]
            let image = if window { image.from_window() } else { image };
            Clip::png(image, place, work)
        });
    }

    /// A picture goes to the disk.
    pub(super) fn shoot(
        &mut self,
        #[cfg_attr(not(target_os = "macos"), expect(unused_mut))] mut shot: Shot,
        task: impl FnOnce(&Work) -> Result<Clip> + Send + 'static,
    ) {
        #[cfg(target_os = "macos")]
        {
            shot.brackets = None;
        }
        #[cfg(windows)]
        let from: Option<Option<(f64, f64)>> = None;
        #[cfg(not(windows))]
        let from = shot.spot.filter(|_| self.shelves(&shot)).map(|s| s.size());
        let dress = self.settings.dressed.then(|| self.settings.dress.clone());
        let job = jobs::work(self.wake.clone(), move |work| {
            let clip = task(work)?;
            // Without its backdrop it is still the picture that someone took.
            if let Some(look) = dress {
                let edit = look.around(clip.original());
                let kept = edit.and_then(|edit| clip.store_edit(&edit));
                kept.or_note("No backdrop behind a new picture");
            }
            let pictures = from.map(|from: Option<(f64, f64)>| {
                let picture = clip.beginning(&clip.current_edit()?, work)?;
                Pictures::of(&picture, from)
            });
            Ok((clip, pictures.transpose()?))
        });
        self.go(Now::Shooting(job.with(Box::new(shot))));
    }

    pub(super) fn poll_shooting(&mut self) {
        let Some(job) = take!(self, Shooting) else {
            return;
        };
        #[cfg_attr(windows, expect(unused_variables))]
        let (result, shot) = match job.finish() {
            Ok(done) => done,
            Err(job) => {
                self.now = Now::Shooting(job);
                return;
            }
        };
        #[cfg_attr(windows, expect(unused_variables))]
        let (clip, pictures) = match result {
            Ok(done) => done,
            Err(e) => return self.call_off(e),
        };
        #[cfg(not(windows))]
        if let (Some(spot), Some(pictures)) = (shot.spot, pictures) {
            if let Err(e) = self.shelve_still(clip, pictures, spot) {
                self.call_off(e);
            }
            return;
        }
        let name = title(&clip);
        self.review(clip, name, vec![]);
    }

    /// Where the file of a picture goes.
    #[cfg(windows)]
    pub(super) fn image_place(&mut self, _: &Shot) -> media::Place {
        media::Place::Scratch(self.temp_file("png"))
    }
}
