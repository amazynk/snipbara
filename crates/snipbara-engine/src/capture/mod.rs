//! The source callback owns no rendering or disk work. A slow consumer can
//! retain the latest frame without growing a queue of old surfaces.
#[cfg(target_os = "linux")]
use crate::portal::screen::Shared;
#[cfg(target_os = "linux")]
pub use crate::portal::screen::{Ask, Wish};
use crate::{
    FrameRate, Original,
    jobs::{self, Work},
};
use anyhow::{Result, bail};
pub use platform::Display;
#[cfg(not(windows))]
pub(crate) use platform::Surface;
#[cfg(target_os = "macos")]
pub use platform::{Window, WindowInfo, windows};

#[cfg(any(target_os = "linux", test))]
pub(crate) mod cursor;
mod sample;
#[cfg(not(windows))]
mod scrolling;
mod stitch;
#[cfg(not(windows))]
pub use scrolling::{ScrollCapture, ScrollHandle, ScrollProgress, ScrollShot, Way};
#[cfg(target_os = "linux")]
use std::sync::Weak;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        nonpoison::Mutex,
    },
    thread,
    time::{Duration, Instant},
};
pub use stitch::{Alignment, Stitcher};

/// How long a window needs to disappear. KDE and GNOME take a quarter of a
/// second for that and may begin a little later.
#[cfg(target_os = "linux")]
const LEAVING: Duration = Duration::from_millis(400);

/// When nothing that belongs to a capture is on the screen any more.
#[cfg(target_os = "linux")]
fn free(window: Option<Instant>, dialog: Option<Instant>) -> Option<Instant> {
    window.max(dialog.map(|closed| closed + LEAVING))
}

/// What it says when someone closed the desktop's own choice of a screen.
/// They know that, so nobody has to tell them.
pub const CANCELLED: &str = "Selection cancelled";

/// What it says when the system no longer shows us the screen. Usually someone
/// has stopped it there, with the red dot of the desktop or in the menu bar.
pub const ENDED: &str = "Screen sharing ended";

/// macOS shows us nothing until someone allows it.
#[cfg(target_os = "macos")]
#[derive(Clone, Copy, Debug)]
pub struct Refused;

#[cfg(target_os = "macos")]
impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("macOS doesn’t let Snipbara see the screen")
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Source {
    Display(Display),
    #[cfg(target_os = "macos")]
    Window(Window),
    Sample,
}

/// What a display capture leaves out. The wallpaper always stays.
#[cfg(target_os = "macos")]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Omit {
    /// Files and disks on the desktop.
    pub icons: bool,
    /// Only from recordings. A still keeps what was on screen.
    pub notifications: bool,
}

#[cfg(target_os = "macos")]
impl Omit {
    fn any(self) -> bool {
        self.icons || self.notifications
    }
}

#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod platform;
#[cfg(windows)]
#[path = "windows.rs"]
mod platform;
#[cfg(target_os = "linux")]
#[path = "linux.rs"]
mod platform;

pub use crate::frame::{Area, Frame, MOST_PIXELS};

/// A selected frame. Native screen surfaces stay on the recording path.
/// Only the poster, preview tiles and software encoders need packed pixels.
#[derive(Clone)]
pub(crate) enum SourceFrame {
    Packed(Frame),
    #[cfg(target_os = "macos")]
    Surface(platform::Surface),
    /// The pointer is drawn into it, and can be taken out again.
    #[cfg(target_os = "linux")]
    Pointed(Frame, cursor::Pointer),
}

/// Enough of a picture to tell whether the screen has changed since. It holds
/// no native buffer, because there are only a few of them.
pub(crate) struct Seen(
    #[cfg(target_os = "macos")] Option<u64>,
    #[cfg(not(target_os = "macos"))] Arc<Vec<u8>>,
);

impl Seen {
    pub fn of(source: &SourceFrame) -> Self {
        cfg_select! {
            target_os = "macos" => match source {
                SourceFrame::Surface(surface) => Self(Some(surface.time)),
                SourceFrame::Packed(_) => Self(None),
            },
            target_os = "linux" => match source {
                // The pointer is in the pixels.
                SourceFrame::Packed(frame) | SourceFrame::Pointed(frame, _) => {
                    Self(frame.pixels.clone())
                }
            },
            _ => {{
                let SourceFrame::Packed(frame) = source;
                Self(frame.pixels.clone())
            }}
        }
    }

