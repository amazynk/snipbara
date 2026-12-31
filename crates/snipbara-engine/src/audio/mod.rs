//! Timestamped, 48 kHz stereo PCM at the platform boundary. Devices can
//! deliver different block sizes. Only the recorder decides which samples
//! belong in the movie.
use crate::errors::told;
use crate::{capture::Session, jobs};
use anyhow::{Context, Result, bail};
use std::{
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, AtomicU16, AtomicU64, Ordering},
        mpsc::{self, Receiver, SyncSender, TrySendError},
    },
    thread,
    time::{Duration, Instant},
};

mod mix;
mod playback;
mod tempo;
mod tracks;
mod wav;
pub(crate) use mix::{LATENCY, Mixer};
use playback::Output;
pub use playback::Player;
pub(crate) use tempo::{FASTEST, Splice, Stretch};
pub(crate) use tracks::Sound;
pub use tracks::{AudioMix, TrackLevel};

#[cfg(target_os = "macos")]
pub(crate) mod macos;
#[cfg(target_os = "macos")]
use macos as platform;
#[cfg(windows)]
#[path = "windows.rs"]
mod platform;
#[cfg(target_os = "linux")]
#[path = "linux.rs"]
mod platform;

pub(crate) const RATE: u32 = 48_000;
pub(crate) type Stereo = [i16; 2];
pub(crate) fn sample_time(sample: u64) -> Duration {
    Duration::from_nanos((u128::from(sample) * 1_000_000_000 / u128::from(RATE)) as u64)
}

