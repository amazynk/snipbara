//! Where a recording waits: nothing moves in it and nobody says anything.
//! What only blinks or turns while a page loads doesn't count as moving.
use super::{Clip, Edit};
use crate::{
    Original,
    frame::{Area, Frame},
    jobs::Work,
};
use anyhow::{Result, bail};
use std::{
    collections::HashMap,
    ops::Range,
    sync::atomic::{AtomicUsize, Ordering},
    thread,
};

/// It compares this many pictures of a second. On a Mac that is how often a
/// recording has a picture that doesn't need the ones before it.
const RATE: u64 = 3;
/// A tile is this wide and tall. A letter changes the brightness of one a lot,
/// and what the encoder leaves behind hardly does.
const TILE: usize = 16;
const NOTICED: u8 = 4;
const LARGE: u32 = 1400;
/// What changes in the same place this often, in so many pictures before and
/// after, only fidgets. A caret blinks and a clock counts. Typing moves on.
const OFTEN: usize = 4;
const AROUND: usize = 6;
/// Something larger than this part of the picture never fidgets. It may be a
/// film that someone shows.
const SMALL: usize = 100;

/// The sound is measured in steps this long, in parts of a second.
const STEPS: u64 = 20;
/// This many times louder than the background is something to hear.
const OVER: f32 = 3.2;
/// Below the first nobody hears anything, and above the second everybody
/// does, even if it goes on all the time like music.
const SILENT: f32 = 60.;
const PLAIN: f32 = 600.;

/// What stays, in tenths of a second: after something happened, before the
/// next thing, and at the end, where the result shows.
const AFTER: u64 = 6;
const BEFORE: u64 = 4;
const LAST: u64 = 15;
/// Nobody notices less than that. In tenths of a second as well.
const WORTH: u64 = 7;

/// The tiles that look different from the picture before. Nothing if there are
/// too many to be something small.
type Change = Option<Vec<u32>>;

impl Clip {
    /// The parts of this edit in which nothing happens, without a moment
    /// before and after. `keep` are parts that somebody needs.
    pub fn lulls(&self, edit: &Edit, keep: &[Range<u64>], work: &Work) -> Result<Vec<Range<u64>>> {
        let Some(rate) = self.rate() else {
            return Ok(vec![]);
        };
        let fps = u64::from(rate.fps());
        let step = (fps / RATE).max(1);
        // The same places as the pictures that stand for themselves.
        let mut ticks: Vec<_> = (edit.from.next_multiple_of(step)..edit.until)
            .step_by(step as usize)
            .collect();
        if ticks.first() != Some(&edit.from) {
            ticks.insert(0, edit.from);
        }
        let heard = self.loud(edit, &ticks, fps, work)?;
        let changes = self.compare(edit, &ticks, &heard, work)?;
        let moves = moving(&changes);
        let mut calm: Vec<Range<u64>> = vec![];
        for (i, pair) in ticks.windows(2).enumerate() {
            if moves[i] || heard[i] {
                continue;
            }
            match calm.last_mut() {
                Some(last) if last.end == pair[0] => last.end = pair[1],
                _ => calm.push(pair[0]..pair[1]),
            }
        }
        // The last step is shorter, and nothing was compared with its end.
        if let (Some(last), Some(end)) = (calm.last_mut(), ticks.last())
            && last.end == *end
        {
            last.end = edit.until;
        }
        Ok(trim(calm, edit, &needed(edit, keep, fps), fps))
    }

    /// Whether there is something to hear between two of these ticks.
    fn loud(&self, edit: &Edit, ticks: &[u64], fps: u64, work: &Work) -> Result<Vec<bool>> {
        let steps = ticks.len().saturating_sub(1);
        let Some((sound, samples)) = self.sound() else {
            return Ok(vec![false; steps]);
        };
        let long = (samples * fps / STEPS) as usize;
        let mut levels = Vec::with_capacity(steps);
        for pair in ticks.windows(2) {
            work.check()?;
            let (from, count) = (pair[0] * samples, (pair[1] - pair[0]) * samples);
            let pcm = sound.read(from, count as usize, edit.audio)?;
            let level = |part: &[[i16; 2]]| {
                let all = part.as_flattened();
                let sum: f32 = all.iter().map(|v| f32::from(*v).powi(2)).sum();
                (sum / all.len().max(1) as f32).sqrt()
            };
            levels.push(pcm.chunks(long.max(1)).map(level).collect::<Vec<_>>());
        }
        Ok(heard(&levels))
    }

