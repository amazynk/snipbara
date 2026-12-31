#[macro_use]
mod state;
mod again;
mod agent;
#[cfg(target_os = "macos")]
mod aside;
mod backdrop;
#[cfg(target_os = "macos")]
mod bar;
#[cfg(target_os = "linux")]
pub mod brackets;
mod captions;
mod capture;
#[cfg(not(target_os = "macos"))]
mod choosing;
#[cfg(target_os = "linux")]
mod corner;
#[cfg(target_os = "linux")]
mod counting;
#[cfg(target_os = "linux")]
mod desktop;
#[cfg(target_os = "linux")]
mod floating;
mod follow;
#[cfg(target_os = "linux")]
mod glance;
#[cfg(not(windows))]
mod hindsight;
#[cfg(target_os = "linux")]
mod ink;
mod input;
mod keep;
mod lens;
mod limits;
#[cfg(not(windows))]
mod live;
mod lulls;
mod marks;
mod markup;
#[cfg(not(windows))]
mod news;
mod notice;
#[cfg(target_os = "linux")]
mod noting;
mod open;
#[cfg(target_os = "macos")]
mod outbox;
#[cfg(target_os = "linux")]
mod overlay;
#[cfg(not(target_os = "macos"))]
mod pane;
#[cfg(not(windows))]
mod past;
#[cfg(target_os = "macos")]
mod pick;
#[cfg(target_os = "linux")]
mod pinned;
#[cfg(not(windows))]
mod pins;
mod playback;
#[cfg(not(target_os = "macos"))]
mod prefs;
mod reading;
#[cfg(not(windows))]
mod recent;
mod record;
#[cfg(target_os = "linux")]
mod resting;
#[cfg(not(windows))]
mod scroll;
#[cfg(not(windows))]
mod sent;
mod settings;
mod sharing;
#[cfg(not(windows))]
mod shelf;
#[cfg(not(windows))]
mod steer;
#[cfg(target_os = "linux")]
mod strip;
#[cfg(not(windows))]
mod tips;
#[cfg(not(windows))]
mod tools;
#[cfg(target_os = "linux")]
mod typing;
mod view;
#[cfg(not(windows))]
use crate::bar::Rest;
#[cfg(target_os = "macos")]
use crate::macos::links;
use crate::{
    capture::{Frame, Session},
    draw::{self, Canvas},
    editor::{Editor, Point, Tool},
    feedback::{Draft, Feedback, Moment},
    jobs::{self, Job, Work},
    media::{self, Clip, Control, Decoder, Edit, Recording, RecordingEvent, Recovery},
    scratch::Scratch,
    ui::{
        Action::{self, *},
        Controls, Review,
    },
};
use anyhow::{Context, Result, ensure};
#[cfg(target_os = "macos")]
use global_hotkey::hotkey::HotKey;
use notice::Notice;
use sharing::{To, Want};
use snipbara_engine::note;
use snipbara_engine::{
    AudioSources, FrameRate, Original,
    capture::{Display, Source},
};
use state::{Leave, Media, Now, Open, Recovering, Stage};
use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};
use winit::{
    dpi::LogicalSize,
    event_loop::ActiveEventLoop,
    keyboard::{KeyCode, ModifiersState},
    monitor::MonitorHandle,
    window::{CursorIcon, Window},
};

fn recovery_root() -> Result<PathBuf> {
    #[cfg(target_os = "macos")]
    let base = std::env::home_dir().map(|dir| dir.join("Library/Application Support"));
    #[cfg(windows)]
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    #[cfg(target_os = "linux")]
    let base = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::home_dir().map(|dir| dir.join(".local/state")));
    let base = base
        .filter(|dir| dir.is_absolute())
        .context("Cannot locate a private recovery folder")?;
    Ok(base.join(if cfg!(target_os = "linux") {
        "snipbara/recovery"
    } else {
        "Snipbara/Recovery"
    }))
}

/// What went wrong, for a bug report.
pub fn journal() -> Result<PathBuf> {
    cfg_select! {
        target_os = "macos" => {
            let home = std::env::home_dir().context("Cannot locate a folder for the log")?;
            Ok(home.join("Library/Logs/Snipbara/log.txt"))
        }
        _ => Ok(recovery_root()?.with_file_name("log.txt")),
    }
}

/// Nobody knows where such a file is. This opens its folder and selects it, so
/// it can go right into a message.
fn show_log() -> Result<()> {
    let path = journal()?;
    ensure!(path.is_file(), "There is no log yet");
    reveal(path);
    Ok(())
}

/// Open the folder of a file with the file selected.
fn reveal(path: PathBuf) {
    cfg_select! {
        target_os = "macos" => crate::macos::show_in_finder(&path),
        target_os = "linux" => crate::linux::show(path),
        _ => {
            use snipbara_engine::errors::Note;
            use std::os::windows::process::CommandExt;
            // It wants the quotes in the middle.
            let select = format!("/select,\"{}\"", path.display());
            let explorer = std::process::Command::new("explorer")
                .raw_arg(select)
                .spawn();
            drop(explorer.or_note("No file manager"));
        }
    }
}

/// Hand a page to the browser.
fn browse(site: crate::family::Site) {
    let address = site.address();
    cfg_select! {
        target_os = "macos" => crate::macos::browse(address),
        target_os = "linux" => crate::linux::browse(address),
        _ => {
            use snipbara_engine::errors::Note;
            let handler = ["url.dll,FileProtocolHandler", address];
            let browser = std::process::Command::new("rundll32").args(handler).spawn();
            drop(browser.or_note("No browser"));
        }
    }
}

/// Somewhere a person can still get it back from.
#[cfg(not(windows))]
fn trash(path: &std::path::Path) -> Result<()> {
    cfg_select! {
        target_os = "macos" => crate::macos::trash(path),
        _ => crate::linux::files::trash(path),
    }
}

/// Small pictures for the timeline and their ticks.
type Thumbnails = Vec<(u64, Original)>;

pub fn wayland() -> bool {
    cfg!(target_os = "linux")
        && (std::env::var_os("WAYLAND_DISPLAY").is_some()
            || std::env::var_os("WAYLAND_SOCKET").is_some())
}

