//! Watch the pointer while a recording runs. ScreenCaptureKit delivers the
//! screen twice, with and without the pointer. The recorder encodes the first
//! and this compares both near the pointer. Everything here is optional: a
//! failure only means the pointer can't be changed later.
use super::{
    CLICK, KEY, NONE, Pixel, UNKNOWN,
    buttons::{Buttons, Event},
    record, write_moment, write_shape,
};
use crate::{
    activity,
    capture::Surface,
    frame::{Area, Frame},
    jobs,
};
use anyhow::{Context, Result};
use objc2::rc::autoreleasepool;
use objc2_app_kit::{NSBitmapImageRep, NSCursor};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGColorSpace, CGContext, CGEvent, CGEventSource, CGEventSourceStateID,
    CGEventType, CGImageAlphaInfo, CGImageByteOrderInfo, CGMouseButton, kCGColorSpaceSRGB,
};
use std::{
    collections::{HashMap, VecDeque},
    fs::File,
    hash::{DefaultHasher, Hash, Hasher},
    io::{BufWriter, Write},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::Receiver,
        nonpoison::Mutex,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

unsafe extern "C" {
    fn mach_absolute_time() -> u64;
}

/// The clock that ScreenCaptureKit writes on its pictures.
fn now() -> u64 {
    // SAFETY: a plain system call.
    unsafe { mach_absolute_time() }
}

/// Apple Silicon counts at 24 MHz.
const MS: u64 = 24_000;
const PACE: Duration = Duration::from_millis(4);
/// The picture without the pointer can arrive a little after the other.
const PATIENCE: u64 = 25 * MS;
/// Color rounding differs by a level or two between the streams.
const NOISE: u8 = 5;
/// Points around the pointer. The codec smears a few pixels further.
const MARGIN: f64 = 52.;
const SMEAR: u32 = 10;

/// A shortcut as people write it, and when it was pressed.
pub(crate) type Key = (Instant, String);

/// Where the captured pixels are on screen.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct View {
    pub origin: CGPoint,
    pub scale: f64,
}

struct Seen {
    time: u64,
    full: Area,
    region: Area,
    pixels: Vec<Pixel>,
}

enum Found {
    Unknown,
    Absent,
    /// The clean pixels and the exact extent of the pointer.
    At(Area, Vec<Pixel>, Area),
}

#[derive(Default)]
struct State {
    view: Option<View>,
    /// Recent positions on screen.
    path: VecDeque<(u64, CGPoint)>,
    clean: VecDeque<Surface>,
    seen: VecDeque<Seen>,
    written: VecDeque<(u64, u64)>,
    clock: Option<Span>,
}

/// The part of the recording that runs, or ran until a pause or the end.
#[derive(Clone, Copy)]
struct Span {
    /// When tick 0 would have been without any pause.
    epoch: Instant,
    from: Instant,
    until: Option<Instant>,
}

/// Collects what the capture callbacks and the encoder report.
pub(crate) struct Taps {
    state: Mutex<State>,
    stopped: AtomicBool,
    ready: AtomicBool,
    /// Pictures from before this time have no pointer.
    shown: AtomicU64,
    area: Area,
    fps: u32,
}

/// Owns the side file and its thread.
pub(crate) struct Watcher {
    pub taps: Arc<Taps>,
    thread: Option<JoinHandle<()>>,
}

impl Watcher {
    pub fn start(path: PathBuf, area: Area, fps: u32, keys: Receiver<Key>) -> Result<Self> {
        let taps = Arc::new(Taps {
            state: Mutex::default(),
            stopped: AtomicBool::new(false),
            ready: AtomicBool::new(false),
            shown: AtomicU64::new(u64::MAX),
            area,
            fps,
        });
        let mut log = Log {
            taps: taps.clone(),
            out: BufWriter::new(File::create_new(path)?),
            keys,
            shapes: HashMap::new(),
            shape: None,
            found: VecDeque::new(),
            buttons: Buttons::new(held(), presses()),
            started: Instant::now(),
            late: 14 * MS,
            looked: Instant::now(),
            flushed: Instant::now(),
        };
        let watch = move || {
            activity::keep_time();
            log.run()
        };
        let watched = taps.clone();
        let thread = jobs::run("pointer", watch, move |result| {
            if let Err(e) = result {
                crate::note!("Pointer data stopped: {e:#}");
            }
            watched.stopped.store(true, Ordering::Release);
        })?;
        Ok(Self {
            taps,
            thread: Some(thread),
        })
    }
}

