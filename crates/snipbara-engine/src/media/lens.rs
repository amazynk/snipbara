//! Writes what the camera sees next to the screen, on the same clock. Nothing
//! here can stop the recording itself.
use super::{Clip, Place, Timeline, Track, Video, backend};
use crate::{
    FrameRate, Original,
    camera::{Camera, Face},
    capture::{Area, Frame, SourceFrame},
    jobs,
};
use anyhow::{Context, Result, bail, ensure};
use std::{
    fs,
    ops::Range,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        nonpoison::Mutex,
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

pub(super) const MOVIE: &str = "camera.mp4";
/// Its size and where it was on the screen.
pub(super) const NOTE: &str = "camera";

#[derive(serde::Serialize, serde::Deserialize)]
struct Note {
    w: u32,
    h: u32,
    face: Face,
    /// Ticks in which someone had hidden the camera. The movie is black.
    #[serde(default)]
    away: Vec<Range<u64>>,
}

impl Note {
    /// An interrupted recording needs it too, so it is never half written.
    fn save(&self, dir: &Path) -> Result<()> {
        let new = dir.join("camera.new");
        fs::write(&new, serde_json::to_vec(self)?)?;
        Ok(fs::rename(new, dir.join(NOTE))?)
    }
}

/// The camera next to a recording.
pub(super) struct Webcam {
    pub clip: Clip,
    pub face: Face,
    away: Vec<Range<u64>>,
}

impl Webcam {
    /// Until when it is hidden, if it is.
    pub fn hidden(&self, tick: u64) -> Option<u64> {
        let span = self.away.iter().find(|s| s.contains(&tick))?;
        Some(span.end)
    }

    /// When someone hides it next.
    pub fn hides(&self, tick: u64) -> u64 {
        let starts = self.away.iter().map(|s| s.start);
        starts.filter(|s| *s > tick).min().unwrap_or(u64::MAX)
    }

    /// The first picture, unless it was hidden then.
    pub fn first(&self) -> Option<&Original> {
        self.hidden(0).is_none().then(|| self.clip.poster())
    }
}

#[derive(Clone, Default)]
struct Clock {
    epoch: Option<Instant>,
    paused: Option<Instant>,
    end: Option<u64>,
    /// Since which tick it is hidden.
    hidden: Option<u64>,
}

pub(super) struct Lane {
    clock: Arc<Mutex<Clock>>,
    closing: Arc<AtomicBool>,
    thread: Option<JoinHandle<Result<()>>>,
}

impl Lane {
    pub fn start(camera: Camera, face: Face, dir: PathBuf, rate: FrameRate) -> Result<Self> {
        let clock = Arc::new(Mutex::new(Clock::default()));
        let closing = Arc::new(AtomicBool::new(false));
        let (shared, close) = (clock.clone(), closing.clone());
        let watch = move || record(&camera, face, &dir, rate.fps(), &shared, close);
        let thread = jobs::run("lens", watch, |result| result)?;
        Ok(Self {
            clock,
            closing,
            thread: Some(thread),
        })
    }

    /// The recording began, paused or continued. Pictures from after `paused`
    /// are left out.
    pub fn clock(&self, epoch: Instant, paused: Option<Instant>) {
        let mut clock = self.clock.lock();
        (clock.epoch, clock.paused) = (Some(epoch), paused);
    }

    /// Keep what it sees from this tick on, or leave it out.
    pub fn look(&self, on: bool, tick: u64) {
        let mut clock = self.clock.lock();
        clock.hidden = match clock.hidden {
            _ if on => None,
            old => old.or(Some(tick)),
        };
    }

    /// The recording stopped at `at`. Hold the last picture until its end. The
    /// movie is completed in the background.
    pub fn stop(&self, epoch: Instant, at: Instant, frames: u64) {
        let mut clock = self.clock.lock();
        clock.epoch = Some(epoch);
        clock.paused = Some(at);
        clock.end = Some(frames);
        drop(clock);
        self.closing.store(true, Ordering::Release);
    }

    /// Wait for the movie after `stop`.
    pub fn finish(mut self) -> Result<()> {
        let thread = self.thread.take().context("Already finished")?;
        thread
            .join()
            .map_err(|_| anyhow::anyhow!("The camera stopped unexpectedly"))?
    }
}

impl Drop for Lane {
    fn drop(&mut self) {
        if let Some(thread) = self.thread.take() {
            self.clock.lock().end = Some(0);
            self.closing.store(true, Ordering::Release);
            jobs::wait(thread);
        }
    }
}

/// The movie on its way to disk.
struct Movie {
    writer: backend::Writer,
    timing: Timeline,
    note: Note,
    dir: PathBuf,
    black: Option<SourceFrame>,
}

impl Movie {
    /// Show a picture from the end of the last one. Without one it is black.
    fn write(&mut self, frame: Option<&SourceFrame>, until: u64) -> Result<()> {
        let from = self.timing.frames();
        if until <= from {
            return Ok(());
        }
        if let Some(frame) = frame {
            self.writer.write_capture(
                frame,
                from..until,
                #[cfg(not(windows))]
                &[],
            )?;
        } else {
            let (w, h) = (self.note.w, self.note.h);
            if self.black.is_none() {
                let pixels = [0, 0, 0, 255].repeat(w as usize * h as usize);
                self.black = Some(SourceFrame::Packed(Frame::from_bgra(w, h, pixels)?));
            }
            let black = self.black.as_ref().context("Missing picture")?;
            self.writer.write_capture(
                black,
                from..until,
                #[cfg(not(windows))]
                &[],
            )?;
        }
        self.timing.push(until)
    }

    fn hide(&mut self, tick: u64) -> Result<()> {
        self.note.away.push(tick..u64::MAX);
        self.note.save(&self.dir)
    }

    fn show(&mut self, tick: u64) -> Result<()> {
        if let Some(span) = self.note.away.last_mut() {
            span.end = tick;
        }
        self.note.away.retain(|s| !s.is_empty());
        self.note.save(&self.dir)
    }
}

fn record(
    camera: &Camera,
    face: Face,
    dir: &Path,
    fps: u32,
    clock: &Mutex<Clock>,
    closing: Arc<AtomicBool>,
) -> Result<()> {
    let mut movie: Option<Movie> = None;
    // What it shows and since when. Nothing while the camera is hidden.
    let mut current: Option<(Option<SourceFrame>, u64)> = None;
    let mut seen = 0;
    let mut broken = None;
    loop {
        let next = camera.next(seen, Duration::from_millis(60));
        let now = clock.lock().clone();
        if let (Some(tick), Some(movie), Some((Some(face), since))) =
            (now.hidden, &mut movie, &current)
        {
            // The last picture can be from after that, too.
            if *since < tick {
                movie.write(Some(face), tick)?;
            }
            let tick = tick.max(movie.timing.frames());
            movie.hide(tick)?;
            current = Some((None, tick));
        }
        // A camera delivers what it saw before the end a little later.
        let late = |at: Instant| now.paused.is_some_and(|end| at < end);
        if let Some(end) = now.end
            && next.as_ref().is_none_or(|(_, _, at)| !late(*at))
        {
            if let (Some((frame, _)), Some(movie)) = (&current, &mut movie) {
                movie.write(frame.as_ref(), end)?;
            }
            break;
        }
        let Some((count, frame, at)) = next else {
            if let Some(error) = camera.error() {
                if let (Some((frame, tick)), Some(movie)) = (&current, &mut movie) {
                    movie.write(frame.as_ref(), tick + 1)?;
                }
                broken = Some(error);
                break;
            }
            continue;
        };
        seen = count;
        let tick = match now {
            Clock {
                paused: Some(paused),
                ..
            } if at >= paused => continue,
            Clock {
                epoch: Some(epoch), ..
            } => {
                let time = at.saturating_duration_since(epoch);
                (time.as_nanos() * u128::from(fps) / 1_000_000_000) as u64
            }
            // What it saw last before the start is the first picture.
            _ => 0,
        };
        if movie.is_none() {
            let size = crate::capture::Snapshot(frame.clone()).size();
            let note = Note {
                w: size.w,
                h: size.h,
                face,
                away: vec![],
            };
            note.save(dir)?;
            #[cfg(target_os = "macos")]
            let new = {
                let mut new = backend::Writer::beside(&dir.join(MOVIE), video(&note, fps))?;
                new.set_closing(closing.clone());
                new
            };
            #[cfg(not(target_os = "macos"))]
            let new = backend::Writer::new(&dir.join(MOVIE), video(&note, fps), true)?;
            movie = Some(Movie {
                writer: new,
                timing: Timeline::default(),
                note,
                dir: dir.to_owned(),
                black: None,
            });
        }
        let movie = movie.as_mut().context("Missing camera writer")?;
        match &current {
            Some((None, _)) if now.hidden.is_some() => {}
            // A late picture from before it was hidden.
            Some((None, last)) if tick < *last => {}
            // It is back.
            Some((None, _)) => {
                movie.write(None, tick)?;
                movie.show(tick)?;
                current = Some((Some(frame), tick));
            }
            // Two pictures in one tick. The later one wins.
            Some((_, last)) if tick <= *last => current = Some((Some(frame), *last)),
            Some((old, _)) => {
                movie.write(old.as_ref(), tick)?;
                current = Some((Some(frame), tick));
            }
            None if now.hidden.is_some() => {
                movie.hide(0)?;
                current = Some((None, 0));
            }
            None => current = Some((Some(frame), tick)),
        }
    }
    drop(closing);
    if current.is_none() && broken.is_none() {
        broken = Some("It sent no pictures.".into());
    }
    if let Some(movie) = movie.filter(|m| m.timing.frames() > 0) {
        movie.writer.finish(movie.timing.frames())?;
    }
    broken.map_or(Ok(()), |e| bail!(e))
}

fn video(note: &Note, fps: u32) -> Video {
    Video {
        area: Area::full(note.w, note.h),
        fps,
        audio: false,
        small: false,
    }
}

/// The camera movie of a take as a clip of its own.
pub(super) fn load(dir: &Path, rate: FrameRate) -> Result<Option<Webcam>> {
    let path = dir.join(MOVIE);
    if !path.exists() {
        return Ok(None);
    }
    let note: Note = serde_json::from_slice(&fs::read(dir.join(NOTE))?)?;
    Area::full(note.w, note.h).checked(8192, 8192)?;
    ensure!(note.face.valid(), "Invalid camera position");
    let (track, frames) = Track::recover(&path, video(&note, rate.fps()), || true)?;
    ensure!(frames > 0, "The camera saw nothing");
    let poster = track.reader(&path, 0)?.read()?;
    // It belongs to the take.
    let place = Place::Kept(path);
    let clip = Clip::video(place, poster, track, None, rate, frames, None);
    Ok(Some(Webcam {
        clip,
        face: note.face,
        away: note.away,
    }))
}