pub struct App {
    /// What is going on, with everything that only this needs.
    now: Now,
    /// What the window and the menus were arranged for.
    arranged: Stage,
    /// Editors behind what is going on. The last one comes back first.
    #[cfg(target_os = "macos")]
    aside: Vec<aside::Aside>,
    /// Words on their way to the clipboard, and since when.
    #[cfg(not(windows))]
    reading: Option<Job<String, Instant>>,
    /// Text recognition on its way to being ready.
    #[cfg(target_os = "macos")]
    preparing: Option<Job<()>>,
    /// Finished captures.
    #[cfg(not(windows))]
    shelf: shelf::Shelf,
    /// Files that other apps got from us.
    #[cfg(not(windows))]
    sent: sent::Sent,
    /// Captures from the last days.
    #[cfg(not(windows))]
    past: past::Past,
    #[cfg(target_os = "macos")]
    menus: crate::macos::Menus,
    wake: media::Wake,
    /// Declared before the window, which must outlive it.
    pub reader: crate::access::Reader,
    #[cfg(target_os = "macos")]
    window: Arc<Window>,
    #[cfg(not(target_os = "macos"))]
    window: pane::Pane,
    pub canvas: Canvas,
    pub modifiers: ModifiersState,
    controls: Controls,
    /// For whatever moves in the window.
    #[cfg(not(target_os = "macos"))]
    beat: crate::spring::Beat,
    error: Option<String>,
    notice: Notice,
    /// What someone could do faster.
    #[cfg(not(windows))]
    teacher: tips::Teacher,
    confirm_close: Option<Leave>,
    exit: bool,
    data: Scratch,
    counter: u32,
    /// What the editor's window should get, to notice when someone resizes it.
    asked_size: Option<LogicalSize<f64>>,
    clipboard: Option<arboard::Clipboard>,
    pasted: Option<PathBuf>,
    /// For the next recording.
    rate: FrameRate,
    pending: Vec<Recovery>,
    /// The last picture that someone hung behind a capture.
    wall: Option<snipbara_engine::backdrop::Wall>,
    /// Names of the captures that can be laid on this one.
    #[cfg(target_os = "macos")]
    latest: Vec<past::Kept>,
    button: input::Button,
    /// When and where the toolbar was pressed last, to notice a double click.
    #[cfg(target_os = "macos")]
    grabbed: Option<(Instant, Point)>,
    settings: crate::settings::Settings,
    shortcuts: crate::settings::Shortcuts,
    #[cfg(target_os = "macos")]
    settings_window: Option<crate::macos::settings::Panel>,
    /// The settings are open in the window.
    #[cfg(not(target_os = "macos"))]
    prefs: Option<prefs::Shown>,
    /// Helps with a permission.
    #[cfg(target_os = "macos")]
    guide: Option<crate::macos::grant::Guide>,
    /// macOS asks about the microphone or the camera, from Settings.
    #[cfg(target_os = "macos")]
    granting: Option<Job<bool>>,
    #[cfg(target_os = "macos")]
    welcome: Option<crate::macos::welcome::Welcome>,
    /// Settings brought the app to the front, not the main window.
    #[cfg(target_os = "macos")]
    summoned: bool,
    style: crate::editor::markup::Style,
    /// An input method can open for the label being typed.
    composing: bool,
    /// When something last needed memory for pictures.
    #[cfg(target_os = "macos")]
    used: Option<Instant>,
    /// A capture that starts once the editor has left full screen.
    #[cfg(target_os = "macos")]
    upcoming: Option<(Action, Instant)>,
    #[cfg(target_os = "macos")]
    colors: Option<crate::macos::colors::Colors>,
    /// Someone was told where Snipbara goes when its windows close.
    #[cfg(target_os = "macos")]
    left: bool,
    #[cfg(target_os = "linux")]
    rested: bool,
    #[cfg(target_os = "linux")]
    desktop: crate::linux::Desktop,
    /// What stays on the screen without our window.
    #[cfg(target_os = "linux")]
    floating: floating::Floating,
    #[cfg(target_os = "macos")]
    desk: bar::Desk,
    #[cfg(not(windows))]
    reel: Option<recent::Strip>,
    #[cfg(not(windows))]
    hindsight: hindsight::Hindsight,
    /// The last press on the picture, to notice a double click.
    clicked: Option<(Instant, Point)>,
    /// The last message and since when it is there.
    told: (Notice, Instant),
    /// What the panel beside the picture shows.
    tab: crate::ui::Tab,
    /// Nothing on screen can show a frame. Keep the menu bar current without
    /// submitting work to the GPU.
    pub occluded: bool,
}

