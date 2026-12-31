//! Keep a mark on content that scrolls or moves. Screen content moves in
//! whole pixels and rarely changes on the way, so comparing pixels finds the
//! exact place. If the content disappears the mark stays where it last was,
//! because a redaction must never open by itself.
use super::Clip;
use crate::{
    frame::{Area, Frame},
    jobs::Work,
    markup::{Markup, Step},
};
use anyhow::{Result, ensure};
use std::ops::Range;

pub struct Followed {
    pub path: Vec<Step>,
    /// Ticks where the content is missing or looks different. Content that
    /// left past an edge doesn't count.
    pub unsure: Vec<Range<u64>>,
}

/// How much of the content has to be on screen.
const VISIBLE: f32 = 0.15;
/// Rows of a table can differ in a single digit. Compression alone changes
/// far fewer pixels than that.
const EXACT: f32 = 0.005;
/// Something else may cover a part, or a cursor blinks inside.
const SIMILAR: f32 = 0.3;

#[derive(Clone, Copy)]
struct Sample {
    x: i32,
    y: i32,
    value: u8,
}

struct Gray {
    w: i32,
    h: i32,
    pixels: Vec<u8>,
}

fn workers() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get().min(8))
}

fn luma(px: &[u8]) -> u32 {
    u32::from(px[0]) + 2 * u32::from(px[1]) + u32::from(px[2])
}

impl Gray {
    /// Average blocks of `by` pixels.
    fn new(frame: &Frame, by: usize) -> Self {
        let stride = frame.width() as usize * 4;
        let (w, h) = (frame.width() as usize / by, frame.height() as usize / by);
        let mut pixels = Vec::with_capacity(w * h);
        let mut sums = vec![0u32; w];
        for rows in frame.bgra().chunks_exact(stride * by).take(h) {
            sums.fill(0);
            for row in rows.chunks_exact(stride) {
                for (sum, block) in sums.iter_mut().zip(row.chunks_exact(4 * by)) {
                    *sum += block
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .map(|p| luma(p))
                        .sum::<u32>();
                }
            }
            let count = 4 * (by * by) as u32;
            pixels.extend(sums.iter().map(|s| (s / count) as u8));
        }
        Self {
            w: w as i32,
            h: h as i32,
            pixels,
        }
    }

    /// Scrolling rarely moves by whole blocks. Soft edges still compare well.
    fn soft(frame: &Frame, by: usize) -> Self {
        let mut image = Self::new(frame, by);
        if by > 1 {
            let (w, h) = (image.w as usize, image.h as usize);
            let mix = |a: u8, b: u8, c: u8| {
                ((u16::from(a) + 2 * u16::from(b) + u16::from(c) + 2) / 4) as u8
            };
            let source = image.pixels.clone();
            for (to, row) in image.pixels.chunks_exact_mut(w).zip(source.chunks_exact(w)) {
                for x in 1..w.saturating_sub(1) {
                    to[x] = mix(row[x - 1], row[x], row[x + 1]);
                }
            }
            let source = image.pixels.clone();
            for y in 1..h.saturating_sub(1) {
                for x in 0..w {
                    let i = y * w + x;
                    image.pixels[i] = mix(source[i - w], source[i], source[i + w]);
                }
            }
        }
        image
    }

    fn at(&self, x: i32, y: i32) -> Option<u8> {
        ((0..self.w).contains(&x) && (0..self.h).contains(&y))
            .then(|| self.pixels[(y * self.w + x) as usize])
    }

    /// The most distinctive pixel of about `count` equal cells. Flat areas
    /// still contribute one, so blank space cannot match text.
    fn samples(&self, [x, y, w, h]: [i32; 4], count: i32) -> Vec<Sample> {
        let cell = ((w * h) as f32 / count as f32).sqrt().max(1.);
        let split = |length: i32| ((length as f32 / cell).round() as i32).clamp(1, length);
        let (columns, rows) = (split(w), split(h));
        let mut out = vec![];
        for j in 0..rows {
            for i in 0..columns {
                let mut best = None;
                for py in y + j * h / rows..y + (j + 1) * h / rows {
                    for px in x + i * w / columns..x + (i + 1) * w / columns {
                        let Some(value) = self.at(px, py) else {
                            continue;
                        };
                        let near = |dx, dy| {
                            self.at(px + dx, py + dy)
                                .map_or(0, |v| i32::from(v.abs_diff(value)))
                        };
                        let edge = near(1, 0) + near(0, 1) + near(-1, 0) + near(0, -1);
                        if best.is_none_or(|(most, _)| edge > most) {
                            best = Some((
                                edge,
                                Sample {
                                    x: px,
                                    y: py,
                                    value,
                                },
                            ));
                        }
                    }
                }
                out.extend(best.map(|b| b.1));
            }
        }
        out
    }
}