    pub fn still(&self, now: &SourceFrame) -> bool {
        let now = Self::of(now);
        cfg_select! {
            target_os = "macos" => self.0.is_some() && self.0 == now.0,
            _ => Arc::ptr_eq(&self.0, &now.0),
        }
    }
}

/// A frozen selection. Cloning only retains its backing storage. A native
/// screen buffer need not be mapped until the user keeps the annotation.
#[derive(Clone)]
pub struct Snapshot(pub(crate) SourceFrame);

impl From<Frame> for Snapshot {
    fn from(frame: Frame) -> Self {
        Self(SourceFrame::Packed(frame))
    }
}

impl From<Original> for Snapshot {
    fn from(picture: Original) -> Self {
        picture.into_uncovered().into()
    }
}

impl Snapshot {
    pub fn size(&self) -> Area {
        match &self.0 {
            SourceFrame::Packed(f) => f.rect(),
            #[cfg(target_os = "macos")]
            SourceFrame::Surface(s) => Area::full(s.area.w, s.area.h),
            #[cfg(target_os = "linux")]
            SourceFrame::Pointed(f, _) => f.rect(),
        }
    }

    /// Copies a surface back from the GPU. Packed frames share their pixels.
    pub fn pixels(&self, _: &Work) -> Result<Original> {
        self.0.snapshot().map(Original::from)
    }

    /// Pixels that are in memory already.
    pub fn packed(&self) -> Option<Original> {
        match &self.0 {
            SourceFrame::Packed(frame) => Some(frame.clone().into()),
            #[cfg(target_os = "macos")]
            SourceFrame::Surface(_) => None,
            #[cfg(target_os = "linux")]
            SourceFrame::Pointed(frame, _) => Some(frame.clone().into()),
        }
    }

    /// For local presentation only. The surface covers the entire source.
    /// Display only the supplied selection and never export the raw surface.
    #[cfg(target_os = "macos")]
    pub fn presentation(&self) -> Option<Presentation> {
        let SourceFrame::Surface(surface) = &self.0 else {
            return None;
        };
        Some(Presentation {
            surface: objc2_core_video::CVPixelBufferGetIOSurface(Some(&surface.pixel))?,
            crop: surface.area,
            full: surface.full,
        })
    }
}

#[cfg(target_os = "macos")]
pub struct Presentation {
    pub surface: objc2_core_foundation::CFRetained<objc2_io_surface::IOSurfaceRef>,
    pub crop: Area,
    pub full: Area,
}

impl SourceFrame {
    pub(crate) fn snapshot(&self) -> Result<Frame> {
        match self {
            Self::Packed(frame) => Ok(frame.clone()),
            #[cfg(target_os = "linux")]
            Self::Pointed(frame, _) => Ok(frame.clone()),
            #[cfg(target_os = "macos")]
            Self::Surface(surface) => surface.with_pixels(|pixels, pitch, area| {
                let mut bytes = Vec::with_capacity(area.w as usize * area.h as usize * 4);
                for y in area.y..area.y + area.h {
                    let start = y as usize * pitch + area.x as usize * 4;
                    bytes.extend_from_slice(&pixels[start..start + area.w as usize * 4]);
                }
                Frame {
                    w: area.w,
                    h: area.h,
                    translucent: false,
                    pixels: bytes.into(),
                }
            }),
        }
    }

    pub(crate) fn thumbnail(&self) -> Result<Frame> {
        let scale = |pixels: &[u8], pitch, area| Frame::glimpse(pixels, pitch, area, 224);
        match self {
            Self::Packed(frame) => Ok(scale(&frame.pixels, frame.w as usize * 4, frame.rect())),
            #[cfg(target_os = "linux")]
            Self::Pointed(frame, _) => Ok(scale(&frame.pixels, frame.w as usize * 4, frame.rect())),
            #[cfg(target_os = "macos")]
            Self::Surface(surface) => surface.with_pixels(scale),
        }
    }
}