impl App {
    pub fn open(
        events: &ActiveEventLoop,
        _proxy: winit::event_loop::EventLoopProxy<Action>,
        #[cfg(target_os = "linux")] desktop: crate::linux::Desktop,
    ) -> Result<Self> {
        let settings = crate::settings::Settings::load();
        #[cfg(target_os = "macos")]
        crate::speech::prefer_whisper(settings.whisper);
        let size = f64::from(settings.size) / 100.;
        let (w, h) = view::first_size();
        let first = LogicalSize::new(w * size, h * size);
        // Whoever started Snipbara may have passed one on.
        #[cfg(target_os = "linux")]
        let token = std::env::var("XDG_ACTIVATION_TOKEN").ok();
        #[cfg(not(target_os = "linux"))]
        let token = None;
        let window = Arc::new(events.create_window(view::attributes(Some(first), token)?)?);
        #[cfg(windows)]
        window.set_content_protected(true);
        let mut canvas = Canvas::new(window.clone())?;
        canvas.scale *= size as f32;
        let proxy = _proxy.clone();
        let wake: media::Wake = Arc::new(move || {
            crate::ui::send(&proxy, Wake);
        });
        let mut app = Self {
            now: Now::Home,
            arranged: Stage::Home,
            #[cfg(target_os = "macos")]
            aside: vec![],
            #[cfg(not(windows))]
            reading: None,
            #[cfg(target_os = "macos")]
            preparing: None,
            #[cfg(not(windows))]
            shelf: Default::default(),
            #[cfg(not(windows))]
            sent: Default::default(),
            #[cfg(not(windows))]
            past: Default::default(),
            #[cfg(target_os = "macos")]
            menus: crate::macos::Menus::install(_proxy),
            reader: crate::access::Reader::new(events, &window, &wake),
            wake,
            #[cfg(target_os = "macos")]
            window,
            #[cfg(not(target_os = "macos"))]
            window: pane::Pane::new(window),
            canvas,
            modifiers: ModifiersState::empty(),
            controls: Controls::default(),
            #[cfg(not(target_os = "macos"))]
            beat: crate::spring::Beat::default(),
            error: None,
            notice: Notice::Nothing,
            #[cfg(not(windows))]
            teacher: tips::Teacher::default(),
            confirm_close: None,
            exit: false,
            data: Scratch::new()?,
            counter: 0,
            asked_size: None,
            clipboard: None,
            pasted: None,
            rate: settings.rate,
            pending: vec![],
            wall: None,
            #[cfg(target_os = "macos")]
            latest: vec![],
            button: input::Button::default(),
            #[cfg(target_os = "macos")]
            grabbed: None,
            #[cfg(not(windows))]
            hindsight: Default::default(),
            settings,
            shortcuts: Default::default(),
            #[cfg(target_os = "macos")]
            settings_window: None,
            #[cfg(not(target_os = "macos"))]
            prefs: None,
            #[cfg(target_os = "macos")]
            guide: None,
            #[cfg(target_os = "macos")]
            granting: None,
            #[cfg(target_os = "macos")]
            welcome: None,
            #[cfg(target_os = "macos")]
            summoned: false,
            style: Default::default(),
            composing: false,
            #[cfg(target_os = "macos")]
            used: Some(Instant::now()),
            #[cfg(target_os = "macos")]
            upcoming: None,
            #[cfg(target_os = "macos")]
            colors: None,
            #[cfg(target_os = "macos")]
            left: false,
            #[cfg(target_os = "linux")]
            rested: false,
            #[cfg(target_os = "linux")]
            desktop,
            #[cfg(target_os = "linux")]
            floating: Default::default(),
            #[cfg(target_os = "macos")]
            desk: Default::default(),
            #[cfg(not(windows))]
            reel: None,
            clicked: None,
            told: (Notice::Nothing, Instant::now()),
            tab: Default::default(),
            occluded: false,
        };
        app.refresh_home();
        // At login the menu bar is enough.
        #[cfg(target_os = "macos")]
        {
            app.occluded = true;
            if app.settings.welcomed || !crate::macos::grant::packaged() {
                // Nothing to explain.
            } else if !crate::macos::login::launched() && std::env::args_os().len() == 1 {
                app.open_welcome(false);
            }
            if app.welcome.is_none() && !crate::macos::login::launched() {
                app.rest();
                // The news goes above the bar.
                app.sync_bar();
                app.tell_pending();
            }
            app.prepare_reading();
        }
        // The bar is enough where it can float. Nobody has seen the window yet.
        #[cfg(target_os = "linux")]
        app.prepare_floating();
        #[cfg(target_os = "linux")]
        let shows = !app.may_rest();
        #[cfg(target_os = "linux")]
        if !shows {
            app.drop_window();
            if std::env::args_os().len() == 1 {
                app.floating.resting = Some(Rest::Asked);
                app.tell_pending();
            }
        }
        #[cfg(windows)]
        let shows = true;
        #[cfg(not(target_os = "macos"))]
        if shows {
            app.draw();
            app.window.set_visible(true);
        }
        app.window.request_redraw();
        // On Linux they come in like the ones of a second start.
        #[cfg(not(target_os = "linux"))]
        if std::env::args_os().any(|arg| arg == "--demo") {
            app.act(Demo);
        } else {
            // Several pictures end up side by side, like a drop.
            for file in std::env::args_os().skip(1).map(PathBuf::from) {
                if file.is_file() {
                    app.drop_file(file);
                }
            }
        }
        Ok(app)
    }

    pub fn exiting(&mut self) -> bool {
        #[cfg(not(windows))]
        if self.exit {
            self.hindsight.end();
        }
        self.exit
    }

    /// Whether this is about our window. A screen reader hears of it first.
    pub fn reads(
        &mut self,
        id: winit::window::WindowId,
        event: &winit::event::WindowEvent,
    ) -> bool {
        #[cfg(target_os = "macos")]
        let window = Some(&*self.window);
        #[cfg(not(target_os = "macos"))]
        let window = self.window.get();
        let Some(window) = window.filter(|w| w.id() == id) else {
            return false;
        };
        self.reader.event(window, event);
        true
    }

    pub fn redraw(&self) {
        self.window.request_redraw();
    }

    pub fn resized(&mut self, size: winit::dpi::PhysicalSize<u32>) {
        let density = self.density() as f32;
        self.canvas.resize(size.width, size.height, density);
        self.redraw();
    }

    pub fn rescaled(&mut self) {
        self.resized(self.window.inner_size());
    }

    /// The last time ended in the middle of something. A Mac tells people
    /// about that itself.
    #[cfg(not(target_os = "macos"))]
    pub fn confess(&mut self) {
        #[cfg(target_os = "linux")]
        if self.window.away() {
            return crate::linux::say(
                "Snipbara stopped unexpectedly last time",
                "Its icon in the tray has Copy Log for a Bug Report in its menu.",
            );
        }
        self.error = Some(
            "Snipbara stopped unexpectedly last time. Settings → Help has the log of what happened, for a bug report"
                .into(),
        );
        self.redraw();
    }
    fn temp_file(&mut self, ext: &str) -> PathBuf {
        self.counter += 1;
        self.data
            .path()
            .join(format!("Snipbara {:03}.{ext}", self.counter))
    }

    /// What went on before lets go of everything it had.
    fn put(&mut self, next: Now) {
        // Nobody can answer a question about something that is gone.
        self.confirm_close = None;
        #[cfg(not(target_os = "macos"))]
        {
            self.prefs = None;
        }
        match std::mem::replace(&mut self.now, next) {
            // Other apps may still read what someone dragged there.
            #[cfg(target_os = "macos")]
            Now::Review(open) => self.sent.park(open.outbox.sent()),
            before => drop(before),
        }
    }

    /// Go on with something else.
    fn go(&mut self, next: Now) {
        self.put(next);
        self.arrange();
    }

    /// Nothing goes on any more.
    fn home(&mut self) {
        // An unreadable index must never turn a video save into permission
        // to delete the original take. Keep it in Recover for another try.
        if let Now::Review(open) = &self.now
            && !open.feedback.session.restoring()
            && let Some(take) = open.clip().and_then(Clip::recovery)
            && !take.kept()
        {
            take.discard();
        }
        #[cfg(target_os = "linux")]
        if self.may_rest() {
            // The bar is enough between captures. Without a tray nothing else
            // leads back to Snipbara.
            if !self.desktop.tray() {
                self.floating.resting.get_or_insert(Rest::Asked);
            }
            self.floating.handed = self.overlaid() && self.floating.resting.is_some();
            self.window.go_away();
        }
        // Without a window before the capture, there is none after it.
        #[cfg(target_os = "linux")]
        let away = match &self.now {
            _ if self.may_rest() => true,
            Now::Choosing(choosing) if choosing.quiet => {
                self.window.go_away();
                true
            }
            // It only closed because nobody could see it.
            Now::Choosing(_) if self.overlaid() => false,
            _ => self.window.away(),
        };
        #[cfg(not(target_os = "linux"))]
        let away = false;
        #[cfg(target_os = "linux")]
        let filled = !self.overlaid();
        #[cfg(windows)]
        let filled = true;
        #[cfg(not(target_os = "macos"))]
        if !away && filled && matches!(self.now, Now::Choosing(_)) {
            self.window.uncover();
        }
        #[cfg(target_os = "linux")]
        self.uncover_window();
        self.put(Now::Home);
        self.canvas.clear_picture();
        if !away {
            self.unminimize();
        }
        if !self.exit {
            self.refresh_home();
        }
    }