impl Drop for Watcher {
    /// Everything is on disk afterwards.
    fn drop(&mut self) {
        self.taps.stopped.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            thread.thread().unpark();
            jobs::wait(thread);
        }
    }
}

impl Taps {
    pub fn stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }

    /// A clean picture has arrived, so the pointer can appear.
    pub fn ready(&self) -> bool {
        self.ready.load(Ordering::Acquire)
    }

    /// The main stream is about to show the pointer.
    pub fn show(&self) {
        let now = now();
        self.shown.store(now, Ordering::Release);
    }

    pub fn clean(&self, surface: Surface) {
        let old = {
            let mut state = self.state.lock();
            state.clean.push_back(surface);
            (state.clean.len() > 3).then(|| state.clean.pop_front())
        };
        drop(old);
        self.ready.store(true, Ordering::Release);
    }

    /// Keep the surroundings of the pointer. The full picture has to return
    /// to the capture queue quickly.
    pub fn seen(&self, surface: &Surface, view: Option<View>) {
        if self.stopped() {
            return;
        }
        let region = {
            let mut state = self.state.lock();
            state.view = view.or(state.view);
            let Some(view) = state.view else { return };
            let recent = state
                .path
                .iter()
                .filter(|(at, _)| at + 60 * MS > surface.time)
                .map(|(_, p)| *p);
            let Some(region) = around(recent, view, surface.full) else {
                return;
            };
            region
        };
        let Ok(pixels) = cut(surface, region) else {
            return;
        };
        let mut state = self.state.lock();
        state.seen.push_back(Seen {
            time: surface.time,
            full: surface.full,
            region,
            pixels,
        });
        if state.seen.len() > 32 {
            state.seen.pop_front();
        }
    }

    /// The encoder accepted this picture for this tick.
    pub fn written(&self, time: u64, tick: u64) {
        let mut state = self.state.lock();
        if state.written.back().is_none_or(|w| w.0 != time) {
            state.written.push_back((time, tick));
        }
    }

    /// The recording began, paused, continued or stopped.
    pub fn clock(&self, epoch: Instant, until: Option<Instant>) {
        let mut state = self.state.lock();
        let from = match state.clock {
            None => epoch,
            // A pause moves the epoch by its own length.
            Some(old) => old
                .until
                .filter(|_| until.is_none())
                .map_or(old.from, |paused| paused + (epoch - old.epoch)),
        };
        state.clock = Some(Span { epoch, from, until });
    }
}

/// Pixels that can contain a pointer at any of these positions. An area
/// without pixels if it is elsewhere.
fn around(points: impl Iterator<Item = CGPoint>, view: View, full: Area) -> Option<Area> {
    let mut bounds: Option<[f64; 4]> = None;
    for p in points {
        let (x, y) = (p.x - view.origin.x, p.y - view.origin.y);
        let b = bounds.get_or_insert([x, y, x, y]);
        *b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
    }
    let [l, t, r, b] = bounds?;
    let side = |v: f64, most: u32| (v * view.scale).clamp(0., f64::from(most)) as u32;
    let (x, y) = (side(l - MARGIN, full.w), side(t - MARGIN, full.h));
    Some(Area {
        x,
        y,
        w: side(r + MARGIN, full.w) - x,
        h: side(b + MARGIN, full.h) - y,
    })
}

fn cut(surface: &Surface, region: Area) -> Result<Vec<Pixel>> {
    let mut out = Vec::with_capacity(region.w as usize * region.h as usize);
    if region.w == 0 || region.h == 0 {
        return Ok(out);
    }
    surface.with_pixels(|bytes, pitch, _| {
        for y in region.y..region.y + region.h {
            let start = y as usize * pitch + region.x as usize * 4;
            let row = &bytes[start..start + region.w as usize * 4];
            out.extend_from_slice(row.as_chunks::<4>().0);
        }
    })?;
    Ok(out)
}