#[derive(Default)]
struct State {
    #[cfg(target_os = "macos")]
    surface: Option<platform::Surface>,
    /// What `last` was copied from while someone selects.
    #[cfg(target_os = "macos")]
    first: Option<platform::Surface>,
    #[cfg(target_os = "macos")]
    geometry: Option<platform::Geometry>,
    /// Only pictures of this stream count. A later one shows less.
    #[cfg(target_os = "macos")]
    stream: u32,
    /// What it delivered so far may show something that has to stay out.
    #[cfg(target_os = "macos")]
    stale: bool,
    last: Option<Frame>,
    error: Option<String>,
    crop: Option<Area>,
    paused: bool,
    generation: u64,
    size: Option<(u32, u32)>,
    spare: Option<Vec<u8>>,
    ready: Option<Box<dyn FnOnce() + Send>>,
    /// The pointer in `last`.
    #[cfg(target_os = "linux")]
    pointer: cursor::Pointer,
}

#[derive(Default)]
struct Feed {
    #[cfg(target_os = "macos")]
    system_audio: std::sync::OnceLock<platform::AudioRequest>,
    #[cfg(target_os = "macos")]
    pointer: std::sync::OnceLock<Arc<crate::pointer::Taps>>,
    /// Pictures go there and nowhere else while someone scrolls a page.
    #[cfg(not(windows))]
    scrolling: std::sync::OnceLock<Arc<scrolling::Stream>>,
    #[cfg(target_os = "macos")]
    omit: Omit,
    /// Windows that a recording leaves out.
    #[cfg(target_os = "macos")]
    hidden: std::sync::OnceLock<Vec<Window>>,
    /// A single picture is enough.
    #[cfg(target_os = "macos")]
    once: bool,
    /// What to ask the desktop for on Wayland.
    #[cfg(target_os = "linux")]
    wish: Wish,
    /// Or what it shares already.
    #[cfg(target_os = "linux")]
    again: Option<Arc<Shared>>,
    /// What it shares now. It ends with the last stream of it.
    #[cfg(target_os = "linux")]
    shared: std::sync::OnceLock<Weak<Shared>>,
    /// What the next wish should have.
    #[cfg(target_os = "linux")]
    kept: std::sync::OnceLock<Option<String>>,
    /// Where the screen is among the others.
    #[cfg(target_os = "linux")]
    place: std::sync::OnceLock<Option<(i32, i32)>>,
    /// It is a window and not a screen, whatever was asked for.
    #[cfg(target_os = "linux")]
    window: AtomicBool,
    /// The pointer, if the desktop sends it beside the picture.
    #[cfg(target_os = "linux")]
    cursor: Mutex<cursor::Cursor>,
    /// Our own window is gone from the screen by then.
    #[cfg(target_os = "linux")]
    free: Option<Instant>,
    state: Mutex<State>,
    stopped: AtomicBool,
}

impl Feed {
    /// Wait until our window has left the picture, unless the desktop keeps it
    /// out, and the dialog of the desktop, if that closed just now.
    #[cfg(target_os = "linux")]
    fn clear(&self, dialog: Option<Instant>) {
        if let Some(free) = free(self.free, dialog) {
            thread::sleep(free.saturating_duration_since(Instant::now()));
        }
    }

    #[cfg(target_os = "linux")]
    fn started(&self) -> bool {
        self.state.lock().size.is_some()
    }

    fn done(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }

    #[cfg(target_os = "macos")]
    fn hidden(&self) -> &[Window] {
        self.hidden.get().map_or(&[], Vec::as_slice)
    }

    /// The recorder has claimed an area of this source.
    #[cfg(target_os = "macos")]
    fn recording(&self) -> bool {
        self.state.lock().crop.is_some()
    }

    fn needs_pixels(&self) -> bool {
        let state = self.state.lock();
        !state.paused && (state.last.is_none() || state.crop.is_some())
    }