    /// Something went wrong, and there is nothing to go on with.
    fn call_off(&mut self, e: anyhow::Error) {
        self.home();
        self.fail(e);
    }

    /// Something that someone asked for didn’t work. A choice starts from the
    /// beginning, but nothing that holds a capture ends because of that.
    fn stumble(&mut self, e: anyhow::Error) {
        match &self.now {
            Now::Home | Now::Opening(_) | Now::Waiting(_) | Now::Selecting(_) => self.home(),
            #[cfg(not(target_os = "macos"))]
            Now::Choosing(_) => self.home(),
            #[cfg(target_os = "linux")]
            Now::Counting(_) => self.home(),
            #[cfg(target_os = "macos")]
            Now::Picking(_) | Now::Counting(_) | Now::Asking(_) => self.home(),
            #[cfg(not(windows))]
            Now::Scrolling(_) => {}
            Now::Shooting(_)
            | Now::Recovering(_)
            | Now::Recording(_)
            | Now::Finishing(_)
            | Now::Review(_) => {}
        }
        self.fail(e);
    }

    fn refresh_home(&mut self) {
        let error = self.load_takes().err();
        self.arrange();
        if let Some(e) = error {
            self.fail(e);
        }
    }

    fn restore(&mut self, take: Recovery) {
        let again = take.kept();
        let path = self.temp_file("mp4");
        let job = jobs::work(self.wake.clone(), move |work| {
            let clip = take.restore(&path, work)?;
            let thumbnails = clip.thumbnails(work).unwrap_or_else(|e| {
                // The movie itself is fine.
                note!("No pictures for the timeline: {e:#}");
                vec![]
            });
            Ok((clip, thumbnails))
        });
        self.go(Now::Recovering(Recovering {
            job,
            again,
            #[cfg(target_os = "linux")]
            since: Instant::now(),
        }));
    }

    fn poll_recovering(&mut self) {
        let Some(Recovering {
            job,
            again,
            #[cfg(target_os = "linux")]
            since,
        }) = take!(self, Recovering)
        else {
            return;
        };
        let wanted = job.wanted();
        match job.finish() {
            // Until then a cancelled one still holds on to its take.
            Err(job) => {
                self.now = Now::Recovering(Recovering {
                    job,
                    again,
                    #[cfg(target_os = "linux")]
                    since,
                });
            }
            Ok(_) if !wanted => self.home(),
            Ok((Ok((clip, thumbnails)), ())) => {
                let title = capture::title(&clip);
                self.review(clip, title, thumbnails);
            }
            Ok((Err(e), ())) => self.call_off(e),
        }
    }

    /// Release the previous handles first. Each holds the lock of its take.
    fn load_takes(&mut self) -> Result<()> {
        self.pending.clear();
        let takes = recovery_root().and_then(|root| Recovery::discover(&root))?;
        let (_kept, pending) = takes.into_iter().partition(Recovery::kept);
        self.pending = pending;
        #[cfg(not(windows))]
        self.load_recent(_kept);
        Ok(())
    }

    fn fail(&mut self, e: anyhow::Error) {
        note!("{e:#}");
        #[cfg(target_os = "macos")]
        if !self.in_sight() {
            let offer = e
                .is::<crate::capture::Refused>()
                .then_some(news::Offer::Allow(crate::macos::grant::Need::Screen));
            self.tell(crate::icons::Icon::Warning, &e.to_string(), "", offer);
            return;
        }
        #[cfg(target_os = "linux")]
        if self.window.away() {
            if let Some(missing) = e.downcast_ref::<crate::linux::reading::Missing>() {
                let offer = missing.command.map(news::Offer::Reader);
                let command = missing.command.unwrap_or_default();
                self.tell(crate::icons::Icon::Warning, missing.why(), command, offer);
                return;
            }
            let words = e.to_string();
            if words != crate::capture::CANCELLED {
                self.tell(crate::icons::Icon::Warning, &words, "", None);
            }
            return;
        }
        self.error = Some(e.to_string());
        self.window.request_redraw();
    }

    pub fn tick(&mut self) -> Option<Duration> {
        let (settle, due) = self.canvas.settle();
        if due {
            self.window.request_redraw();
        }
        self.listen();
        #[cfg(target_os = "macos")]
        {
            self.poll_settings();
            self.poll_granting();
            self.poll_welcome();
            self.poll_shots();
            self.poll_bar();
            let shelf = self.poll_shelf();
            let reel = self.poll_reel();
            let guide = self.poll_guide();
            let next = self.keep_up();
            self.poll_aside();
            self.poll_colors();
            self.settle_window();
            let scan = self.scan_patience();
            let tip = self.tip_patience();
            let live = self.poll_live();
            let bar = self.sync_bar();
            let news = self.news_patience();
            let lesson = self.poll_tips();
            let tidy = self.tidy();
            let kept = self.keep_edit();
            let past = self.poll_hindsight();
            // Nothing asks a hidden window to draw, and that updates them.
            if self.occluded || !self.in_sight() {
                self.sync_menus();
            }
            [
                shelf, reel, guide, next, scan, tip, live, bar, news, lesson, tidy, settle, kept,
                past,
            ]
            .into_iter()
            .flatten()
            .min()
        }
        #[cfg(not(target_os = "macos"))]
        {
            #[cfg(target_os = "linux")]
            self.poll_desktop();
            #[cfg(target_os = "linux")]
            self.poll_shots();
            #[cfg(target_os = "linux")]
            let shelf = [self.poll_shelf(), self.poll_reel()]
                .into_iter()
                .flatten()
                .min();
            #[cfg(not(target_os = "linux"))]
            let shelf = None;
            let next = self.keep_up();
            let news = self.news_patience();
            #[cfg(target_os = "linux")]
            let lesson = [self.poll_tips(), self.say_reading()]
                .into_iter()
                .flatten()
                .min();
            #[cfg(not(target_os = "linux"))]
            let lesson = None;
            #[cfg(target_os = "linux")]
            let floating = self.sync_floating();
            #[cfg(not(target_os = "linux"))]
            let floating = None;
            #[cfg(target_os = "linux")]
            let past = self.poll_hindsight();
            #[cfg(not(target_os = "linux"))]
            let past = None;
            [
                shelf,
                past,
                next,
                self.tip_patience(),
                self.over_patience(),
                news,
                lesson,
                settle,
                floating,
                self.keep_edit(),
            ]
            .into_iter()
            .flatten()
            .min()
        }
    }