fn spread(values: impl Iterator<Item = u8>) -> u8 {
    let (mut low, mut high) = (255, 0);
    for v in values {
        (low, high) = (v.min(low), v.max(high));
    }
    high.saturating_sub(low)
}

/// A place where the content could be.
#[derive(Clone, Copy)]
struct Match {
    /// Share of pixels that clearly differ.
    off: f32,
    /// Share of the content on screen.
    seen: f32,
    place: (i32, i32),
}

struct Tracker {
    full: Area,
    area: [i32; 4],
    by: i32,
    fine: Vec<Sample>,
    coarse: Vec<Sample>,
    contrast: u8,
}

/// Mean difference of the visible samples at an offset, on the small copy.
fn rough(samples: &[Sample], at: impl Fn(i32, i32) -> Option<u8>, limit: f32) -> Option<f32> {
    let (mut sum, mut seen) = (0u32, 0usize);
    for (i, s) in samples.iter().enumerate() {
        if let Some(v) = at(s.x, s.y) {
            sum += u32::from(v.abs_diff(s.value));
            seen += 1;
        }
        // Most places are clearly wrong after a few samples.
        if i % 16 == 15 && sum as f32 > limit * 2. * seen.max(8) as f32 {
            return None;
        }
    }
    let mean = sum as f32 / seen.max(1) as f32;
    let share = seen as f32 / samples.len() as f32;
    // A strip at the edge of the screen is easy to match by accident.
    (share >= VISIBLE && mean <= limit).then_some(mean + (1. - share) * limit)
}

fn value(frame: &Frame, x: i32, y: i32) -> Option<u8> {
    let (w, h) = (frame.width() as i32, frame.height() as i32);
    ((0..w).contains(&x) && (0..h).contains(&y)).then(|| {
        let k = (y as usize * w as usize + x as usize) * 4;
        (luma(&frame.bgra()[k..k + 4]) / 4) as u8
    })
}

impl Tracker {
    fn new(frame: &Frame, area: Area) -> Result<Self> {
        ensure!(area.w >= 8 && area.h >= 8, "Select a larger area to follow");
        let full = frame.rect();
        let by = (full.w.max(full.h).div_ceil(960).max(1) as i32)
            .min(area.w.min(area.h) as i32 / 6)
            .max(1);
        let rect = [area.x, area.y, area.w, area.h].map(|v| v as i32);
        let mut fine = Gray::new(frame, 1).samples(rect, 1000);
        // Mix them, so that the first few already speak for the whole area.
        fine.sort_by_key(|s| (s.x.wrapping_mul(7919) ^ s.y.wrapping_mul(104_729)) & 0xfff);
        let small = rect.map(|v| v / by);
        let small = [small[0], small[1], small[2].max(1), small[3].max(1)];
        let coarse = Gray::soft(frame, by as usize).samples(small, 120);
        let contrast = spread(fine.iter().map(|s| s.value));
        ensure!(contrast >= 24, "There is too little detail here to follow");
        Ok(Self {
            full,
            area: rect,
            by,
            fine,
            coarse,
            contrast,
        })
    }

    fn compare(&self, frame: &Frame, (dx, dy): (i32, i32), limit: f32) -> Option<Match> {
        let far = (self.contrast / 3).clamp(12, 48);
        let count = self.fine.len() as f32;
        let (mut off, mut seen) = (0u32, 0u32);
        let (mut low, mut high) = (255, 0);
        for (i, s) in self.fine.iter().enumerate() {
            // Far beyond the limit already. More samples won't change that.
            if i == 48 && off as f32 > (limit + 0.2) * 48. {
                return None;
            }
            if let Some(v) = value(frame, s.x + dx, s.y + dy) {
                seen += 1;
                (low, high) = (s.value.min(low), s.value.max(high));
                if v.abs_diff(s.value) > far {
                    off += 1;
                    if off as f32 > limit * count {
                        return None;
                    }
                }
            }
        }
        let (off, seen) = (off as f32 / seen.max(1) as f32, seen as f32 / count);
        // A blank strip at the edge of the screen proves nothing.
        let detail = u16::from(high.saturating_sub(low)) * 2 >= u16::from(self.contrast);
        (off <= limit && seen >= VISIBLE && detail).then_some(Match {
            off,
            seen,
            place: (dx, dy),
        })
    }

