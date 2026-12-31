//! Variable-duration AVC and optional Opus. The video sample table doubles as the
//! editor's seek index, so playback doesn't need a general MP4 parser.
#[path = "mp4/opus.rs"]
mod opus;
use crate::media::{Timeline, Video};

const IDENTITY: [u32; 9] = [65536, 0, 0, 0, 65536, 0, 0, 0, 1 << 30];
use anyhow::{Context, Result, ensure};
use std::{
    fs::File,
    io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write},
    path::Path,
};

#[derive(Default)]
pub(super) struct Index {
    offsets: Vec<u64>,
    sizes: Vec<u32>,
    durations: Vec<u32>,
    sync: Vec<u32>, // ISO BMFF numbers samples starting at one.
    sps: Vec<u8>,
    pps: Vec<u8>,
}
impl Index {
    /// The MP4 sample table normally lives at the end of the movie. Until
    /// it exists, a sidecar records the AVC configuration and frame offsets.
    pub(super) fn recover(path: &Path, active: impl Fn() -> bool) -> Result<(Self, Timeline)> {
        let len = path.metadata()?.len();
        let journal = path.with_extension("index");
        ensure!(
            journal.symlink_metadata()?.is_file(),
            "Missing recording index"
        );
        let mut file = BufReader::new(File::open(journal)?);
        let mut index = Self::default();
        for nal in [&mut index.sps, &mut index.pps] {
            let mut size = [0; 2];
            file.read_exact(&mut size)?;
            let size = u16::from_le_bytes(size);
            ensure!(size >= 4, "Invalid AVC configuration");
            nal.resize(size as usize, 0);
            file.read_exact(nal)?;
        }
        let mut timing = Timeline::default();
        let mut last = 0;
        let mut record = [0; 13];
        while file.read_exact(&mut record).is_ok() {
            ensure!(active(), "Recovery cancelled");
            let start = u64::from_le_bytes(record[..8].try_into()?);
            let size = u32::from_le_bytes(record[8..12].try_into()?);
            let Some(end) = start.checked_add(u64::from(size)) else {
                break;
            };
            if start < last
                || end > len
                || !(5..=64 * 1024 * 1024).contains(&size)
                || record[12] & 0x7f > 1
            {
                break;
            }
            // Old journals stored only the keyframe flag and always
            // described one tick. Bit 7 adds an explicit tick count.
            let duration = if record[12] & 0x80 == 0 {
                1
            } else {
                let mut bytes = [0; 4];
                if file.read_exact(&mut bytes).is_err() {
                    break;
                }
                u32::from_le_bytes(bytes)
            };
            let through = timing.frames() + u64::from(duration);
            if duration == 0 || through > u64::from(u32::MAX) {
                break;
            }
            timing.push(through)?;
            index.durations.push(duration);
            if record[12] & 1 != 0 {
                index.sync.push(u32::try_from(index.sizes.len() + 1)?);
            }
            ensure!(!index.sync.is_empty(), "Missing initial keyframe");
            index.offsets.push(start);
            index.sizes.push(size);
            last = end;
        }
        Ok((index, timing))
    }

    /// Whether pictures of both can be in one movie.
    pub(super) fn fits(&self, other: &Self) -> bool {
        self.sps == other.sps && self.pps == other.pps
    }

    pub(super) fn next_key(&self, from: usize) -> Option<usize> {
        let before = self.sync.partition_point(|&n| (n as usize) <= from);
        self.sync.get(before).map(|&n| n as usize - 1)
    }

    pub(super) fn preceding_key(&self, target: usize) -> usize {
        let count = self.sync.partition_point(|&n| n as usize <= target + 1);
        self.sync[count - 1] as usize - 1
    }
    pub(super) fn read(&self, file: &mut File, n: usize, packet: &mut Vec<u8>) -> Result<()> {
        let &size = self.sizes.get(n).context("Unexpected end of recording")?;
        if n == 0 || file.stream_position()? != self.offsets[n] {
            file.seek(SeekFrom::Start(self.offsets[n]))?;
        }
        packet.clear();
        if self.sync.binary_search(&(n as u32 + 1)).is_ok() {
            for nal in [&self.sps, &self.pps] {
                packet.extend_from_slice(&[0, 0, 0, 1]);
                packet.extend_from_slice(nal);
            }
        }
        let mut p = packet.len();
        packet.resize(p + size as usize, 0);
        file.read_exact(&mut packet[p..])?;
        // Convert the MP4 length prefixes back to Annex B start codes in place.
        while p < packet.len() {
            let prefix = packet.get_mut(p..p + 4).context("Truncated AVC length")?;
            let len = u32::from_be_bytes(prefix[..].try_into()?) as usize;
            ensure!(len > 0 && len <= packet.len() - p - 4, "Invalid AVC sample");
            packet[p..p + 4].copy_from_slice(&[0, 0, 0, 1]);
            p += 4 + len;
        }
        Ok(())
    }
}

