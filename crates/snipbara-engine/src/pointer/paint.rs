//! Take the recorded pointer out of a picture and draw it again.
use super::{Look, Pixel, Track, runs};
use crate::frame::{Area, Frame};

const RING: [f32; 3] = [61., 200., 255.];

/// Everything to change around the pointer at one moment.
#[derive(Clone, PartialEq)]
pub(crate) struct Cursor {
    clean: Option<Patch>,
    ring: Option<Ring>,
    sprite: Option<Patch>,
}

#[derive(Clone)]
struct Patch {
    x: i32,
    y: i32,
    image: Frame,
}
impl PartialEq for Patch {
    fn eq(&self, other: &Self) -> bool {
        (self.x, self.y, self.image.rect()) == (other.x, other.y, other.image.rect())
            && self.image.bgra() == other.image.bgra()
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Ring {
    at: (f32, f32),
    radius: f32,
    strength: f32,
}

impl Track {
    /// Nothing if the pointer has to stay as it was recorded.
    pub(crate) fn cursor(&self, look: Look, tick: u64) -> Option<Cursor> {
        let now = self.moment(tick).filter(|m| m.known)?;
        let count = now.under.w as usize * now.under.h as usize;
        let clean = if count > 0 {
            let pixels = runs(&self.bytes[now.data.clone()], count, false).ok()?;
            Some(Patch {
                x: now.under.x as i32,
                y: now.under.y as i32,
                image: Frame::from_bgra(now.under.w, now.under.h, pixels.into_flattened()).ok()?,
            })
        } else {
            None
        };
        let shape = now.shape.map(|i| &self.shapes[usize::from(i)]);
        let at = self.place(look, tick, now);
        let sprite = shape.filter(|_| look.size > 0).map(|shape| {
            let by = f32::from(look.size) / 100.;
            let side = |v: f32| (v * by).round().max(1.) as u32;
            let image = scaled(&shape.image, side(shape.size.0), side(shape.size.1));
            Patch {
                x: (at.0 - shape.hot.0 * by).round() as i32,
                y: (at.1 - shape.hot.1 * by).round() as i32,
                image,
            }
        });
        Some(Cursor {
            clean,
            ring: look.clicks.then(|| self.ring(tick, at, look)).flatten(),
            sprite,
        })
    }

    fn ring(&self, tick: u64, at: (f32, f32), look: Look) -> Option<Ring> {
        let fade = self.fade() as f32;
        let click = self
            .clicks
            .iter()
            .rfind(|c| c.from <= tick && tick < c.until.saturating_add(self.fade()))?;
        // Measured against the pointer, so it suits every display scale.
        let unit = self.shapes.first()?.size.1 * f32::from(look.size.max(100)) / 100.;
        let grown = ((tick - click.from + 1) as f32 / (fade * 0.4)).min(1.);
        let gone = tick.saturating_sub(click.until) as f32 / fade;
        let held = tick < click.until;
        Some(Ring {
            at: if held { at } else { click.end },
            radius: unit * (0.35 + 0.25 * grown + if held { 0. } else { 0.3 * gone }),
            strength: 0.55 * (1. - gone),
        })
    }
}

/// Smaller by area, larger by blending between neighbors.
fn scaled(image: &Frame, w: u32, h: u32) -> Frame {
    if w <= image.w && h <= image.h {
        return image.resize(w, h);
    }
    let pixels = image.bgra().as_chunks::<4>().0;
    let place = |i: u32, from: u32, to: u32| {
        let at = ((i as f32 + 0.5) * from as f32 / to as f32 - 0.5).clamp(0., (from - 1) as f32);
        (
            at as usize,
            (at as usize + 1).min(from as usize - 1),
            at.fract(),
        )
    };
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        let (top, bottom, v) = place(y, image.h, h);
        for x in 0..w {
            let (left, right, u) = place(x, image.w, w);
            let at = |x: usize, y: usize| pixels[y * image.w as usize + x].map(f32::from);
            let (a, b, c, d) = (
                at(left, top),
                at(right, top),
                at(left, bottom),
                at(right, bottom),
            );
            for i in 0..4 {
                let high = a[i] + (b[i] - a[i]) * u;
                let low = c[i] + (d[i] - c[i]) * u;
                out.push((high + (low - high) * v + 0.5) as u8);
            }
        }
    }
    Frame {
        w,
        h,
        translucent: true,
        pixels: out.into(),
    }
}

/// The part of an image that falls into an area, as rows of both.
fn rows(
    patch: &Patch,
    area: Area,
) -> impl Iterator<Item = (std::ops::Range<usize>, std::ops::Range<usize>)> + use<> {
    let (w, h) = (patch.image.w as i32, patch.image.h as i32);
    let (x, y) = (patch.x - area.x as i32, patch.y - area.y as i32);
    let (left, right) = (x.max(0), (x + w).min(area.w as i32));
    let (top, bottom) = (y.max(0), (y + h).min(area.h as i32));
    let width = area.w as i32;
    (top..bottom.max(top))
        .filter(move |_| right > left)
        .map(move |row| {
            let to = row * width;
            let from = (row - y) * w - x;
            (
                (to + left) as usize..(to + right) as usize,
                (from + left) as usize..(from + right) as usize,
            )
        })
}

impl Cursor {
    pub fn paint(&self, area: Area, pixels: &mut [Pixel]) {
        if let Some(clean) = &self.clean {
            let source = clean.image.bgra().as_chunks::<4>().0;
            for (to, from) in rows(clean, area) {
                for (d, s) in pixels[to].iter_mut().zip(&source[from]) {
                    d[..3].copy_from_slice(&s[..3]);
                }
            }
        }
        if let Some(ring) = self.ring {
            ring.paint(area, pixels);
        }
        if let Some(sprite) = &self.sprite {
            let source = sprite.image.bgra().as_chunks::<4>().0;
            for (to, from) in rows(sprite, area) {
                for (d, s) in pixels[to].iter_mut().zip(&source[from]) {
                    let keep = 255 - u32::from(s[3]);
                    for (d, s) in d.iter_mut().zip(s) {
                        *d = (u32::from(*s) + (u32::from(*d) * keep + 127) / 255).min(255) as u8;
                    }
                }
            }
        }
    }