/// Compare the same region with and without the pointer.
fn compare(seen: &Seen, clean: &[Pixel]) -> Found {
    let region = seen.region;
    let mut found: Option<[u32; 4]> = None;
    let rows = seen.pixels.chunks_exact(region.w.max(1) as usize);
    for (y, (a, b)) in (0..).zip(rows.zip(clean.chunks_exact(region.w.max(1) as usize))) {
        let differs = |(a, b): (&Pixel, &Pixel)| (0..3).any(|i| a[i].abs_diff(b[i]) > NOISE);
        let mut pairs = a.iter().zip(b);
        if let Some(left) = pairs.position(differs) {
            let right = a.iter().zip(b).rposition(differs).unwrap_or(left);
            let (left, right) = (left as u32, right as u32 + 1);
            let f = found.get_or_insert([left, y, right, y + 1]);
            *f = [f[0].min(left), f[1], f[2].max(right), y + 1];
        }
    }
    let Some([l, t, r, b]) = found else {
        return Found::Absent;
    };
    // Reaching the edge means more of it lies outside.
    let cut_off = l == 0 && region.x > 0
        || t == 0 && region.y > 0
        || r == region.w && region.x + r < seen.full.w
        || b == region.h && region.y + b < seen.full.h;
    if cut_off || r - l > 600 || b - t > 600 {
        return Found::Unknown;
    }
    let exact = Area {
        x: region.x + l,
        y: region.y + t,
        w: r - l,
        h: b - t,
    };
    let (l, t) = (l.saturating_sub(SMEAR), t.saturating_sub(SMEAR));
    let (r, b) = ((r + SMEAR).min(region.w), (b + SMEAR).min(region.h));
    let under = Area {
        x: region.x + l,
        y: region.y + t,
        w: r - l,
        h: b - t,
    };
    let mut pixels = Vec::with_capacity((under.w * under.h) as usize);
    for y in t..b {
        let row = (y * region.w) as usize;
        pixels.extend_from_slice(&clean[row + l as usize..row + r as usize]);
    }
    Found::At(under, pixels, exact)
}

struct Known {
    id: u16,
    /// In points, along with the part that is visible.
    hot: CGPoint,
    solid: CGRect,
}

/// Display time, comparison, and the position with its shape.
type Match = (u64, Found, Option<(f32, f32, u16)>);

struct Log {
    taps: Arc<Taps>,
    out: BufWriter<File>,
    keys: Receiver<Key>,
    shapes: HashMap<u64, Known>,
    shape: Option<u64>,
    found: VecDeque<Match>,
    buttons: Buttons,
    started: Instant,
    late: u64,
    looked: Instant,
    flushed: Instant,
}

impl Log {
    fn run(&mut self) -> Result<()> {
        loop {
            let last = self.taps.stopped();
            autoreleasepool(|_| {
                self.typed()?;
                self.sample()?;
                self.pair(last);
                self.commit(last)
            })?;
            if last {
                self.out.flush()?;
                return Ok(());
            }
            if self.flushed.elapsed() > Duration::from_secs(1) {
                self.flushed = Instant::now();
                self.out.flush()?;
            }
            thread::park_timeout(PACE);
        }
    }

    /// Write down the shortcuts that arrived. Those from before the start or
    /// from a pause are not part of the recording.
    fn typed(&mut self) -> Result<()> {
        while let Ok((at, label)) = self.keys.try_recv() {
            let clock = self.taps.state.lock().clock;
            let Some(Span { epoch, from, until }) = clock else {
                continue;
            };
            if at < from || until.is_some_and(|until| at >= until) {
                continue;
            }
            let tick =
                at.duration_since(epoch).as_nanos() * u128::from(self.taps.fps) / 1_000_000_000;
            let mut data = (tick as u32).to_le_bytes().to_vec();
            data.extend(label.as_bytes());
            record(&mut self.out, KEY, &data)?;
        }
        Ok(())
    }

