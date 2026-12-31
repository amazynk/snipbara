//! Animated GIF. Every picture stores only the part that changed, with its
//! own palette, because screen content mostly stands still.
use crate::frame::{Area, Frame};
use anyhow::{Result, ensure};
use std::{collections::HashMap, io::Write};

type Color = [u8; 3];
/// A codec changes still pixels a little between pictures. Ignore that much.
const NOISE: u8 = 5;
/// A pixel that has come to rest is drawn once more if it is further off than
/// this. Otherwise moved text would leave faint traces.
const TRACE: u8 = 2;
/// One index stays free for pixels that keep their color.
const COLORS: usize = 255;
/// Up to this many colors are kept exactly.
const FEW: usize = 63;

pub(super) struct Gif<W: Write> {
    out: W,
    w: u32,
    h: u32,
    pixels: Vec<Pixel>,
    last: Option<Frame>,
    /// Waits for its duration, which ends at the next change.
    pending: Option<Picture>,
    /// Start and bytes of every finished picture.
    sizes: Vec<(u64, u64)>,
    /// Fewer colors and no dithering, which compresses better.
    small: bool,
    /// This continues a longer GIF, whose last picture comes first and is not
    /// written again.
    resumed: bool,
}

#[derive(Clone, Copy, Default)]
struct Pixel {
    /// The color in the recording when this pixel was last drawn.
    source: Color,
    /// The color it got, limited by the palette.
    drawn: Color,
    settled: bool,
}

struct Picture {
    area: Area,
    palette: Vec<Color>,
    indices: Vec<u8>,
    start: u64,
}

impl<W: Write> Gif<W> {
    pub fn new(mut out: W, w: u32, h: u32, small: bool, resumed: bool) -> Result<Self> {
        ensure!(w <= 0xffff && h <= 0xffff, "Too large for a GIF");
        out.write_all(b"GIF89a")?;
        out.write_all(&(w as u16).to_le_bytes())?;
        out.write_all(&(h as u16).to_le_bytes())?;
        out.write_all(&[0x70, 0, 0])?;
        out.write_all(b"\x21\xff\x0bNETSCAPE2.0\x03\x01\0\0\0")?;
        Ok(Self {
            out,
            w,
            h,
            pixels: vec![],
            last: None,
            pending: None,
            sizes: vec![],
            small,
            resumed,
        })
    }

    /// `at` is in hundredths of a second and must not go back.
    pub fn push(&mut self, frame: &Frame, at: u64) -> Result<()> {
        ensure!(
            (frame.w, frame.h) == (self.w, self.h),
            "GIF pictures differ in size"
        );
        let pixels = frame.pixels.as_chunks::<4>().0;
        let before = self.last.replace(frame.clone());
        if before.is_none() {
            self.pixels = vec![Pixel::default(); pixels.len()];
            if self.resumed {
                for (old, new) in self.pixels.iter_mut().zip(pixels) {
                    let color = [new[0], new[1], new[2]];
                    *old = Pixel {
                        source: color,
                        drawn: color,
                        settled: true,
                    };
                }
                return Ok(());
            }
        }
        let before = before.as_ref().map(|f| f.pixels.as_chunks::<4>().0);
        let apart = |a: &[u8], b: &[u8]| {
            let by = |k: usize| a[k].abs_diff(b[k]);
            by(0).max(by(1)).max(by(2))
        };
        let differs = |i: usize| {
            let Some(before) = before else {
                return true;
            };
            let old = &self.pixels[i];
            apart(&pixels[i], &old.source) > NOISE
                || !old.settled
                    && apart(&pixels[i], &old.drawn) > TRACE
                    && apart(&pixels[i], &before[i]) <= 1
        };
        let Some(area) = self.changed(&differs) else {
            return Ok(());
        };
        let (x, y) = (area.x as usize, area.y as usize);
        let spots: Vec<usize> = (y..y + area.h as usize)
            .flat_map(|row| {
                let start = row * self.w as usize + x;
                start..start + area.w as usize
            })
            .collect();
        let fresh: Vec<bool> = spots.iter().map(|&i| differs(i)).collect();
        let palette = Palette::new(
            spots
                .iter()
                .zip(&fresh)
                .filter(|(_, fresh)| **fresh)
                .map(|(&i, _)| [pixels[i][0], pixels[i][1], pixels[i][2]]),
            if self.small { 63 } else { COLORS },
        );
        let mut lookup = palette.lookup(!self.small);
        let keep = palette.colors.len() as u8;
        let mut indices = Vec::with_capacity(spots.len());
        for (&i, &fresh) in spots.iter().zip(&fresh) {
            if fresh {
                let color = [pixels[i][0], pixels[i][1], pixels[i][2]];
                let index = lookup.find(color, i % self.w as usize, i / self.w as usize);
                indices.push(index);
                let old = &mut self.pixels[i];
                *old = Pixel {
                    source: color,
                    drawn: lookup.palette.colors[usize::from(index)],
                    settled: apart(&color, &old.source) <= NOISE,
                };
            } else {
                indices.push(keep);
            }
        }
        self.flush(at)?;
        self.pending = Some(Picture {
            area,
            palette: palette.colors,
            indices,
            start: at,
        });
        Ok(())
    }