pub(super) struct Movie {
    file: BufWriter<File>,
    journal: Option<BufWriter<File>>,
    index: Index,
    offset: u64,
    mdat: u64,
    sample_start: u64,
    sound: Option<opus::Track>,
}
impl Movie {
    pub(super) fn create(path: &Path, audio: bool, live: bool) -> Result<Self> {
        let mut file = BufWriter::new(File::create_new(path)?);
        let mut header = Boxes::default();
        header.atom(b"ftyp", |b| {
            b.bytes(b"isom");
            b.u32(512);
            b.bytes(b"isomiso2avc1mp41");
        });
        file.write_all(&header.0)?;
        let mdat = header.0.len() as u64;
        file.write_all(b"\0\0\0\x01mdat")?;
        file.write_all(&[0; 8])?;
        Ok(Self {
            file,
            journal: live
                .then(|| File::create_new(path.with_extension("index")).map(BufWriter::new))
                .transpose()?,
            index: Index::default(),
            offset: mdat + 16,
            mdat,
            sample_start: mdat + 16,
            sound: audio.then(opus::Track::new).transpose()?,
        })
    }

    /// Copy only the indexed video payload. Copying a contiguous piece of
    /// mdat would also retain the old, possibly muted, audio packets.
    pub(super) fn copy_video(
        &mut self,
        index: &Index,
        file: &mut File,
        n: usize,
        ticks: u32,
        packet: &mut Vec<u8>,
    ) -> Result<()> {
        if self.index.sizes.is_empty() {
            self.index.sps.clone_from(&index.sps);
            self.index.pps.clone_from(&index.pps);
        }
        let &size = index.sizes.get(n).context("Missing video sample")?;
        file.seek(SeekFrom::Start(index.offsets[n]))?;
        packet.resize(size as usize, 0);
        file.read_exact(packet)?;
        self.file.write_all(packet)?;
        self.offset += u64::from(size);
        self.end_sample(index.sync.binary_search(&(n as u32 + 1)).is_ok(), ticks)
    }

    pub(super) fn nal(&mut self, bytes: &[u8]) -> Result<()> {
        let nal = bytes
            .strip_prefix(&[0, 0, 0, 1])
            .or_else(|| bytes.strip_prefix(&[0, 0, 1]))
            .context("Missing AVC start code")?;
        let kind = nal.first().context("Empty AVC unit")? & 31;
        if matches!(kind, 7 | 8) {
            ensure!(
                nal.len() >= 4 && nal.len() <= u16::MAX as usize,
                "Invalid AVC configuration"
            );
            let parameter = if kind == 7 {
                &mut self.index.sps
            } else {
                &mut self.index.pps
            };
            if parameter.is_empty() {
                parameter.extend_from_slice(nal);
            }
            ensure!(parameter == nal, "The encoder changed format mid-recording");
        } else {
            self.file
                .write_all(&u32::try_from(nal.len())?.to_be_bytes())?;
            self.file.write_all(nal)?;
            self.offset += 4 + nal.len() as u64;
        }
        Ok(())
    }

    pub(super) fn end_sample(&mut self, key: bool, duration: u32) -> Result<()> {
        let i = &mut self.index;
        let start = self.sample_start;
        self.sample_start = self.offset;
        ensure!(
            self.offset > start && (key || !i.sync.is_empty()),
            "Missing AVC frame"
        );
        let sample = u32::try_from(i.sizes.len() + 1)?;
        if key {
            i.sync.push(sample);
        }
        i.offsets.push(start);
        let size = u32::try_from(self.offset - start)?;
        i.sizes.push(size);
        i.durations.push(duration);
        if let Some(log) = &mut self.journal {
            if sample == 1 {
                for nal in [&i.sps, &i.pps] {
                    log.write_all(&u16::try_from(nal.len())?.to_le_bytes())?;
                    log.write_all(nal)?;
                }
            }
            log.write_all(&start.to_le_bytes())?;
            log.write_all(&size.to_le_bytes())?;
            let extended = if duration == 1 { 0 } else { 0x80 };
            log.write_all(&[extended | u8::from(key)])?;
            if extended != 0 {
                log.write_all(&duration.to_le_bytes())?;
            }
            // Keep the last partial group out of the recoverable prefix.
            if key || sample.is_multiple_of(15) {
                self.file.flush()?;
                log.flush()?;
            }
        }
        Ok(())
    }

    pub(super) fn write_audio(&mut self, offset: u64, pcm: &[crate::audio::Stereo]) -> Result<()> {
        let sound = self.sound.as_mut().context("Missing Opus track")?;
        sound.push(offset, pcm, &mut self.file, &mut self.offset)?;
        self.sample_start = self.offset;
        Ok(())
    }