    /// Where this can differ from the recorded picture.
    pub fn areas(&self, full: Area) -> impl Iterator<Item = Area> {
        let patch = |p: &Patch| {
            [
                p.x as f32,
                p.y as f32,
                (p.x + p.image.w as i32) as f32,
                (p.y + p.image.h as i32) as f32,
            ]
        };
        let ring = self.ring.map(|r| {
            let by = r.radius + 1.;
            [r.at.0 - by, r.at.1 - by, r.at.0 + by, r.at.1 + by]
        });
        [
            self.clean.as_ref().map(patch),
            ring,
            self.sprite.as_ref().map(patch),
        ]
        .into_iter()
        .flatten()
        .filter_map(move |[l, t, r, b]| {
            let (x, y) = (l.floor().max(0.) as u32, t.floor().max(0.) as u32);
            let right = r.ceil().clamp(0., full.w as f32) as u32;
            let bottom = b.ceil().clamp(0., full.h as f32) as u32;
            (right > x && bottom > y).then(|| Area {
                x,
                y,
                w: right - x,
                h: bottom - y,
            })
        })
    }

    /// For a smaller copy of the picture.
    pub fn scaled(mut self, by: (f32, f32)) -> Self {
        for patch in [&mut self.clean, &mut self.sprite].into_iter().flatten() {
            let edge = |v: i32, by: f32| v as f32 * by;
            let (x, y) = (edge(patch.x, by.0).floor(), edge(patch.y, by.1).floor());
            let right = edge(patch.x + patch.image.w as i32, by.0).ceil();
            let bottom = edge(patch.y + patch.image.h as i32, by.1).ceil();
            patch.image = scaled(&patch.image, (right - x) as u32, (bottom - y) as u32);
            (patch.x, patch.y) = (x as i32, y as i32);
        }
        if let Some(ring) = &mut self.ring {
            ring.at = (ring.at.0 * by.0, ring.at.1 * by.1);
            ring.radius *= by.0;
        }
        self
    }
}

impl Ring {
    fn paint(self, area: Area, pixels: &mut [Pixel]) {
        let (cx, cy) = (self.at.0 - area.x as f32, self.at.1 - area.y as f32);
        let reach = self.radius + 1.;
        let span = |mid: f32, size: u32| {
            let from = (mid - reach).floor().clamp(0., size as f32) as usize;
            from..(mid + reach).ceil().clamp(0., size as f32) as usize
        };
        let rim = (self.radius * 0.09).max(1.);
        for y in span(cy, area.h) {
            for x in span(cx, area.w) {
                let d = (x as f32 + 0.5 - cx).hypot(y as f32 + 0.5 - cy) - self.radius;
                let inside = (0.5 - d).clamp(0., 1.);
                let edge = inside * (d + rim + 0.5).clamp(0., 1.);
                let a = (inside * 0.6 + edge * 0.4) * self.strength;
                if a > 0. {
                    let px = &mut pixels[y * area.w as usize + x];
                    for (d, c) in px.iter_mut().zip(RING) {
                        *d = (f32::from(*d) + (c - f32::from(*d)) * a + 0.5) as u8;
                    }
                }
            }
        }
    }
}
