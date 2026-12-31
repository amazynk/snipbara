//! The codec owns a thread. A busy writer costs video cadence, never
//! control latency or room in the audio device queues.
#[cfg(not(windows))]
use super::inked::Inked;
use super::{Recovery, Timeline, Track, Video, backend};
use crate::errors::told;
use crate::{
    AudioMix, Original,
    audio::{RATE, Sound, Stereo},
    capture::SourceFrame,
    jobs,
};
use anyhow::{Context, Result, anyhow, bail, ensure};
use std::{
    collections::VecDeque,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
        nonpoison::Mutex,
    },
    thread::JoinHandle,
};

struct Picture {
    tick: u64,
    source: SourceFrame,
}

// A second Mac surface absorbs brief writer jitter without retaining
// more than four ScreenCaptureKit frames (writing, lookahead, two waiting).
const WAITING: usize = if cfg!(target_os = "macos") { 2 } else { 1 };

#[derive(Default)]
struct Pending {
    // Keep the poster at zero and absorb brief scheduling jitter.
    first: Option<Picture>,
    waiting: VecDeque<Picture>,
    audio: Vec<Stereo>,
    through: u64,
    end: Option<u64>,
}

#[derive(Default)]
struct Shared {
    pending: Mutex<Pending>,
    thumbnails: Mutex<Vec<(u64, Original)>>,
    /// What someone draws into it.
    #[cfg(not(windows))]
    inked: Inked,
    /// What is written so far.
    #[cfg(target_os = "macos")]
    timing: Arc<Mutex<Timeline>>,
    started: AtomicBool,
    cancelled: AtomicBool,
    closing: Arc<AtomicBool>,
}

pub(super) struct Encoder {
    shared: Arc<Shared>,
    notify: Option<mpsc::SyncSender<()>>,
    worker: Option<JoinHandle<Result<Track>>>,
}

impl Encoder {
    pub fn open(
        path: &Path,
        video: Video,
        sound: Option<Sound>,
        recovery: Option<Recovery>,
        #[cfg(target_os = "macos")] pointer: Option<std::sync::Arc<crate::pointer::Taps>>,
        #[cfg(target_os = "linux")] mut pointer: Option<crate::pointer::Log>,
        #[cfg(not(windows))] inked: Inked,
    ) -> Result<Self> {
        let shared = Arc::new(Shared {
            #[cfg(not(windows))]
            inked,
            ..Shared::default()
        });
        let state = shared.clone();
        // Wake-ups coalesce. Take a picture and the committed audio
        // watermark together under a short lock.
        let (notify, work) = mpsc::sync_channel(1);
        let (ready, wait) = mpsc::sync_channel(0);
        let path = path.to_owned();
        let encode = move || {
            let mut writer = backend::Writer::new(&path, video, true)?;
            #[cfg(target_os = "macos")]
            writer.set_closing(state.closing.clone());
            ready.send(())?;
            let written = |picture: &Picture| {
                #[cfg(target_os = "macos")]
                if let (Some(taps), SourceFrame::Surface(s)) = (&pointer, &picture.source) {
                    taps.written(s.time, picture.tick);
                }
                #[cfg(target_os = "linux")]
                if let (Some(log), SourceFrame::Pointed(_, now)) = (&mut pointer, &picture.source)
                    && let Err(e) = log.written(now, picture.tick)
                {
                    // Only changing it later is lost.
                    crate::note!("Pointer data stopped: {e:#}");
                    pointer = None;
                }
                #[cfg(windows)]
                let _ = picture;
            };
            let timing = state.encode(
                &mut writer,
                video,
                work,
                sound.as_ref(),
                recovery.as_ref(),
                written,
            )?;
            #[cfg(target_os = "linux")]
            if let Some(Err(e)) = pointer.map(crate::pointer::Log::finish) {
                crate::note!("Pointer data is incomplete: {e:#}");
            }
            let native = writer.finish(timing.frames())?;
            Ok(Track::new(native, timing))
        };
        let worker = jobs::run("encoder", encode, |result| result)?;
        let mut encoder = Self {
            shared,
            notify: Some(notify),
            worker: Some(worker),
        };
        if wait.recv().is_err() {
            encoder.join()?;
            bail!("Encoder stopped during startup");
        }
        Ok(encoder)
    }

    pub fn started(&self) -> bool {
        self.shared.started.load(Ordering::Acquire)
    }

    pub fn take_thumbnails(&self) -> Vec<(u64, Original)> {
        std::mem::take(&mut *self.shared.thumbnails.lock())
    }

    #[cfg(target_os = "macos")]
    pub fn timing(&self) -> Arc<Mutex<Timeline>> {
        self.shared.timing.clone()
    }

    pub fn check(&mut self) -> Result<()> {
        if self.worker.as_ref().is_some_and(JoinHandle::is_finished) {
            self.join()?;
            bail!("Encoder stopped unexpectedly");
        }
        Ok(())
    }

    pub fn submit(&self, source: SourceFrame, tick: u64) {
        let picture = Picture { tick, source };
        let old = {
            let mut pending = self.shared.pending.lock();
            if tick == 0 {
                pending.first.replace(picture)
            } else {
                let old = if pending.waiting.len() == WAITING {
                    pending.waiting.pop_front()
                } else {
                    None
                };
                pending.waiting.push_back(picture);
                old
            }
        };
        // Releasing a surface can call back into the capture framework.
        drop(old);
        self.notify();
    }