    /// Where the content is, and whether that is beyond doubt.
    fn find(
        &self,
        frame: &Frame,
        last: (i32, i32),
        next: (i32, i32),
    ) -> Option<((i32, i32), bool)> {
        // Most pictures leave the content where it was.
        if self
            .compare(frame, last, EXACT)
            .is_some_and(|m| m.seen > 0.9)
        {
            return Some((last, true));
        }
        // Search around a rough place and keep the best position.
        let refine = |(dx, dy): (i32, i32)| {
            let reach = self.by + self.by / 2 + 1;
            let mut best: Option<Match> = None;
            for fy in dy * self.by - reach..=dy * self.by + reach {
                for fx in dx * self.by - reach..=dx * self.by + reach {
                    let limit = best.map_or(SIMILAR, |b| b.off);
                    if let Some(m) = self.compare(frame, (fx, fy), limit)
                        && best.is_none_or(|b| m.off < b.off)
                    {
                        best = Some(m);
                    }
                }
            }
            best
        };
        let mut found: Vec<Match> = vec![];
        for p in [next, last] {
            let m = refine((p.0.div_euclid(self.by), p.1.div_euclid(self.by)));
            // Smooth scrolling needs no further search.
            if let Some(m) = m.filter(|m| m.off <= EXACT && m.seen > 0.9) {
                return Some((m.place, true));
            }
            found.extend(m);
        }
        let places = self.places(frame);
        std::thread::scope(|scope| {
            let jobs: Vec<_> = places
                .chunks(places.len().div_ceil(workers()).max(1))
                .map(|part| scope.spawn(|| part.iter().copied().filter_map(&refine).collect()))
                .collect();
            for job in jobs {
                let part: Vec<Match> = job.join().unwrap_or_default();
                found.extend(part);
            }
        });
        let away = |a: (i32, i32), b: (i32, i32)| (a.0 - b.0).abs() + (a.1 - b.1).abs();
        // The same text can appear twice. The nearest one is the likely one.
        let exact = found
            .iter()
            .filter(|m| m.off <= EXACT)
            .min_by_key(|m| (m.seen < 0.9, away(m.place, last)));
        if let Some(m) = exact {
            return Some((m.place, true));
        }
        let best = found.iter().min_by(|a, b| a.off.total_cmp(&b.off))?;
        // Several similar places mean a list whose row is not on screen.
        let alone = found
            .iter()
            .all(|m| away(m.place, best.place) < 4 || m.off > best.off + 0.1);
        alone.then_some((best.place, false))
    }

    /// Likely places from a smaller copy of the picture, best first.
    fn places(&self, frame: &Frame) -> Vec<(i32, i32)> {
        let small = Gray::soft(frame, self.by as usize);
        let [x, y, w, h] = self.area.map(|v| v / self.by);
        let rows: Vec<i32> = (-y - h + 1..small.h - y).collect();
        let limit = f32::from(self.contrast) * 0.15 + 8.;
        let mut hits: Vec<(f32, i32, i32)> = std::thread::scope(|scope| {
            let jobs: Vec<_> = rows
                .chunks(rows.len().div_ceil(workers()).max(1))
                .map(|rows| {
                    let small = &small;
                    scope.spawn(move || {
                        let mut hits: Vec<(f32, i32, i32)> = vec![];
                        for &dy in rows {
                            for dx in -x - w + 1..small.w - x {
                                let at = |px, py| small.at(px + dx, py + dy);
                                if let Some(s) = rough(&self.coarse, at, limit) {
                                    hits.push((s, dx, dy));
                                }
                            }
                        }
                        hits.sort_by(|a, b| a.0.total_cmp(&b.0));
                        hits.truncate(256);
                        hits
                    })
                })
                .collect();
            jobs.into_iter()
                .flat_map(|j| j.join().unwrap_or_default())
                .collect()
        });
        hits.sort_by(|a, b| a.0.total_cmp(&b.0));
        // One place produces several neighbouring hits.
        let mut places: Vec<(i32, i32)> = vec![];
        for (_, dx, dy) in hits {
            if places.len() == 64 {
                break;
            }
            if places
                .iter()
                .all(|p| (p.0 - dx).abs() > 1 || (p.1 - dy).abs() > 1)
            {
                places.push((dx, dy));
            }
        }
        places
    }