    fn push(&self, w: u32, h: u32, stride: usize, bytes: &[u8]) {
        if self.done() {
            return;
        }
        if w == 0
            || h == 0
            || w > 16384
            || h > 16384
            || stride < w as usize * 4
            || bytes.len()
                < stride
                    .saturating_mul(h as usize - 1)
                    .saturating_add(w as usize * 4)
        {
            self.fail("The screen returned invalid dimensions.");
            return;
        }
        let (crop, generation, spare) = {
            let mut state = self.state.lock();
            if *state.size.get_or_insert((w, h)) != (w, h) {
                drop(state);
                self.fail("Screen dimensions changed. Select the area again.");
                return;
            }
            if state.paused || (state.last.is_some() && state.crop.is_none()) {
                return;
            }
            (state.crop, state.generation, state.spare.take())
        };
        let area = crop.unwrap_or(Area::full(w, h));
        let row_bytes = area.w as usize * 4;
        let mut data = spare.unwrap_or_else(|| Vec::with_capacity(row_bytes * area.h as usize));
        data.clear();
        for y in area.y..area.y + area.h {
            let start = y as usize * stride + area.x as usize * 4;
            data.extend_from_slice(&bytes[start..start + row_bytes]);
        }
        #[cfg(target_os = "linux")]
        if let (Some(page), Some(_)) = (self.scrolling.get(), crop) {
            return page.offer(Surface::new(area.w, area.h, data));
        }
        // Someone who chooses sees the screen without it, like the picture.
        #[cfg(target_os = "linux")]
        let pointer = crop.map_or_default(|crop| self.cursor.lock().draw(crop, &mut data));
        let frame = Frame {
            w: area.w,
            h: area.h,
            translucent: false,
            pixels: Arc::new(data),
        };
        let mut state = self.state.lock();
        if !state.paused && state.crop == crop && state.generation == generation {
            // Recycle only when the recorder has already released this frame.
            state.spare = state
                .last
                .replace(frame)
                .and_then(|old| Arc::into_inner(old.pixels));
            #[cfg(target_os = "linux")]
            {
                state.pointer = pointer;
            }
            if let Some(wake) = state.ready.take() {
                drop(state);
                wake();
            }
        }
    }

    /// Only the pointer has moved, and the desktop sends no new picture.
    #[cfg(target_os = "linux")]
    fn point(&self) {
        // A page comes without the pointer.
        if self.scrolling.get().is_some() {
            return;
        }
        let (last, old, crop, generation, spare) = {
            let mut state = self.state.lock();
            let (Some(last), Some(crop), false) = (state.last.clone(), state.crop, state.paused)
            else {
                return;
            };
            let old = state.pointer.clone();
            (last, old, crop, state.generation, state.spare.take())
        };
        let mut data = spare.unwrap_or_default();
        data.clear();
        data.extend_from_slice(&last.pixels);
        old.put_back(crop.w, &mut data);
        let new = self.cursor.lock().draw(crop, &mut data);
        let mut state = self.state.lock();
        if (old.is_there() || new.is_there())
            && !state.paused
            && state.crop == Some(crop)
            && state.generation == generation
        {
            state.last = Some(Frame {
                pixels: Arc::new(data),
                ..last
            });
            state.pointer = new;
        } else {
            state.spare = Some(data);
        }
    }

    fn fail(&self, error: impl ToString) {
        #[cfg(not(windows))]
        if let Some(stream) = self.scrolling.get() {
            stream.close(Some(error.to_string()));
        }
        let mut state = self.state.lock();
        state.error.get_or_insert_with(|| error.to_string());
        self.stopped.store(true, Ordering::Release);
        if let Some(wake) = state.ready.take() {
            drop(state);
            wake();
        }
    }
}

/// What the desktop shares for a capture, for as long as that goes on.
#[cfg(target_os = "linux")]
#[derive(Clone)]
pub struct Same(Weak<Shared>);

pub struct Session {
    #[cfg(target_os = "macos")]
    source: Source,
    feed: Arc<Feed>,
    #[cfg(target_os = "macos")]
    worker: thread::Thread,
    pub(crate) demo: bool,
    pub(crate) rate: FrameRate,
    #[cfg(target_os = "macos")]
    pub(crate) microphone: Option<String>,
}

impl Drop for Session {
    fn drop(&mut self) {
        self.feed.stopped.store(true, Ordering::Release);
    }
}

impl Session {
    /// Record with this microphone instead of the default one. Without it the
    /// default one is used, because a recording with no voice is worse.
    #[cfg(target_os = "macos")]
    pub fn listen_to(&mut self, microphone: Option<String>) {
        self.microphone = microphone;
    }