    /// Freed pictures go back to macOS once nothing needs new ones. Before
    /// that the next capture can use their memory, which is faster.
    #[cfg(target_os = "macos")]
    fn tidy(&mut self) -> Option<Duration> {
        let working = self.reel.is_some() || self.shelf.working();
        if !matches!(self.now, Now::Home) || !self.aside.is_empty() || working {
            if self.used.replace(Instant::now()).is_none() {
                crate::macos::memory::save_up();
            }
            return None;
        }
        let left = Duration::from_secs(5).saturating_sub(self.used?.elapsed());
        if left.is_zero() {
            self.used = None;
            crate::macos::memory::give_back();
            return None;
        }
        Some(left)
    }

    /// What just happened leaves the picture again by itself. The footer of a
    /// recording keeps it.
    fn news_patience(&mut self) -> Option<Duration> {
        if self.told.0 != self.notice {
            self.told = (self.notice.clone(), Instant::now());
        }
        let still = self.now.open().is_some_and(|open| open.editor.fps == 0);
        let stay = self.notice.stays().filter(|_| still)?;
        let left = stay.saturating_sub(self.told.1.elapsed());
        if left.is_zero() {
            self.notice = Notice::Nothing;
            self.window.request_redraw();
            return None;
        }
        Some(left)
    }

    /// Take in what was finished in the background. Returns when to look again
    /// if nothing else happens.
    fn keep_up(&mut self) -> Option<Duration> {
        let next = loop {
            let before = std::mem::discriminant(&self.now);
            let next = self.advance();
            // Whatever comes next has a pace of its own.
            if before == std::mem::discriminant(&self.now) {
                break next;
            }
        };
        if self.arranged != self.now.stage() {
            self.arrange();
        }
        next
    }

    fn advance(&mut self) -> Option<Duration> {
        #[cfg(not(windows))]
        self.poll_tools();
        self.poll_feedback();
        self.poll_following();
        self.poll_captions();
        self.poll_lulls();
        self.poll_waves();
        self.poll_hanging();
        self.poll_adding();
        self.recording_update();
        match &self.now {
            Now::Home | Now::Selecting(_) | Now::Finishing(_) => return None,
            #[cfg(not(target_os = "macos"))]
            Now::Choosing(_) => return None,
            #[cfg(target_os = "linux")]
            Now::Counting(_) => return None,
            Now::Opening(_) => self.poll_opening(),
            Now::Waiting(_) => {
                self.poll_waiting();
                #[cfg(target_os = "linux")]
                if let Now::Waiting(waiting) = &mut self.now {
                    let wait = waiting.brief();
                    // Once is enough. Redrawing asks for this again.
                    if wait.is_none() && !std::mem::replace(&mut waiting.told, true) {
                        self.window.request_redraw();
                    }
                    return wait;
                }
            }
            #[cfg(target_os = "macos")]
            Now::Picking(_) => self.poll_pick(),
            #[cfg(target_os = "macos")]
            Now::Counting(_) => return self.poll_wait(),
            Now::Shooting(_) => self.poll_shooting(),
            #[cfg(not(windows))]
            Now::Scrolling(_) => return self.poll_scroll(),
            Now::Recovering(_) => self.poll_recovering(),
            #[cfg(target_os = "macos")]
            Now::Asking(_) => self.poll_asking(),
            Now::Recording(_) => {
                self.poll_again();
                return self.poll_recording();
            }
            Now::Review(_) => {
                self.poll_export();
                #[cfg(target_os = "macos")]
                self.poll_outbox();
                return self.playback();
            }
        }
        None
    }

    pub(super) fn close(&mut self, leave: Leave) {
        #[cfg(not(windows))]
        let exit = leave == Leave::App;
        #[cfg(not(windows))]
        if self.end_tools() && !exit {
            return;
        }
        if self.panel_action(Back) {
            return;
        }
        self.finish_typing();
        if let Now::Review(open) = &self.now
            && let Err(e) = open.store_edit()
        {
            self.fail(e.context("Could not keep your edits"));
            self.confirm_close = Some(leave);
            return;
        }
        match &mut self.now {
            Now::Recording(_) => self.stop(),
            Now::Finishing(_) | Now::Shooting(_) => {}
            Now::Recovering(recovering) => {
                recovering.job.cancel();
                self.exit = leave == Leave::App;
                self.window.request_redraw();
            }
            #[cfg(target_os = "macos")]
            Now::Review(open) if open.outbox.delivering() => {
                self.notice = Notice::Dropping;
                self.window.request_redraw();
            }
            Now::Review(open) if open.export.is_some() || open.clip().is_none() => {
                self.notice = Notice::Work("Finishing your video…");
                self.window.request_redraw();
            }
            #[cfg(not(windows))]
            _ if exit && self.shelf.busy() => self.shelf.quit_when_ready(),
            Now::Review(open) if open.unsaved() => {
                open.playing = None;
                self.confirm_close = Some(leave);
                self.controls.focus = Some(Keep);
                self.window.request_redraw();
            }
            Now::Home | Now::Opening(_) | Now::Waiting(_) | Now::Selecting(_) | Now::Review(_) => {
                self.let_close(leave);
            }
            #[cfg(target_os = "macos")]
            Now::Picking(_) | Now::Asking(_) => self.let_close(leave),
            #[cfg(not(windows))]
            Now::Counting(_) | Now::Scrolling(_) => self.let_close(leave),
            #[cfg(not(target_os = "macos"))]
            Now::Choosing(_) => self.let_close(leave),
        }
    }

    #[cfg(windows)]
    pub fn close_window(&mut self) {
        self.close(Leave::App);
    }

    /// Nothing about it would be lost.
    fn let_close(&mut self, leave: Leave) {
        let exit = leave == Leave::App;
        // Each editor that waits comes back and says if it has to stay.
        #[cfg(target_os = "macos")]
        if exit && !self.aside.is_empty() {
            self.home();
            self.bring_back();
            return self.close(Leave::App);
        }
        self.exit = exit;
        if self.now.open().is_some() {
            self.keep_size();
        }
        #[cfg(not(windows))]
        let edited = self.now.open().is_some();
        self.home();
        // The way on from an editor is the next capture.
        #[cfg(target_os = "macos")]
        if edited && !exit && self.aside.is_empty() {
            self.wait_as(Rest::Back);
        }
        #[cfg(target_os = "linux")]
        if edited && !exit && self.may_rest() {
            self.wait_as(Rest::Back);
        } else if leave == Leave::Window {
            self.rest();
        }
    }