pub(crate) fn samples(duration: Duration) -> u64 {
    // Count sample starts strictly before the boundary. This also makes
    // samples(sample_time(n)) exact for non-integral nanosecond periods.
    (duration.as_nanos() * u128::from(RATE)).div_ceil(1_000_000_000) as u64
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AudioSources {
    pub microphone: bool,
    pub system: bool,
}
impl AudioSources {
    pub const fn enabled(self) -> bool {
        self.microphone || self.system
    }

    pub fn tracks(self) -> impl Iterator<Item = Source> {
        self.microphone
            .then_some(Source::Microphone)
            .into_iter()
            .chain(self.system.then_some(Source::System))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Microphone,
    System,
}

struct Packet {
    at: Instant,
    pcm: Vec<Stereo>,
}

struct State {
    origin: Instant,
    last_packet: AtomicU64,
    accept_until: AtomicU64,
    stopped: AtomicBool,
    started: AtomicBool,
    restart: AtomicBool,
    offline: AtomicBool,
    error: OnceLock<String>,
}

/// Peak sample magnitude per enabled input, in the range 0.0 to 1.0.
#[derive(Default, Debug, Clone, Copy, PartialEq)]
pub struct AudioLevels {
    pub microphone: f32,
    pub system: f32,
}

#[derive(Default)]
pub(crate) struct Meters {
    microphone: AtomicU16,
    system: AtomicU16,
}
impl Meters {
    pub(crate) fn take(&self) -> AudioLevels {
        let read = |peak: &AtomicU16| f32::from(peak.swap(0, Ordering::Relaxed)) / 32768.;
        AudioLevels {
            microphone: read(&self.microphone),
            system: read(&self.system),
        }
    }
    fn push(&self, source: Source, pcm: &[Stereo]) {
        let level = pcm
            .as_flattened()
            .iter()
            .map(|s| s.unsigned_abs())
            .max()
            .unwrap_or(0);
        let meter = match source {
            Source::Microphone => &self.microphone,
            Source::System => &self.system,
        };
        meter.fetch_max(level, Ordering::Relaxed);
    }
}

#[derive(Clone)]
pub(crate) struct Input {
    meters: Option<Arc<Meters>>,
    source: Source,
    tx: SyncSender<Packet>,
    state: Arc<State>,
    /// Record this microphone while it is connected.
    #[cfg(target_os = "macos")]
    chosen: Option<String>,
}

impl Input {
    pub(crate) fn stopped(&self) -> bool {
        self.state.stopped.load(Ordering::Acquire) || self.failed()
    }

    pub(crate) fn failed(&self) -> bool {
        self.state.restart.load(Ordering::Acquire)
    }

    pub(crate) fn connected(&self, ready: &mpsc::Sender<Result<()>>) {
        if self.source == Source::System {
            // A connected output may legitimately produce no packets.
            self.state.offline.store(false, Ordering::Release);
        }
        if !self.state.started.swap(true, Ordering::AcqRel) {
            told(ready.send(Ok(())));
        }
    }

    pub(crate) fn retry(&self) {
        self.state.last_packet.store(
            self.state.origin.elapsed().as_nanos() as u64,
            Ordering::Release,
        );
        self.state.restart.store(false, Ordering::Release);
    }

    pub(crate) fn fail(&self, error: impl std::fmt::Display) {
        self.state.interrupt(self.source, error);
    }

    /// No device callback can block on the encoder or grow a backing queue.
    pub(crate) fn submit(&self, at: Instant, pcm: Vec<Stereo>) {
        if self.stopped() || pcm.is_empty() {
            return;
        }
        self.state.last_packet.store(
            self.state.origin.elapsed().as_nanos() as u64,
            Ordering::Release,
        );
        self.state.offline.store(false, Ordering::Release);
        let offset = at.saturating_duration_since(self.state.origin).as_nanos();
        if offset >= u128::from(self.state.accept_until.load(Ordering::Acquire)) {
            return;
        }
        if let Some(meters) = &self.meters {
            meters.push(self.source, &pcm);
        }
        if let Err(TrySendError::Full(_)) = self.tx.try_send(Packet { at, pcm }) {
            self.state
                .error
                .get_or_init(|| format!("{:?} input fell behind", self.source));
        }
    }
}

impl State {
    /// It wasn't there when the recording began.
    fn miss(&self, source: Source) {
        self.error.get_or_init(|| match source {
            Source::Microphone => "No microphone was found".into(),
            Source::System => "The sound of the computer could not be recorded".into(),
        });
        self.offline.store(true, Ordering::Release);
        self.restart.store(true, Ordering::Release);
    }

    fn interrupt(&self, source: Source, cause: impl std::fmt::Display) {
        self.error
            .get_or_init(|| format!("{source:?} audio interrupted ({cause})"));
        self.offline.store(true, Ordering::Release);
        self.restart.store(true, Ordering::Release);
    }
}

/// Reopen the affected endpoint on its own thread. The recorder
/// never waits for devices after starting, including during backoff.
fn supervise(input: Input, ready: mpsc::Sender<Result<()>>) {
    let state = &input.state;
    let mut delay = 0;
    while !state.stopped.load(Ordering::Acquire) {
        let attempt = Instant::now();
        let result = platform::capture(&input, &ready);
        if state.stopped.load(Ordering::Acquire) {
            break;
        }
        if !state.started.load(Ordering::Acquire) && Patience::of(input.source).needed {
            told(
                ready.send(Err(result
                    .err()
                    .unwrap_or_else(|| anyhow::anyhow!("Audio setup ended")))),
            );
            break;
        }
        if attempt.elapsed() > Duration::from_secs(1) && !state.offline.load(Ordering::Acquire) {
            delay = 0;
        }
        input.fail(
            result
                .err()
                .unwrap_or_else(|| anyhow::anyhow!("Device changed")),
        );
        for _ in 0..delay {
            if state.stopped.load(Ordering::Acquire) {
                return;
            }
            thread::sleep(Duration::from_millis(25));
        }
        delay = (delay * 2).clamp(10, 80);
        input.retry();
    }
}

struct Device {
    source: Source,
    state: Arc<State>,
    rx: Receiver<Packet>,
}

impl Drop for Device {
    fn drop(&mut self) {
        self.state.stopped.store(true, Ordering::Release);
    }
}

impl Device {
    fn channel(source: Source) -> (Self, Input) {
        let (tx, rx) = mpsc::sync_channel(256);
        let state = Arc::new(State {
            origin: Instant::now(),
            last_packet: AtomicU64::new(0),
            accept_until: AtomicU64::new(u64::MAX),
            stopped: AtomicBool::new(false),
            started: AtomicBool::new(false),
            restart: AtomicBool::new(false),
            offline: AtomicBool::new(false),
            error: OnceLock::new(),
        });
        let device = Self {
            source,
            state: state.clone(),
            rx,
        };
        let input = Input {
            source,
            tx,
            state,
            meters: None,
            #[cfg(target_os = "macos")]
            chosen: None,
        };
        (device, input)
    }

    fn offline(&self) -> bool {
        let last = Duration::from_nanos(self.state.last_packet.load(Ordering::Acquire));
        if self.source == Source::Microphone
            && self.state.started.load(Ordering::Acquire)
            && self.state.origin.elapsed().saturating_sub(last) > Duration::from_secs(2)
        {
            self.state.interrupt(self.source, "No microphone samples");
        }
        self.state.offline.load(Ordering::Acquire)
    }

    fn accept_until(&self, cutoff: Option<Instant>) {
        let at = cutoff.map_or(u64::MAX, |end| {
            end.saturating_duration_since(self.state.origin).as_nanos() as u64
        });
        self.state.accept_until.store(at, Ordering::Release);
    }

    fn open(
        session: &Session,
        source: Source,
        stopping: &AtomicBool,
        meters: Arc<Meters>,
    ) -> Result<Self> {
        let (device, mut input) = Self::channel(source);
        input.meters = Some(meters);
        #[cfg(target_os = "macos")]
        {
            input.chosen = session.microphone.clone();
        }
        // Wait for the recording clock before retaining any samples.
        device.accept_until(Some(device.state.origin));
        if session.demo {
            let play = move || {
                synthetic(input);
                Ok(())
            };
            jobs::run("sample-audio", play, |_| {})?;
            return Ok(device);
        }
        let (tx, ready) = mpsc::channel();
        match source {
            #[cfg(target_os = "macos")]
            Source::System => session.enable_system_audio(input, tx)?,
            _ => {
                let state = device.state.clone();
                let listen = move || {
                    supervise(input, tx);
                    Ok(())
                };
                jobs::run(&format!("{source:?}"), listen, move |result| {
                    if let Err(e) = result {
                        state.interrupt(source, e);
                    }
                })?;
            }
        }
        device.settle(&ready, stopping, Patience::of(source))?;
        Ok(device)
    }

    /// Wait until it delivers something, or go on without it.
    fn settle(
        &self,
        ready: &Receiver<Result<()>>,
        stopping: &AtomicBool,
        patience: Patience,
    ) -> Result<()> {
        let Err(e) = self.answer(ready, stopping, patience) else {
            return Ok(());
        };
        if stopping.load(Ordering::Acquire) || patience.needed {
            return Err(e);
        }
        crate::note!("Recording without the {:?}: {e:#}", self.source);
        // It is as if someone had pulled it out. It joins when it comes back.
        self.state.started.store(true, Ordering::Release);
        self.state.miss(self.source);
        Ok(())
    }

    fn answer(
        &self,
        ready: &Receiver<Result<()>>,
        stopping: &AtomicBool,
        patience: Patience,
    ) -> Result<()> {
        // The OS permission sheet may outlive this recording. A cancelled
        // attempt must never open a microphone when permission arrives later.
        let deadline = Instant::now() + patience.device;
        loop {
            if stopping.load(Ordering::Acquire) {
                bail!("Audio setup cancelled");
            }
            match ready.recv_timeout(Duration::from_millis(25)) {
                Ok(result) => {
                    result?;
                    break;
                }
                Err(mpsc::RecvTimeoutError::Timeout) if Instant::now() < deadline => {}
                Err(e) => return Err(e).context("Could not open the selected audio device"),
            }
        }
        // A silent loopback endpoint can legitimately have no packets.
        // The microphone must have delivered PCM before we claim it is on.
        let start = Instant::now();
        while self.source == Source::Microphone
            && self.state.last_packet.load(Ordering::Acquire) == 0
        {
            if stopping.load(Ordering::Acquire) {
                bail!("Audio setup cancelled");
            }
            if self.state.error.get().is_some() {
                break;
            }
            if start.elapsed() >= patience.samples {
                bail!(
                    "No microphone samples arrived. Check microphone access and the default input."
                );
            }
            thread::sleep(Duration::from_millis(5));
        }
        if let Some(error) = self.state.error.get() {
            bail!("{error}");
        }
        Ok(())
    }
}

/// How long a recording waits for a device before it begins.
#[derive(Clone, Copy)]
struct Patience {
    device: Duration,
    samples: Duration,
    /// Without it there is no recording at all.
    needed: bool,
}

impl Patience {
    fn of(source: Source) -> Self {
        let samples = Duration::from_secs(4);
        match source {
            // macOS asks someone for permission first, and says why not.
            _ if cfg!(target_os = "macos") => Self {
                device: Duration::from_secs(if source == Source::System { 8 } else { 90 }),
                samples,
                needed: true,
            },
            // Nobody is asked here. Many computers have no microphone, and
            // that must never cost the picture.
            Source::Microphone | Source::System => Self {
                device: Duration::from_millis(800),
                samples: Duration::from_millis(800),
                needed: false,
            },
        }
    }
}

// The demo never opens devices. Distinct notes exercise the actual mix,
// timeline, encoders and editor without requiring microphone permission.
fn synthetic(input: Input) {
    let start = Instant::now();
    let frequency = match input.source {
        Source::Microphone => 440.,
        Source::System => 660.,
    };
    let mut offset = 0;
    while !input.stopped() {
        let pcm = (offset..offset + 480)
            .map(|n| {
                let t = n as f64 / f64::from(RATE);
                let tone = (std::f64::consts::TAU * frequency * t).sin();
                let gate = (std::f64::consts::PI * t * 2.).sin().powi(8);
                [(tone * gate * 4800.) as i16; 2]
            })
            .collect();
        let at = start + sample_time(offset);
        offset += 480;
        thread::sleep((start + sample_time(offset)).saturating_duration_since(Instant::now()));
        input.submit(at, pcm);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A computer without a microphone recorded nothing at all.
    #[test]
    fn a_missing_microphone_does_not_cost_the_picture() {
        let (device, input) = Device::channel(Source::Microphone);
        let (_quiet, ready) = mpsc::channel();
        let patience = Patience {
            device: Duration::from_millis(1),
            samples: Duration::from_millis(1),
            needed: false,
        };
        let stopping = AtomicBool::new(false);
        device.settle(&ready, &stopping, patience).unwrap();
        assert!(device.offline());
        assert_eq!(
            device.state.error.get().map(String::as_str),
            Some("No microphone was found")
        );

        // Someone plugs one in.
        input.retry();
        input.submit(Instant::now(), vec![[0; 2]]);
        assert!(!device.offline());
    }
}