    fn changed(&self, differs: &impl Fn(usize) -> bool) -> Option<Area> {
        let (w, h) = (self.w as usize, self.h as usize);
        let row = |y: usize| (0..w).any(|x| differs(y * w + x));
        let top = (0..h).find(|&y| row(y))?;
        let bottom = (top..h).rev().find(|&y| row(y))?;
        let (mut left, mut right) = (w, 0);
        for y in top..=bottom {
            if let Some(x) = (0..left).find(|&x| differs(y * w + x)) {
                left = x;
            }
            if let Some(x) = (right..w).rev().find(|&x| differs(y * w + x)) {
                right = right.max(x);
            }
        }
        Some(Area {
            x: left as u32,
            y: top as u32,
            w: (right - left + 1) as u32,
            h: (bottom - top + 1) as u32,
        })
    }

    fn flush(&mut self, end: u64) -> Result<()> {
        let Some(p) = self.pending.take() else {
            return Ok(());
        };
        let delay = (end - p.start).clamp(1, 0xffff) as u16;
        let mut out = Vec::with_capacity(p.indices.len() / 4 + 1024);
        // Leave each picture in place and draw the next one over it.
        out.extend([0x21, 0xf9, 4, 0b101]);
        out.extend(delay.to_le_bytes());
        out.extend([p.palette.len() as u8, 0, 0x2c]);
        for v in [p.area.x, p.area.y, p.area.w, p.area.h] {
            out.extend((v as u16).to_le_bytes());
        }
        let bits = usize::BITS - p.palette.len().max(1).leading_zeros();
        out.push(0x80 | (bits as u8 - 1));
        for i in 0..1 << bits {
            let [b, g, r] = p.palette.get(i).copied().unwrap_or_default();
            out.extend([r, g, b]);
        }
        compress(&mut out, &p.indices, bits.max(2))?;
        self.out.write_all(&out)?;
        self.sizes.push((p.start, out.len() as u64));
        Ok(())
    }

    /// Returns the start and size of every picture along with the output.
    pub fn finish(mut self, end: u64) -> Result<(W, Vec<(u64, u64)>)> {
        self.flush(end)?;
        ensure!(
            self.resumed || !self.sizes.is_empty(),
            "No pictures for the GIF"
        );
        self.out.write_all(&[0x3b])?;
        self.out.flush()?;
        Ok((self.out, self.sizes))
    }
}