    #[cfg(target_os = "macos")]
    pub fn drain_menu(&mut self) {
        while !self.exit
            && let Some(action) = self.menus.next_command()
        {
            match action {
                Show => self.come_back(),
                Settings => self.open_settings(),
                UnlockPins => self.shelf.unlock_pins(),
                RemovePins => self.shelf.remove_pins(),
                Reopen if std::mem::take(&mut self.summoned) => {}
                // Restoring a minimized window stays the user's choice.
                Reopen if self.window.is_minimized() == Some(true) => {}
                Reopen if !self.in_sight() => self.come_back(),
                Reopen => {}
                Windowed => self.go_on(),
                Behind => self.keep_keys(),
                CloseWindow if self.close_settings() || self.close_welcome() => {}
                CloseWindow if self.colors.as_ref().is_some_and(|c| c.close_if_key()) => {}
                CloseWindow => self.close_window(),
                Leave => self.leave(),
                _ => self.act(action),
            }
        }
        while !self.exit
            && let Some(request) = links::next()
        {
            match request {
                links::Request::File(path) => self.open_from_outside(path),
                links::Request::Do(Show) => self.come_back(),
                links::Request::Do(action) => self.act(action),
            }
        }
    }

    /// Someone asked for Snipbara. Between captures that is the bar.
    #[cfg(target_os = "macos")]
    fn come_back(&mut self) {
        match (&self.now, &self.welcome) {
            (Now::Home, Some(welcome)) => welcome.front(),
            (Now::Home, None) => self.rest(),
            _ if self.windowed_stage() => self.reveal_window(true),
            _ => {}
        }
    }

    /// Whether someone can see the main window, as far as that is up to us.
    #[cfg(target_os = "macos")]
    pub(super) fn in_sight(&self) -> bool {
        !self.vanished() && !self.desk.leaving && self.window.is_visible() != Some(false)
    }

    /// The window shows nothing while the editor in it waits.
    #[cfg(target_os = "macos")]
    fn vanished(&self) -> bool {
        !self.aside.is_empty() && !self.windowed_stage()
    }

    /// Bring the window back from Close, Hide or the Dock. Only take focus
    /// when the user asked for Snipbara.
    #[cfg(target_os = "macos")]
    pub(super) fn reveal_window(&mut self, focus: bool) {
        crate::macos::unhide();
        self.unminimize();
        crate::macos::chrome::come_along(&self.window, || {
            self.window.set_visible(true);
            self.occluded = false;
            if focus {
                self.window.focus_window();
            }
        });
        self.window.request_redraw();
    }

    /// Close the editor first. With nothing open, put the bar away and stay in
    /// the menu bar.
    #[cfg(target_os = "macos")]
    pub fn close_window(&mut self) {
        if self.now.open().is_some() && self.inspecting() {
            // The window closes, not only the search in it.
            self.end_tools();
        }
        let home = matches!(self.now, Now::Home);
        if home && self.confirm_close.is_none() && self.reading.is_none() {
            self.put_away();
        } else {
            self.close(Leave::Editor);
        }
    }

    /// Every window closes, and Snipbara stays in the menu bar. People press
    /// Command-Q to be done with a window, and then the shortcut would be gone.
    #[cfg(target_os = "macos")]
    pub(super) fn leave(&mut self) {
        if let Some(panel) = &self.settings_window {
            panel.close();
        }
        if let Some(welcome) = &self.welcome {
            welcome.close();
        }
        if !matches!(self.now, Now::Home | Now::Review(_)) {
            // The capture ends first.
            return self.close(Leave::Editor);
        }
        while self.now.open().is_some() || !self.aside.is_empty() {
            if !self.clear_editor() {
                // It says why.
                return;
            }
        }
        self.put_away();
        if !std::mem::replace(&mut self.left, true) {
            self.tell(
                crate::icons::Icon::Area,
                "Snipbara stays in the menu bar",
                "Quit it from there.",
                None,
            );
        }
    }

