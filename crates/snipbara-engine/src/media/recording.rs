#[cfg(target_os = "macos")]
use super::ahead::{Ahead, Drawing, Say, Source};
#[cfg(not(windows))]
use super::inked::Inked;
use super::{Clip, Place, Recovery, Video, Wake, clip::Staging, encoder::Encoder, lens::Lane};
use crate::errors::{Fill, Note, told};
#[cfg(not(windows))]
use crate::markup::Markup;
use crate::{
    AudioSources, FrameRate, Original,
    activity::{self, Activity},
    audio::{self, Mixer},
    camera::{Camera, Face},
    capture::{Area, Frame, Seen, Session, Snapshot, SourceFrame},
    jobs::{self, Work},
};
use anyhow::{Context, Result, ensure};
use std::{
    cell::Cell,
    path::PathBuf,
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Control {
    Pause,
    Resume,
    Stop,
    Cancel,
    /// Record only these inputs from now on. The rest is silence.
    Listen(AudioSources),
    /// Keep what the camera sees, or leave it out.
    Look(bool),
}

/// Display data only. No file handle or filesystem path escapes before
/// successful finalization.
pub struct Preview {
    /// The first picture. The recording ended just now, so nobody can have
    /// covered anything in it yet.
    pub poster: Frame,
    pub frames: u64,
    pub rate: FrameRate,
    pub thumbnails: Vec<(u64, Original)>,
}

/// Every recording emits one ordered stream. Finished or Cancelled is terminal.
pub enum RecordingEvent {
    Started(Instant),
    /// Inputs temporarily unavailable. An empty set means all have returned.
    AudioOffline(AudioSources),
    Preview(Preview),
    Finished(Result<Clip>),
    Cancelled,
}

struct Command {
    control: Control,
    at: Instant,
}

enum Destination {
    File(PathBuf),
    Recovery(PathBuf),
    /// The same, but it is gone if nobody asks for it.
    Passing(PathBuf),
}

pub struct Recording {
    source: std::sync::Weak<Session>,
    take: Arc<OnceLock<Recovery>>,
    started: bool,
    meters: Arc<audio::Meters>,
    stopping: Arc<AtomicBool>,
    commands: Sender<Command>,
    #[cfg(target_os = "macos")]
    keys: Sender<crate::pointer::Key>,
    #[cfg(target_os = "macos")]
    drawn: Sender<Say>,
    #[cfg(not(windows))]
    inked: Inked,
    events: Receiver<RecordingEvent>,
    done: bool,
    on_drop: Control,
}

impl Recording {
    pub fn start(session: Session, area: Area, path: PathBuf, wake: Wake) -> Result<Self> {
        Self::start_with_audio(session, area, path, AudioSources::default(), wake)
    }

    pub fn start_with_audio(
        session: Session,
        area: Area,
        path: PathBuf,
        sources: AudioSources,
        wake: Wake,
    ) -> Result<Self> {
        Self::spawn(session, area, Destination::File(path), sources, None, wake)
    }

    /// Record to a private take. The camera goes into a movie of its own, and
    /// the edit starts with the face where it was. Call `clip.recovery().unwrap().discard()`
    /// when the user has saved or deliberately discarded the clip.
    pub fn start_recoverable(
        session: Session,
        area: Area,
        root: PathBuf,
        sources: AudioSources,
        camera: Option<(Camera, Face)>,
        wake: Wake,
    ) -> Result<Self> {
        Self::spawn(
            session,
            area,
            Destination::Recovery(root),
            sources,
            camera,
            wake,
        )
    }

    /// Record what may turn out to be worth keeping, without any sound. Dropping
    /// this deletes it, and after a crash `Recovery::discover` does, unless
    /// somebody has called `rescue`.
    pub fn start_passing(session: Session, area: Area, root: PathBuf, wake: Wake) -> Result<Self> {
        let sources = AudioSources::default();
        Self::spawn(
            session,
            area,
            Destination::Passing(root),
            sources,
            None,
            wake,
        )
    }

    fn spawn(
        session: Session,
        area: Area,
        destination: Destination,
        sources: AudioSources,
        camera: Option<(Camera, Face)>,
        wake: Wake,
    ) -> Result<Self> {
        // An abandoned desktop handle must preserve work. Only an
        // explicit Cancel can throw away a protected recording.
        let on_drop = match &destination {
            Destination::Recovery(_) => Control::Stop,
            Destination::File(_) | Destination::Passing(_) => Control::Cancel,
        };
        let (commands, rx) = mpsc::channel();
        let stopping = Arc::new(AtomicBool::new(false));
        let abort = stopping.clone();
        let meters = Arc::new(audio::Meters::default());
        let peaks = meters.clone();
        let (tx, events) = mpsc::channel();
        let session = Arc::new(session);
        let source = Arc::downgrade(&session);
        let take = Arc::new(OnceLock::new());
        let lease = take.clone();
        #[cfg(target_os = "macos")]
        let (keys, typed) = mpsc::channel();
        #[cfg(target_os = "macos")]
        let (drawn, seen) = mpsc::channel();
        #[cfg(not(windows))]
        let inked = Inked::default();
        let worker = Worker {
            #[cfg(not(windows))]
            inked: inked.clone(),
            take: lease,
            stopping: abort,
            meters: peaks,
            commands: rx,
            events: tx.clone(),
            wake: wake.clone(),
            camera: Cell::new(camera),
            #[cfg(target_os = "macos")]
            typed: Cell::new(Some(typed)),
            #[cfg(target_os = "macos")]
            drawn: Cell::new(Some((drawn.clone(), seen))),
        };
        let record = move || {
            // Cover startup as well. The app may already be napping.
            let _awake = Activity::begin("Recording the screen");
            activity::keep_time();
            worker.run(session, area, destination, sources)
        };
        jobs::run("recorder", record, move |result| {
            let last = match result.transpose() {
                Some(result) => RecordingEvent::Finished(result),
                None => RecordingEvent::Cancelled,
            };
            if tx.send(last).is_ok() {
                wake();
            }
        })?;
        Ok(Self {
            source,
            take,
            started: false,
            meters,
            stopping,
            commands,
            #[cfg(target_os = "macos")]
            keys,
            #[cfg(target_os = "macos")]
            drawn,
            #[cfg(not(windows))]
            inked,
            events,
            done: false,
            on_drop,
        })
    }

    /// Sidecars can share the recording's lifetime once Started is delivered.
    pub fn recovery(&self) -> Option<&Recovery> {
        self.take.get()
    }

    /// Freeze the current, already cropped source for a review note. The
    /// recorder owns the session and never waits for annotation or PNG I/O.
    /// Only expose frames after the worker has applied the selection.
    pub fn freeze(&self) -> Result<Snapshot> {
        ensure!(
            self.started && !self.stopping.load(Ordering::Acquire),
            "Recording isn’t active"
        );
        self.source
            .upgrade()
            .context("Recording ended")?
            .video()?
            .map(Snapshot)
            .context("No frame is available yet")
    }

    /// Synchronous readback for callers that require packed pixels.
    pub fn snapshot(&self, work: &Work) -> Result<Original> {
        self.freeze()?.pixels(work)
    }

    /// Read and clear both peaks. The UI chooses its own refresh rate.
    pub fn take_levels(&self) -> crate::AudioLevels {
        self.meters.take()
    }

    /// Remember a shortcut, so the editor can show it. Pass only what may
    /// end up in the video, never ordinary typing.
    #[cfg(target_os = "macos")]
    pub fn press(&self, at: Instant, label: String) {
        told(self.keys.send((at, label)));
    }

    /// What someone has drawn so far. It is encoded right away, so an export
    /// with the same marks has little left to do.
    #[cfg(target_os = "macos")]
    pub fn draw(&self, drawing: Drawing) {
        told(self.drawn.send(Say::Drawn(drawing)));
    }

    /// Everything someone draws right into the recording. It stays there.
    #[cfg(not(windows))]
    pub fn ink(&self, marks: Vec<Markup>) {
        self.inked.set(marks);
    }

    pub fn command(&self, control: Control) {
        if matches!(control, Control::Pause | Control::Resume) {
            self.meters.take();
        }
        if matches!(control, Control::Stop | Control::Cancel) {
            self.stopping.store(true, Ordering::Release);
        }
        told(self.commands.send(Command {
            control,
            at: Instant::now(),
        }));
    }
    /// End a recording that began by itself, and keep it. From here on neither
    /// a crash nor dropping it can lose it.
    pub fn rescue(&mut self) -> Result<()> {
        self.recovery().context("Nothing is recorded yet")?.keep()?;
        self.on_drop = Control::Stop;
        self.command(Control::Stop);
        Ok(())
    }
    pub fn poll(&mut self) -> Option<RecordingEvent> {
        if self.done {
            return None;
        }
        let event = match self.events.try_recv() {
            Ok(e) => e,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => RecordingEvent::Finished(Err(anyhow::anyhow!(
                "Recording worker stopped unexpectedly"
            ))),
        };
        if matches!(event, RecordingEvent::Started(_)) {
            self.started = true;
        }
        self.done = matches!(
            event,
            RecordingEvent::Cancelled | RecordingEvent::Finished(_)
        );
        Some(event)
    }
}
impl Drop for Recording {
    fn drop(&mut self) {
        if !self.done {
            self.command(self.on_drop);
        }
    }
}

/// Wall-clock deadlines are always derived from an integer frame number.
/// Moving the epoch on resume removes the pause without accumulating drift.
struct Clock {
    epoch: Instant,
    paused: Option<Instant>,
    frames: u64,
    rate: FrameRate,
}
impl Clock {
    fn new(rate: FrameRate) -> Self {
        Self {
            epoch: Instant::now(),
            paused: None,
            // The poster is submitted at the epoch.
            frames: 1,
            rate,
        }
    }
    fn deadline(&self) -> Instant {
        // Sample at the start of each interval. Stop can then keep a
        // partial final interval without manufacturing an extra picture.
        self.epoch + audio::sample_time(self.audio_end())
    }
    fn update(&mut self, command: Command, audio: &mut Option<Mixer>, session: &Session) {
        let now = command.at.max(self.epoch);
        match command.control {
            Control::Pause if self.paused.is_none() => {
                self.paused = Some(now);
                if let Some(audio) = audio {
                    audio.pause(self.epoch, now);
                }
                session.pause(true);
            }
            Control::Resume => {
                if let Some(paused) = self.paused.take() {
                    self.epoch += now.saturating_duration_since(paused);
                    if let Some(audio) = audio {
                        audio.resume();
                    }
                    session.pause(false);
                }
            }
            _ => {}
        }
    }
    fn audio_end(&self) -> u64 {
        self.frames * self.rate.samples_per_frame()
    }

    fn flush_audio(&self, audio: &mut Mixer, encoder: &Encoder) -> Result<()> {
        let through = self
            .through(Instant::now() - audio::LATENCY)
            .min(self.audio_end());
        audio.render(self.epoch, through, through, |n, pcm| {
            encoder.write_audio(n, pcm)
        })
    }
    fn through(&self, now: Instant) -> u64 {
        let end = self.paused.map_or(now, |pause| pause.min(now));
        audio::samples(end.saturating_duration_since(self.epoch))
    }
}

struct Worker {
    #[cfg(not(windows))]
    inked: Inked,
    take: Arc<OnceLock<Recovery>>,
    meters: Arc<audio::Meters>,
    stopping: Arc<AtomicBool>,
    commands: Receiver<Command>,
    events: Sender<RecordingEvent>,
    wake: Wake,
    camera: Cell<Option<(Camera, Face)>>,
    /// Shortcuts on their way to the side file.
    #[cfg(target_os = "macos")]
    typed: Cell<Option<Receiver<crate::pointer::Key>>>,
    #[cfg(target_os = "macos")]
    drawn: Cell<Option<(Sender<Say>, Receiver<Say>)>>,
}
impl Worker {
    fn emit(&self, event: RecordingEvent) {
        if self.events.send(event).is_ok() {
            (self.wake)();
        }
    }

    fn wait_for_source(&self, session: &Session) -> Result<Option<SourceFrame>> {
        let wait = Instant::now();
        loop {
            if let Some(frame) = session.video()? {
                return Ok(Some(frame));
            }
            ensure!(
                wait.elapsed() < Duration::from_secs(6),
                "No video frames arrived. Check screen access."
            );
            match self.commands.recv_timeout(Duration::from_millis(4)) {
                Ok(Command {
                    control: Control::Cancel | Control::Stop,
                    ..
                })
                | Err(RecvTimeoutError::Disconnected) => {
                    return Ok(None);
                }
                _ => {}
            }
        }
    }

    fn run(
        &self,
        session: Arc<Session>,
        area: Area,
        destination: Destination,
        sources: AudioSources,
    ) -> Result<Option<Clip>> {
        let (path, recovery) = match destination {
            Destination::File(path) => (path, None),
            Destination::Recovery(ref root) | Destination::Passing(ref root) => {
                let passing = matches!(destination, Destination::Passing(_));
                let take = Recovery::create(root, area, session.rate, sources, passing)?;
                self.take.fill(take.clone());
                (take.movie(), Some(take))
            }
        };
        let result = self.record(session, area, path, sources, recovery.as_ref())?;
        if result.is_none()
            && let Some(take) = &recovery
        {
            take.discard();
        }
        Ok(result.map(|clip| clip.protect(recovery)))
    }

    fn record(
        &self,
        session: Arc<Session>,
        area: Area,
        path: PathBuf,
        sources: AudioSources,
        recovery: Option<&Recovery>,
    ) -> Result<Option<Clip>> {
        let rate = session.rate;
        let video = Video {
            // Nearly all of it is thrown away again, after going to the disk.
            small: recovery.is_some_and(Recovery::passing),
            area: Area::full(area.w, area.h),
            fps: rate.fps(),
            audio: sources.enabled(),
        };
        let stage = recovery
            .is_none()
            .then(|| Staging::new(&path))
            .transpose()?;
        let movie = stage.as_ref().map_or(&path, |s| &s.path);
        if cfg!(target_os = "linux") && !session.demo {
            // Give the compositor time to hide the recording controls.
            thread::sleep(Duration::from_millis(300));
        }
        if self.stopping.load(Ordering::Acquire) {
            return Ok(None);
        }
        let inputs = Mixer::open(
            &session,
            sources,
            &self.stopping,
            recovery.map(Recovery::dir),
            &self.meters,
        );
        if self.stopping.load(Ordering::Acquire) {
            return Ok(None);
        }
        let (mut mix, sound) = inputs?.unzip();
        session.select(area)?;
        // Ends after the encoder, once every picture has been matched.
        #[cfg(target_os = "macos")]
        let watcher = recovery
            .filter(|_| !session.demo)
            .zip(self.typed.take())
            .and_then(|(take, keys)| take.watch_pointer(area, keys).or_note("No pointer"));
        #[cfg(target_os = "macos")]
        if let Some(watcher) = &watcher {
            session.watch_pointer(watcher.taps.clone());
        }
        let lane = recovery
            .zip(self.camera.take())
            .and_then(|(take, (c, face))| {
                Lane::start(c, face, take.dir().to_owned(), rate).or_note("No camera")
            });
        let mut encoder = Encoder::open(
            movie,
            video,
            sound,
            recovery.cloned(),
            #[cfg(target_os = "macos")]
            watcher.as_ref().map(|w| w.taps.clone()),
            #[cfg(target_os = "linux")]
            recovery.and_then(|take| take.log_pointer().or_note("No pointer")),
            #[cfg(not(windows))]
            self.inked.clone(),
        )?;
        let Some(first) = self.wait_for_source(&session)? else {
            return Ok(None);
        };
        // Copy the single full-size poster before starting the shared
        // clock. Review snapshots map a surface only on explicit request.
        let poster = first.snapshot()?;
        if self.stopping.load(Ordering::Acquire) {
            return Ok(None);
        }
        #[cfg(target_os = "macos")]
        let ahead = self.drawn.take().and_then(|(say, hear)| {
            let source = Source {
                movie: movie.clone(),
                video,
                poster: poster.clone().into(),
                rate,
                timing: encoder.timing(),
            };
            Ahead::start(source, say, hear)
                .or_note("Drawings wait for the end")
                .flatten()
        });
        let mut clock = Clock::new(rate);
        #[cfg(target_os = "macos")]
        if let Some(watcher) = &watcher {
            watcher.taps.clock(clock.epoch, None);
        }
        if let Some(lane) = &lane {
            lane.clock(clock.epoch, None);
        }
        if let Some(audio) = &mix {
            audio.resume();
        }
        // For one that runs all day, a picture that hasn't changed gets a longer
        // time instead of a copy.
        let hold = if video.small {
            u64::from(rate.fps()) / 2
        } else {
            0
        };
        let mut given = (Seen::of(&first), 0);
        encoder.submit(first, 0);
        let mut started = false;
        let mut warning = None;
        let mut offline = AudioSources::default();
        let mut stopped = None;

        loop {
            encoder.check()?;
            if !started && encoder.started() {
                started = true;
                self.emit(RecordingEvent::Started(clock.epoch));
            }
            let due = clock.deadline();
            let wait = if clock.paused.is_some() {
                Duration::from_millis(150)
            } else {
                due.saturating_duration_since(Instant::now())
            };
            match self.commands.recv_timeout(wait) {
                Ok(Command {
                    control: Control::Cancel,
                    ..
                })
                | Err(RecvTimeoutError::Disconnected) => return Ok(None),
                Ok(Command {
                    control: Control::Stop,
                    at,
                }) => {
                    stopped = Some(at);
                    break;
                }
                Ok(Command {
                    control: Control::Listen(heard),
                    at,
                }) => {
                    if let Some(audio) = &mut mix {
                        audio.listen(heard, at);
                    }
                    continue;
                }
                Ok(Command {
                    control: Control::Look(on),
                    at,
                }) => {
                    if let Some(lane) = &lane {
                        lane.look(on, clock.through(at) / rate.samples_per_frame());
                    }
                    continue;
                }
                Ok(change) => {
                    clock.update(change, &mut mix, &session);
                    if let Some(lane) = &lane {
                        lane.clock(clock.epoch, clock.paused);
                    }
                    #[cfg(target_os = "macos")]
                    if let Some(watcher) = &watcher {
                        watcher.taps.clock(clock.epoch, clock.paused);
                    }
                    if let Some(audio) = &mut mix {
                        clock.flush_audio(audio, &encoder)?;
                    }
                    continue;
                }
                Err(RecvTimeoutError::Timeout) => {}
            }
            if let Some(audio) = &mut mix {
                clock.flush_audio(audio, &encoder)?;
                let next = audio.offline();
                if next != offline {
                    offline = next;
                    self.emit(RecordingEvent::AudioOffline(offline));
                }
            }
            let frame = match session.video() {
                Ok(Some(frame)) => frame,
                Ok(None) => continue,
                Err(e) => {
                    warning = Some(e.to_string());
                    break;
                }
            };
            let observed = Instant::now();
            if clock.paused.is_some() || self.stopping.load(Ordering::Acquire) {
                continue;
            }
            // Jump to the current tick after a scheduling delay. Encoding
            // missed ticks here would recreate the backlog.
            let elapsed = (observed.duration_since(clock.epoch).as_nanos() * u128::from(rate.fps())
                / 1_000_000_000) as u64;
            let tick = clock.frames.max(elapsed);
            clock.frames = tick + 1;
            if started && tick < given.1 + hold && given.0.still(&frame) {
                continue;
            }
            given = (Seen::of(&frame), tick);
            encoder.submit(frame, tick);
        }
        let stop = stopped.unwrap_or_else(Instant::now);
        // Hold the last offered surface through the exact stop boundary.
        // Never fetch a new image or make the audio wait for a video write.
        let through = clock.through(stop);
        clock.frames = clock.frames.max(through.div_ceil(rate.samples_per_frame()));
        let frames = clock.frames;
        // Saving takes a moment. Nothing may go on until then.
        let end = clock.paused.unwrap_or(stop);
        if let Some(lane) = &lane {
            lane.stop(clock.epoch, end, frames);
        }
        #[cfg(target_os = "macos")]
        if let Some(watcher) = &watcher {
            watcher.taps.clock(clock.epoch, Some(end));
        }
        if !started && encoder.started() {
            started = true;
            self.emit(RecordingEvent::Started(clock.epoch));
        }
        let preview = Preview {
            poster: poster.clone(),
            frames,
            rate,
            thumbnails: encoder.take_thumbnails(),
        };
        let deferred = if started {
            self.emit(RecordingEvent::Preview(preview));
            None
        } else {
            Some(preview)
        };
        let sound = if let Some(mut audio) = mix {
            // Keep the hardware queues alive for the last in-flight packet.
            // Output ends on the video boundary. Never use sound after Stop.
            let cutoff = clock.paused.unwrap_or(stop);
            thread::sleep((cutoff + audio::LATENCY).saturating_duration_since(Instant::now()));
            audio.render(clock.epoch, through, clock.audio_end(), |n, pcm| {
                encoder.write_audio(n, pcm)
            })?;
            warning = warning.or_else(|| audio.warning());
            Some(audio.finish())
        } else {
            None
        };
        drop(session);
        #[cfg(target_os = "macos")]
        if let Some(ahead) = &ahead {
            ahead.end();
        }
        let track = encoder
            .finish(frames)
            .context("Couldn’t finalize recording")?;
        if let Some(Err(e)) = lane.map(Lane::finish) {
            warning.get_or_insert(format!("The camera is missing, at least in part. {e}"));
        }
        #[cfg(target_os = "macos")]
        drop(watcher);
        #[cfg(not(windows))]
        if let Some(take) = recovery {
            let kept = self.inked.keep(take.dir(), frames);
            kept.or_note("Nobody knows what was drawn where");
        }
        if self
            .commands
            .try_iter()
            .any(|c| c.control == Control::Cancel)
        {
            return Ok(None);
        }
        if let Some(preview) = deferred {
            self.emit(RecordingEvent::Started(clock.epoch));
            self.emit(RecordingEvent::Preview(preview));
        }
        if let Some(stage) = stage {
            stage.publish(&path)?;
        }
        let clip = Clip::video(
            Place::Kept(path),
            poster.into(),
            track,
            sound,
            rate,
            frames,
            warning,
        );
        #[cfg(target_os = "macos")]
        let clip = clip.with_ahead(ahead);
        Ok(Some(clip))
    }
}