/// GIF's variant of LZW, in blocks of at most 255 bytes.
fn compress(out: &mut impl Write, indices: &[u8], bits: u32) -> Result<()> {
    const SLOTS: usize = 1 << 14;
    out.write_all(&[bits as u8])?;
    let (clear, end) = (1u32 << bits, (1u32 << bits) + 1);
    // Prefix code, next byte and the code for both.
    let mut table = vec![(u32::MAX, 0u16); SLOTS];
    let mut block = Vec::with_capacity(256);
    let (mut buffer, mut held) = (0u32, 0u32);
    let mut emit = |out: &mut dyn Write, code: u32, size: u32| -> Result<()> {
        buffer |= code << held;
        held += size;
        while held >= 8 {
            block.push(buffer as u8);
            buffer >>= 8;
            held -= 8;
            if block.len() == 255 {
                out.write_all(&[255])?;
                out.write_all(&block)?;
                block.clear();
            }
        }
        Ok(())
    };
    let (mut size, mut next) = (bits + 1, end + 1);
    emit(out, clear, size)?;
    let mut indices = indices.iter().copied();
    let mut prefix = u32::from(indices.next().unwrap_or(0));
    for index in indices {
        let key = prefix << 8 | u32::from(index);
        let mut slot = (key.wrapping_mul(0x9e37_79b1) >> 18) as usize % SLOTS;
        while table[slot].0 != u32::MAX && table[slot].0 != key {
            slot = (slot + 1) % SLOTS;
        }
        if table[slot].0 == key {
            prefix = u32::from(table[slot].1);
            continue;
        }
        emit(out, prefix, size)?;
        prefix = u32::from(index);
        if next == 4096 {
            emit(out, clear, size)?;
            table.fill((u32::MAX, 0));
            (size, next) = (bits + 1, end + 1);
        } else {
            table[slot] = (key, next as u16);
            if next == 1 << size {
                size += 1;
            }
            next += 1;
        }
    }
    emit(out, prefix, size)?;
    // The decoder has added one more code by now.
    if next == 1 << size && size < 12 {
        size += 1;
    }
    emit(out, end, size)?;
    emit(out, 0, 7)?;
    if !block.is_empty() {
        out.write_all(&[block.len() as u8])?;
        out.write_all(&block)?;
    }
    out.write_all(&[0])?;
    Ok(())
}

struct Palette {
    colors: Vec<Color>,
    /// Every color of the picture is in the palette.
    exact: bool,
}

#[derive(Clone, Copy, Default)]
struct Bin {
    count: u32,
    sum: [u32; 3],
    /// The most common color, if one color makes up most of the bin.
    main: Color,
    votes: u32,
}

fn bin(c: Color) -> usize {
    usize::from(c[0] >> 3) << 10 | usize::from(c[1] >> 3) << 5 | usize::from(c[2] >> 3)
}

impl Palette {
    fn new(colors: impl Iterator<Item = Color> + Clone, most: usize) -> Self {
        let mut few: Vec<Color> = vec![];
        let mut last = None;
        for c in colors.clone() {
            if last != Some(c) && !few.contains(&c) {
                few.push(c);
                if few.len() > FEW {
                    break;
                }
            }
            last = Some(c);
        }
        if few.len() <= FEW {
            return Self {
                colors: few,
                exact: true,
            };
        }
        let mut bins = vec![Bin::default(); 1 << 15];
        for c in colors {
            let b = &mut bins[bin(c)];
            b.count += 1;
            for (sum, v) in b.sum.iter_mut().zip(c) {
                *sum += u32::from(v);
            }
            if b.main == c {
                b.votes += 1;
            } else if b.votes == 0 {
                (b.main, b.votes) = (c, 1);
            } else {
                b.votes -= 1;
            }
        }
        let used: Vec<Bin> = bins.into_iter().filter(|b| b.count > 0).collect();
        Self {
            colors: cut(used, most),
            exact: false,
        }
    }

    fn lookup(&self, dither: bool) -> Lookup<'_> {
        Lookup {
            palette: self,
            dither,
            known: HashMap::new(),
            bins: vec![u16::MAX; if self.exact { 0 } else { 1 << 15 }],
        }
    }
}

