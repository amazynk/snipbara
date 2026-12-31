//! How the webcam looks in the finished picture.
use crate::{Original, frame::Frame};
use std::{ops::RangeInclusive, sync::Arc};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Shape {
    Circle,
    Square,
    /// Everything the camera sees.
    Wide,
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Face {
    pub shape: Shape,
    /// Height in percent of the shorter side of the crop.
    pub size: u8,
    /// Its center, as a part of the crop.
    pub at: (f32, f32),
    pub mirrored: bool,
}

impl Default for Face {
    fn default() -> Self {
        Self {
            shape: Shape::Circle,
            size: 26,
            at: (0., 1.),
            mirrored: false,
        }
    }
}

/// The finished camera picture and where its top left corner goes.
pub struct Bubble {
    pub x: i32,
    pub y: i32,
    /// Includes the shadow around it.
    pub frame: Frame,
}

impl Face {
    pub const SIZE: RangeInclusive<u8> = 8..=90;

    pub(crate) fn valid(&self) -> bool {
        Self::SIZE.contains(&self.size)
            && [self.at.0, self.at.1]
                .iter()
                .all(|v| (0. ..=1.).contains(v))
    }

    /// Left, top, width and height in a crop of this size. It stays inside
    /// with a little space around it.
    pub fn place(&self, (w, h): (f64, f64), lens: (u32, u32)) -> [f64; 4] {
        let short = w.min(h);
        let aspect = match self.shape {
            Shape::Wide => f64::from(lens.0) / f64::from(lens.1.max(1)),
            _ => 1.,
        };
        let gap = short * 0.04;
        let high = (short * f64::from(self.size) / 100.)
            .min(h - 2. * gap)
            .min((w - 2. * gap) / aspect);
        let wide = high * aspect;
        let edge = |at: f32, size: f64, all: f64| {
            (f64::from(at) * all - size / 2.).clamp(gap, (all - gap - size).max(gap))
        };
        [
            edge(self.at.0, wide, w),
            edge(self.at.1, high, h),
            wide,
            high,
        ]
    }

    /// Cut the camera picture into shape for a crop shown at this size.
    pub fn bubble(&self, camera: &Original, (w, h): (u32, u32)) -> Bubble {
        let camera = camera.uncovered();
        let lens = (camera.w, camera.h);
        let [x, y, wide, high] = self.place((w.into(), h.into()), lens);
        let (wide, high) = (wide.round().max(2.), high.round().max(2.));
        let (cw, ch) = (f64::from(camera.w), f64::from(camera.h));
        // Fill the shape and cut off what doesn't fit.
        let scale = (cw / wide).min(ch / high);
        let (vw, vh) = (wide * scale, high * scale);
        let view = [(cw - vw) / 2., (ch - vh) / 2., vw, vh];
        let picture = camera.sample(view, wide as u32, high as u32);
        let source = picture.bgra().as_chunks::<4>().0;

        let radius = high as f32
            * match self.shape {
                Shape::Circle => 0.5,
                Shape::Square => 0.18,
                Shape::Wide => 0.1,
            };
        let pad = (high * 0.07).ceil() as i32;
        let (iw, ih) = (wide as i32, high as i32);
        let (ow, oh) = (iw + 2 * pad, ih + 2 * pad);
        let mut out = vec![0; ow as usize * oh as usize * 4];
        let edge = |x: f32, y: f32| {
            let dx = (x - iw as f32 / 2.).abs() - iw as f32 / 2. + radius;
            let dy = (y - ih as f32 / 2.).abs() - ih as f32 / 2. + radius;
            dx.max(0.).hypot(dy.max(0.)) + dx.max(dy).min(0.) - radius
        };
        let rows = out.as_chunks_mut::<4>().0.chunks_mut(ow as usize);
        for (iy, row) in (-pad..).zip(rows) {
            let fy = iy as f32 + 0.5;
            let line = (0..ih)
                .contains(&iy)
                .then(|| &source[(iy * iw) as usize..][..iw as usize]);
            // Most of a row lies well inside the shape and needs no math.
            let inside = line.and_then(|_| {
                let left = (0..iw / 2).find(|&x| edge(x as f32 + 0.5, fy) <= -0.5)?;
                Some(left..iw - left)
            });
            let inside = inside.unwrap_or(0..0);
            if let Some(line) = line {
                let to = (inside.start + pad) as usize..(inside.end + pad) as usize;
                let span = inside.start as usize..inside.end as usize;
                // Both ends are the same distance from the middle.
                row[to.clone()].copy_from_slice(&line[span]);
                if self.mirrored {
                    row[to.clone()].reverse();
                }
                row[to].iter_mut().for_each(|px| px[3] = 255);
            }
            for ix in (-pad..inside.start).chain(inside.end.max(-pad)..iw + pad) {
                let px = &mut row[(ix + pad) as usize];
                let fx = ix as f32 + 0.5;
                let cover = (0.5 - edge(fx, fy)).clamp(0., 1.);
                let mut dark = 0.;
                if cover < 1. {
                    let away = edge(fx, fy - pad as f32 * 0.25).max(0.) / (pad as f32 * 0.75);
                    dark = 0.34 * (1. - away).clamp(0., 1.).powi(2) * (1. - cover);
                }
                if let Some(line) = line.filter(|_| (0..iw).contains(&ix)) {
                    let color = line[if self.mirrored { iw - 1 - ix } else { ix } as usize];
                    for (to, from) in px.iter_mut().zip(color).take(3) {
                        *to = (f32::from(from) * cover + 0.5) as u8;
                    }
                }
                px[3] = ((cover + dark) * 255. + 0.5) as u8;
            }
        }
        Bubble {
            x: x.round() as i32 - pad,
            y: y.round() as i32 - pad,
            frame: Frame {
                w: ow as u32,
                h: oh as u32,
                translucent: true,
                pixels: out.into(),
            },
        }
    }
}

impl Bubble {
    /// Lay it over a finished crop.
    pub(crate) fn blend(&self, picture: &mut Frame) {
        let (w, h) = (picture.w as i32, picture.h as i32);
        let (bw, bh) = (self.frame.w as i32, self.frame.h as i32);
        let source = self.frame.bgra().as_chunks::<4>().0;
        let out = Arc::make_mut(&mut picture.pixels).as_chunks_mut::<4>().0;
        let (left, right) = (self.x.max(0), (self.x + bw).min(w));
        if left >= right {
            return;
        }
        for y in self.y.max(0)..(self.y + bh).min(h) {
            let row = ((y - self.y) * bw - self.x) as isize;
            let from = &source[(row + left as isize) as usize..(row + right as isize) as usize];
            let to = &mut out[(y * w + left) as usize..(y * w + right) as usize];
            for (dst, src) in to.iter_mut().zip(from) {
                let rest = 255 - u32::from(src[3]);
                for (d, s) in dst.iter_mut().zip(src) {
                    *d = (u32::from(*s) + (u32::from(*d) * rest + 127) / 255).min(255) as u8;
                }
            }
        }
    }
}