    fn sample(&mut self) -> Result<()> {
        let now = now();
        let Some(at) = CGEvent::new(None).map(|e| CGEvent::location(Some(&e))) else {
            return Ok(());
        };
        let (moved, view, clock) = {
            let mut state = self.taps.state.lock();
            let moved = state.path.back().is_none_or(|(_, p)| *p != at);
            state.path.push_back((now, at));
            while state.path.front().is_some_and(|(t, _)| t + 150 * MS < now) {
                state.path.pop_front();
            }
            (moved, state.view, state.clock)
        };
        let since = self.started.elapsed();
        let events = self.buttons.look(held(), presses(), since);
        let wait = if moved || !events.is_empty() { 30 } else { 250 };
        if self.shape.is_none() || self.looked.elapsed() > Duration::from_millis(wait) {
            self.looked = Instant::now();
            if let Some(view) = view {
                self.look(view)?;
            }
        }
        let running = clock.filter(|c| c.until.is_none());
        let (Some(view), Some(Span { epoch, .. })) = (view, running) else {
            return Ok(());
        };
        let tick = (epoch.elapsed().as_nanos() * u128::from(self.taps.fps) / 1_000_000_000) as u32;
        let (x, y) = self.place(at, view);
        let inside =
            x >= 0. && y >= 0. && x < self.taps.area.w as f32 && y < self.taps.area.h as f32;
        let meant = !events.is_empty() && inside && !own_window(at, self.taps.area, view);
        for event in events {
            match event {
                Event::Down { other } if meant => self.click(tick, (x, y), Some(other))?,
                Event::Tap { other } if meant => {
                    self.click(tick, (x, y), Some(other))?;
                    self.click(tick + self.taps.fps / 15, (x, y), None)?;
                }
                Event::Up => self.click(tick, (x, y), None)?,
                Event::Down { .. } | Event::Tap { .. } => {}
            }
        }
        Ok(())
    }

    fn place(&self, p: CGPoint, view: View) -> (f32, f32) {
        let (area, scale) = (self.taps.area, view.scale);
        (
            ((p.x - view.origin.x) * scale - f64::from(area.x)) as f32,
            ((p.y - view.origin.y) * scale - f64::from(area.y)) as f32,
        )
    }

    /// Remember the current shape. The system pointer is documented to
    /// disappear from a future macOS, where the arrow has to do.
    fn look(&mut self, view: View) -> Result<()> {
        #[expect(deprecated)]
        let cursor = NSCursor::currentSystemCursor().unwrap_or_else(NSCursor::arrowCursor);
        let image = cursor.image();
        let (size, hot) = (image.size(), cursor.hotSpot());
        let mut sizes: Vec<_> = image
            .representations()
            .to_vec()
            .into_iter()
            .filter_map(|r| r.downcast::<NSBitmapImageRep>().ok())
            .filter(|r| (1..=400).contains(&r.pixelsWide()) && (1..=400).contains(&r.pixelsHigh()))
            .collect();
        sizes.sort_by_key(|r| r.pixelsWide());
        let (Some(small), Some(large)) = (sizes.first(), sizes.last()) else {
            return Ok(());
        };
        let mut key = DefaultHasher::new();
        for v in [size.width, size.height, hot.x, hot.y] {
            v.to_bits().hash(&mut key);
        }
        let first = draw(small)?;
        first.bgra().hash(&mut key);
        let key = key.finish();
        if !self.shapes.contains_key(&key) {
            let id = self.shapes.len() as u16;
            if id >= 1000 {
                return Ok(());
            }
            let image = draw(large)?;
            let by = view.scale as f32;
            let place = |x: f64, y: f64| (x as f32 * by, y as f32 * by);
            write_shape(
                &mut self.out,
                (image.w, image.h, image.bgra().as_chunks().0),
                place(size.width, size.height),
                place(hot.x, hot.y),
            )?;
            let solid = solid(&image, size);
            self.shapes.insert(key, Known { id, hot, solid });
        }
        self.shape = Some(key);
        Ok(())
    }

