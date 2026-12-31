//! Read a view as lines across the direction in which it scrolls.
use super::{LANES, Look};
use crate::frame::Area;
use std::ops::Range;

#[derive(Clone, Copy)]
pub(in crate::capture) struct View<'a> {
    pub pixels: &'a [u8],
    pub pitch: usize,
    pub area: Area,
}

impl View<'_> {
    /// Hand over whole lines in order. Columns are collected in groups,
    /// because reading them one at a time misses the cache on every pixel.
    pub fn read(&self, sideways: bool, lines: Range<usize>, mut put: impl FnMut(usize, &[u8])) {
        const GROUP: usize = 16;
        let (x, y) = (self.area.x as usize, self.area.y as usize);
        let (w, h) = (self.area.w as usize, self.area.h as usize);
        if !sideways {
            for line in lines {
                let start = (y + line) * self.pitch + x * 4;
                put(line, &self.pixels[start..start + w * 4]);
            }
            return;
        }
        let mut group = vec![0; if lines.is_empty() { 0 } else { GROUP * h * 4 }];
        for first in lines.clone().step_by(GROUP) {
            let count = GROUP.min(lines.end - first);
            for row in 0..h {
                let start = (y + row) * self.pitch + (x + first) * 4;
                let pixels = &self.pixels[start..start + count * 4];
                for (i, pixel) in pixels.as_chunks::<4>().0.iter().enumerate() {
                    let at = (i * h + row) * 4;
                    group[at..at + 4].copy_from_slice(pixel);
                }
            }
            for (i, line) in group.chunks_exact(h * 4).take(count).enumerate() {
                put(first + i, line);
            }
        }
    }

    /// Measure every lane in every line.
    pub fn look(&self, sideways: bool, lanes: &[Range<usize>], out: &mut [Look]) {
        debug_assert_eq!(lanes.len(), LANES);
        let w = self.area.w as usize;
        let origin = self.area.y as usize * self.pitch + self.area.x as usize * 4;
        let mut bright = vec![0u8; w];
        let measure = |row: usize, bright: &mut [u8]| {
            let pixels = &self.pixels[origin + row * self.pitch..][..w * 4];
            for (to, p) in bright.iter_mut().zip(pixels.as_chunks::<4>().0) {
                *to = ((u16::from(p[0]) + 2 * u16::from(p[1]) + u16::from(p[2])) / 4) as u8;
            }
        };
        if !sideways {
            for (row, look) in out.iter_mut().enumerate() {
                measure(row, &mut bright);
                for (value, lane) in look.iter_mut().zip(lanes) {
                    let sum: u32 = bright[lane.clone()].iter().map(|&v| u32::from(v)).sum();
                    *value = (sum / lane.len() as u32) as u8;
                }
            }
            return;
        }
        // Walk along the rows in memory.
        let mut sums = vec![0u32; w];
        for (i, lane) in lanes.iter().enumerate() {
            sums.fill(0);
            for row in lane.clone() {
                measure(row, &mut bright);
                for (sum, &v) in sums.iter_mut().zip(&bright) {
                    *sum += u32::from(v);
                }
            }
            for (look, sum) in out.iter_mut().zip(&sums) {
                look[i] = (sum / lane.len() as u32) as u8;
            }
        }
    }
}
