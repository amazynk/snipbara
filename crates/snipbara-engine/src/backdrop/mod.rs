//! A background around the finished capture. Export and preview evaluate the
//! same function of the output position, so both show the same colors.
mod wall;

use crate::{
    Original,
    frame::{Area, Frame},
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Deserializer, Serialize};
use std::sync::Arc;
pub use wall::Wall;

type Pixel = [u8; 4];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Fill {
    #[default]
    Colors,
    /// The capture itself, too soft to read.
    Capture,
    /// The picture that comes with the edit.
    Picture,
}

impl Fill {
    // Without the field, older versions can still open the edit.
    fn plain(&self) -> bool {
        *self == Self::Colors
    }
}

/// How round the corners are and how dark the shadow is unless someone says so.
pub const CORNERS: f32 = 1.6;
pub const SHADOW: f32 = 0.6;

/// Older edits only say whether there is one.
#[derive(Deserialize)]
#[serde(untagged)]
enum Amount {
    Switch(bool),
    Value(f32),
}

impl Amount {
    fn or(self, usual: f32) -> f32 {
        match self {
            Self::Switch(on) => f32::from(on) * usual,
            Self::Value(value) => value,
        }
    }
}

fn corners<'de, D: Deserializer<'de>>(from: D) -> std::result::Result<f32, D::Error> {
    Ok(Amount::deserialize(from)?.or(CORNERS))
}

fn shadow<'de, D: Deserializer<'de>>(from: D) -> std::result::Result<f32, D::Error> {
    Ok(Amount::deserialize(from)?.or(SHADOW))
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Backdrop {
    #[serde(default, skip_serializing_if = "Fill::plain")]
    pub fill: Fill,
    /// RGBA in the top left and bottom right corner.
    pub colors: [u32; 2],
    /// Space around the picture, in percent of its mean side.
    pub padding: f32,
    /// Radius of the corners, in the same measure.
    #[serde(alias = "rounded", deserialize_with = "corners")]
    pub corners: f32,
    /// From nothing to the darkest and widest at 1.
    #[serde(deserialize_with = "shadow")]
    pub shadow: f32,
    /// Width to height of the output. Nothing follows the picture.
    pub ratio: Option<(u8, u8)>,
}

/// Where a picture sits in the output.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placement {
    pub w: u32,
    pub h: u32,
    pub picture: Area,
}

/// Mean side, on which every measure depends. A long page or a thin strip
/// counts as if it were twice as long as wide.
fn side(crop: Area) -> f32 {
    let (long, short) = (crop.w.max(crop.h), crop.w.min(crop.h));
    (short + long.min(2 * short)) as f32 / 2.
}

impl Backdrop {
    pub(crate) fn valid(&self) -> bool {
        (0. ..=50.).contains(&self.padding)
            && (0. ..=50.).contains(&self.corners)
            && (0. ..=1.).contains(&self.shadow)
            && self.ratio.is_none_or(|(w, h)| w > 0 && h > 0)
    }

    /// One line of text, to use it again another time.
    pub fn line(&self) -> Result<String> {
        Ok(serde_json::to_string(self)?)
    }

    pub fn read(line: &str) -> Option<Self> {
        let read: Self = serde_json::from_str(line).ok()?;
        read.valid().then_some(read)
    }

    pub fn place(&self, crop: Area) -> Placement {
        let pad = (side(crop) / 100. * self.padding).round() as u32;
        let (mut w, mut h) = (crop.w + 2 * pad, crop.h + 2 * pad);
        if let Some((a, b)) = self.ratio {
            let (a, b) = (u64::from(a), u64::from(b));
            let wide = (u64::from(h) * a).div_ceil(b) as u32;
            let high = (u64::from(w) * b).div_ceil(a) as u32;
            (w, h) = if wide > w { (wide, h) } else { (w, high) };
        }
        // Video needs even sides.
        let (w, h) = (w.next_multiple_of(2), h.next_multiple_of(2));
        Placement {
            w,
            h,
            picture: Area {
                x: (w - crop.w) / 2,
                y: (h - crop.h) / 2,
                w: crop.w,
                h: crop.h,
            },
        }
    }