    /// Match pictures that show the same moment.
    fn pair(&mut self, last: bool) {
        loop {
            let now = now();
            let (seen, clean, view, path) = {
                let mut state = self.taps.state.lock();
                let Some(time) = state.seen.front().map(|s| s.time) else {
                    return;
                };
                let arrived = state.clean.iter().any(|c| c.time >= time);
                if !arrived && !last && now < time + PATIENCE {
                    return;
                }
                let clean: Vec<_> = state.clean.iter().cloned().collect();
                let path: Vec<_> = state.path.iter().copied().collect();
                (state.seen.pop_front(), clean, state.view, path)
            };
            let (Some(seen), Some(view)) = (seen, view) else {
                return;
            };
            let known = self.shape.and_then(|key| self.shapes.get(&key));
            let mut found = Found::Unknown;
            let mut place = None;
            if seen.region.w == 0
                || seen.region.h == 0
                || seen.time < self.taps.shown.load(Ordering::Acquire)
            {
                found = Found::Absent;
            } else if let Some(shape) = known {
                // Recording a display gives both streams the same clock. The
                // older picture is right if only the pointer has moved since.
                let before = clean.iter().rfind(|c| c.time <= seen.time);
                let after = clean.iter().find(|c| c.time > seen.time);
                found = [before, after]
                    .into_iter()
                    .flatten()
                    .filter_map(|c| Some(compare(&seen, &cut(c, seen.region).ok()?)))
                    .find(|f| !matches!(f, Found::Unknown))
                    .unwrap_or(Found::Unknown);
                if let Found::At(_, _, exact) = &found {
                    let (at, when) = settle(&path, seen.time, *exact, shape, view);
                    if let Some(when) = when {
                        // How far the drawn pointer trails behind, smoothed.
                        let late = seen.time.saturating_sub(when);
                        self.late = (self.late * 7 + late) / 8;
                    }
                    let (x, y) = self.place(at, view);
                    place = Some((x, y, shape.id));
                } else if matches!(found, Found::Unknown)
                    && let Some(at) = along(&path, seen.time.saturating_sub(self.late))
                    && let Some(nearest) = clean.iter().min_by_key(|c| c.time.abs_diff(seen.time))
                {
                    // Windows have their own clock for every stream. While
                    // the content moves, borrow from the closest picture.
                    let area = shape.extent(at, view, seen.full);
                    if area.w == 0 || area.h == 0 {
                        found = Found::Absent;
                    } else if let Ok(pixels) = cut(nearest, area) {
                        found = Found::At(area, pixels, area);
                        let (x, y) = self.place(at, view);
                        place = Some((x, y, shape.id));
                    }
                }
            }
            self.found.push_back((seen.time, found, place));
            if self.found.len() > 64 {
                self.found.pop_front();
            }
        }
    }

    /// Write a record for each picture that made it into the movie.
    fn commit(&mut self, last: bool) -> Result<()> {
        loop {
            let Some((time, tick)) = self.taps.state.lock().written.front().copied() else {
                return Ok(());
            };
            let index = self.found.iter().position(|(t, ..)| *t == time);
            let now = now();
            if index.is_none() && !last && now < time + 2 * PATIENCE {
                return Ok(());
            }
            self.taps.state.lock().written.pop_front();
            let (found, place) = match index {
                Some(i) => {
                    self.found.drain(..i);
                    let (_, found, place) = self.found.pop_front().context("Missing match")?;
                    (found, place)
                }
                None => (Found::Unknown, None),
            };
            let area = self.taps.area;
            let (x, y, shape) = match (&found, place) {
                (Found::Absent, _) => (0., 0., NONE),
                (Found::At(..), Some(place)) => place,
                _ => (0., 0., UNKNOWN),
            };
            let mut under = Area::full(0, 0);
            let mut pixels = vec![];
            if let Found::At(part, all, _) = found
                && shape != UNKNOWN
            {
                let (l, t) = (part.x.max(area.x), part.y.max(area.y));
                let (r, b) = (
                    (part.x + part.w).min(area.x + area.w),
                    (part.y + part.h).min(area.y + area.h),
                );
                if r > l && b > t {
                    under = Area {
                        x: l - area.x,
                        y: t - area.y,
                        w: r - l,
                        h: b - t,
                    };
                    for y in t..b {
                        let row = ((y - part.y) * part.w) as usize;
                        let columns = (l - part.x) as usize..(r - part.x) as usize;
                        pixels.extend_from_slice(&all[row + columns.start..row + columns.end]);
                    }
                }
            }
            write_moment(&mut self.out, tick, (x, y, shape), under, &pixels)?;
        }
    }