    /// How each picture differs from the one before. Where someone hears
    /// something it doesn't matter, so those aren't looked at.
    fn compare(
        &self,
        edit: &Edit,
        ticks: &[u64],
        heard: &[bool],
        work: &Work,
    ) -> Result<Vec<Change>> {
        let workers = thread::available_parallelism().map_or(1, |n| n.get().div_ceil(2).min(4));
        let long = heard.len().div_ceil(workers).max(1);
        let done = AtomicUsize::new(0);
        let look = |first: usize, heard: &[bool]| -> Result<Vec<Change>> {
            let mut eye = Eye::new(self, edit.crop);
            let mut before: Option<(usize, Vec<u8>)> = None;
            let mut changes = Vec::with_capacity(heard.len());
            for (i, heard) in (first..).zip(heard) {
                let count = done.fetch_add(1, Ordering::Relaxed);
                work.report((count * 100 / ticks.len()) as u8)?;
                if *heard {
                    changes.push(None);
                    continue;
                }
                let old = match before.take() {
                    Some((at, tiles)) if at == i => tiles,
                    _ => eye.look(ticks[i])?,
                };
                let new = eye.look(ticks[i + 1])?;
                changes.push(differ(&old, &new));
                before = Some((i + 1, new));
            }
            Ok(changes)
        };
        let parts: Vec<Result<Vec<Change>>> = thread::scope(|scope| {
            let start = |(i, part)| scope.spawn(move || look(i * long, part));
            let threads: Vec<_> = heard.chunks(long).enumerate().map(start).collect();
            let end = |thread: thread::ScopedJoinHandle<'_, _>| {
                thread
                    .join()
                    .unwrap_or_else(|_| bail!("Couldn’t look for pauses"))
            };
            threads.into_iter().map(end).collect()
        });
        Ok(parts.into_iter().collect::<Result<Vec<_>>>()?.concat())
    }
}

/// Looks at one picture after the other.
struct Eye<'a> {
    clip: &'a Clip,
    crop: Area,
    full: Area,
    /// Half as wide is enough to see a letter, and takes much less time.
    wide: u32,
    /// The pictures of a Mac can be read one by one. Elsewhere they need the
    /// ones before, so the same reader goes on.
    #[cfg(not(target_os = "macos"))]
    reader: Option<(u64, super::Reader)>,
}

impl<'a> Eye<'a> {
    fn new(clip: &'a Clip, crop: Area) -> Self {
        let full = clip.poster().rect();
        Self {
            clip,
            crop,
            full,
            wide: if full.w > LARGE { full.w / 2 } else { full.w },
            #[cfg(not(target_os = "macos"))]
            reader: None,
        }
    }

    fn look(&mut self, tick: u64) -> Result<Vec<u8>> {
        let picture = self.read(tick)?.into_uncovered();
        // Not every system makes them smaller while it reads them.
        let times = (self.full.w / picture.rect().w).max(1);
        Ok(tiles(&picture, self.crop, times))
    }

    #[cfg(target_os = "macos")]
    fn read(&self, tick: u64) -> Result<Original> {
        self.clip.small_reader(tick..tick + 1, self.wide)?.read()
    }

    #[cfg(not(target_os = "macos"))]
    fn read(&mut self, tick: u64) -> Result<Original> {
        let second = self.clip.rate().map_or(30, |r| u64::from(r.fps()));
        let near = |(at, _): &(u64, _)| (*at..*at + second).contains(&tick);
        let mut reader = match self.reader.take().filter(near) {
            Some((_, reader)) => reader,
            None => self.clip.small_reader(tick..tick + 1, self.wide)?,
        };
        reader.skip_to(tick)?;
        let picture = reader.read()?;
        self.reader = Some((tick + 1, reader));
        Ok(picture)
    }
}

/// Whether each step has something in it that stands out, from how loud its
/// parts are.
fn heard(levels: &[Vec<f32>]) -> Vec<bool> {
    let mut all: Vec<f32> = levels.iter().flatten().copied().collect();
    all.sort_by(f32::total_cmp);
    // A fan or a room is there all the time.
    let background = all.get(all.len() / 5).copied().unwrap_or(0.);
    let least = (background * OVER).clamp(SILENT, PLAIN);
    let loud = |step: &Vec<f32>| step.iter().any(|level| *level > least);
    levels.iter().map(loud).collect()
}