/// Split the box with the largest error until there are enough colors.
fn cut(bins: Vec<Bin>, most: usize) -> Vec<Color> {
    struct Part {
        bins: Vec<Bin>,
        axis: usize,
        error: f32,
    }
    let mean = |b: &Bin, k: usize| b.sum[k] as f32 / b.count as f32;
    let measure = |bins: Vec<Bin>| {
        let total: f32 = bins.iter().map(|b| b.count as f32).sum();
        let (mut axis, mut error) = (0, -1.);
        for k in 0..3 {
            let mid = bins.iter().map(|b| b.sum[k] as f32).sum::<f32>() / total;
            // Common colors matter more, but rare ones must not vanish.
            let spread: f32 = bins
                .iter()
                .map(|b| (b.count as f32).sqrt() * (mean(b, k) - mid).powi(2))
                .sum();
            if spread > error {
                (axis, error) = (k, spread);
            }
        }
        Part { bins, axis, error }
    };
    let mut parts = vec![measure(bins)];
    while parts.len() < most {
        let Some((i, _)) = parts
            .iter()
            .enumerate()
            .filter(|(_, p)| p.bins.len() > 1)
            .max_by(|a, b| a.1.error.total_cmp(&b.1.error))
        else {
            break;
        };
        let Part { mut bins, axis, .. } = parts.swap_remove(i);
        bins.sort_by(|a, b| mean(a, axis).total_cmp(&mean(b, axis)));
        let weight = |b: &Bin| (b.count as f32).sqrt();
        let total: f32 = bins.iter().map(weight).sum();
        let mut seen = 0.;
        let middle = bins
            .iter()
            .position(|b| {
                seen += weight(b);
                seen >= total / 2.
            })
            .unwrap_or(0);
        let rest = bins.split_off((middle + 1).min(bins.len() - 1));
        parts.push(measure(bins));
        parts.push(measure(rest));
    }
    parts
        .iter()
        .map(|p| {
            let count: u64 = p.bins.iter().map(|b| u64::from(b.count)).sum();
            // Keep a background exact instead of tinting it with its neighbors.
            if let Some(b) = p.bins.iter().find(|b| u64::from(b.votes) * 2 > count) {
                return b.main;
            }
            std::array::from_fn(|k| {
                let sum: u64 = p.bins.iter().map(|b| u64::from(b.sum[k])).sum();
                ((sum + count / 2) / count) as u8
            })
        })
        .collect()
}

struct Lookup<'a> {
    palette: &'a Palette,
    dither: bool,
    known: HashMap<Color, u8>,
    bins: Vec<u16>,
}

impl Lookup<'_> {
    fn find(&mut self, color: Color, x: usize, y: usize) -> u8 {
        if self.palette.exact {
            let colors = &self.palette.colors;
            return *self
                .known
                .entry(color)
                .or_insert_with(|| colors.iter().position(|c| *c == color).unwrap_or(0) as u8);
        }
        let i = self.nearest(color);
        let c = self.palette.colors[usize::from(i)];
        let off = (0..3).map(|k| c[k].abs_diff(color[k])).max().unwrap_or(0);
        if off <= 3 || !self.dither {
            return i;
        }
        // A fixed pattern hides steps in gradients and stays put over time.
        const PATTERN: [[i16; 4]; 4] =
            [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];
        let by = (PATTERN[y % 4][x % 4] * 2 - 15) * i16::from(off.min(16)) / 15;
        self.nearest(color.map(|v| (i16::from(v) + by).clamp(0, 255) as u8))
    }

    fn nearest(&mut self, color: Color) -> u8 {
        let slot = bin(color);
        if self.bins[slot] == u16::MAX {
            let far = |c: &Color| -> u32 {
                (0..3)
                    .map(|k| u32::from(c[k].abs_diff(color[k])).pow(2) * [2, 4, 3][k])
                    .sum()
            };
            let best = (0..self.palette.colors.len()).min_by_key(|&i| far(&self.palette.colors[i]));
            self.bins[slot] = best.unwrap_or(0) as u16;
        }
        self.bins[slot] as u8
    }
}
