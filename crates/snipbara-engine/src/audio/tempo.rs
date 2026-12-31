//! Sound for the parts of a clip that play faster or slower. Short blocks move
//! closer together or further apart, and each one shifts a little to where it
//! continues the block before. Voices keep their pitch that way.
use super::{Sound, Stereo, tracks::Gains};
use anyhow::Result;
use std::ops::Range;

const BLOCK: u64 = 1440;
const FADE: u64 = 480;
const SEARCH: u64 = 720;
/// Nobody can follow speech beyond this, so faster parts are silent.
pub(crate) const FASTEST: u64 = 200;

/// Source samples, how fast they play, and which of the resulting samples to
/// use.
#[derive(Clone, Debug)]
pub(crate) struct Stretch {
    pub source: Range<u64>,
    pub percent: u64,
    pub shown: Range<u64>,
}

#[derive(Clone)]
struct Part {
    stretch: Stretch,
    /// How far each block moved, from the first one in use.
    shifts: Vec<u64>,
}

/// All parts of an edited clip as one stream.
#[derive(Clone)]
pub(crate) struct Splice {
    sound: Sound,
    parts: Vec<Part>,
}

type Fetch<'a> = &'a dyn Fn(u64, usize) -> Result<Vec<Stereo>>;

impl Splice {
    pub fn new(sound: Sound, parts: impl IntoIterator<Item = Stretch>) -> Self {
        let parts = parts.into_iter().map(|stretch| Part {
            stretch,
            shifts: vec![],
        });
        Self {
            sound,
            parts: parts.collect(),
        }
    }

    pub fn len(&self) -> u64 {
        self.parts.iter().map(Part::len).sum()
    }

    /// Fewer samples only at the end. `fetch` reads from the source.
    pub fn read(&mut self, offset: u64, count: usize, fetch: Fetch) -> Result<Vec<Stereo>> {
        let mut skip = offset;
        let mut out = Vec::with_capacity(count);
        // A device buffer may straddle several joins. Fill it without
        // reopening the device or inserting silence.
        for part in &mut self.parts {
            if out.len() == count {
                break;
            }
            let len = part.len();
            if skip >= len {
                skip -= len;
                continue;
            }
            let n = (len - skip).min((count - out.len()) as u64);
            let at = part.stretch.shown.start + skip;
            match part.stretch.percent {
                100 => out.extend(fetch(part.stretch.source.start + at, n as usize)?),
                p if p > FASTEST => out.resize(out.len() + n as usize, [0; 2]),
                _ => part.read(&self.sound, at..at + n, fetch, &mut out)?,
            }
            skip = 0;
        }
        Ok(out)
    }
}

impl Part {
    fn len(&self) -> u64 {
        self.stretch.shown.end - self.stretch.shown.start
    }

    fn first(&self) -> u64 {
        self.stretch.shown.start / BLOCK
    }

    /// Where a block starts in the source before it shifts.
    fn base(&self, block: u64) -> u64 {
        block * BLOCK * self.stretch.percent / 100
    }

    fn place(&self, block: u64) -> u64 {
        self.base(block) + self.shifts[(block - self.first()) as usize]
    }

    /// Samples from inside this part, and silence beyond it. What was cut out
    /// next to it must not come back.
    fn inside(&self, at: u64, count: u64, fetch: Fetch) -> Result<Vec<Stereo>> {
        let source = &self.stretch.source;
        let left = (source.end - source.start).saturating_sub(at).min(count);
        let mut out = if left > 0 {
            fetch(source.start + at, left as usize)?
        } else {
            vec![]
        };
        out.resize(count as usize, [0; 2]);
        Ok(out)
    }

    fn read(
        &mut self,
        sound: &Sound,
        range: Range<u64>,
        fetch: Fetch,
        out: &mut Vec<Stereo>,
    ) -> Result<()> {
        let mut at = range.start;
        while at < range.end {
            let (block, start) = (at / BLOCK, at % BLOCK);
            let count = (BLOCK - start).min(range.end - at);
            self.plan(sound, block)?;
            let mut now = self.inside(self.place(block) + start, count, fetch)?;
            if block > self.first() && start < FADE {
                let count = (FADE - start).min(count);
                let tail = self.place(block - 1) + BLOCK + start;
                let tail = self.inside(tail, count, fetch)?;
                for ((i, new), old) in (start as i32..).zip(&mut now).zip(tail) {
                    for (new, old) in new.iter_mut().zip(old) {
                        let mix = i32::from(old) * (FADE as i32 - i) + i32::from(*new) * i;
                        *new = (mix / FADE as i32) as i16;
                    }
                }
            }
            out.extend(now);
            at += count;
        }
        Ok(())
    }

    /// Settle the shift of every block up to this one. All tracks and volumes
    /// share them, so separate files stay in step.
    fn plan(&mut self, sound: &Sound, block: u64) -> Result<()> {
        let all = Gains([100; 2]);
        let fetch = |at, count| sound.render(at, count, all, all);
        let mono = |samples: Vec<Stereo>| -> Vec<f32> {
            let sum = |[a, b]: Stereo| f32::from(a) + f32::from(b);
            samples.into_iter().map(sum).collect()
        };
        for next in self.first() + self.shifts.len() as u64..=block {
            let shift = if next == self.first() {
                0
            } else {
                let tail = self.inside(self.place(next - 1) + BLOCK, FADE, &fetch)?;
                let area = self.inside(self.base(next), SEARCH + FADE, &fetch)?;
                best(&mono(tail), &mono(area)) as u64
            };
            self.shifts.push(shift);
        }
        Ok(())
    }
}

/// Where `tail` fits best in `area`. A rough search first, then every sample
/// around the winner.
fn best(tail: &[f32], area: &[f32]) -> usize {
    let score = |shift: usize, step: usize| {
        let (mut same, mut power) = (0., 1.);
        let pairs = tail.iter().zip(&area[shift..]);
        for (a, b) in pairs.step_by(step) {
            same += a * b;
            power += b * b;
        }
        same / f32::sqrt(power)
    };
    let find = |shifts: &mut dyn Iterator<Item = usize>, step: usize| {
        shifts
            .map(|shift| (score(shift, step), shift))
            .fold((0., 0), |a, b| if b.0 > a.0 { b } else { a })
            .1
    };
    let last = area.len() - tail.len();
    let rough = find(&mut (0..=last).step_by(4), 4);
    find(&mut (rough.saturating_sub(4)..=(rough + 4).min(last)), 1)
}