    pub fn start(source: Source, rate: FrameRate) -> Result<Self> {
        Self::launch(source, rate, Feed::default(), || {})
    }

    /// `leaving` says that our own window was on the screen until now. `first`
    /// runs before the desktop is asked, on another thread.
    #[cfg(target_os = "linux")]
    pub fn ask(
        source: Source,
        rate: FrameRate,
        wish: Wish,
        leaving: bool,
        first: impl FnOnce() + Send + 'static,
    ) -> Result<Self> {
        let feed = Feed {
            wish,
            free: leaving.then(|| Instant::now() + LEAVING),
            ..Feed::default()
        };
        Self::launch(source, rate, feed, first)
    }

    /// Capture what another session does as well. The desktop would ask
    /// someone again, and it never keeps the choice of a window. Returns
    /// nothing if that session is over.
    #[cfg(target_os = "linux")]
    pub fn again(source: Source, rate: FrameRate, same: &Same) -> Option<Result<Self>> {
        let feed = Feed {
            again: Some(same.0.upgrade()?),
            ..Feed::default()
        };
        Some(Self::launch(source, rate, feed, || {}))
    }

    #[cfg(target_os = "linux")]
    pub fn same(&self) -> Option<Same> {
        self.feed.shared.get().cloned().map(Same)
    }

    /// Where the screen is among the others, if the desktop told us.
    #[cfg(target_os = "linux")]
    pub fn place(&self) -> Option<(i32, i32)> {
        self.feed.place.get().copied().flatten()
    }

    /// Only one window is in it. Some desktops ignore what was asked for.
    #[cfg(target_os = "linux")]
    pub fn one_window(&self) -> bool {
        self.feed.window.load(Ordering::Acquire)
    }

    /// What to ask for the next time. Nothing if that stays as it was.
    #[cfg(target_os = "linux")]
    pub fn kept(&self) -> Option<Option<String>> {
        // Whatever is wrong with that one, asking for it again won't help.
        if self.feed.wish.repeats() && self.feed.state.lock().error.is_some() {
            return Some(None);
        }
        self.feed.kept.get().cloned()
    }

    #[cfg(target_os = "macos")]
    pub fn start_without(source: Source, rate: FrameRate, omit: Omit) -> Result<Self> {
        let feed = Feed {
            omit,
            ..Feed::default()
        };
        Self::launch(source, rate, feed, || {})
    }

    /// Leave these windows out of the recording. If that isn't possible any
    /// more, there is no recording.
    #[cfg(target_os = "macos")]
    pub fn hide(&self, windows: Vec<Window>) {
        crate::errors::Fill::fill(&self.feed.hidden, windows);
    }

    /// One picture of a window. A stream would make macOS mark the window as
    /// shared, in place of the buttons in its title bar.
    #[cfg(target_os = "macos")]
    pub fn still(window: Window) -> Result<Self> {
        let feed = Feed {
            once: true,
            ..Feed::default()
        };
        Self::launch(Source::Window(window), FrameRate::Fps60, feed, || {})
    }

    fn launch(
        source: Source,
        rate: FrameRate,
        feed: Feed,
        first: impl FnOnce() + Send + 'static,
    ) -> Result<Self> {
        let fps = rate.fps();
        let feed = Arc::new(feed);
        let (worker, broken) = (Arc::clone(&feed), Arc::clone(&feed));
        let demo = matches!(source, Source::Sample);
        let capture = move || {
            first();
            if worker.done() {
                return Ok(());
            }
            match source {
                #[cfg(not(target_os = "macos"))]
                Source::Display(target) => platform::run(worker, target, fps),
                #[cfg(target_os = "macos")]
                Source::Display(_) | Source::Window(_) => platform::run(worker, source, fps),
                Source::Sample => sample::run(&worker, fps),
            }
        };
        // Without this a recording would go on with the last picture.
        let _thread = jobs::run("source", capture, move |result| {
            if let Err(err) = result {
                broken.fail(format!("{err:#}"));
            }
        })?;
        Ok(Self {
            #[cfg(target_os = "macos")]
            source,
            feed,
            #[cfg(target_os = "macos")]
            worker: _thread.thread().clone(),
            demo,
            rate,
            #[cfg(target_os = "macos")]
            microphone: None,
        })
    }

