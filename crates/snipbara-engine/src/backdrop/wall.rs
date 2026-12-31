//! Pictures for a background: one that somebody chose, stored with the edit,
//! or a soft copy of the capture itself.
use crate::{
    frame::{Area, Frame},
    kept::Kept,
};

/// Sharp enough behind a capture, and nothing lies behind it.
pub type Wall = Kept<1920, false>;

impl Wall {
    /// Its colors in the top left and bottom right corner, for a small picture
    /// of it.
    pub fn colors(&self) -> [u32; 2] {
        let small = self.frame().resize(4, 4);
        [(0, 0), (3, 3)].map(|at| small.color(at) << 8 | 0xff)
    }
}

/// Cells along the longer side of a soft copy. Enlarged, they look like a
/// strong blur.
const CELLS: u32 = 40;

/// The colors of a capture without its details. Anything under `covered` is
/// black before it can blend into its surroundings.
pub(super) fn soften(source: &Frame, crop: Area, covered: &[Area]) -> Frame {
    let long = crop.w.max(crop.h);
    let cells = |n: u32| (n * CELLS / long).max(2) as usize;
    let (w, h) = (cells(crop.w), cells(crop.h));
    let pixels = source.pixels.as_chunks::<4>().0;
    let mut light = vec![[0f32; 3]; w * h];
    const SAMPLES: usize = 8;
    let at = |i: usize, all: usize, from: u32, size: u32| {
        from + ((2 * i + 1) as u64 * u64::from(size) / (2 * all) as u64) as u32
    };
    for y in 0..h * SAMPLES {
        for x in 0..w * SAMPLES {
            let px = at(x, w * SAMPLES, crop.x, crop.w);
            let py = at(y, h * SAMPLES, crop.y, crop.h);
            let hidden =
                |a: &Area| (a.x..a.x + a.w).contains(&px) && (a.y..a.y + a.h).contains(&py);
            if covered.iter().any(hidden) {
                continue;
            }
            let [b, g, r, _] = pixels[py as usize * source.w as usize + px as usize];
            let cell = &mut light[y / SAMPLES * w + x / SAMPLES];
            for (sum, v) in cell.iter_mut().zip([b, g, r]) {
                *sum += f32::from(v) / (SAMPLES * SAMPLES) as f32;
            }
        }
    }
    for _ in 0..3 {
        for (stride, line, length, lines) in [(1, w, w, h), (w, 1, h, w)] {
            let before = light.clone();
            for i in 0..lines {
                for j in 0..length {
                    let near = j.saturating_sub(2)..(j + 3).min(length);
                    let count = near.len() as f32;
                    let mut sum = [0f32; 3];
                    for k in near {
                        for (sum, v) in sum.iter_mut().zip(before[i * line + k * stride]) {
                            *sum += v / count;
                        }
                    }
                    light[i * line + j * stride] = sum;
                }
            }
        }
    }
    let bytes = light
        .into_iter()
        .flat_map(|cell| {
            // A little more color and less light, so the capture stands out.
            let gray = cell.iter().sum::<f32>() / 3.;
            let [b, g, r] = cell.map(|v| ((gray + (v - gray) * 1.9) * 0.86).clamp(0., 255.) as u8);
            [b, g, r, 255]
        })
        .collect::<Vec<u8>>();
    Frame {
        w: w as u32,
        h: h as u32,
        translucent: false,
        pixels: bytes.into(),
    }
}
