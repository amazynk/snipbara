use super::tracks::{Sum, Track};
use super::{AudioSources, Device, Packet, Sound, Stereo, sample_time, samples};
use crate::capture::Session;
use anyhow::Result;
use std::{
    collections::VecDeque,
    fs::File,
    io::Write,
    sync::atomic::AtomicBool,
    time::{Duration, Instant},
};

/// Allow late hardware callbacks to arrive before committing their samples.
/// This is a write delay only. It never changes a presentation timestamp.
pub(crate) const LATENCY: Duration = Duration::from_millis(120);

struct Lane {
    device: Device,
    packets: VecDeque<Packet>,
    /// When someone muted this input, and when they heard it again.
    quiet: Vec<(Instant, Option<Instant>)>,
    file: File,
}

impl Lane {
    fn new(device: Device, file: File) -> Self {
        Self {
            device,
            packets: VecDeque::new(),
            quiet: Vec::new(),
            file,
        }
    }

    fn listen(&mut self, on: bool, at: Instant) {
        match self.quiet.last_mut() {
            Some((_, until @ None)) if on => *until = Some(at),
            Some((_, None)) => {}
            _ if on => {}
            _ => self.quiet.push((at, None)),
        }
    }

    /// Muted sound never reaches a file. `at` is the time of the first sample.
    /// Times between two samples round toward silence.
    fn hush(&mut self, at: Instant, pcm: &mut [Stereo]) {
        let end = pcm.len();
        let index = |t: Instant| samples(t.saturating_duration_since(at)) as usize;
        for (from, until) in &self.quiet {
            let from = index(*from).saturating_sub(1).min(end);
            let until = until.map_or(end, index).min(end);
            pcm[from..until.max(from)].fill([0; 2]);
        }
        self.quiet
            .retain(|(_, until)| until.is_none_or(|until| until > at));
    }

    fn receive(&mut self) {
        for packet in self.device.rx.try_iter() {
            self.packets.push_back(packet);
        }
        // A long pause can otherwise retain all the sound since its start.
        while self.packets.len() > 256 {
            self.packets.pop_front();
        }
    }

    fn align(&mut self, at: Instant, dst: &mut [Stereo]) {
        let mut filled = 0;
        while let Some(packet) = self.packets.front() {
            // Map both packet boundaries to the host clock, never by
            // accumulating rounded packet durations. Small discrepancies
            // are sample-clock drift. Larger gaps remain actual silence.
            let position = |t: Instant| {
                let delta = |d: Duration| {
                    ((d.as_nanos() * u128::from(super::RATE) + 500_000_000) / 1_000_000_000) as i64
                };
                if t >= at {
                    delta(t - at)
                } else {
                    -delta(at - t)
                }
            };
            let offset = position(packet.at);
            let nominal = packet.pcm.len();
            let width = self
                .packets
                .get(1)
                .and_then(|next| usize::try_from(position(next.at) - offset).ok())
                .filter(|&n| n > 0 && nominal.abs_diff(n) <= nominal.div_ceil(400))
                .unwrap_or(nominal);
            let first = offset.max(filled) as usize;
            if first >= dst.len() {
                break;
            }
            let skip = (first as i64 - offset) as usize;
            let available = width.saturating_sub(skip);
            let count = available.min(dst.len() - first);
            if count != 0 {
                let out = &mut dst[first..first + count];
                if width == nominal {
                    out.copy_from_slice(&packet.pcm[skip..skip + count]);
                } else {
                    stretch(&packet.pcm, width, skip, out);
                }
            }
            filled = (first + count) as i64;
            if count < available {
                break;
            }
            self.packets.pop_front();
        }
    }
}

/// Interpolate within a single packet. Limit the filter to the active
/// portion so it cannot pull sound across a pause or stop boundary.
fn stretch(src: &[Stereo], width: usize, skip: usize, out: &mut [Stereo]) {
    let boundary = |i: usize| (i * src.len()).div_ceil(width);
    let first = boundary(skip).min(src.len() - 1);
    let last = boundary(skip + out.len()) - 1;
    for (i, frame) in out.iter_mut().enumerate() {
        let pos = (skip + i) * src.len();
        let j = (pos / width).clamp(first, last);
        let k = (pos / width + 1).clamp(first, last);
        let fraction = (pos % width) as f32 / width as f32;
        for (c, v) in frame.iter_mut().enumerate() {
            let a = f32::from(src[j][c]);
            let b = f32::from(src[k][c]);
            *v = (a + (b - a) * fraction).round() as i16;
        }
    }
}

struct Span {
    epoch: Instant,
    until: u64,
}

pub(crate) struct Mixer {
    lanes: Vec<Lane>,
    closed: VecDeque<Span>,
    cursor: u64,
}