    /// Where content that is partly past an edge ends up once it is gone.
    fn outside(&self, (dx, dy): (i32, i32)) -> Option<(i32, i32)> {
        let [x, y, w, h] = self.area;
        let (right, bottom) = (self.full.w as i32, self.full.h as i32);
        let push = |start: i32, length: i32, end: i32| {
            if start < 0 {
                -end - length
            } else if start + length > end {
                end + length
            } else {
                0
            }
        };
        let (px, py) = (push(x + dx, w, right), push(y + dy, h, bottom));
        ((px, py) != (0, 0)).then_some((dx + px, dy + py))
    }
}

impl Clip {
    /// Find the content under a mark at `tick` in every picture of `range`.
    /// Decodes the whole range.
    pub fn follow(
        &self,
        mark: &Markup,
        tick: u64,
        range: Range<u64>,
        work: &Work,
    ) -> Result<Followed> {
        ensure!(self.rate().is_some(), "Only recordings can move");
        let first = self.frame_at(tick, work)?;
        let area = mark.cover(tick, first.rect());
        let area = area.ok_or_else(|| anyhow::anyhow!("The mark is off screen here"))?;
        // Only the places leave this function.
        let tracker = Tracker::new(first.uncovered(), area)?;
        drop(first);
        let mut path: Vec<Step> = vec![];
        let mut unsure: Vec<Range<u64>> = vec![];
        let mut doubt = |span: Range<u64>| match unsure.last_mut() {
            Some(gap) if gap.end == span.start => gap.end = span.end,
            _ => unsure.push(span),
        };
        let mut last = (0, 0);
        let mut speed = (0, 0);
        let mut reader = self.reader(range.start)?;
        let mut at = range.start;
        let mut go = |tick, (dx, dy)| {
            if path.last().is_none_or(|s| (s.dx, s.dy) != (dx, dy)) {
                path.push(Step { tick, dx, dy });
            }
        };
        while at < range.end {
            let done = 100 * (at - range.start) / (range.end - range.start);
            work.report(done as u8)?;
            let (frame, span) = reader.read_until(range.end)?;
            at = span.end;
            let near = (last.0 + speed.0, last.1 + speed.1);
            match tracker.find(frame.uncovered(), last, near) {
                Some((place, sure)) => {
                    go(span.start, place);
                    speed = (place.0 - last.0, place.1 - last.1);
                    last = place;
                    if !sure {
                        doubt(span);
                    }
                }
                // An arrow leaves with its target. What hides something waits
                // at the edge in case it is still visible there.
                None if let Some(place) = tracker.outside(last) => {
                    if !mark.kind().hides() {
                        go(span.start, place);
                    }
                }
                None => doubt(span),
            }
        }
        Ok(Followed { path, unsure })
    }
}

/// A blur left the picture before the last of what it hid.
#[test]
fn whatever_hides_something_waits_at_the_edge() {
    use crate::markup::Kind;
    let (w, h) = (640_u32, 360_u32);
    // A block of its own pattern that goes to the right and out.
    let picture = |left: u32| {
        let pixels = (0..w * h).flat_map(|i| {
            let (x, y) = (i % w, i / w);
            let inside = (left..left + 120).contains(&x) && (120..220).contains(&y);
            let (u, v) = (x.wrapping_sub(left) / 10, y / 10);
            let dark = (u.wrapping_mul(0x9E37_79B1) ^ v.wrapping_mul(0x85EB_CA77)) >> 13 & 1 == 0;
            let gray = match (inside, dark) {
                (false, _) => 128,
                (true, false) => 235,
                (true, true) => 20,
            };
            [gray, gray, gray, 255]
        });
        Frame::from_bgra(w, h, pixels.collect()).unwrap()
    };
    let steps: Vec<_> = (0..20_u32)
        .map(|n| {
            let from = u64::from(n) * 2;
            (picture(300 + n * 18), from..from + 2)
        })
        .collect();
    let root = tempfile::tempdir().unwrap();
    let work = Work::headless();
    let take = super::Recovery::sample(root.path(), &steps);
    let clip = take.restore(&root.path().join("open.mp4"), &work).unwrap();
    let end = |kind| {
        let area = Area {
            x: 295,
            y: 115,
            w: 130,
            h: 110,
        };
        let mark = Markup::covering(kind, area, 6.);
        let found = clip.follow(&mark, 0, 0..40, &work).unwrap();
        found.path.last().map_or(0, |step| step.dx)
    };
    let waits = end(Kind::Redact);
    assert!((100..345).contains(&waits), "{waits}");
    assert_eq!((end(Kind::Blur), end(Kind::Pixelate)), (waits, waits));
    assert!(end(Kind::Rectangle) > waits);
}