    /// Corner radius of the picture. A window keeps its own shape.
    pub fn radius(&self, crop: Area, window: bool) -> f32 {
        if window {
            return 0.;
        }
        (side(crop) / 100. * self.corners).min(crop.w.min(crop.h) as f32 / 2.)
    }

    fn blur(&self, crop: Area) -> f32 {
        side(crop) * 0.047 * self.shadow
    }

    /// What casts the shadow and what lies behind it. Can read the whole
    /// picture, so keep the result. `covered` stays out of a soft copy.
    pub fn ground(
        &self,
        crop: Area,
        source: &Original,
        covered: &[Area],
        wall: Option<&Wall>,
    ) -> Ground {
        let source = source.uncovered();
        let shape = if source.translucent && self.shadow > 0. {
            Shape::Mask(Mask::new(source, crop, self.blur(crop)))
        } else {
            Shape::Corners(self.radius(crop, source.translucent))
        };
        let picture = match self.fill {
            Fill::Colors => None,
            Fill::Capture => Some(wall::soften(source, crop, covered)),
            Fill::Picture => wall.map(|w| w.frame().clone()),
        };
        Ground { shape, picture }
    }

    /// The visible part of the background at the size it has on screen.
    /// `scale` is screen pixels per output pixel and `window` the part of the
    /// scaled output to draw.
    pub fn view(&self, crop: Area, ground: &Ground, scale: f32, window: Area) -> Result<Frame> {
        let paint = Paint::new(self, crop, &ground.shape);
        let behind = ground.picture.as_ref().map(|picture| {
            // Cover the whole output from the middle.
            let place = self.place(crop);
            let (w, h) = (f64::from(place.w), f64::from(place.h));
            let (across, down) = (f64::from(picture.w), f64::from(picture.h));
            let fit = (across / w).min(down / h);
            let by = fit / f64::from(scale);
            picture.sample(
                [
                    (across - w * fit) / 2. + f64::from(window.x) * by,
                    (down - h * fit) / 2. + f64::from(window.y) * by,
                    f64::from(window.w) * by,
                    f64::from(window.h) * by,
                ],
                window.w,
                window.h,
            )
        });
        let mut pixels = vec![0; window.w as usize * window.h as usize * 4];
        let behind = behind.as_ref().map(|f| f.pixels.as_chunks::<4>().0);
        paint.fill(&mut pixels, window.w as usize, behind, |x, y| {
            (
                (window.x as f32 + x as f32 + 0.5) / scale,
                (window.y as f32 + y as f32 + 0.5) / scale,
            )
        });
        Frame::from_bgra(window.w, window.h, pixels)
    }
}

/// What a background needs to know about the capture in front of it.
pub struct Ground {
    shape: Shape,
    picture: Option<Frame>,
}

enum Shape {
    /// A rectangle with corners of this radius.
    Corners(f32),
    /// A window, or several pictures with space between them.
    Mask(Mask),
}

/// Soft copy of the alpha channel with some room around it.
struct Mask {
    cell: f32,
    margin: f32,
    size: (usize, usize),
    values: Vec<f32>,
}