    pub fn act(&mut self, a: Action) {
        // It also works while there is an editor.
        #[cfg(target_os = "linux")]
        if let Global(id, true) = a
            && self.shortcuts.find(id) == Some(crate::settings::Global::Capture)
        {
            return self.capture_now(None);
        }
        let a = match a {
            Global(id, pressed) => match self.global(id, pressed) {
                Some(a) => a,
                None => return,
            },
            a => a,
        };
        // An error that sends someone there stays on the screen.
        if a == ShowLog {
            if let Err(e) = show_log() {
                self.fail(e);
            }
            return;
        }
        if let Browse(site) = a {
            return browse(site);
        }
        if self.confirm_close.is_some() && !matches!(a, Discard | Keep) {
            return;
        }
        if a == Copy
            && let Some(part) = self.now.editor().and_then(Editor::typed_part)
        {
            // What is selected in a label comes before the picture.
            if let Err(e) = self.overwrite().and_then(|c| Ok(c.set_text(part)?)) {
                self.fail(e);
            }
            return;
        }
        if !matches!(a, Ink(_) | Weight(_) | Fill) {
            self.finish_typing();
        }
        #[cfg(target_os = "macos")]
        let sharing = matches!(a, Share | PinPicture | SaveNow);
        #[cfg(not(target_os = "macos"))]
        let sharing = false;
        if (sharing
            || matches!(
                a,
                Copy | Save | ShareReview | CopyReview | SaveGuide | CopyGuide | ExportTracks
            ))
            && self.now.editor().is_some_and(Editor::dragging)
        {
            self.notice = Notice::news("Finish the edit or press Esc before sharing");
            self.window.request_redraw();
            return;
        }
        #[cfg(target_os = "macos")]
        if matches!(
            a,
            Select | ChooseWindow | SameArea | Start(..) | Inspect(crate::analysis::Command::Quick)
        ) && self.may_capture()
            && (self.screen_refused() || self.leave_full_screen(a) || !self.set_aside())
        {
            return;
        }
        // The menu says Cut for both.
        if a == Cut && self.now.editor().is_some_and(|ed| ed.typing.is_some()) {
            self.type_key(winit::keyboard::KeyCode::KeyX, None, true, false);
            return;
        }
        let picked = |ed: &Editor| ed.selected.is_none() && ed.picked().is_some();
        let a = match a {
            Erase if self.now.editor().is_some_and(picked) => TakeBack,
            a => a,
        };
        self.error = None;
        self.controls.focus = None;
        if self.panel_action(a) {
            return;
        }
        #[cfg(not(windows))]
        if self.tool_action(a) {
            return;
        }
        if self.mark_action(a) || self.queue(a) {
            return;
        }
        let result = match (a, self.now.stage()) {
            (Recover, Stage::Home) if !self.pending.is_empty() => {
                self.restore(self.pending[0].clone());
                Ok(())
            }
            #[cfg(not(target_os = "macos"))]
            (NextTake, Stage::Home) if self.pending.len() > 1 => {
                self.pending.rotate_left(1);
                Ok(())
            }
            #[cfg(not(target_os = "macos"))]
            (DiscardTake, Stage::Home) if !self.pending.is_empty() => {
                self.confirm_close = Some(Leave::Editor);
                self.controls.focus = Some(Keep);
                Ok(())
            }
            #[cfg(target_os = "macos")]
            (ChooseWindow, Stage::Home) => self.choose(|p| p.aim(crate::plan::Aim::Window)),
            #[cfg(target_os = "macos")]
            (Start(film, aim), Stage::Home) => self.choose(|p| {
                p.film(film.unwrap_or(p.film));
                p.aim(aim);
            }),
            #[cfg(target_os = "macos")]
            (Recent(index), Stage::Home | Stage::Review) => {
                self.open_latest(index);
                Ok(())
            }
            #[cfg(not(windows))]
            (SameArea, Stage::Home) => self.same_area(),
            #[cfg(not(windows))]
            (KeepLast, Stage::Home | Stage::Review) => self.keep_last(),
            #[cfg(target_os = "macos")]
            (Select, Stage::Home) => self.choose(crate::plan::Plan::usual),
            #[cfg(not(target_os = "macos"))]
            (Select, Stage::Home) => {
                self.plan(crate::plan::Plan::usual);
                self.select(false)
            }
            (Demo, Stage::Home) => self.select(true),
            #[cfg(not(target_os = "macos"))]
            (Bar(press), Stage::Choosing) => self.press_bar(press),
            #[cfg(target_os = "linux")]
            (Bar(press), Stage::Counting) => self.press_count(press),
            #[cfg(target_os = "linux")]
            (Bar(press), Stage::Scrolling) => {
                self.press_page(press);
                Ok(())
            }
            #[cfg(target_os = "linux")]
            (Bar(press), Stage::Recording) => self.steer(press),
            #[cfg(target_os = "linux")]
            (Bar(press), Stage::Home) => self.press_rest(press),
            #[cfg(target_os = "linux")]
            (Bar(crate::bar::Press::Step | crate::bar::Press::Away), Stage::Recovering) => {
                self.close(Leave::Editor);
                Ok(())
            }
            (Open, Stage::Home | Stage::Review) => self.choose_file(),
            (Paste, Stage::Home) => self.open_clipboard(),
            (Paste, Stage::Review) if self.may_add() => self.open_clipboard(),
            (AddPicture, Stage::Review) if self.may_add() => self.add_picture(),
            #[cfg(target_os = "macos")]
            (ChoosePicture, Stage::Review) if self.may_add() => self.choose_picture(),
            #[cfg(target_os = "macos")]
            (Lay(index), Stage::Review) if self.may_add() => self.lay_latest(index),
            (Beside, Stage::Review) if self.may_add() => self.place_beside(),
            (SaveProject, Stage::Review) => self.save_project(),
            #[cfg(target_os = "macos")]
            (Settings, _) => {
                self.open_settings();
                Ok(())
            }
            #[cfg(not(target_os = "macos"))]
            (Settings, _) => {
                self.open_prefs(None);
                Ok(())
            }
            // Nothing else ends because one of them didn't work.
            #[cfg(not(target_os = "macos"))]
            (Change(change), _) => {
                if let Err(e) = self.change_setting(change) {
                    self.fail(e);
                }
                Ok(())
            }
            #[cfg(target_os = "macos")]
            (Welcome, Stage::Home) => {
                self.open_welcome(true);
                Ok(())
            }
            #[cfg(target_os = "macos")]
            (Captures, Stage::Home | Stage::Review) => {
                self.open_reel();
                Ok(())
            }
            #[cfg(target_os = "linux")]
            (Captures, Stage::Home | Stage::Review) => {
                self.show_past();
                Ok(())
            }
            (Mic, Stage::SelectArea) => self.flip(|shot| &mut shot.audio.microphone),
            (SystemSound, Stage::SelectArea) => self.flip(|shot| &mut shot.audio.system),
            #[cfg(target_os = "macos")]
            (Webcam, Stage::SelectArea) => self.flip(|shot| &mut shot.film),
            (Record | Still, Stage::SelectArea) => self.record(a == Record),
            #[cfg(target_os = "macos")]
            (AutoScroll, Stage::Scrolling) => self.auto_scroll(),
            #[cfg(target_os = "macos")]
            (Stop, Stage::Picking) => self.choose_again(),
            #[cfg(not(windows))]
            (Stop, Stage::Scrolling) => {
                self.stop();
                Ok(())
            }
            (RetryMarks | Mark, Stage::Recording) | (RetryMarks | EditMarks(_), Stage::Review)
                if self.now.feedback().is_some_and(|f| f.session.failed()) =>
            {
                self.notice = Notice::Nothing;
                if let Some(feedback) = self.now.feedback_mut() {
                    feedback.session.retry(self.wake.clone());
                }
                Ok(())
            }
            (Mark, Stage::Recording) => self.mark(),
            (EditMarks(index), Stage::Review) => self.open_marks(index),
            (AddNote, Stage::Review) => self.add_note(),
            (NoteClicks, Stage::Review) => self.note_clicks(),
            (Visit(index), Stage::Review) => {
                if let Now::Review(open) = &mut self.now
                    && let Some(mark) = open.feedback.session.marks().get(index)
                {
                    open.playing = None;
                    open.editor.visit(mark.tick);
                    open.seek(&mut self.canvas);
                }
                Ok(())
            }
            (AddMark | CancelMark, Stage::Recording) => {
                self.end_mark(a == AddMark);
                Ok(())
            }
            (Undo, Stage::Recording) => {
                let draft = self.now.feedback_mut().and_then(Feedback::active_mut);
                if let Some(draft) = draft {
                    draft.undo();
                }
                Ok(())
            }
            (Pause, Stage::Recording) => {
                self.pause();
                Ok(())
            }
            #[cfg(not(target_os = "macos"))]
            (StartOver, Stage::Recording) => self.press_over(),
            #[cfg(target_os = "macos")]
            (StartOver, Stage::Recording) => self.ask_again(),
            (Stop, Stage::Recording) => {
                self.stop();
                Ok(())
            }
            (Play, Stage::Review) => {
                self.play();
                Ok(())
            }
            (Copy, Stage::Review) => self.share(Want::File(To::Clipboard)),
            (Save, Stage::Review) => self.share(Want::File(To::Asked)),
            #[cfg(target_os = "macos")]
            (SaveNow, Stage::Review) => self.share(Want::File(To::Folder)),
            (CopyReview, Stage::Review) => self.share(Want::Review { copy: true }),
            (ShareReview, Stage::Review) => self.share(Want::Review { copy: false }),
            (CopyGuide, Stage::Review) => self.share(Want::Guide { copy: true }),
            (SaveGuide, Stage::Review) => self.share(Want::Guide { copy: false }),
            (ExportTracks, Stage::Review) => self.share(Want::Tracks),
            (Say(crate::editor::captions::Say::Listen), Stage::Review) => self.write_captions(),
            (CutPauses, Stage::Review) => self.cut_lulls(),
            (Mute(track), Stage::Review) => {
                if let Some(ed) = self.now.editor_mut() {
                    ed.mute(track);
                }
                self.edited();
                Ok(())
            }
            (Undo, Stage::Review | Stage::SelectArea) => self.change(|ed| ed.undo(false)),
            (Redo, Stage::Review | Stage::SelectArea) => self.change(|ed| ed.undo(true)),
            #[cfg(target_os = "macos")]
            (Share, Stage::Review) => self.offer(),
            #[cfg(target_os = "macos")]
            (PinPicture, Stage::Review) => self.share(Want::Pin),
            #[cfg(target_os = "macos")]
            (ShowFile, Stage::Review) => {
                if let Some(path) = self.now.open().and_then(|o| o.saved_file.as_ref()) {
                    crate::macos::show_in_finder(path);
                }
                Ok(())
            }
            // It goes into the tray, and the first time it says so.
            #[cfg(target_os = "linux")]
            (Back, _) if self.may_rest() && self.desktop.tray() => {
                self.close(Leave::Window);
                Ok(())
            }
            (Back | Quit, _) => {
                self.close(if a == Quit { Leave::App } else { Leave::Editor });
                Ok(())
            }
            (Keep, _) => {
                self.confirm_close = None;
                Ok(())
            }
            (Discard, _) => {
                if let Some(leave) = self.confirm_close.take() {
                    if matches!(self.now, Now::Home) && !self.pending.is_empty() {
                        self.pending.remove(0).discard();
                    }
                    self.let_close(leave);
                }
                Ok(())
            }
            // All of them by name. A new one doesn't compile until it is
            // here or has something to do.
            #[cfg(target_os = "macos")]
            (
                Inspect(_) | ChooseWindow | AutoScroll | Webcam | SameArea | KeepLast | Start(..)
                | Recent(_) | Transcribe | SaveNow | AnyInk | Share | ChoosePicture | Lay(_) | Show
                | Welcome | Reopen | CloseWindow | Leave | Captures | ShowFile | PinPicture
                | UnlockPins | RemovePins | Windowed | Behind,
                _,
            ) => self.idle(a),
            #[cfg(target_os = "linux")]
            (Inspect(_) | Captures | SameArea | KeepLast, _) => self.idle(a),
            #[cfg(not(target_os = "macos"))]
            (NextTake | DiscardTake, _) => self.idle(a),
            #[cfg(not(target_os = "macos"))]
            (Bar(_), _) => self.idle(a),
            (
                Select | Demo | Recover | Mic | SystemSound | Mute(_) | Slide(_) | ExportTracks
                | Record | Still | Pause | StartOver | Stop | Mark | RetryMarks | EditMarks(_)
                | AddNote | NoteClicks | SaveGuide | CopyGuide | Visit(_) | MoveMark(_)
                | RemoveMark | AddMark | CancelMark | ShareReview | CopyReview | Follow | Look(_)
                | Format(_) | Fit(_) | Pointer(_) | Say(_) | Film(_) | Cut | Faster | Pace(_)
                | ZoomIn | ZoomClicks | ZoomFollows | CutPauses | TakeBack | Done | Pick(_)
                | Edge(_) | Trim(_) | Loop | Choose | Draw(_) | Ink(_) | Weight(_) | Fill | Erase
                | Duplicate | Restack(_) | Inspector(_) | Undo | Redo | Play | Copy | Save | Open
                | Paste | SaveProject | AddPicture | Beside | Global(..) | ShowLog | Browse(_)
                | Wake,
                _,
            ) => self.idle(a),
        };
        if let Err(e) = result {
            self.stumble(e);
        }
        self.window.request_redraw();
    }

