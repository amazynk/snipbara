//! Turns a screen into dark letters on white paper, because Tesseract learned
//! to read from print. Buttons, dark windows and colored code cost it every
//! second word before.
use std::ops::Range;

/// Places share what is behind them in squares of this many pixels.
const TILE: usize = 8;
/// This many squares around it count too, to the sides and up and down. It
/// has to be about a line of text, and no more than a button.
const AROUND: (usize, usize) = (2, 1);
/// Letters are short runs of a color, and what is behind them long ones. A run
/// of this many pixels is no letter, and more of them don't say more.
const RUN: u8 = 32;
/// Letters are taller than they have wide strokes, so from top to bottom it
/// takes this many.
const TALL: u8 = 64;
/// Nor is one as thick as this both ways.
const THICK: u8 = 16;
/// Frames and underlines are longer than this and no thicker than that.
const LINE: (u8, u8) = (TALL, 2);
/// Weaker contrast than this is no writing, so it doesn't get stronger.
const FAINT: u32 = 48;
/// Colors this close look the same.
const ALIKE: u32 = 6;
/// Letters on a screen have half the pixels that Tesseract likes.
pub const TIMES: usize = 2;
/// White around everything, because letters at the very edge get lost.
pub const EDGE: usize = 24;

/// Gray, one byte for each pixel.
pub struct Paper {
    pub w: usize,
    pub h: usize,
    pub gray: Vec<u8>,
}

/// What is behind the letters here, and how far they are from it.
#[derive(Clone, Copy)]
struct Ground {
    color: [u8; 3],
    contrast: u32,
}

/// All pixels of about the same color.
#[derive(Clone, Copy, Default)]
struct Shade {
    count: u32,
    votes: u32,
    sum: [u32; 3],
}

impl Shade {
    fn color(self) -> [u8; 3] {
        self.sum.map(|sum| (sum / self.count.max(1)) as u8)
    }
}

const SHADES: usize = 1 << 12;

fn shade([b, g, r, _]: [u8; 4]) -> usize {
    let bits = |v: u8| usize::from(v >> 4);
    bits(b) << 8 | bits(g) << 4 | bits(r)
}

fn apart(a: [u8; 3], b: [u8; 3]) -> u32 {
    let far = |i: usize| u32::from(a[i].abs_diff(b[i]));
    far(0).max(far(1)).max(far(2))
}

/// The `rows` of a picture with BGRA pixels, larger and with an edge.
pub fn paper(pixels: &[[u8; 4]], w: usize, rows: Range<usize>) -> Paper {
    let pixels = &pixels[rows.start * w..rows.end * w];
    enlarge(&flat(pixels, w), w)
}

/// The same size, in dark gray on white.
fn flat(pixels: &[[u8; 4]], w: usize) -> Vec<u8> {
    let h = pixels.len() / w;
    let (wide, tall) = (runs(pixels, w), columns(pixels, w));
    let grounds = grounds(pixels, &wide, w, h);
    let (across, down) = (w.div_ceil(TILE), h.div_ceil(TILE));
    let mut gray = Vec::with_capacity(pixels.len());
    for (i, &[b, g, r, _]) in pixels.iter().enumerate() {
        let (wide, tall) = (wide[i], tall[i]);
        let (tx, ty) = (i % w / TILE, i / w / TILE);
        let ground = grounds[ty * across + tx];
        let far = apart([b, g, r], ground.color);
        // The edge of a button lies somewhere in a square. What is on the
        // other side of it is no letter.
        let beyond = || {
            let rows = ty.saturating_sub(1)..(ty + 2).min(down);
            rows.flat_map(|y| &grounds[y * across..][tx.saturating_sub(1)..(tx + 2).min(across)])
                .any(|near| apart([b, g, r], near.color) <= ALIKE)
        };
        let line = wide.max(tall) >= LINE.0 && wide.min(tall) <= LINE.1;
        let plain = wide >= RUN || tall >= TALL || wide.min(tall) >= THICK;
        gray.push(if far <= ALIKE || line || plain && beyond() {
            255
        } else {
            255 - (far * 255 / ground.contrast.max(FAINT)).min(255) as u8
        });
    }
    gray
}

/// How long the run of one color is that each pixel is in.
fn runs(pixels: &[[u8; 4]], w: usize) -> Vec<u8> {
    let mut runs = Vec::with_capacity(pixels.len());
    for row in pixels.chunks_exact(w) {
        for run in row.chunk_by(|a, b| shade(*a) == shade(*b)) {
            let long = run.len().min(u8::MAX.into()) as u8;
            runs.extend(std::iter::repeat_n(long, run.len()));
        }
    }
    runs
}

/// The same from top to bottom.
fn columns(pixels: &[[u8; 4]], w: usize) -> Vec<u8> {
    let mut runs = vec![1_u8; pixels.len()];
    // Count on the way down, and bring the end back up.
    for i in w..pixels.len() {
        if shade(pixels[i]) == shade(pixels[i - w]) {
            runs[i] = runs[i - w].saturating_add(1);
        }
    }
    for i in (w..pixels.len()).rev() {
        if shade(pixels[i]) == shade(pixels[i - w]) {
            runs[i - w] = runs[i];
        }
    }
    runs
}