    pub(super) fn finish(mut self, video: Video, frames: u64) -> Result<Index> {
        if let Some(log) = &mut self.journal {
            self.file.flush()?;
            log.flush()?;
        }
        let i = &self.index;
        ensure!(
            i.sizes.len() == i.durations.len()
                && frames == i.durations.iter().copied().map(u64::from).sum::<u64>()
                && !i.sync.is_empty()
                && !i.sps.is_empty()
                && !i.pps.is_empty(),
            "Incomplete recording"
        );
        let mut boxes = Boxes::default();
        if let Some(sound) = &mut self.sound {
            let samples = video.sample_at(frames);
            sound.finish(samples, &mut self.file, &mut self.offset)?;
        }
        boxes.movie(i, video, self.sound.as_ref(), frames.try_into()?);
        self.file.write_all(&boxes.0)?;
        self.file.seek(SeekFrom::Start(self.mdat + 8))?;
        self.file
            .write_all(&(self.offset - self.mdat).to_be_bytes())?;
        self.file.flush()?;
        Ok(self.index)
    }
}

#[derive(Default)]
struct Boxes(Vec<u8>);
impl Boxes {
    fn bytes(&mut self, b: &[u8]) {
        self.0.extend_from_slice(b);
    }
    fn u16(&mut self, v: u16) {
        self.bytes(&v.to_be_bytes());
    }
    fn u32(&mut self, v: u32) {
        self.bytes(&v.to_be_bytes());
    }
    fn words(&mut self, fields: &[u32]) {
        for &x in fields {
            self.u32(x);
        }
    }
    fn atom(&mut self, tag: &[u8; 4], write: impl FnOnce(&mut Self)) {
        let at = self.0.len();
        self.u32(0);
        self.bytes(tag);
        write(self);
        let len = (self.0.len() - at) as u32;
        self.0[at..at + 4].copy_from_slice(&len.to_be_bytes());
    }

    fn movie(&mut self, index: &Index, video: Video, sound: Option<&opus::Track>, duration: u32) {
        let count = index.sizes.len() as u32;
        let (w, h) = video.size();
        let time = [0, 0, 0, video.fps, duration];
        self.atom(b"moov", |b| {
            b.atom(b"mvhd", |b| {
                b.words(&time);
                b.words(&[65536, 1 << 24, 0, 0]);
                b.words(&IDENTITY);
                b.words(&[0, 0, 0, 0, 0, 0, if sound.is_some() { 3 } else { 2 }]);
            });
            b.atom(b"trak", |b| {
                b.atom(b"tkhd", |b| {
                    b.words(&[7, 0, 0, 1, 0, duration, 0, 0, 0, 0]);
                    b.words(&IDENTITY);
                    b.words(&[w << 16, h << 16]);
                });
                b.atom(b"mdia", |b| {
                    b.atom(b"mdhd", |b| {
                        b.words(&time);
                        b.u32(0x55c40000);
                    });
                    b.atom(b"hdlr", |b| {
                        b.words(&[0, 0]);
                        b.bytes(b"vide");
                        b.words(&[0, 0, 0]);
                        b.bytes(b"Snipbara\0");
                    });
                    b.atom(b"minf", |b| {
                        b.atom(b"vmhd", |b| b.words(&[1, 0, 0]));
                        b.atom(b"dinf", |b| {
                            b.atom(b"dref", |b| {
                                b.words(&[0, 1]);
                                b.atom(b"url ", |b| b.u32(1));
                            })
                        });
                        b.atom(b"stbl", |b| b.samples(index, count, w, h));
                    });
                });
            });
            if let Some(sound) = sound {
                sound.write_track(b, duration);
            }
        });
    }
    fn samples(&mut self, i: &Index, count: u32, w: u32, h: u32) {
        self.atom(b"stsd", |b| {
            b.words(&[0, 1]);
            b.atom(b"avc1", |b| {
                b.words(&[0, 1, 0, 0, 0, 0, (w << 16) | h, 72 << 16, 72 << 16, 0]);
                b.u16(1);
                b.bytes(&[0; 32]);
                b.u16(24);
                b.u16(0xffff);
                b.atom(b"avcC", |b| {
                    b.bytes(&[1, i.sps[1], i.sps[2], i.sps[3], 0xff, 0xe1]);
                    b.u16(i.sps.len() as u16);
                    b.bytes(&i.sps);
                    b.bytes(&[1]);
                    b.u16(i.pps.len() as u16);
                    b.bytes(&i.pps);
                });
            });
        });
        self.atom(b"stts", |b| {
            let runs = || i.durations.chunk_by(|a, b| a == b);
            b.words(&[0, runs().count() as u32]);
            for run in runs() {
                b.words(&[run.len() as u32, run[0]]);
            }
        });
        self.atom(b"stsc", |b| b.words(&[0, 1, 1, 1, 1]));
        self.atom(b"stsz", |b| {
            b.words(&[0, 0, count]);
            b.words(&i.sizes);
        });
        self.atom(b"co64", |b| {
            b.words(&[0, count]);
            for &offset in &i.offsets {
                b.bytes(&offset.to_be_bytes());
            }
        });
        self.atom(b"stss", |b| {
            b.words(&[0, i.sync.len() as u32]);
            b.words(&i.sync);
        });
    }
}