    pub fn on_ready(&self, wake: impl FnOnce() + Send + 'static) {
        let mut state = self.feed.state.lock();
        if state.last.is_some() || state.error.is_some() {
            drop(state);
            wake();
        } else {
            state.ready = Some(Box::new(wake));
        }
    }

    /// The screen right now. Reads it back from the GPU on a Mac.
    pub fn now(&self) -> Result<Option<Frame>> {
        self.video()?.map(|f| f.snapshot()).transpose()
    }

    /// The first picture, which stays the same while someone selects.
    pub fn latest(&self) -> Result<Option<Frame>> {
        let state = self.feed.state.lock();
        if let Some(error) = &state.error {
            bail!("{error}");
        }
        Ok(state.last.clone())
    }

    /// Look at the screen again. Until the new picture is there, `latest` has
    /// none.
    #[cfg(target_os = "linux")]
    pub fn renew(&self) {
        let mut state = self.feed.state.lock();
        if state.crop.is_none() {
            state.last = None;
        }
    }

    /// The same picture as `latest`, in the memory where the system put it.
    /// A screen shows that without another copy. Hand it out once, because
    /// the stream has only a few of them.
    #[cfg(target_os = "macos")]
    pub fn first(&self) -> Option<Snapshot> {
        let first = self.feed.state.lock().first.take();
        first.map(|surface| Snapshot(SourceFrame::Surface(surface)))
    }

    pub(crate) fn video(&self) -> Result<Option<SourceFrame>> {
        let state = self.feed.state.lock();
        if let Some(error) = &state.error {
            bail!("{error}");
        }
        #[cfg(target_os = "macos")]
        if state.stale {
            return Ok(None);
        }
        #[cfg(target_os = "macos")]
        if let Some(frame) = &state.surface {
            return Ok(Some(SourceFrame::Surface(frame.clone())));
        }
        let last = state.last.clone();
        Ok(cfg_select! {
            target_os = "linux" => last.map(|f| SourceFrame::Pointed(f, state.pointer.clone())),
            _ => last.map(SourceFrame::Packed),
        })
    }

    /// Keep the last pre-pause frame until fresh pixels arrive. Crops that
    /// were being copied across a pause boundary must never become current.
    pub(crate) fn pause(&self, paused: bool) {
        let mut state = self.feed.state.lock();
        if state.paused != paused {
            state.paused = paused;
            state.generation = state.generation.wrapping_add(1);
        }
    }

    pub(crate) fn select(&self, area: Area) -> Result<()> {
        let mut state = self.feed.state.lock();
        let (w, h) = state
            .size
            .ok_or_else(|| anyhow::anyhow!("Source isn’t ready"))?;
        let area = area.checked(w, h)?;
        state.crop = Some(area);
        state.last = None;
        #[cfg(target_os = "macos")]
        {
            state.first = None;
        }
        #[cfg(target_os = "macos")]
        if let Some(surface) = &mut state.surface {
            // A static Mac window may not produce a new frame at Record.
            surface.area = area;
        }
        #[cfg(target_os = "macos")]
        {
            // Without a banner on screen the old pictures are clean as well,
            // and the filter changes before a new one can slide in. Otherwise
            // no picture of the stream counts any more that showed the choice.
            // After a change macOS still delivers one or two as before it.
            let banner = || self.feed.omit.notifications && platform::banner();
            if matches!(self.source, Source::Display(_))
                && (!self.feed.hidden().is_empty() || banner())
            {
                state.stream += 1;
                state.stale = true;
            }
            drop(state);
            self.worker.unpark();
        }
        Ok(())
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn a_dialog_that_just_closed_is_not_in_the_picture() {
        let start = Instant::now();
        let window = Some(start + LEAVING);
        // Someone needed a while to choose, so our window is long gone.
        let closed = start + Duration::from_secs(8);
        assert_eq!(free(window, Some(closed)), Some(closed + LEAVING));
        assert_eq!(free(None, Some(closed)), Some(closed + LEAVING));
        // A shortcut with a kept screen waits for nothing.
        assert_eq!(free(None, None), None);
        assert_eq!(free(window, None), window);
    }
}