/// How bright each tile of this part of a recording is. The picture may be
/// some times smaller than that.
fn tiles(frame: &Frame, crop: Area, times: u32) -> Vec<u8> {
    let part = |v: u32| (v / times) as usize;
    let (left, wide) = (part(crop.x) * 4, part(crop.w).max(1));
    let tile = TILE / times as usize;
    let across = wide.div_ceil(tile);
    let mut all = vec![];
    let rows: Vec<_> = frame
        .bgra()
        .chunks_exact(frame.rect().w as usize * 4)
        .skip(part(crop.y))
        .take(part(crop.h).max(1))
        .collect();
    for band in rows.chunks(tile) {
        let mut sums = vec![0u32; across];
        for row in band {
            let row = &row[left..left + wide * 4];
            for (sum, tile) in sums.iter_mut().zip(row.chunks(tile * 4)) {
                let bright = |p: &[u8; 4]| u32::from(p[0]) + 2 * u32::from(p[1]) + u32::from(p[2]);
                *sum += tile.as_chunks().0.iter().map(bright).sum::<u32>();
            }
        }
        for (i, sum) in sums.iter().enumerate() {
            let pixels = (wide - i * tile).min(tile) * band.len() * 4;
            all.push((sum / pixels as u32) as u8);
        }
    }
    all
}

fn differ(old: &[u8], new: &[u8]) -> Change {
    let other = |(i, (a, b)): (usize, (&u8, &u8))| (a.abs_diff(*b) >= NOTICED).then_some(i as u32);
    let list: Vec<u32> = old.iter().zip(new).enumerate().filter_map(other).collect();
    (list.len() <= (old.len() / SMALL).max(8)).then_some(list)
}

/// Which of these changes are more than something small that fidgets.
fn moving(changes: &[Change]) -> Vec<bool> {
    // When each tile changed.
    let mut times: HashMap<u32, Vec<usize>> = HashMap::new();
    for (i, change) in changes.iter().enumerate() {
        for tile in change.iter().flatten() {
            times.entry(*tile).or_default().push(i);
        }
    }
    let fidgets = |tile: &u32, i: usize| {
        times.get(tile).is_some_and(|times| {
            let first = times.partition_point(|t| t + AROUND < i);
            let last = times.partition_point(|t| *t <= i + AROUND);
            last - first >= OFTEN
        })
    };
    let moves = |(i, change): (usize, &Change)| match change {
        None => true,
        Some(tiles) => !tiles.iter().all(|tile| fidgets(tile, i)),
    };
    changes.iter().enumerate().map(moves).collect()
}

/// What has to stay although nothing moves there, in order.
fn needed(edit: &Edit, keep: &[Range<u64>], fps: u64) -> Vec<Range<u64>> {
    let mut all = keep.to_vec();
    all.extend(edit.cuts().iter().cloned());
    all.extend(edit.speeds().iter().map(|s| s.from..s.until));
    all.extend(edit.closeups().iter().map(|c| c.from..c.until));
    all.extend(edit.captions().iter().map(|c| c.from..c.until));
    // Someone put them there to be read.
    all.extend(edit.marks().iter().filter_map(|m| m.span().cloned()));
    let deeds = edit.trail().map(|t| t.busy()).unwrap_or_default();
    all.extend(deeds.iter().map(|t| t.saturating_sub(fps / 2)..t + fps / 2));
    all.sort_by_key(|r| r.start);
    all
}