impl Mask {
    fn new(source: &Frame, crop: Area, blur: f32) -> Self {
        let cell = (blur / 6.).max(1.);
        let margin = (blur * 1.7 / cell).ceil() * cell;
        let count = |length: u32| ((length as f32 + 2. * margin) / cell).ceil() as usize + 1;
        let (w, h) = (count(crop.w), count(crop.h));
        let mut sums = vec![(0f32, 0f32); w * h];
        // Large cells don't need every pixel.
        let step = (cell / 3.).max(1.) as usize;
        let pixels = source.pixels.as_chunks::<4>().0;
        for y in (0..crop.h as usize).step_by(step) {
            let row = ((y as f32 + margin) / cell) as usize * w;
            let from = (crop.y as usize + y) * source.w as usize + crop.x as usize;
            for x in (0..crop.w as usize).step_by(step) {
                let sum = &mut sums[row + ((x as f32 + margin) / cell) as usize];
                sum.0 += f32::from(pixels[from + x][3]);
                sum.1 += 255.;
            }
        }
        let mut values: Vec<f32> = sums
            .iter()
            .map(|&(sum, all)| if all > 0. { sum / all } else { 0. })
            .collect();
        // Three box filters are close to a round, natural shadow.
        for _ in 0..3 {
            for (stride, line, length, lines) in [(1, w, w, h), (w, 1, h, w)] {
                let source = values.clone();
                for i in 0..lines {
                    for j in 0..length {
                        let sum: f32 = (j.saturating_sub(2)..(j + 3).min(length))
                            .map(|k| source[i * line + k * stride])
                            .sum();
                        values[i * line + j * stride] = sum / 5.;
                    }
                }
            }
        }
        Self {
            cell,
            margin,
            size: (w, h),
            values,
        }
    }

    /// Position relative to the picture.
    fn at(&self, x: f32, y: f32) -> f32 {
        let place = |v: f32| ((v + self.margin) / self.cell - 0.5).max(0.);
        let (x, y) = (place(x), place(y));
        let (column, row) = (x as usize, y as usize);
        if column + 1 >= self.size.0 || row + 1 >= self.size.1 {
            return 0.;
        }
        let (u, v) = (x.fract(), y.fract());
        let i = row * self.size.0 + column;
        let mix = |i: usize| self.values[i] * (1. - u) + self.values[i + 1] * u;
        mix(i) * (1. - v) + mix(i + self.size.0) * v
    }
}

struct Paint<'a> {
    size: (f32, f32),
    colors: [[f32; 3]; 2],
    middle: (f32, f32),
    half: (f32, f32),
    shape: &'a Shape,
    blur: f32,
    dark: f32,
}

impl<'a> Paint<'a> {
    fn new(b: &Backdrop, crop: Area, shape: &'a Shape) -> Self {
        let place = b.place(crop);
        let p = place.picture;
        let (w, h) = (p.w as f32, p.h as f32);
        Self {
            size: (place.w as f32, place.h as f32),
            colors: b.colors.map(|c| {
                let [r, g, b, _] = c.to_be_bytes().map(f32::from);
                [b, g, r]
            }),
            middle: (p.x as f32 + w / 2., p.y as f32 + h / 2.),
            half: (w / 2., h / 2.),
            shape,
            blur: b.blur(crop),
            dark: 0.18 + 0.4 * b.shadow,
        }
    }

    /// Color of the background at an output position. `behind` replaces the
    /// gradient.
    fn at(&self, (x, y): (f32, f32), noise: f32, behind: Option<Pixel>) -> Pixel {
        let t = (x / self.size.0 + y / self.size.1) / 2.;
        let mut light = 1.;
        if self.blur > 0. {
            // The light comes from above.
            let (x, y) = (x - self.middle.0, y - self.middle.1 - self.blur * 0.35);
            let s = match self.shape {
                Shape::Corners(corner) => {
                    let (dx, dy) = (
                        x.abs() - self.half.0 + corner,
                        y.abs() - self.half.1 + corner,
                    );
                    let d = dx.max(0.).hypot(dy.max(0.)) + dx.max(dy).min(0.) - corner;
                    let s = ((self.blur - d) / (2. * self.blur)).clamp(0., 1.);
                    s * s * (3. - 2. * s)
                }
                Shape::Mask(mask) => mask.at(x + self.half.0, y + self.half.1),
            };
            light -= self.dark * s;
        }
        let [a, b] = &self.colors;
        let mix = |i: usize| {
            let color = behind.map_or(a[i] + (b[i] - a[i]) * t, |px| f32::from(px[i]));
            (color * light + noise + 0.5) as u8
        };
        [mix(0), mix(1), mix(2), 255]
    }