impl Mixer {
    pub(crate) fn open(
        session: &Session,
        sources: AudioSources,
        stopping: &AtomicBool,
        recovery: Option<&std::path::Path>,
        meters: &std::sync::Arc<super::Meters>,
    ) -> Result<Option<(Self, Sound)>> {
        if !sources.enabled() {
            return Ok(None);
        }
        let mut lanes = Vec::with_capacity(2);
        let mut readers = Vec::with_capacity(2);
        for source in sources.tracks() {
            let device = Device::open(session, source, stopping, meters.clone())?;
            // The encoder may have to catch up from disk. Open a separate
            // file cursor so seeking never moves the capture write head.
            let (file, reader) = match recovery {
                Some(dir) => {
                    let path = dir.join(source.filename());
                    let file = File::create_new(&path)?;
                    (file, File::open(path)?)
                }
                None => {
                    let tmp = tempfile::NamedTempFile::new()?;
                    let reader = tmp.reopen()?;
                    (tmp.into_file(), reader)
                }
            };
            readers.push(Track {
                source,
                file: reader.into(),
                // Live reads are bounded by the committed sample cursor.
                samples: u64::MAX,
            });
            lanes.push(Lane::new(device, file));
        }
        Ok(Some((
            Self {
                lanes,
                closed: VecDeque::new(),
                cursor: 0,
            },
            Sound(readers.into()),
        )))
    }

    /// Freeze the old mapping before the video clock shifts its epoch.
    /// A packet spanning a boundary can contribute only its unpaused part.
    pub(crate) fn pause(&mut self, epoch: Instant, at: Instant) {
        for lane in &self.lanes {
            lane.device.accept_until(Some(at));
        }
        self.closed.push_back(Span {
            epoch,
            until: samples(at.saturating_duration_since(epoch)),
        });
    }

    pub(crate) fn resume(&self) {
        for lane in &self.lanes {
            lane.device.accept_until(None);
        }
    }

    /// Record only these inputs from this moment on. The others stay silent,
    /// so every track keeps its length.
    pub(crate) fn listen(&mut self, heard: AudioSources, at: Instant) {
        for lane in &mut self.lanes {
            let on = match lane.device.source {
                super::Source::Microphone => heard.microphone,
                super::Source::System => heard.system,
            };
            lane.listen(on, at);
        }
    }

    pub(crate) fn offline(&self) -> AudioSources {
        let mut offline = AudioSources::default();
        for lane in &self.lanes {
            match lane.device.source {
                super::Source::Microphone => offline.microphone = lane.device.offline(),
                super::Source::System => offline.system = lane.device.offline(),
            }
        }
        offline
    }

    pub(crate) fn warning(&self) -> Option<String> {
        self.lanes
            .iter()
            .find_map(|lane| lane.device.state.error.get())
            .map(|cause| format!("{cause}. Gaps were filled with silence."))
    }

    pub(crate) fn render(
        &mut self,
        epoch: Instant,
        until: u64,
        end: u64,
        mut write: impl FnMut(u64, &[Stereo]) -> Result<()>,
    ) -> Result<()> {
        for lane in &mut self.lanes {
            lane.receive();
        }
        while self.cursor < end {
            while self
                .closed
                .front()
                .is_some_and(|span| span.until <= self.cursor)
            {
                self.closed.pop_front();
            }
            let (origin, limit) = match self.closed.front() {
                Some(span) => (span.epoch, span.until.min(end)),
                None => (epoch, end),
            };
            let len = (limit - self.cursor).min(2048) as usize;
            let active = until.saturating_sub(self.cursor).min(len as u64) as usize;
            let at = origin + sample_time(self.cursor);
            let mut sum = Sum::new(len);
            let mut pcm = vec![[0; 2]; len];
            let mut bytes = Vec::with_capacity(len * 4);
            for lane in &mut self.lanes {
                // The identical range (including gaps and final padding) is
                // committed to each track before rendering the default mix.
                pcm.fill([0; 2]);
                lane.align(at, &mut pcm[..active]);
                lane.hush(at, &mut pcm[..active]);
                bytes.clear();
                bytes.extend(pcm.as_flattened().iter().flat_map(|v| v.to_le_bytes()));
                lane.file.write_all(&bytes)?;
                sum.add(&pcm, 100, 100);
            }
            write(self.cursor, &sum.finish(self.lanes.len()))?;
            self.cursor += len as u64;
        }
        Ok(())
    }

    pub(crate) fn finish(self) -> Sound {
        Sound(
            self.lanes
                .into_iter()
                .map(|lane| Track {
                    source: lane.device.source,
                    file: lane.file.into(),
                    samples: self.cursor,
                })
                .collect(),
        )
    }
}