/// Leave a moment around everything that happens, and forget what is too
/// short to be worth a cut.
fn trim(calm: Vec<Range<u64>>, edit: &Edit, needed: &[Range<u64>], fps: u64) -> Vec<Range<u64>> {
    let tenths = |n: u64| n * fps / 10;
    let mut lulls = vec![];
    for part in calm {
        let mut at = part.start;
        let end = part.end..part.end;
        let inside = needed
            .iter()
            .filter(|n| n.start < part.end && n.end > part.start);
        for next in inside.chain([&end]) {
            let free = at..next.start.max(at);
            at = at.max(next.end);
            let after = match free.start == edit.from {
                true if free.end < edit.until => 0,
                true => tenths(LAST),
                false if free.end == edit.until => tenths(LAST),
                false => tenths(AFTER),
            };
            let before = if free.end == edit.until {
                0
            } else {
                tenths(BEFORE)
            };
            let (from, until) = (free.start + after, free.end.saturating_sub(before));
            if from + tenths(WORTH) <= until {
                lulls.push(from..until);
            }
        }
    }
    lulls
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(tiles: &[u32]) -> Change {
        Some(tiles.to_vec())
    }

    #[test]
    fn a_caret_and_a_spinner_wait_but_typing_does_not() {
        // The caret blinks at 7 and something turns at 40 and 41.
        let waits: Vec<_> = (0..20)
            .map(|i| match i % 3 {
                0 => change(&[40, 41]),
                1 => change(&[7, 40]),
                _ => change(&[7, 41]),
            })
            .collect();
        assert!(moving(&waits).iter().all(|m| !m));
        // Each letter is somewhere else, and the caret goes along.
        let types: Vec<_> = (0..20).map(|i| change(&[i, i + 1])).collect();
        assert!(moving(&types).iter().all(|m| *m));
        // A click opens a menu while the caret blinks elsewhere.
        let mut opens = waits.clone();
        opens[9] = change(&[7, 200, 201]);
        let moves = moving(&opens);
        assert_eq!(moves.iter().filter(|m| **m).count(), 1);
        assert!(moves[9]);
        // A film changes too much to be something small.
        assert_eq!(moving(&[None, change(&[])]), [true, false]);
    }

    #[test]
    fn a_letter_shows_and_the_encoder_does_not() {
        let (w, h) = (320, 160);
        let white = Frame::from_bgra(w, h, vec![250; (w * h * 4) as usize]).unwrap();
        let mut bytes = white.bgra().to_vec();
        for y in 40..60 {
            for x in 100..103 {
                bytes[(y * w as usize + x) * 4..][..4].copy_from_slice(&[20, 20, 20, 255]);
            }
        }
        let letter = Frame::from_bgra(w, h, bytes).unwrap();
        let noise: Vec<u8> = (0..w * h * 4).map(|i| 248 + (i % 5) as u8).collect();
        let noise = Frame::from_bgra(w, h, noise).unwrap();
        let all = Area::full(w, h);
        let before = tiles(&white, all, 1);
        assert_eq!(before.len(), 200);
        // It lies across two rows of tiles.
        assert_eq!(differ(&before, &tiles(&letter, all, 1)), Some(vec![46, 66]));
        assert_eq!(differ(&before, &tiles(&noise, all, 1)), Some(vec![]));
        // Outside the crop nobody sees it.
        let part = Area {
            x: 160,
            y: 0,
            w: 160,
            h: 160,
        };
        let (a, b) = (tiles(&white, part, 1), tiles(&letter, part, 1));
        assert_eq!(differ(&a, &b), Some(vec![]));
    }

    #[test]
    fn a_voice_is_heard_over_a_fan_and_music_is_never_background() {
        let fan = || vec![90., 100., 110.];
        let mut levels = vec![fan(), fan(), fan(), vec![100., 900., 300.], fan()];
        assert_eq!(heard(&levels), [false, false, false, true, false]);
        levels.iter_mut().for_each(|l| l.fill(2000.));
        assert_eq!(heard(&levels), [true; 5]);
        assert_eq!(heard(&[vec![0.; 3], vec![12.; 3]]), [false, false]);
    }

    #[test]
    fn a_moment_stays_around_everything_that_happens() {
        let edit = Edit::new(Area::full(100, 100), 600);
        let cut = |calm: &[(u64, u64)], needed: &[(u64, u64)]| {
            let ranges = |list: &[(u64, u64)]| list.iter().map(|(a, b)| *a..*b).collect::<Vec<_>>();
            let lulls = trim(ranges(calm), &edit, &ranges(needed), 30);
            lulls.iter().map(|r| (r.start, r.end)).collect::<Vec<_>>()
        };
        // 0.6 s after, 0.4 s before. A second and a half is not worth it.
        assert_eq!(cut(&[(100, 200), (300, 345)], &[]), [(118, 188)]);
        // Straight to the first thing, and the result stays for a while.
        assert_eq!(cut(&[(0, 100), (400, 600)], &[]), [(0, 88), (445, 600)]);
        // Nothing happens at all.
        assert_eq!(cut(&[(0, 600)], &[]), [(45, 600)]);
        // A note in the middle needs its moment.
        assert_eq!(cut(&[(100, 300)], &[(190, 210)]), [(118, 178), (228, 288)]);
    }
}
