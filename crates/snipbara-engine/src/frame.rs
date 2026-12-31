//! Physical-pixel regions and tightly packed top-down BGRA8 frames.
use anyhow::{Result, ensure};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub struct Area {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

impl Area {
    pub const fn full(w: u32, h: u32) -> Self {
        Self { x: 0, y: 0, w, h }
    }

    pub fn checked(self, w: u32, h: u32) -> Result<Self> {
        ensure!(
            self.w > 0
                && self.h > 0
                && self.w <= w
                && self.h <= h
                && self.x <= w - self.w
                && self.y <= h - self.h,
            "Selection outside the source"
        );
        Ok(self)
    }
}

/// The most pixels in one picture. They take a gigabyte of memory, and as a
/// page as wide as a large window that is about fifty screens.
pub const MOST_PIXELS: u64 = 1 << 28;

#[derive(Clone)]
pub struct Frame {
    pub(crate) w: u32,
    pub(crate) h: u32,
    /// The fourth byte is alpha and colors are premultiplied. Set for see-through
    /// pictures, like windows with rounded corners. Otherwise that byte has no
    /// meaning.
    pub(crate) translucent: bool,
    pub(crate) pixels: Arc<Vec<u8>>,
}

/// Never the pixels, because they can be private.
impl std::fmt::Debug for Frame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Frame({} × {})", self.w, self.h)
    }
}

impl Frame {
    /// Stands in for a frame that has been handed on.
    pub(crate) fn empty() -> Self {
        Self {
            w: 0,
            h: 0,
            translucent: false,
            pixels: Arc::default(),
        }
    }

    pub fn from_bgra(w: u32, h: u32, bytes: Vec<u8>) -> Result<Self> {
        let length = (w as usize)
            .checked_mul(h as usize)
            .and_then(|pixels| pixels.checked_mul(4));
        ensure!(
            w > 0 && h > 0 && length == Some(bytes.len()),
            "Invalid BGRA frame dimensions"
        );
        Ok(Self {
            w,
            h,
            translucent: false,
            pixels: bytes.into(),
        })
    }
    pub const fn width(&self) -> u32 {
        self.w
    }
    pub const fn height(&self) -> u32 {
        self.h
    }
    /// Whether parts of the picture are see-through.
    pub const fn translucent(&self) -> bool {
        self.translucent
    }

    /// Keep the rounded corners of a captured Mac window. ScreenCaptureKit
    /// multiplies its colors by alpha twice. Undo one, or the edge gets a
    /// dark fringe.
    #[cfg(target_os = "macos")]
    pub fn from_window(mut self) -> Self {
        for px in Arc::make_mut(&mut self.pixels).as_chunks_mut::<4>().0 {
            let a = u32::from(px[3]);
            if (1..255).contains(&a) {
                for c in &mut px[..3] {
                    *c = ((u32::from(*c) * 255 + a / 2) / a).min(a) as u8;
                }
            }
        }
        self.with_alpha()
    }

    /// Use the fourth byte. Colors must be premultiplied.
    pub fn with_alpha(mut self) -> Self {
        self.translucent = self.pixels.as_chunks::<4>().0.iter().any(|px| px[3] < 255);
        self
    }

    pub fn bgra(&self) -> &[u8] {
        self.pixels.as_slice()
    }

    pub fn rect(&self) -> Area {
        Area::full(self.w, self.h)
    }

    /// The color of a pixel, as red, green and blue in one number. Black
    /// beyond the edges.
    pub fn color(&self, (x, y): (u32, u32)) -> u32 {
        let at = (y as usize * self.w as usize + x as usize) * 4;
        let pixel = self.pixels.get(at..at + 4).filter(|_| x < self.w);
        pixel.map_or(0, |p| u32::from_be_bytes([0, p[2], p[1], p[0]]))
    }

    pub fn crop(&self, area: Area) -> Result<Self> {
        area.checked(self.w, self.h)?;
        if area == self.rect() {
            return Ok(self.clone());
        }
        let stride = self.w as usize * 4;
        let width = area.w as usize * 4;
        let offset = area.x as usize * 4;
        let mut pixels = Vec::with_capacity(width * area.h as usize);
        for line in self
            .pixels
            .chunks_exact(stride)
            .skip(area.y as usize)
            .take(area.h as usize)
        {
            pixels.extend_from_slice(&line[offset..offset + width]);
        }
        Ok(Self {
            w: area.w,
            h: area.h,
            translucent: self.translucent,
            pixels: pixels.into(),
        })
    }

    /// A smaller copy for previews.
    pub fn shrink(&self, longest: u32) -> Self {
        if self.w.max(self.h) <= longest {
            return self.clone();
        }
        let small = Self::glimpse(&self.pixels, self.w as usize * 4, self.rect(), longest);
        Self {
            translucent: self.translucent,
            ..small
        }
    }

