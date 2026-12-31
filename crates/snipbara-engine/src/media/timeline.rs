//! The editor and PCM tracks always use the requested 30/60 Hz clock.
//! A single encoded picture can cover several consecutive ticks.
use super::{Video, backend};
use crate::{Original, audio::Stereo};
use anyhow::{Context, Result, ensure};
use std::{
    ops::Range,
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(Default)]
pub(super) struct Timeline {
    // Exclusive ends, in ticks. The first picture starts at zero.
    ends: Vec<u64>,
}

impl Timeline {
    pub fn frames(&self) -> u64 {
        self.ends.last().copied().unwrap_or(0)
    }

    pub fn push(&mut self, end: u64) -> Result<()> {
        ensure!(end > self.frames(), "Video timestamps must increase");
        // Reject corrupt timestamps before conversion to PCM offsets or
        // native time scales. Our MP4 duration field is 32 bits in ticks.
        ensure!(u32::try_from(end).is_ok(), "Invalid video duration");
        self.ends.push(end);
        Ok(())
    }

    /// Only the pictures that are over by then.
    #[cfg(target_os = "macos")]
    pub fn until(&self, tick: u64) -> Self {
        let count = self.ends.partition_point(|&end| end <= tick);
        Self {
            ends: self.ends[..count].to_vec(),
        }
    }

    /// A native reader gives us timestamped compressed pictures. Prefer
    /// the next timestamp over a codec's nominal per-picture duration.
    #[cfg(any(target_os = "macos", windows))]
    pub fn scan(
        mut sample: impl FnMut() -> Result<(u64, u64)>,
        active: impl Fn() -> bool,
    ) -> Result<Self> {
        let mut timing = Self::default();
        let mut tail = None;
        while let Ok((start, duration)) = sample() {
            ensure!(active(), "Recovery cancelled");
            if tail.is_some() {
                if start <= timing.frames() {
                    break;
                }
                timing.push(start)?;
            } else {
                ensure!(start == 0, "Missing initial video sample");
            }
            tail = Some(
                start
                    .checked_add(duration.max(1))
                    .ok_or_else(|| anyhow::anyhow!("Invalid sample duration"))?,
            );
        }
        if let Some(end) = tail {
            timing.push(end)?;
        }
        Ok(timing)
    }

    pub fn span(&self, index: usize) -> Range<u64> {
        let start = if index == 0 { 0 } else { self.ends[index - 1] };
        start..self.ends[index]
    }

    pub fn spans(&self) -> impl Iterator<Item = Range<u64>> + '_ {
        (0..self.ends.len()).map(|i| self.span(i))
    }

    pub fn pictures(&self) -> u64 {
        self.ends.len() as u64
    }

    /// Ticks without a picture of their own.
    pub fn skipped(&self) -> u64 {
        self.frames() - self.pictures()
    }
}

/// Pictures of one movie that go into another one as they are.
pub(super) struct Part {
    pub path: PathBuf,
    #[cfg(not(windows))]
    pub track: backend::Track,
    #[cfg(target_os = "linux")]
    pub first: usize,
    /// When the first one begins in its own movie.
    #[cfg(target_os = "macos")]
    pub start: u64,
    /// Where they go.
    pub spans: Vec<Range<u64>>,
}

#[derive(Clone)]
pub(super) struct Track {
    native: backend::Track,
    timing: Arc<Timeline>,
}

impl Track {
    pub fn new(native: backend::Track, timing: Timeline) -> Self {
        Self {
            native,
            timing: Arc::new(timing),
        }
    }

    pub fn recover(path: &Path, video: Video, active: impl Fn() -> bool) -> Result<(Self, u64)> {
        let (native, timing) = backend::Track::recover(path, video, active)?;
        let frames = timing.frames();
        Ok((Self::new(native, timing), frames))
    }

    pub fn pictures(&self) -> u64 {
        self.timing.pictures()
    }