    /// Which button went down, or that it came up.
    fn click(&mut self, tick: u32, at: (f32, f32), other: Option<bool>) -> Result<()> {
        let mut data = tick.to_le_bytes().to_vec();
        data.extend(at.0.to_le_bytes());
        data.extend(at.1.to_le_bytes());
        data.extend([other.is_some(), other == Some(true)].map(u8::from));
        record(&mut self.out, CLICK, &data)
    }
}

impl Known {
    /// Pixels the pointer can cover when its hot spot is here.
    fn extent(&self, at: CGPoint, view: View, full: Area) -> Area {
        let side = |v: f64, by: f64, most: u32| {
            (v * view.scale + by).round().clamp(0., f64::from(most)) as u32
        };
        let pad = f64::from(SMEAR) + 2. * view.scale;
        let left = at.x - view.origin.x - self.hot.x + self.solid.origin.x;
        let top = at.y - view.origin.y - self.hot.y + self.solid.origin.y;
        let (x, y) = (side(left, -pad, full.w), side(top, -pad, full.h));
        Area {
            x,
            y,
            w: side(left + self.solid.size.width, pad, full.w) - x,
            h: side(top + self.solid.size.height, pad, full.h) - y,
        }
    }
}

/// The position at a given time.
fn along(path: &[(u64, CGPoint)], time: u64) -> Option<CGPoint> {
    let after = path.partition_point(|(t, _)| *t < time);
    let (from, a) = *path.get(after.saturating_sub(1))?;
    let (until, b) = *path.get(after).unwrap_or(&(from, a));
    let t = if until > from {
        (time.saturating_sub(from) as f64 / (until - from) as f64).min(1.)
    } else {
        1.
    };
    Some(CGPoint {
        x: a.x + (b.x - a.x) * t,
        y: a.y + (b.y - a.y) * t,
    })
}

/// Where the pointer was when this picture was made. Its visible extent is
/// exact to a pixel or two. Of the recent positions, take the closest. While
/// it moves this also tells when that was.
fn settle(
    path: &[(u64, CGPoint)],
    time: u64,
    exact: Area,
    shape: &Known,
    view: View,
) -> (CGPoint, Option<u64>) {
    let drawn = CGPoint {
        x: f64::from(exact.x) / view.scale + view.origin.x + shape.hot.x - shape.solid.origin.x,
        y: f64::from(exact.y) / view.scale + view.origin.y + shape.hot.y - shape.solid.origin.y,
    };
    let far = |p: CGPoint| (p.x - drawn.x).hypot(p.y - drawn.y);
    let mut best: Option<(CGPoint, Option<u64>)> = None;
    for pair in path.windows(2) {
        let [(from, a), (until, b)] = [pair[0], pair[1]];
        if until + 60 * MS < time || from > time + 10 * MS {
            continue;
        }
        let (dx, dy) = (b.x - a.x, b.y - a.y);
        let long = dx * dx + dy * dy;
        let t = if long > 0. {
            (((drawn.x - a.x) * dx + (drawn.y - a.y) * dy) / long).clamp(0., 1.)
        } else {
            1.
        };
        let p = CGPoint {
            x: a.x + dx * t,
            y: a.y + dy * t,
        };
        // Later positions win a tie.
        if best.is_none_or(|(b, _)| far(p) <= far(b)) {
            let when = from + ((until - from) as f64 * t) as u64;
            best = Some((p, (long > 1.).then_some(when)));
        }
    }
    best.filter(|(p, _)| far(*p) < 12.).unwrap_or((drawn, None))
}