/// Correct a one-sample clock slip across a render boundary, but do not
/// stretch the preceding packet into a genuine device outage.
#[test]
fn clock_slip_followed_by_disconnect() -> Result<()> {
    let (device, input) = Device::channel(super::Source::Microphone);
    let mut lane = Lane::new(device, tempfile::tempfile()?);
    let at = Instant::now() + Duration::from_hours(6);
    input.submit(at, vec![[1; 2]; 479]);
    input.submit(at + sample_time(480), vec![[2; 2]; 480]);
    input.submit(at + sample_time(1440), vec![[3; 2]; 480]);
    lane.receive();
    let mut out = [[0; 2]; 1920];
    lane.align(at, &mut out[..317]);
    lane.align(at + sample_time(317), &mut out[317..]);
    for (block, expected) in out.as_chunks::<480>().0.iter().zip([1, 2, 0, 3]) {
        assert!(block.iter().all(|&s| s == [expected; 2]));
    }
    Ok(())
}

/// Paused samples must never reach a file, even when the corresponding
/// callbacks arrive after resume and cross many independent packet edges.
#[test]
fn delayed_packets_across_pause_boundaries() -> Result<()> {
    use super::{AudioMix, Source};
    let (mic, voice) = Device::channel(Source::Microphone);
    let (system, desktop) = Device::channel(Source::System);
    let lane = |device| -> Result<Lane> { Ok(Lane::new(device, tempfile::tempfile()?)) };
    let mut mixer = Mixer {
        lanes: vec![lane(mic)?, lane(system)?],
        closed: VecDeque::new(),
        cursor: 0,
    };
    let start = Instant::now();
    let mut expected = Vec::new();
    let mut raw = Vec::new();
    let mut epoch = start;
    for n in 1..=100 {
        // 5 ms captured, 3 ms paused. Neither aligns with a 10 ms packet.
        raw.extend_from_slice(&[[n * 4, n * 4]; 240]);
        expected.extend_from_slice(&[[n, n]; 240]);
        let pause = start + sample_time(raw.len() as u64);
        mixer.pause(epoch, pause);
        raw.extend_from_slice(&[[i16::MAX; 2]; 144]);
        epoch += Duration::from_millis(3);
        mixer.resume();
    }
    for (n, packet) in raw.chunks(480).enumerate() {
        voice.submit(start + sample_time(n as u64 * 480), packet.to_vec());
    }
    // The system device has a different callback size and phase. Its
    // right channel cancels the microphone in the original mix.
    for (n, packet) in raw.chunks(317).enumerate() {
        desktop.submit(
            start + sample_time(n as u64 * 317),
            packet.iter().map(|f| [0, -f[1]]).collect(),
        );
    }
    let mut actual = Vec::new();
    let end = expected.len() as u64;
    for limit in [731, 8029, end] {
        mixer.render(epoch, limit, limit, |offset, pcm| {
            assert_eq!(offset, actual.len() as u64);
            actual.extend_from_slice(pcm);
            Ok(())
        })?;
    }
    let sound = mixer.finish();
    let mut mix = AudioMix::default();
    assert_eq!(sound.read(0, expected.len(), mix)?, actual);
    mix.microphone.set_volume(50);
    mix.system.muted = true;
    let voice = sound.read(0, expected.len(), mix)?;
    mix.microphone.muted = true;
    mix.system.muted = false;
    let system = sound.read(0, expected.len(), mix)?;
    for (i, &[n, _]) in expected.iter().enumerate() {
        assert_eq!(actual[i], [2 * n, 0], "Original mix at sample {i}");
        assert_eq!(voice[i], [n, n], "Isolated microphone at sample {i}");
        assert_eq!(
            system[i],
            [0, -2 * n],
            "Isolated system audio at sample {i}"
        );
    }
    Ok(())
}

/// Someone mutes because of what comes next, so not even one sample of it may
/// be kept, whatever the packets and a pause in between look like.
#[test]
fn muted_samples_are_never_written() -> Result<()> {
    use super::{AudioMix, Source};
    let (device, input) = Device::channel(Source::Microphone);
    let mut mixer = Mixer {
        lanes: vec![Lane::new(device, tempfile::tempfile()?)],
        closed: VecDeque::new(),
        cursor: 0,
    };
    let start = Instant::now();
    let time = |n| start + sample_time(n);
    for n in 0..10 {
        input.submit(time(n * 480), vec![[n as i16 + 1; 2]; 480]);
    }
    let heard = |microphone| AudioSources {
        microphone,
        system: false,
    };
    mixer.listen(heard(false), time(700));
    mixer.listen(heard(false), time(720));
    // Paused from 1200 to 2160, heard again in the middle of it.
    mixer.pause(start, time(1200));
    mixer.listen(heard(true), time(1900));
    let epoch = start + sample_time(960);
    mixer.resume();
    mixer.listen(heard(false), time(3000));
    for limit in [650, 1100, 3000] {
        mixer.render(epoch, limit, limit, |_, _| Ok(()))?;
    }
    let sound = mixer.finish().read(0, 3000, AudioMix::default())?;
    for (n, &[left, _]) in sound.iter().enumerate() {
        match n {
            700..1200 | 2040.. => assert_eq!(left, 0, "Sample {n}"),
            // Rounding may take one sample next to them.
            699 | 1200 | 2039 => {}
            _ => assert_ne!(left, 0, "Sample {n}"),
        }
    }
    Ok(())
}