    pub fn spans(&self) -> impl Iterator<Item = Range<u64>> + '_ {
        self.timing.spans()
    }

    pub fn skipped(&self) -> u64 {
        self.timing.skipped()
    }

    /// These ticks of it, for a movie that reaches `out` so far. They have to
    /// begin with a whole picture. The recordings have no frame reordering, so
    /// nothing depends on what was cut off, and none of that comes along.
    pub fn part(&self, path: &Path, ticks: Range<u64>, out: u64) -> Result<Part> {
        let first = self.timing.ends.partition_point(|&end| end <= ticks.start);
        let spans = (first..self.timing.ends.len())
            .map(|i| self.timing.span(i))
            .take_while(|span| span.start < ticks.end)
            .map(|span| span.start..span.end.min(ticks.end));
        let spans: Vec<_> = spans
            .map(|span| out + span.start - ticks.start..out + span.end - ticks.start)
            .collect();
        ensure!(
            spans.first().is_some_and(|span| span.start == out),
            "A copy begins with a picture"
        );
        Ok(Part {
            path: path.to_owned(),
            #[cfg(not(windows))]
            track: self.native.clone(),
            #[cfg(target_os = "linux")]
            first,
            #[cfg(target_os = "macos")]
            start: ticks.start,
            spans,
        })
    }

    /// Whether one movie can have pictures of both.
    #[cfg(not(windows))]
    pub fn fit(a: &Self, at: &Path, b: &Self, bt: &Path) -> Result<bool> {
        backend::Track::fit((&a.native, at), (&b.native, bt))
    }

    /// Put them one after the other. Returns nothing if their encoders were
    /// set up differently, because one movie can't have both.
    pub fn join(
        parts: &[Part],
        dest: &Path,
        video: Video,
        audio_at: impl Fn(u64) -> Result<Option<Vec<Stereo>>>,
    ) -> Result<Option<Self>> {
        let mut timing = Timeline::default();
        for span in parts.iter().flat_map(|part| &part.spans) {
            ensure!(span.start == timing.frames(), "A copy has a gap");
            timing.push(span.end)?;
        }
        let native = backend::Track::join(parts, dest, video, timing.frames(), audio_at)?;
        Ok(native.map(|native| Self::new(native, timing)))
    }

    /// The same pictures with another sound.
    pub fn remix(
        &self,
        src: &Path,
        dest: &Path,
        video: Video,
        audio_at: impl Fn(u64) -> Result<Option<Vec<Stereo>>>,
    ) -> Result<Self> {
        let all = self.part(src, 0..self.timing.frames(), 0)?;
        Self::join(&[all], dest, video, audio_at)?.context("This movie doesn’t fit itself")
    }

    /// How its encoder was set up.
    #[cfg(not(windows))]
    pub fn video(&self) -> Video {
        self.native.video()
    }

    /// The first whole picture from then on. The others only say what has
    /// changed since the one before.
    #[cfg(not(windows))]
    pub fn next_whole(&self, _path: &Path, at: u64) -> Result<Option<u64>> {
        cfg_select! {
            target_os = "macos" => self.native.next_keyframe(_path, at),
            _ => {{
                let index = self.timing.ends.partition_point(|&end| end <= at);
                let inside = self.timing.span(index).start < at;
                let key = self.native.next_keyframe(index + usize::from(inside));
                Ok(key.map(|key| self.timing.span(key).start))
            }}
        }
    }

    pub fn reader(&self, path: &Path, at: u64) -> Result<Reader> {
        self.start(at, |index| self.native.reader(path, &self.timing, index))
    }

    /// The picture that decoding has to start with.
    #[cfg(target_os = "macos")]
    pub fn keyframe(&self, path: &Path, at: u64) -> Result<u64> {
        self.native.keyframe(path, at)
    }

    #[cfg(target_os = "macos")]
    pub fn small_reader(&self, path: &Path, part: Range<u64>, width: u32) -> Result<Reader> {
        self.start(part.start, |index| {
            let start = self.timing.span(index).start;
            self.native.small_reader(path, start..part.end, width)
        })
    }

    fn start(
        &self,
        at: u64,
        open: impl FnOnce(usize) -> Result<backend::Reader>,
    ) -> Result<Reader> {
        ensure!(at < self.timing.frames(), "Frame outside the recording");
        let index = self.timing.ends.partition_point(|&end| end <= at);
        Ok(Reader {
            native: open(index)?,
            timing: self.timing.clone(),
            index,
            tick: at,
            held: None,
        })
    }
}

/// Seeking into a hold decodes the picture at its actual timestamp.
/// Reuse its pixel storage for the remaining ticks of that hold.
pub(super) struct Reader {
    native: backend::Reader,
    timing: Arc<Timeline>,
    index: usize,
    tick: u64,
    held: Option<Original>,
}

impl Reader {
    pub fn read(&mut self) -> Result<Original> {
        self.read_until(self.tick + 1).map(|(frame, _)| frame)
    }

    /// Move ahead to the picture at `tick` without copying the ones before.
    pub fn skip_to(&mut self, tick: u64) -> Result<()> {
        ensure!(
            self.tick <= tick && tick < self.timing.frames(),
            "End of video"
        );
        while self.timing.span(self.index).end <= tick {
            if self.held.take().is_none() {
                self.native.skip()?;
            }
            self.index += 1;
        }
        self.tick = tick;
        Ok(())
    }

    /// During export a trim can cut either end of a held picture.
    pub fn read_until(&mut self, until: u64) -> Result<(Original, Range<u64>)> {
        ensure!(
            self.tick < until && until <= self.timing.frames(),
            "End of video"
        );
        let span = self.timing.span(self.index);
        let frame = match self.held.take() {
            Some(previous) => previous,
            None => self.native.read(span.start)?.into(),
        };
        let output = self.tick..span.end.min(until);
        self.tick = output.end;
        if self.tick == span.end {
            self.index += 1;
        } else {
            self.held = Some(frame.clone());
        }
        Ok((frame, output))
    }
}
