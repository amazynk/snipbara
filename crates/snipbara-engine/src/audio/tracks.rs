//! The recorder, preview and exporter use the same levels and headroom.
//! Only preview ramps changes between consecutive device buffers.
use super::{AudioSources, Source, Stereo};
use crate::jobs::Work;
use anyhow::Result;
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
    sync::{Arc, nonpoison::Mutex},
};

/// Mute leaves the slider position intact. 100% is the recorded level, and a
/// quiet voice can go beyond that.
#[derive(Debug, Copy, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TrackLevel {
    volume: u8,
    pub muted: bool,
}
impl Default for TrackLevel {
    fn default() -> Self {
        Self {
            volume: 100,
            muted: false,
        }
    }
}
impl TrackLevel {
    pub const LOUDEST: u8 = 150;

    pub fn volume(self) -> u8 {
        self.volume
    }
    pub fn set_volume(&mut self, percent: u8) {
        self.volume = percent.min(Self::LOUDEST);
    }
    pub fn gain(self) -> u8 {
        if self.muted { 0 } else { self.volume }
    }
}

#[derive(Debug, Default, Copy, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AudioMix {
    pub microphone: TrackLevel,
    pub system: TrackLevel,
}

impl AudioMix {
    pub fn level(self, track: Source) -> TrackLevel {
        match track {
            Source::Microphone => self.microphone,
            Source::System => self.system,
        }
    }

    pub fn level_mut(&mut self, track: Source) -> &mut TrackLevel {
        match track {
            Source::Microphone => &mut self.microphone,
            Source::System => &mut self.system,
        }
    }

    pub fn audible(self, sources: AudioSources) -> bool {
        sources.tracks().any(|track| self.level(track).gain() != 0)
    }

    pub(super) fn gains(self) -> Gains {
        Gains([self.microphone.gain(), self.system.gain()])
    }
}

#[derive(Clone, Copy)]
pub(super) struct Gains(pub [u8; 2]);
impl Gains {
    fn get(self, source: Source) -> u8 {
        match source {
            Source::Microphone => self.0[0],
            Source::System => self.0[1],
        }
    }
}

// Four milliseconds at 48 kHz. Two full-scale inputs at the loudest level
// fit in i32 with the gain expressed in hundredths of a ramp step.
const RAMP: i32 = 192;
pub(super) struct Sum(Vec<[i32; 2]>);

impl Sum {
    pub(super) fn new(count: usize) -> Self {
        Self(vec![[0; 2]; count])
    }

    pub(super) fn add(&mut self, pcm: &[Stereo], from: u8, to: u8) {
        let start = i32::from(from);
        let change = i32::from(to) - start;
        for (i, (out, frame)) in self.0.iter_mut().zip(pcm).enumerate() {
            let gain = start * RAMP + change * (i as i32 + 1).min(RAMP);
            out[0] += i32::from(frame[0]) * gain;
            out[1] += i32::from(frame[1]) * gain;
        }
    }

    pub(super) fn finish(self, tracks: usize) -> Vec<Stereo> {
        // The divisor is fixed at capture. Muting one source must never
        // cause the other to jump in volume or clip.
        let scale = tracks as i32 * 100 * RAMP;
        self.0
            .into_iter()
            .map(|f| f.map(|v| clamp(v / scale)))
            .collect()
    }
}

pub(super) fn clamp(v: i32) -> i16 {
    v.clamp(i16::MIN.into(), i16::MAX.into()) as i16
}

pub(super) struct Track {
    pub source: Source,
    pub file: Mutex<File>,
    pub samples: u64,
}

impl Track {
    pub(crate) fn read(&self, start: u64, count: usize) -> Result<Vec<Stereo>> {
        let mut bytes = vec![0; count * 4];
        // A crash can leave a short final packet. Preserve full video and
        // the healthy track, padding only the unavailable samples.
        let available = self.samples.saturating_sub(start).min(count as u64) as usize;
        if available > 0 {
            let mut file = self.file.lock();
            file.seek(SeekFrom::Start(start * 4))?;
            file.read_exact(&mut bytes[..available * 4])?;
        }
        Ok(bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&[a, b, c, d]| [i16::from_le_bytes([a, b]), i16::from_le_bytes([c, d])])
            .collect())
    }
}

impl Source {
    pub(crate) fn filename(self) -> &'static str {
        match self {
            Self::Microphone => "microphone.pcm",
            Self::System => "system.pcm",
        }
    }
}

/// One private PCM file per enabled source. Cloned clips share
/// the immutable tracks, never the playback cursor or the edit decisions.
#[derive(Clone)]
pub(crate) struct Sound(pub(super) Arc<[Track]>);

impl Sound {
    pub(crate) fn reopen(
        dir: &Path,
        sources: AudioSources,
        requested: u64,
    ) -> Result<(Option<Self>, bool)> {
        let mut tracks = Vec::new();
        let mut incomplete = false;
        for source in sources.tracks() {
            let path = dir.join(source.filename());
            if !path.try_exists()? {
                incomplete = true;
                continue;
            }
            anyhow::ensure!(path.symlink_metadata()?.is_file(), "Invalid audio file");
            let file = File::open(path)?;
            let samples = file.metadata()?.len() / 4;
            incomplete |= samples < requested;
            if samples > 0 {
                tracks.push(Track {
                    source,
                    file: Mutex::new(file),
                    samples,
                });
            }
        }
        Ok((
            (!tracks.is_empty()).then(|| Self(tracks.into())),
            incomplete,
        ))
    }

    pub(crate) fn sources(&self) -> AudioSources {
        let mut sources = AudioSources::default();
        for track in &*self.0 {
            match track.source {
                Source::Microphone => sources.microphone = true,
                Source::System => sources.system = true,
            }
        }
        sources
    }

    /// The peaks of every track in `count` parts of equal length. Long parts
    /// are represented by their first 50 ms, so an hour costs no more to read
    /// than a few minutes.
    pub(crate) fn waves(
        &self,
        samples: u64,
        count: usize,
        work: &Work,
    ) -> Result<Vec<(Source, Vec<u8>)>> {
        let at = |i: usize| samples * i as u64 / count as u64;
        let peak = |track: &Track, i: usize| {
            work.check()?;
            let long = (at(i + 1) - at(i)).clamp(1, 2400) as usize;
            let pcm = track.read(at(i), long)?;
            let loudest = pcm.as_flattened().iter().map(|v| v.unsigned_abs()).max();
            Ok((loudest.unwrap_or(0) >> 7).min(255) as u8)
        };
        let whole = |track: &Track| {
            let peaks: Result<_> = (0..count).map(|i| peak(track, i)).collect();
            Ok((track.source, peaks?))
        };
        self.0.iter().map(whole).collect()
    }

    pub(crate) fn read(&self, start: u64, count: usize, mix: AudioMix) -> Result<Vec<Stereo>> {
        self.render(start, count, mix.gains(), mix.gains())
    }

    pub(super) fn render(
        &self,
        start: u64,
        count: usize,
        from: Gains,
        to: Gains,
    ) -> Result<Vec<Stereo>> {
        let mut sum = Sum::new(count);
        for track in &*self.0 {
            let (a, b) = (from.get(track.source), to.get(track.source));
            if a != 0 || b != 0 {
                sum.add(&track.read(start, count)?, a, b);
            }
        }
        Ok(sum.finish(self.0.len()))
    }
}