fn grounds(pixels: &[[u8; 4]], runs: &[u8], w: usize, h: usize) -> Vec<Ground> {
    let mut shades = vec![Shade::default(); SHADES];
    let mut there = vec![];
    let mut grounds = vec![];
    let near = |at: usize, around: usize, end: usize| {
        at.saturating_sub(around) * TILE..((at + around + 1) * TILE).min(end)
    };
    for ty in 0..h.div_ceil(TILE) {
        for tx in 0..w.div_ceil(TILE) {
            let across = near(tx, AROUND.0, w);
            for y in near(ty, AROUND.1, h) {
                let part = y * w + across.start..y * w + across.end;
                for (&pixel, &run) in pixels[part.clone()].iter().zip(&runs[part]) {
                    let key = shade(pixel);
                    let shade = &mut shades[key];
                    if shade.count == 0 {
                        there.push(key);
                    }
                    shade.count += 1;
                    shade.votes += u32::from(run.min(RUN));
                    for (sum, part) in shade.sum.iter_mut().zip(pixel) {
                        *sum += u32::from(part);
                    }
                }
            }
            let most = there.iter().map(|key| shades[*key]);
            let color = most.max_by_key(|s| s.votes).unwrap_or_default().color();
            // One or two pixels are the smooth edge of something.
            let others = there.iter().map(|key| shades[*key]);
            let others = others.filter(|s| s.count > 2);
            let contrast = others.map(|s| apart(s.color(), color)).max();
            grounds.push(Ground {
                color,
                contrast: contrast.unwrap_or(0),
            });
            for key in there.drain(..) {
                shades[key] = Shade::default();
            }
        }
    }
    grounds
}

/// The weights of four neighbors for a pixel between the middle two, after
/// Catmull and Rom.
fn between(at: f32) -> [f32; 4] {
    let (one, two, three) = (at, at * at, at * at * at);
    [
        -0.5 * one + two - 0.5 * three,
        1. - 2.5 * two + 1.5 * three,
        0.5 * one + 2. * two - 1.5 * three,
        -0.5 * two + 0.5 * three,
    ]
}

fn enlarge(gray: &[u8], w: usize) -> Paper {
    let h = gray.len() / w;
    let (wide, high) = (w * TIMES + 2 * EDGE, h * TIMES + 2 * EDGE);
    // Where a new pixel lies: the first of its four neighbors, and how far it
    // is between the middle two.
    let step = |i: usize| {
        let at = (i as f32 + 0.5) / TIMES as f32 - 0.5;
        (at.floor() as isize - 1, between(at - at.floor()))
    };
    let mix = |parts: [u8; 4], by: [f32; 4]| {
        let sum: f32 = parts.iter().zip(by).map(|(p, by)| f32::from(*p) * by).sum();
        sum.clamp(0., 255.) as u8
    };
    let mut rows = vec![255; wide * h];
    for (row, line) in rows.chunks_exact_mut(wide).zip(gray.chunks_exact(w)) {
        for (i, out) in row[EDGE..EDGE + w * TIMES].iter_mut().enumerate() {
            let (first, by) = step(i);
            let at = |n: isize| line[(first + n).clamp(0, w as isize - 1) as usize];
            *out = mix([at(0), at(1), at(2), at(3)], by);
        }
    }
    let mut all = vec![255; wide * high];
    let inner = all[EDGE * wide..].chunks_exact_mut(wide);
    for (i, out) in inner.take(h * TIMES).enumerate() {
        let (first, by) = step(i);
        let line = |n: isize| {
            let y = (first + n).clamp(0, h as isize - 1) as usize;
            &rows[y * wide..][..wide]
        };
        let lines = [line(0), line(1), line(2), line(3)];
        for (x, out) in out.iter_mut().enumerate() {
            *out = mix(lines.map(|line| line[x]), by);
        }
    }
    Paper {
        w: wide,
        h: high,
        gray: all,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// White words on a green button and gray ones in a dark window have to
    /// look like the black ones on white, or Tesseract leaves them out.
    #[test]
    fn letters_are_dark_on_white_whatever_they_stood_on() {
        // Thin strokes, as letters have them, on a ground with room around.
        const W: usize = 96;
        let page = |ink: [u8; 3], ground: [u8; 3]| -> Vec<[u8; 4]> {
            let stroke =
                |x: usize, y: usize| (32..64).contains(&x) && (12..22).contains(&y) && x % 5 < 2;
            let pixel = |i: usize| if stroke(i % W, i / W) { ink } else { ground };
            (0..W * 34)
                .map(pixel)
                .map(|[b, g, r]| [b, g, r, 255])
                .collect()
        };
        let print = flat(&page([0; 3], [255; 3]), W);
        assert!(print.contains(&0) && print.contains(&255));
        for (ink, ground) in [
            ([255; 3], [76, 107, 47]),
            ([150; 3], [36, 34, 31]),
            ([170; 3], [255; 3]),
            // As bright as what it stands on.
            ([60, 60, 230], [80, 150, 40]),
        ] {
            assert!(
                flat(&page(ink, ground), W) == print,
                "{ink:?} on {ground:?}"
            );
        }
        let large = enlarge(&print, W);
        assert_eq!(large.gray.len(), large.w * large.h);
        assert_eq!(large.w, W * TIMES + 2 * EDGE);
    }

    /// A dark edge around a colored button made Tesseract leave out its name.
    #[test]
    fn nothing_but_the_name_of_a_button_is_dark() {
        const W: usize = 160;
        let pixel = |i: usize| {
            let (x, y) = (i % W, i / W);
            let button = (50..115).contains(&x) && (33..63).contains(&y);
            let name = (70..95).contains(&x) && (43..53).contains(&y) && x % 5 < 2;
            let [b, g, r] = if button && !name {
                [76, 107, 47]
            } else {
                [255; 3]
            };
            [b, g, r, 255]
        };
        let pixels: Vec<_> = (0..W * 96).map(pixel).collect();
        let gray = flat(&pixels, W);
        let dark = (0..gray.len()).filter(|i| gray[*i] < 128);
        let (mut left, mut right) = (W, 0);
        for i in dark {
            (left, right) = (left.min(i % W), right.max(i % W));
        }
        assert_eq!((left, right), (70, 91));
    }
}