    /// The recorder still writes the end. Do this as soon as it has.
    fn queue(&mut self, a: Action) -> bool {
        let Now::Review(open) = &mut self.now else {
            return false;
        };
        let Media::Writing { queued, .. } = &mut open.media else {
            return false;
        };
        let news = match a {
            Copy => "Copying when ready…",
            CopyReview => "Copying for your agent when ready…",
            CopyGuide => "Copying the guide when ready…",
            NoteClicks => "Writing notes when ready…",
            Save | ShareReview | SaveGuide | ExportTracks => "Opening Save As when ready…",
            #[cfg(target_os = "macos")]
            SaveNow => "Saving when ready…",
            #[cfg(target_os = "macos")]
            Share => "Sharing when ready…",
            Play => "Starting playback…",
            _ => return false,
        };
        *queued = Some(a);
        self.notice = Notice::Work(news);
        self.window.request_redraw();
        true
    }

    /// One step back or forward.
    fn change(&mut self, go: impl FnOnce(&mut Editor)) -> Result<()> {
        let Some(ed) = self.now.editor_mut() else {
            return Ok(());
        };
        let (frame, before) = (ed.frame, ed.edit.clone());
        go(ed);
        let now = &ed.edit;
        let kept = (before.from, before.until, before.cuts()) == (now.from, now.until, now.cuts());
        let moved = ed.frame != frame;
        if let Now::Review(open) = &mut self.now {
            if !kept {
                open.playing = None;
            }
            if moved {
                open.seek(&mut self.canvas);
            }
        }
        self.edited();
        Ok(())
    }

    /// Every command has its moments, and this wasn't one. A button that does
    /// nothing is easier to find when it says so.
    fn idle(&self, a: Action) -> Result<()> {
        if cfg!(debug_assertions) && !matches!(a, Wake | Global(..)) {
            note!("{a:?} does nothing now: {:?}", self.now.stage());
        }
        Ok(())
    }
}