    /// A part of some pixels, small enough for a preview. Averages 16 samples
    /// per pixel, so the cost depends on the result and not on the source. With
    /// a single one, text falls to pieces.
    pub(crate) fn glimpse(pixels: &[u8], pitch: usize, area: Area, longest: u32) -> Self {
        let span = area.w.max(area.h);
        let scaled = |n: u32| ((u64::from(n) * u64::from(longest) / u64::from(span)) as u32).max(1);
        let (w, h) = (scaled(area.w), scaled(area.h));
        let mut out = Vec::with_capacity(w as usize * h as usize * 4);
        // Sample positions in eighths, centered in each quarter of a pixel.
        let at = |i: u32, k: u32, from: u32, to: u32| {
            (u64::from(i * 8 + k * 2 + 1) * u64::from(from) / u64::from(to * 8)) as usize
        };
        let (left, top) = (area.x as usize, area.y as usize);
        for y in 0..h {
            let rows: [usize; 4] =
                std::array::from_fn(|k| (top + at(y, k as u32, area.h, h)) * pitch);
            for x in 0..w {
                let columns: [usize; 4] =
                    std::array::from_fn(|k| (left + at(x, k as u32, area.w, w)) * 4);
                let mut sum = [0u32; 4];
                for row in rows {
                    for column in columns {
                        let i = row + column;
                        for (total, &byte) in sum.iter_mut().zip(&pixels[i..i + 4]) {
                            *total += u32::from(byte);
                        }
                    }
                }
                out.extend(sum.map(|s| (s / 16) as u8));
            }
        }
        Self {
            w,
            h,
            translucent: false,
            pixels: Arc::new(out),
        }
    }

    /// A smaller picture for a file. Every source pixel counts by the area it
    /// covers, so thin lines and text do not break up.
    pub fn resize(&self, w: u32, h: u32) -> Self {
        let (w, h) = (w.clamp(1, self.w), h.clamp(1, self.h));
        let spans = |from: u32, to: u32| -> Vec<(usize, Vec<u32>)> {
            let edge = |i: u32| u64::from(i) * u64::from(from) * 256 / u64::from(to);
            (0..to)
                .map(|i| {
                    let (start, end) = (edge(i), edge(i + 1));
                    let mut given = 0;
                    let weights = (start / 256..end.div_ceil(256))
                        .map(|at| {
                            // Shares of 256 that always add up exactly.
                            let covered = end.min((at + 1) * 256) - start;
                            let share = (covered * 256 / (end - start)) as u32 - given;
                            given += share;
                            share
                        })
                        .collect();
                    ((start / 256) as usize, weights)
                })
                .collect()
        };
        let (columns, rows) = (spans(self.w, w), spans(self.h, h));
        let stride = self.w as usize * 4;
        let mut out = vec![0; w as usize * h as usize * 4];
        let workers = if self.w * self.h < 100_000 {
            1
        } else {
            std::thread::available_parallelism().map_or(1, |n| n.get().min(8))
        };
        let band = rows.len().div_ceil(workers);
        std::thread::scope(|scope| {
            for (rows, out) in rows.chunks(band).zip(out.chunks_mut(band * w as usize * 4)) {
                let columns = &columns;
                scope.spawn(move || {
                    let mut sums = vec![[0u32; 4]; w as usize];
                    for ((top, shares), out) in rows.iter().zip(out.chunks_mut(w as usize * 4)) {
                        sums.fill([32768; 4]);
                        for (line, &down) in self.pixels[top * stride..].chunks(stride).zip(shares)
                        {
                            let line = line.as_chunks::<4>().0;
                            for (sum, (left, shares)) in sums.iter_mut().zip(columns) {
                                for (px, across) in line[*left..].iter().zip(shares) {
                                    for (sum, &v) in sum.iter_mut().zip(px) {
                                        *sum += u32::from(v) * across * down;
                                    }
                                }
                            }
                        }
                        for (px, sum) in out.as_chunks_mut::<4>().0.iter_mut().zip(&sums) {
                            *px = sum.map(|s| (s >> 16) as u8);
                        }
                    }
                });
            }
        });
        Self {
            w,
            h,
            translucent: self.translucent,
            pixels: out.into(),
        }
    }