    /// Paint rows in parallel. `at` maps a pixel to its output position.
    fn fill(
        &self,
        pixels: &mut [u8],
        width: usize,
        behind: Option<&[Pixel]>,
        at: impl Fn(usize, usize) -> (f32, f32) + Sync,
    ) {
        let rows = pixels.len() / 4 / width.max(1);
        let workers = std::thread::available_parallelism().map_or(1, |n| n.get().min(8));
        let band = rows.div_ceil(workers).max(1);
        std::thread::scope(|scope| {
            for (i, part) in pixels.chunks_mut(band * width.max(1) * 4).enumerate() {
                let at = &at;
                scope.spawn(move || {
                    for (n, px) in part.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                        let (x, y) = (n % width, i * band + n / width);
                        // Large, soft gradients would show steps without it.
                        let noise = (52.982_918
                            * (0.067_110_56 * x as f32 + 0.005_837_15 * y as f32).fract())
                        .fract()
                            - 0.5;
                        let behind = behind.map(|b| b[i * band * width + n]);
                        *px = self.at(at(x, y), noise, behind);
                    }
                });
            }
        });
    }
}

/// A background painted once and used for every picture of a clip.
pub(crate) struct Stage {
    canvas: Frame,
    place: Placement,
    radius: f32,
}

impl Stage {
    pub fn new(
        backdrop: &Backdrop,
        crop: Area,
        source: &Original,
        covered: &[Area],
        wall: Option<&Wall>,
    ) -> Result<Self> {
        ensure!(backdrop.valid(), "Invalid background");
        let place = backdrop.place(crop);
        let radius = backdrop.radius(crop, source.uncovered().translucent);
        let ground = backdrop.ground(crop, source, covered, wall);
        let canvas = backdrop.view(crop, &ground, 1., Area::full(place.w, place.h))?;
        Ok(Self {
            canvas,
            place,
            radius,
        })
    }

    /// Lay a finished picture on the background.
    pub fn compose(&self, picture: &Frame) -> Frame {
        let mut frame = self.canvas.clone();
        let p = self.place.picture;
        let (width, corner) = (p.w as usize, self.radius.ceil() as u32);
        let out = Arc::make_mut(&mut frame.pixels).as_chunks_mut::<4>().0;
        let source = picture.pixels.as_chunks::<4>().0;
        let over = |dst: &mut Pixel, src: &Pixel, cover: f32| {
            let alpha = if picture.translucent {
                f32::from(src[3]) / 255.
            } else {
                1.
            };
            // The source is premultiplied.
            for (d, s) in dst.iter_mut().zip(src).take(3) {
                *d = (f32::from(*s) * cover + f32::from(*d) * (1. - alpha * cover) + 0.5) as u8;
            }
        };
        for y in 0..p.h {
            let from = &source[y as usize * width..][..width];
            let start = (p.y + y) as usize * self.place.w as usize + p.x as usize;
            let to = &mut out[start..start + width];
            if picture.translucent {
                for (dst, src) in to.iter_mut().zip(from) {
                    over(dst, src, 1.);
                }
                continue;
            }
            let edge = y.min(p.h - 1 - y);
            if edge >= corner {
                to.copy_from_slice(from);
                for px in to {
                    px[3] = 255;
                }
                continue;
            }
            let dy = self.radius - edge as f32 - 0.5;
            for (x, (dst, src)) in to.iter_mut().zip(from).enumerate() {
                let dx = self.radius - x.min(width - 1 - x) as f32 - 0.5;
                let cover = if dx > 0. && dy > 0. {
                    (self.radius - dx.hypot(dy) + 0.5).clamp(0., 1.)
                } else {
                    1.
                };
                over(dst, src, cover);
            }
        }
        frame
    }
}