/// The visible part of a pointer image, in points.
fn solid(image: &Frame, size: CGSize) -> CGRect {
    let mut bounds = [image.w, image.h, 0, 0];
    for (i, px) in (0..).zip(image.bgra().as_chunks::<4>().0) {
        if px[3] > 100 {
            let (x, y) = (i % image.w, i / image.w);
            bounds = [
                bounds[0].min(x),
                bounds[1].min(y),
                bounds[2].max(x + 1),
                bounds[3].max(y + 1),
            ];
        }
    }
    let [l, t, r, b] = bounds.map(f64::from);
    let by = size.width / f64::from(image.w);
    CGRect::new(
        CGPoint::new(l * by, t * by),
        CGSize::new((r - l).max(0.) * by, (b - t).max(0.) * by),
    )
}

/// Premultiplied sRGB pixels of one version of an image.
pub(crate) fn draw(rep: &NSBitmapImageRep) -> Result<Frame> {
    let (w, h) = (rep.pixelsWide() as usize, rep.pixelsHigh() as usize);
    let mut data = vec![0u8; w * h * 4];
    let image = rep.CGImage().context("Unreadable pointer image")?;
    // SAFETY: the context writes into `data` and ends before it moves.
    unsafe {
        let space = CGColorSpace::with_name(Some(kCGColorSpaceSRGB)).context("No sRGB")?;
        let context = CGBitmapContextCreate(
            data.as_mut_ptr().cast(),
            w,
            h,
            8,
            w * 4,
            Some(&space),
            CGImageAlphaInfo::PremultipliedFirst.0 | CGImageByteOrderInfo::Order32Little.0,
        )
        .context("Could not draw the pointer")?;
        let whole = CGRect::new(CGPoint::ZERO, CGSize::new(w as f64, h as f64));
        CGContext::draw_image(Some(&context), whole, Some(&image));
    }
    Ok(Frame::from_bgra(w as u32, h as u32, data)?.with_alpha())
}

fn held() -> [bool; 2] {
    [CGMouseButton::Left, CGMouseButton::Right]
        .map(|b| CGEventSource::button_state(CGEventSourceStateID::CombinedSessionState, b))
}

fn presses() -> [u32; 2] {
    [CGEventType::LeftMouseDown, CGEventType::RightMouseDown].map(|kind| {
        CGEventSource::counter_for_event_type(CGEventSourceStateID::CombinedSessionState, kind)
    })
}

/// A press on Snipbara's own controls is not part of the recording. The
/// frame around the recorded area lets clicks through, so it doesn't count.
fn own_window(at: CGPoint, area: Area, view: View) -> bool {
    use objc2_core_foundation::{CFArray, CFDictionary, CFNumber, CFString, CFType};
    use objc2_core_graphics::{
        CGRectMakeWithDictionaryRepresentation, CGWindowListCopyWindowInfo, CGWindowListOption,
        kCGNullWindowID, kCGWindowBounds, kCGWindowOwnerPID,
    };
    let list = CGWindowListCopyWindowInfo(CGWindowListOption::OptionOnScreenOnly, kCGNullWindowID);
    let Some(list) = list else { return false };
    // SAFETY: this function returns dictionaries with documented value types.
    unsafe {
        let list: &CFArray<CFDictionary<CFString, CFType>> = list.cast_unchecked();
        list.iter().any(|window| {
            let own = window
                .get(kCGWindowOwnerPID)
                .and_then(|v| v.downcast_ref::<CFNumber>().and_then(CFNumber::as_i64))
                == Some(i64::from(std::process::id()));
            let mut r = CGRect::default();
            own && window
                .get(kCGWindowBounds)
                .and_then(|v| v.downcast::<CFDictionary>().ok())
                .is_some_and(|b| CGRectMakeWithDictionaryRepresentation(Some(&b), &mut r))
                && at.x >= r.origin.x
                && at.y >= r.origin.y
                && at.x < r.origin.x + r.size.width
                && at.y < r.origin.y + r.size.height
                && r.size.width * r.size.height
                    < f64::from(area.w) * f64::from(area.h) / (view.scale * view.scale)
        })
    }
}