    /// Scale a part of the picture, given as left, top, width and height. It
    /// can start between two pixels, so slow movements stay smooth.
    pub fn sample(&self, view: [f64; 4], w: u32, h: u32) -> Self {
        // Catmull-Rom, which keeps enlarged text crisp.
        let kernel = |x: f64| {
            let x = x.abs();
            if x < 1. {
                (1.5 * x - 2.5) * x * x + 1.
            } else if x < 2. {
                ((2.5 - 0.5 * x) * x - 4.) * x + 2.
            } else {
                0.
            }
        };
        const ONE: i32 = 1 << 12;
        let spans = |start: f64, size: f64, from: u32, to: u32| -> Vec<(usize, Vec<i32>)> {
            let step = size / f64::from(to);
            let wide = step.max(1.);
            (0..to)
                .map(|i| {
                    let mid = start + (f64::from(i) + 0.5) * step - 0.5;
                    let first = (mid - 2. * wide).floor().max(0.) as usize;
                    let last = ((mid + 2. * wide).ceil() as usize).min(from as usize - 1);
                    let shares: Vec<f64> = (first..=last)
                        .map(|at| kernel((at as f64 - mid) / wide))
                        .collect();
                    let sum: f64 = shares.iter().sum();
                    let mut weights: Vec<i32> = shares
                        .iter()
                        .map(|s| (s / sum * f64::from(ONE)).round() as i32)
                        .collect();
                    let rest = ONE - weights.iter().sum::<i32>();
                    if let Some(most) = weights.iter_mut().max() {
                        *most += rest;
                    }
                    (first, weights)
                })
                .collect()
        };
        let columns = spans(view[0], view[2], self.w, w);
        let rows = spans(view[1], view[3], self.h, h);
        let stride = self.w as usize * 4;
        let mut out = vec![0; w as usize * h as usize * 4];
        // Starting a thread costs about as much as a few thousand pixels.
        let worth = (w as usize * h as usize / 50_000).clamp(1, 12);
        let workers = std::thread::available_parallelism().map_or(1, |n| n.get().min(worth));
        let band = rows.len().div_ceil(workers);
        std::thread::scope(|scope| {
            for (rows, out) in rows.chunks(band).zip(out.chunks_mut(band * w as usize * 4)) {
                let columns = &columns;
                scope.spawn(move || {
                    // Neighboring rows share most of their source lines.
                    let mut lines: std::collections::VecDeque<(usize, Vec<[i32; 4]>)> =
                        Default::default();
                    let mut sums = vec![[0i32; 4]; w as usize];
                    for ((top, shares), out) in rows.iter().zip(out.chunks_mut(w as usize * 4)) {
                        while lines.front().is_some_and(|(y, _)| y < top) {
                            lines.pop_front();
                        }
                        for y in lines.back().map_or(*top, |(y, _)| y + 1)..top + shares.len() {
                            let line = self.pixels[y * stride..][..stride].as_chunks::<4>().0;
                            let scaled = columns.iter().map(|(left, shares)| {
                                let mut sum = [0; 4];
                                for (px, share) in line[*left..].iter().zip(shares) {
                                    for (sum, &v) in sum.iter_mut().zip(px) {
                                        *sum += i32::from(v) * share;
                                    }
                                }
                                // Keep four extra bits for the second pass.
                                sum.map(|s| (s + 128) >> 8)
                            });
                            lines.push_back((y, scaled.collect()));
                        }
                        sums.fill([1 << 15; 4]);
                        for ((_, line), share) in lines.iter().zip(shares) {
                            for (sum, px) in sums.iter_mut().zip(line) {
                                for (sum, v) in sum.iter_mut().zip(px) {
                                    *sum += v * share;
                                }
                            }
                        }
                        for (px, sum) in out.as_chunks_mut::<4>().0.iter_mut().zip(&sums) {
                            *px = sum.map(|s| (s >> 16).clamp(0, 255) as u8);
                        }
                    }
                });
            }
        });
        Self {
            w,
            h,
            translucent: self.translucent,
            pixels: out.into(),
        }
    }

    /// What a PNG file of it holds.
    pub fn png(&self) -> Result<Vec<u8>> {
        let mut file = vec![];
        crate::media::image::write(self, &mut file)?;
        Ok(file)
    }

    /// Straight alpha for files and the clipboard.
    pub fn rgba(&self) -> Vec<u8> {
        let mut data = self.pixels.as_ref().clone();
        for px in data.as_chunks_mut::<4>().0 {
            *px = straight(*px, self.translucent);
        }
        data
    }
}

/// One stored pixel as RGBA with straight alpha.
pub(crate) fn straight([b, g, r, a]: [u8; 4], translucent: bool) -> [u8; 4] {
    if !translucent || a == 255 {
        return [r, g, b, 255];
    }
    if a == 0 {
        return [0; 4];
    }
    let a = u32::from(a);
    let [r, g, b] = [r, g, b].map(|c| ((u32::from(c) * 255 + a / 2) / a).min(255) as u8);
    [r, g, b, a as u8]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The timeline and the card of a recording took one pixel out of
    /// twenty-three, so text in them fell to pieces.
    #[test]
    fn a_small_picture_keeps_thin_lines() {
        let line = |x: u32| if x.is_multiple_of(4) { 0 } else { 255 };
        let pixels = (0..64 * 64).flat_map(|i| [line(i % 64), line(i % 64), line(i % 64), 255]);
        let frame = Frame::from_bgra(64, 64, pixels.collect()).unwrap();
        for small in [
            frame.shrink(16),
            Frame::glimpse(&frame.pixels, 64 * 4, Area::full(64, 32), 16),
        ] {
            assert!(
                small.bgra().iter().step_by(4).all(|&v| v == 191),
                "{:?}",
                small.bgra().iter().step_by(4).take(8).collect::<Vec<_>>()
            );
        }
    }
}