    pub fn write_audio(&self, offset: u64, pcm: &[Stereo]) -> Result<()> {
        let mut pending = self.shared.pending.lock();
        ensure!(offset == pending.through, "Discontinuous mixer output");
        // Retain up to half a second of the default mix. Older audio is
        // already committed to the independent, lossless source tracks.
        if pending.audio.len() + pcm.len() > RATE as usize / 2 {
            pending.audio.clear();
        }
        pending.audio.extend_from_slice(pcm);
        pending.through += pcm.len() as u64;
        Ok(())
    }

    fn notify(&self) {
        // Full means a wake is pending. Disconnection is handled by join,
        // which preserves the actual native error.
        if let Some(tx) = &self.notify {
            told(tx.try_send(()));
        }
    }

    pub fn finish(mut self, frames: u64) -> Result<Track> {
        self.shared.pending.lock().end = Some(frames);
        self.shared.closing.store(true, Ordering::Release);
        self.notify();
        self.join()
    }

    fn join(&mut self) -> Result<Track> {
        self.worker
            .take()
            .context("Encoder already closed")?
            .join()
            .map_err(|_| anyhow!("Encoder thread stopped unexpectedly"))?
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        // On cancellation or an input error the codec must release the
        // staging file before the recorder can remove it.
        if self.worker.is_some() {
            self.shared.cancelled.store(true, Ordering::Release);
            self.shared.closing.store(true, Ordering::Release);
            self.notify.take();
            drop(self.join());
        }
    }
}

impl Shared {
    fn encode(
        &self,
        writer: &mut backend::Writer,
        video: Video,
        work: mpsc::Receiver<()>,
        sound: Option<&Sound>,
        recovery: Option<&Recovery>,
        mut written: impl FnMut(&Picture),
    ) -> Result<Timeline> {
        let mut timing = Timeline::default();
        let mut interval = u64::from(video.fps / 10);
        let mut current: Option<Picture> = None;
        let mut cursor = 0;
        let mut audio = Vec::new();
        // A single wake can cover multiple submissions, including Stop.
        // Recheck the queue between writes so stale frames can be dropped.
        let mut draining = false;
        while (draining || work.recv().is_ok()) && !self.cancelled.load(Ordering::Acquire) {
            audio.clear();
            let (next, through, end) = {
                let mut pending = self.pending.lock();
                std::mem::swap(&mut audio, &mut pending.audio);
                let next = pending.first.take().or_else(|| pending.waiting.pop_front());
                draining = !pending.waiting.is_empty();
                (next, pending.through, pending.end.filter(|_| !draining))
            };
            // One picture of lookahead gives even a stalled frame its real
            // duration. Never timestamp a new image over earlier sound.
            let mut write = |picture: Picture, until: u64| -> Result<()> {
                ensure!(
                    picture.tick == timing.frames() && until > picture.tick,
                    "Invalid video interval"
                );
                writer.write_capture(
                    &picture.source,
                    picture.tick..until,
                    #[cfg(not(windows))]
                    &self.inked.at(picture.tick),
                )?;
                written(&picture);
                timing.push(until)?;
                #[cfg(target_os = "macos")]
                self.timing.lock().push(until)?;
                if picture.tick == 0 {
                    if let Some(take) = recovery {
                        take.preserve();
                    }
                    self.started.store(true, Ordering::Release);
                }
                self.sample(&picture, until, &mut interval);
                Ok(())
            };
            if let Some(next) = next {
                let until = next.tick;
                if let Some(picture) = current.replace(next) {
                    write(picture, until)?;
                }
            }
            if let Some(frames) = end {
                write(current.take().context("Missing last picture")?, frames)?;
            }
            if let Some(tracks) = sound {
                self.mix_to(writer, tracks, &mut cursor, through, &audio)?;
            }
            if let Some(frames) = end {
                ensure!(
                    !video.audio || cursor == video.sample_at(frames),
                    "Audio and video clocks disagree"
                );
                return Ok(timing);
            }
        }
        bail!("Recording cancelled")
    }

    fn mix_to(
        &self,
        writer: &mut backend::Writer,
        tracks: &Sound,
        cursor: &mut u64,
        through: u64,
        audio: &[Stereo],
    ) -> Result<()> {
        // Only an overrun needs disk reads. Both lane writes completed
        // before the recorder advanced the committed sample count.
        let cached = through - audio.len() as u64;
        while *cursor < cached {
            ensure!(
                !self.cancelled.load(Ordering::Acquire),
                "Recording cancelled"
            );
            let count = (cached - *cursor).min(2048) as usize;
            let block = tracks.read(*cursor, count, AudioMix::default())?;
            writer.write_audio(*cursor, &block)?;
            *cursor += count as u64;
        }
        for block in audio.chunks(2048) {
            writer.write_audio(*cursor, block)?;
            *cursor += block.len() as u64;
        }
        ensure!(*cursor == through, "Audio cursor mismatch");
        Ok(())
    }

    // Only sample accepted pictures. A tick inside a hold must show the
    // image that actually made it into the movie. Map pixels outside locks.
    fn sample(&self, picture: &Picture, until: u64, interval: &mut u64) {
        let tick = picture.tick.next_multiple_of(*interval);
        if tick >= until {
            return;
        }
        // Skip optional pixel mapping when another picture is waiting.
        if tick != 0 && !self.pending.lock().waiting.is_empty() {
            return;
        }
        let Ok(frame) = picture.source.thumbnail() else {
            return;
        };
        let mut strip = self.thumbnails.lock();
        if strip.len() == 96 {
            *interval *= 2;
            strip.retain(|(i, _)| i.is_multiple_of(*interval));
        }
        if tick.is_multiple_of(*interval) {
            strip.push((tick, frame.into()));
        }
    }
}
