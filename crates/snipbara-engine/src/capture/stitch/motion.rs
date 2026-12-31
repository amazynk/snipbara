//! What changed between two views, and how far that could have moved.
use super::{FIRST, INNER, LANES, Look, SAME, least_overlap, scene::Scene};

/// Lanes that look for a distance together.
const GROUP: usize = 16;
type Part = [u8; GROUP];

pub(super) struct Motion {
    /// 255 where a lane has changed since the last view, or 0.
    pub changes: Vec<Look>,
    /// 255 for each lane that takes part.
    play: Look,
    votes: Vec<u32>,
}

/// Two lines of a view in a group of lanes, with something in them.
#[derive(Clone, Copy)]
struct Sample {
    group: usize,
    line: usize,
    gap: usize,
}

/// How far a group of lanes may be off. A digit makes more of a difference.
const NOISE: u32 = 16;

impl Motion {
    pub fn new(height: usize) -> Self {
        Self {
            changes: vec![[0; LANES]; height],
            play: [0; LANES],
            votes: vec![],
        }
    }

    /// Compare two views. False if next to nothing has changed.
    pub fn compare(&mut self, last: &[Look], now: &[Look], scene: &Scene) -> bool {
        let mut lanes = [0u32; LANES];
        for ((changes, a), b) in self.changes.iter_mut().zip(last).zip(now) {
            for i in 0..LANES {
                changes[i] = if a[i].abs_diff(b[i]) > SAME { 255 } else { 0 };
                lanes[i] += u32::from(changes[i] & 1);
            }
        }
        self.play = [0; LANES];
        for i in INNER {
            // The lane where a panel begins shows a bit of both.
            let beside = (i - 1..=i + 1).any(|i| scene.beside(i));
            self.play[i] = if lanes[i] > 1 && !beside { 255 } else { 0 };
        }
        let moves = |line: &&Look| line.iter().zip(&self.play).any(|(c, p)| c & p > 0);
        self.changes.iter().filter(moves).count() > 3
    }

    fn groups(&self) -> impl Iterator<Item = (usize, &Part)> {
        let groups = self.play.as_chunks::<GROUP>().0.iter().enumerate();
        groups.filter(|(_, play)| play.iter().any(|&p| p > 0))
    }

    /// The lines with most in them that changed, one for each group of lanes in
    /// every short part of the view.
    fn samples(&self, last: &[Look], now: &[Look], band: usize) -> Vec<Sample> {
        let h = now.len();
        let mut samples = vec![];
        for (group, play) in self.groups() {
            let part = |look: &Look| look.as_chunks::<GROUP>().0[group];
            let far = |a: &Look, b: &Look| apart(&part(a), &part(b), play);
            for start in (0..h).step_by(band) {
                // Letters differ from one line to the next. A photo can take
                // longer to change.
                let pick = |gap: usize| {
                    let contrast = |y: usize| {
                        let moved = far(&last[y], &now[y]) + far(&last[y + gap], &now[y + gap]);
                        far(&now[y], &now[y + gap]).min(moved)
                    };
                    let lines = start..(start + band).min(h - gap);
                    let (weight, line) = lines.map(|y| (contrast(y), y)).max()?;
                    (weight >= 32).then_some(Sample { group, line, gap })
                };
                samples.extend(pick(2).or_else(|| pick(16)));
            }
        }
        samples
    }

    /// The lines that look like a sample of a view.
    fn search(&self, sample: Sample, now: &[Look], old: &[Look]) -> impl Iterator<Item = usize> {
        let Sample { group, line, gap } = sample;
        let play = self.play.as_chunks::<GROUP>().0[group];
        let part = move |look: &Look| look.as_chunks::<GROUP>().0[group];
        let (one, two) = (part(&now[line]), part(&now[line + gap]));
        let like = move |look: &Look, other: &Part| apart(&part(look), other, &play) <= NOISE;
        let pairs = old.iter().zip(&old[gap..]).enumerate();
        let pairs = pairs.filter(move |(_, (a, b))| like(a, &one) && like(b, &two));
        pairs.map(|(at, _)| at)
    }

    /// Rows at which the view could begin, best first. A line that appears once
    /// says more than one that repeats. `old` is what to look for it in, and
    /// the row at which that begins.
    pub fn vote(&mut self, old: (&[Look], usize), last: &[Look], now: &[Look]) -> Vec<isize> {
        const TRIES: usize = 48;
        const FEW: usize = 96;
        let (old, first) = old;
        let first = first as isize;
        let h = now.len();
        let mut votes = std::mem::take(&mut self.votes);
        votes.clear();
        votes.resize(old.len() + h, 0);
        let mut samples = self.samples(last, now, (h / 48).max(8));
        if samples.len() < FEW {
            // Where there is little to see, look at more of it.
            samples = self.samples(last, now, (h / 192).max(4));
        }
        let mut hits = vec![];
        for sample in samples {
            hits.clear();
            hits.extend(self.search(sample, now, old));
            for &at in &hits {
                votes[h + at - sample.line] += 1024 / hits.len() as u32;
            }
        }
        // Fewer lines can agree where less of the view is in the picture.
        for (at, n) in votes.iter_mut().enumerate().filter(|(_, n)| **n > 0) {
            let common = at.min(old.len()) - at.saturating_sub(h);
            let enough = common >= least_overlap(h);
            *n = if enough {
                *n * 1024 / (common + h / 16) as u32
            } else {
                0
            };
        }
        let mut best = vec![];
        let mut most = 0;
        while best.len() < TRIES {
            let Some((at, &n)) = votes.iter().enumerate().max_by_key(|&(_, n)| n) else {
                break;
            };
            most = most.max(n);
            // Lines that repeat have many places that are as good.
            if n == 0 || n * if best.len() < FIRST { 16 } else { 2 } < most {
                break;
            }
            votes[at] = 0;
            best.push(first + at as isize - h as isize);
        }
        self.votes = votes;
        best
    }
}

fn apart(a: &Part, b: &Part, play: &Part) -> u32 {
    let mut sum = 0;
    for i in 0..GROUP {
        sum += u16::from(a[i].abs_diff(b[i]) & play[i]);
    }
    u32::from(sum)
}
