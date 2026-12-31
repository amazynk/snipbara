//! Paint finished pixels for any part of a picture. A pixel gets the same
//! value whichever part is requested, so the preview can repaint only what
//! changed and still match the export.
use super::{Field, Kind, Markup, Point, Typeset, contrast, luma, pixels};
use crate::{
    frame::{Area, Frame},
    pointer::Cursor,
};

type Pixel = [u8; 4];
const TILE: u32 = 32;
/// How much larger things look under a magnifier.
const ZOOM: f32 = 2.;

/// Everything to paint at one moment.
pub(crate) struct Scene {
    cursor: Option<Cursor>,
    /// Pictures and what hides something, in their order. They change what all
    /// the other marks work on.
    layers: Vec<Markup>,
    marks: Vec<Markup>,
    crop: Area,
    full: Area,
}

impl Scene {
    pub fn new(
        marks: &[Markup],
        cursor: Option<Cursor>,
        tick: u64,
        crop: Area,
        full: Area,
    ) -> Self {
        let (layers, marks) = marks
            .iter()
            .filter(|m| m.active(tick))
            .map(|m| m.at(tick))
            .partition(|m| m.kind.hides() || m.kind == Kind::Picture);
        Self {
            cursor,
            layers,
            marks,
            crop,
            full,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.cursor.is_none() && self.layers.is_empty() && self.marks.is_empty()
    }
}

fn overlap(a: Area, b: Area) -> Option<Area> {
    let (x, y) = (a.x.max(b.x), a.y.max(b.y));
    let right = (a.x + a.w).min(b.x + b.w);
    let bottom = (a.y + a.h).min(b.y + b.h);
    (right > x && bottom > y).then(|| Area {
        x,
        y,
        w: right - x,
        h: bottom - y,
    })
}

fn holds(outer: Area, inner: Area) -> bool {
    overlap(outer, inner) == Some(inner)
}

struct Target<'a> {
    area: Area,
    pixels: &'a mut [Pixel],
}

fn over(dst: &mut Pixel, color: [f32; 3], a: f32) {
    // Drawings also show where a window is see-through.
    dst[3] += ((255. - f32::from(dst[3])) * a + 0.5) as u8;
    for (d, c) in dst.iter_mut().zip(color) {
        *d = (f32::from(*d) + (c - f32::from(*d)) * a + 0.5) as u8;
    }
}

fn bgr(color: u32) -> [f32; 3] {
    let [r, g, b, _] = color.to_be_bytes().map(f32::from);
    [b, g, r]
}

/// Coverage of a sharp edge, antialiased over one pixel.
fn sharp(d: f32) -> f32 {
    (0.5 - d).clamp(0., 1.)
}

impl Target<'_> {
    fn copy(&mut self, from: Area, data: &[Pixel]) {
        let Some(part) = overlap(from, self.area) else {
            return;
        };
        let width = part.w as usize;
        for y in part.y..part.y + part.h {
            let at = |a: Area| ((y - a.y) * a.w + part.x - a.x) as usize;
            let (dst, src) = (at(self.area), at(from));
            self.pixels[dst..dst + width].copy_from_slice(&data[src..src + width]);
        }
    }

    fn soften(&mut self, region: Area, soft: &Soft) {
        let Some(part) = overlap(region, self.area) else {
            return;
        };
        let columns: Vec<_> = (part.x - region.x..part.x - region.x + part.w)
            .map(|x| soft.place(x, soft.w))
            .collect();
        for y in part.y..part.y + part.h {
            let (top, bottom, v) = soft.place(y - region.y, soft.h);
            let (top, bottom) = (
                &soft.pixels[top * soft.w..],
                &soft.pixels[bottom * soft.w..],
            );
            let start = ((y - self.area.y) * self.area.w + part.x - self.area.x) as usize;
            for (px, &(left, right, u)) in self.pixels[start..].iter_mut().zip(&columns) {
                *px = std::array::from_fn(|i| {
                    let mix = |row: &[Pixel]| {
                        u32::from(row[left][i]) * (256 - u) + u32::from(row[right][i]) * u
                    };
                    ((mix(top) * (256 - v) + mix(bottom) * v + 32768) >> 16) as u8
                });
            }
        }
    }

    /// `edge` turns a distance into coverage. It must be zero beyond `reach`
    /// outside the shape and one deeper than `depth` inside it.
    fn cover(
        &mut self,
        field: &Field,
        offset: f32,
        (reach, depth): (f32, f32),
        edge: impl Fn(f32) -> f32,
        put: impl Fn(&mut Pixel, f32),
    ) {
        let [l, t, r, b] = field.bounds();
        let bounds = [l - reach, t - reach + offset, r + reach, b + reach + offset];
        let Some(part) = pixels(bounds, self.area) else {
            return;
        };
        let half = TILE as f32 / 2.;
        let diagonal = half * std::f32::consts::SQRT_2 + 0.01;
        for top in (part.y..part.y + part.h).step_by(TILE as usize) {
            for left in (part.x..part.x + part.w).step_by(TILE as usize) {
                let mid = (left as f32 + half, top as f32 + half - offset);
                let near = field.bound(mid);
                if near - diagonal > reach {
                    continue;
                }
                let solid = near + diagonal < -depth;
                let local = (!solid)
                    .then(|| field.near(mid, reach + diagonal))
                    .flatten();
                let right = (left + TILE).min(part.x + part.w);
                for y in top..(top + TILE).min(part.y + part.h) {
                    let row = ((y - self.area.y) * self.area.w) as usize;
                    let span =
                        row + (left - self.area.x) as usize..row + (right - self.area.x) as usize;
                    for (x, px) in (left..).zip(&mut self.pixels[span]) {
                        let a = if solid {
                            1.
                        } else {
                            let p = (x as f32 + 0.5, y as f32 + 0.5 - offset);
                            edge(match &local {
                                Some(runs) => {
                                    runs.iter().map(|f| f.distance(p)).fold(f32::MAX, f32::min)
                                }
                                None => field.distance(p),
                            })
                        };
                        if a > 0. {
                            put(px, a);
                        }
                    }
                }
            }
        }
    }

    fn fill(&mut self, field: &Field, color: u32) {
        let color = bgr(color);
        self.cover(field, 0., (0.5, 0.5), sharp, |px, a| over(px, color, a));
    }

    /// Lift a drawing off busy backgrounds.
    fn shadow(&mut self, field: &Field, size: f32) {
        let soft = size * 1.2;
        let edge = |d: f32| {
            let t = (0.5 - d / (2. * soft)).clamp(0., 1.);
            t * t * (3. - 2. * t)
        };
        self.cover(field, size * 0.3, (soft, soft), edge, |px, a| {
            over(px, [0.; 3], a * 0.38);
        });
    }

    fn sprite(&mut self, text: &Typeset, at: Point) {
        let x = at.0.round() as i64 - i64::from(text.pad);
        let y = at.1.round() as i64 - i64::from(text.pad);
        let (left, top) = (i64::from(self.area.x), i64::from(self.area.y));
        let columns = x.max(left)..(x + i64::from(text.w)).min(left + i64::from(self.area.w));
        let data = text.pixels.as_chunks::<4>().0;
        for row in y.max(top)..(y + i64::from(text.h)).min(top + i64::from(self.area.h)) {
            for column in columns.clone() {
                let src = data[((row - y) * i64::from(text.w) + column - x) as usize];
                if src[3] > 0 {
                    let k = (row - top) * i64::from(self.area.w) + column - left;
                    let keep = 255 - u32::from(src[3]);
                    for (d, s) in self.pixels[k as usize].iter_mut().zip(src) {
                        *d = (u32::from(s) + (u32::from(*d) * keep + 127) / 255).min(255) as u8;
                    }
                }
            }
        }
    }

    fn black_out(&mut self, mark: &Markup, full: Area) {
        let mask = pixels(mark.outline(), full);
        let Some(part) = mask.and_then(|m| overlap(m, self.area)) else {
            return;
        };
        for y in part.y - self.area.y..part.y - self.area.y + part.h {
            let row = y as usize * self.area.w as usize + (part.x - self.area.x) as usize;
            self.pixels[row..row + part.w as usize].fill([0, 0, 0, 255]);
        }
    }

    fn lay(&mut self, mark: &Markup) {
        let field = mark.field();
        let Some(picture) = mark.fitted() else {
            return;
        };
        self.shadow(&field, mark.size * 1.6);
        let Some(part) = pixels(field.bounds(), self.area) else {
            return;
        };
        let (left, top, ..) = mark.seat();
        let source = picture.pixels.as_chunks::<4>().0;
        for y in part.y..part.y + part.h {
            let from = (y as f32 - top) as usize * picture.w as usize;
            let row = ((y - self.area.y) * self.area.w) as usize;
            for x in part.x..part.x + part.w {
                let a = sharp(field.distance((x as f32 + 0.5, y as f32 + 0.5)));
                let src = source[from + (x as f32 - left) as usize];
                let keep = 1. - f32::from(src[3]) / 255. * a;
                let px = &mut self.pixels[row + (x - self.area.x) as usize];
                for (d, s) in px.iter_mut().zip(src) {
                    // The picture is premultiplied.
                    *d = (f32::from(s) * a + f32::from(*d) * keep + 0.5) as u8;
                }
            }
        }
    }

    /// The glass of a magnifier and its rim. `from` is the part of the picture
    /// that `data` holds.
    fn magnify(&mut self, mark: &Markup, from: Area, data: &[Pixel]) {
        let field = mark.field();
        self.shadow(&field, mark.size * 1.6);
        let ((cx, cy), _) = mark.corners();
        if let Some(part) = pixels(field.bounds(), self.area) {
            let place = |v: f32, start: u32, count: u32| {
                let v = (v - start as f32 - 0.5).clamp(0., (count - 1) as f32);
                let low = v as usize;
                (low, (low + 1).min(count as usize - 1), v.fract())
            };
            let width = from.w as usize;
            for y in part.y..part.y + part.h {
                let dy = y as f32 + 0.5 - cy;
                let (top, bottom, v) = place(cy + dy / ZOOM, from.y, from.h);
                let row = ((y - self.area.y) * self.area.w) as usize;
                for x in part.x..part.x + part.w {
                    let dx = x as f32 + 0.5 - cx;
                    let a = sharp(field.distance((cx + dx, cy + dy)));
                    if a <= 0. {
                        continue;
                    }
                    let (left, right, u) = place(cx + dx / ZOOM, from.x, from.w);
                    let px = &mut self.pixels[row + (x - self.area.x) as usize];
                    for (i, d) in px.iter_mut().enumerate() {
                        let at = |x: usize, y: usize| f32::from(data[y * width + x][i]);
                        let mix = |y| at(left, y) * (1. - u) + at(right, y) * u;
                        let larger = mix(top) * (1. - v) + mix(bottom) * v;
                        *d = (f32::from(*d) * (1. - a) + larger * a + 0.5) as u8;
                    }
                }
            }
        }
        let rim = Field::Ring {
            shape: field.into(),
            half: (mark.size * 0.4).max(0.75),
        };
        self.fill(&rim, 0xffffffff);
    }

    fn mark(&mut self, mark: &Markup, dark: bool) {
        let field = mark.field();
        match mark.kind {
            Kind::Redact
            | Kind::Spotlight
            | Kind::Blur
            | Kind::Pixelate
            | Kind::Magnify
            | Kind::Enlarge
            | Kind::Picture => {}
            Kind::Highlight => {
                let ink = bgr(mark.color).map(|c| c / 255.);
                self.cover(&field, 0., (0.5, 0.5), sharp, |px, a| {
                    let color = std::array::from_fn(|i| {
                        let base = f32::from(px[i]);
                        if dark {
                            // Tint a dark page and keep its bright text.
                            255. - (255. - base) * (1. - ink[i] * 0.45)
                        } else {
                            base * ink[i]
                        }
                    });
                    over(px, color, a);
                });
            }
            Kind::Text => {
                if mark.filled {
                    self.shadow(&field, mark.size);
                    self.fill(&field, mark.color);
                }
                self.sprite(mark.typeset(), mark.points[0]);
            }
            Kind::Step => {
                self.shadow(&field, mark.size);
                self.fill(&field, mark.color);
                let (mid, r) = (mark.points[0], mark.radius());
                let rim = Field::Ring {
                    shape: field.into(),
                    half: (r * 0.05).max(0.5),
                };
                self.fill(&rim, contrast(mark.color));
                let text = mark.typeset();
                let top = mid.1 - text.baseline + text.cap / 2.;
                self.sprite(text, (mid.0 - text.size.0 / 2., top));
            }
            Kind::Rectangle | Kind::Ellipse if mark.filled => {
                // A tint keeps what is inside readable.
                let tint = bgr(mark.color);
                self.cover(&field, 0., (0.5, 0.5), sharp, |px, a| {
                    over(px, tint, a * 0.2);
                });
                let edge = Field::Ring {
                    shape: field.into(),
                    half: mark.size * 0.6,
                };
                self.shadow(&edge, mark.size);
                self.fill(&edge, mark.color);
            }
            _ => {
                self.shadow(&field, mark.size);
                self.fill(&field, mark.color);
            }
        }
    }
}

impl Scene {
    /// Pictures, black boxes and what `filters` made of the blurs, in order.
    /// Anything derived from the picture has to start here, so it cannot
    /// reveal what a box covers.
    fn ground(&self, target: &mut Target, filters: &[Vec<(Area, Filter)>]) {
        if let Some(cursor) = &self.cursor {
            cursor.paint(target.area, target.pixels);
        }
        for (i, layer) in self.layers.iter().enumerate() {
            match layer.kind {
                Kind::Picture => target.lay(layer),
                Kind::Redact => target.black_out(layer, self.full),
                _ => {
                    for (region, filter) in filters.get(i).into_iter().flatten() {
                        match filter {
                            Filter::Blur(soft) => target.soften(*region, soft),
                            Filter::Cells(data) => target.copy(*region, data),
                        }
                    }
                }
            }
        }
    }

    /// The ground in one region. `target` still has its source pixels.
    fn read(
        &self,
        source: Option<&Frame>,
        target: &Target,
        region: Area,
        filters: &[Vec<(Area, Filter)>],
    ) -> Option<Vec<Pixel>> {
        let mut out = Vec::with_capacity(region.w as usize * region.h as usize);
        let (area, pixels) = if holds(target.area, region) {
            (target.area, &*target.pixels)
        } else {
            (self.full, source?.bgra().as_chunks::<4>().0)
        };
        for y in region.y - area.y..region.y - area.y + region.h {
            let start = (y * area.w + region.x - area.x) as usize;
            out.extend_from_slice(&pixels[start..start + region.w as usize]);
        }
        let mut part = Target {
            area: region,
            pixels: &mut out,
        };
        self.ground(&mut part, filters);
        Some(out)
    }

    /// What a magnifier shows. Pixels beyond the crop must not come back in
    /// it, so without anything inside of the crop there is no magnifier.
    fn enlarged(&self, mark: &Markup) -> Option<Area> {
        if !mark.kind.magnifies() {
            return None;
        }
        let ((x, y), _) = mark.corners();
        let [l, t, r, b] = mark.outline();
        let (w, h) = ((r - l) / 2. / ZOOM + 1., (b - t) / 2. / ZOOM + 1.);
        overlap(pixels([x - w, y - h, x + w, y + h], self.full)?, self.crop)
    }

    /// Whether the picture under a highlight is dark. Uses a sparse grid, so
    /// the cost doesn't grow with the capture.
    fn dark(&self, source: Option<&Frame>, target: &Target, mark: &Markup) -> bool {
        let Some(bounds) = pixels(mark.outline(), self.full) else {
            return false;
        };
        let bounds = overlap(bounds, self.crop).unwrap_or(bounds);
        let boxes = self.layers.iter().filter(|l| l.kind == Kind::Redact);
        let boxes: Vec<Area> = boxes
            .filter_map(|l| pixels(l.outline(), self.full))
            .collect();
        let (mut sum, mut count) = (0., 0.);
        for j in 0..8 {
            let row = Area {
                y: bounds.y + (2 * j + 1) * bounds.h / 16,
                h: 1,
                ..bounds
            };
            if let Some(line) = self.read(source, target, row, &[]) {
                for i in 0..32 {
                    let at = (2 * i + 1) * line.len() / 64;
                    let spot = Area {
                        x: row.x + at as u32,
                        w: 1,
                        ..row
                    };
                    if !boxes.iter().any(|&m| holds(m, spot)) {
                        let [b, g, r, _] = line[at];
                        sum += luma(b, g, r);
                        count += 1.;
                    }
                }
            }
        }
        count > 0. && sum / count < 0.42
    }

    /// `pixels` holds the source pixels of `area`. `source` may be missing
    /// only when `area` is the whole crop.
    pub fn paint(&self, source: Option<&Frame>, area: Area, pixels: &mut [u8]) {
        let mut target = Target {
            area,
            pixels: pixels.as_chunks_mut().0,
        };
        if self.marks.is_empty() && self.layers.iter().all(|l| l.kind == Kind::Redact) {
            return self.ground(&mut target, &[]);
        }
        let dark: Vec<bool> = self
            .marks
            .iter()
            .map(|m| m.kind == Kind::Highlight && self.dark(source, &target, m))
            .collect();
        let lenses: Vec<Option<Area>> = self
            .marks
            .iter()
            .map(|m| self.enlarged(m).filter(|_| m.within(area).is_some()))
            .collect();
        // Read every input before writing, because filters can overlap.
        let mut filters: Vec<Vec<(Area, Filter)>> = vec![];
        for mark in &self.layers {
            let mut filtered = vec![];
            let whole = super::pixels(mark.outline(), self.full);
            if let Some(whole) = whole.filter(|_| matches!(mark.kind, Kind::Blur | Kind::Pixelate))
            {
                // Cropped-out pixels must not bleed into the part we keep. They
                // still look filtered in the preview around the crop.
                let inside = overlap(whole, self.crop);
                let around = (!holds(self.crop, area) && inside != Some(whole)).then_some(whole);
                for region in [around, inside].into_iter().flatten() {
                    let mut seen = lenses.iter().flatten().chain([&area]);
                    if seen.any(|&s| overlap(region, s).is_some())
                        && let Some(data) = self.read(source, &target, region, &[])
                    {
                        let filter = if mark.kind == Kind::Blur {
                            let size = (region.w as usize, region.h as usize);
                            Filter::Blur(Soft::new(&data, size, (mark.size * 3.).max(2.)))
                        } else {
                            let block = (mark.size * 4.).round().max(4.) as u32;
                            Filter::Cells(pixelate(&data, region, (whole.x, whole.y), block))
                        };
                        filtered.push((region, filter));
                    }
                }
            }
            filters.push(filtered);
        }
        // A magnifier must not undo a blur, so it looks at the result.
        let glass: Vec<Option<(Area, Vec<Pixel>)>> = lenses
            .into_iter()
            .map(|from| Some((from?, self.read(source, &target, from?, &filters)?)))
            .collect();
        let lit: Vec<Field> = self
            .marks
            .iter()
            .filter(|m| m.kind == Kind::Spotlight)
            .map(|m| m.field())
            .collect();
        let lit = (!lit.is_empty()).then_some(Field::Outside(lit));
        let draw = |mut target: Target| {
            self.ground(&mut target, &filters);
            if let Some(lit) = &lit {
                target.cover(lit, 0., (0.5, 0.5), sharp, |px, a| {
                    for c in &mut px[..3] {
                        *c = (f32::from(*c) * (1. - a * 0.6) + 0.5) as u8;
                    }
                });
            }
            for ((mark, dark), glass) in self.marks.iter().zip(&dark).zip(&glass) {
                if let Some((from, data)) = glass {
                    target.magnify(mark, *from, data);
                }
                target.mark(mark, *dark);
            }
        };
        // Any part paints independently, so large pictures split into bands.
        let workers = std::thread::available_parallelism().map_or(1, |n| n.get().min(8)) as u32;
        let rows = area.h.div_ceil(workers).max(64);
        if u64::from(area.w) * u64::from(area.h) < 200_000 || rows >= area.h {
            draw(target);
            return;
        }
        std::thread::scope(|scope| {
            for (i, pixels) in (0..).zip(target.pixels.chunks_mut((rows * area.w) as usize)) {
                let y = area.y + i * rows;
                let h = pixels.len() as u32 / area.w;
                let area = Area { y, h, ..area };
                let draw = &draw;
                scope.spawn(move || draw(Target { area, pixels }));
            }
        });
    }
}

/// Areas that differ between two scenes of the same picture.
pub(crate) fn damage(old: &Scene, new: &Scene) -> Vec<Area> {
    let full = new.full;
    let mut out: Vec<Area> = vec![];
    if old.cursor != new.cursor {
        for cursor in [&old.cursor, &new.cursor].into_iter().flatten() {
            out.extend(cursor.areas(full));
        }
    }
    let changed = |old: &[Markup], new: &[Markup], out: &mut Vec<Area>| {
        for i in 0..old.len().max(new.len()) {
            let pair = [old.get(i), new.get(i)];
            if pair[0] != pair[1] {
                out.extend(pair.into_iter().flatten().filter_map(|m| m.within(full)));
            }
        }
    };
    // These read the picture, so they change along with what's under them.
    let reading = |marks: &[Markup], out: &mut Vec<Area>| {
        for mark in marks {
            let reads = matches!(
                mark.kind,
                Kind::Blur | Kind::Pixelate | Kind::Highlight | Kind::Magnify | Kind::Enlarge
            );
            if reads
                && let Some(area) = mark.within(full)
                && (out.iter().any(|&m| overlap(m, area).is_some())
                    || (old.crop != new.crop && !(holds(old.crop, area) && holds(new.crop, area))))
            {
                out.push(area);
            }
        }
    };
    changed(&old.layers, &new.layers, &mut out);
    reading(&new.layers, &mut out);
    reading(&new.marks, &mut out);
    let lit = |s: &Scene| s.marks.iter().any(|m| m.kind == Kind::Spotlight);
    if lit(old) != lit(new) {
        return vec![full];
    }
    changed(&old.marks, &new.marks, &mut out);
    merge(out)
}

/// Join areas when one upload costs less than several.
fn merge(mut areas: Vec<Area>) -> Vec<Area> {
    let size = |a: Area| u64::from(a.w) * u64::from(a.h);
    let mut i = 0;
    while i < areas.len() {
        let joined = (i + 1..areas.len()).find_map(|j| {
            let (a, b) = (areas[i], areas[j]);
            let (x, y) = (a.x.min(b.x), a.y.min(b.y));
            let union = Area {
                x,
                y,
                w: (a.x + a.w).max(b.x + b.w) - x,
                h: (a.y + a.h).max(b.y + b.h) - y,
            };
            (size(union) <= size(a) + size(b)).then_some((j, union))
        });
        if let Some((j, union)) = joined {
            areas[i] = union;
            areas.swap_remove(j);
            i = 0;
        } else {
            i += 1;
        }
    }
    areas
}

/// One box pass along rows. Writes columns, so two calls blur both ways.
fn pass(src: &[Pixel], w: usize, h: usize, r: usize) -> Vec<Pixel> {
    let mut out = vec![[0; 4]; src.len()];
    let span = (2 * r + 1) as u32;
    for (y, row) in src.chunks_exact(w).enumerate() {
        let at = |i: usize| row[i.min(w - 1)].map(u32::from);
        let mut sum = at(0).map(|v| v * (r as u32 + 1));
        for i in 1..=r {
            let px = at(i);
            for (s, v) in sum.iter_mut().zip(px) {
                *s += v;
            }
        }
        for x in 0..w {
            out[x * h + y] = sum.map(|s| ((s + span / 2) / span) as u8);
            let (add, drop) = (at(x + r + 1), at(x.saturating_sub(r)));
            for ((s, a), d) in sum.iter_mut().zip(add).zip(drop) {
                *s = *s + a - d;
            }
        }
    }
    out
}

enum Filter {
    Blur(Soft),
    Cells(Vec<Pixel>),
}

/// Close to a Gaussian. Strong blurs run on a smaller copy, which is scaled
/// back up while painting.
struct Soft {
    pixels: Vec<Pixel>,
    w: usize,
    h: usize,
    shrink: usize,
}

impl Soft {
    fn new(src: &[Pixel], (w, h): (usize, usize), sigma: f32) -> Self {
        let shrink = ((sigma / 4.) as usize).clamp(1, 8).min(w).min(h);
        let (sw, sh) = (w.div_ceil(shrink), h.div_ceil(shrink));
        let mut pixels = Vec::with_capacity(sw * sh);
        for y in 0..sh {
            for x in 0..sw {
                pixels.push(average(
                    src,
                    w,
                    x * shrink..((x + 1) * shrink).min(w),
                    y * shrink..((y + 1) * shrink).min(h),
                ));
            }
        }
        let r = (sigma / shrink as f32).round().max(1.) as usize;
        for _ in 0..3 {
            pixels = pass(&pixels, sw, sh, r);
            pixels = pass(&pixels, sh, sw, r);
        }
        Self {
            pixels,
            w: sw,
            h: sh,
            shrink,
        }
    }

    /// Neighbours and the weight between them for a full-size position.
    fn place(&self, i: u32, n: usize) -> (usize, usize, u32) {
        let at = ((i as f32 + 0.5) / self.shrink as f32 - 0.5).clamp(0., (n - 1) as f32);
        let low = at as usize;
        (low, (low + 1).min(n - 1), ((at - low as f32) * 256.) as u32)
    }
}

fn average(
    src: &[Pixel],
    w: usize,
    columns: std::ops::Range<usize>,
    rows: std::ops::Range<usize>,
) -> Pixel {
    let count = (columns.len() * rows.len()).max(1) as u32;
    let mut sum = [0u32; 4];
    for y in rows {
        for px in &src[y * w + columns.start..y * w + columns.end] {
            for (s, &v) in sum.iter_mut().zip(px) {
                *s += u32::from(v);
            }
        }
    }
    sum.map(|s| ((s + count / 2) / count) as u8)
}

/// The grid starts at the corner of the whole shape, so it stays still when
/// the crop moves.
fn pixelate(src: &[Pixel], region: Area, origin: (u32, u32), block: u32) -> Vec<Pixel> {
    let (w, h) = (region.w as usize, region.h as usize);
    let cells = |start: u32, origin: u32, length: u32| {
        let mut at = 0;
        let mut first = block - (start - origin) % block;
        std::iter::from_fn(move || {
            (at < length).then(|| {
                let end = (at + first).min(length);
                let cell = at as usize..end as usize;
                (at, first) = (end, block);
                cell
            })
        })
    };
    let mut out = vec![[0; 4]; src.len()];
    for rows in cells(region.y, origin.1, region.h) {
        for columns in cells(region.x, origin.0, region.w) {
            let color = average(src, w, columns.clone(), rows.clone());
            for y in rows.clone() {
                out[y * w + columns.start..y * w + columns.end].fill(color);
            }
        }
    }
    debug_assert!(out.len() == w * h);
    out
}

/// Put a soft shade behind bare text so it stays readable on any picture.
pub(super) fn shade(text: &mut Typeset, size: f32, color: u32) {
    let (w, h) = (text.w as usize, text.h as usize);
    let glyphs = text.pixels.as_chunks_mut::<4>().0;
    let r = (size * 0.45).round().max(1.) as usize;
    let mut soft = glyphs.to_vec();
    for _ in 0..2 {
        soft = pass(&soft, w, h, r);
        soft = pass(&soft, h, w, r);
    }
    let color = bgr(color);
    for (px, soft) in glyphs.iter_mut().zip(soft) {
        let a = (f32::from(soft[3]) / 255. * 1.8).min(0.8) * (1. - f32::from(px[3]) / 255.);
        for (d, c) in px.iter_mut().zip([color[0], color[1], color[2], 255.]) {
            *d = (f32::from(*d) + c * a).min(255.) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        frame::{Area, Frame},
        markup::{Kind, Markup},
        media::Edit,
    };

    /// Secrets are red here. One is cropped out and one is under a black box.
    #[test]
    fn a_magnifier_never_brings_back_what_is_gone() {
        let (w, h) = (240, 120);
        let area = |x, y, w, h| Area { x, y, w, h };
        let hidden = [area(160, 0, 80, 120), area(40, 40, 30, 30)];
        let inside =
            |a: &Area, x, y| (a.x..a.x + a.w).contains(&x) && (a.y..a.y + a.h).contains(&y);
        let mut pixels = vec![];
        for y in 0..h {
            for x in 0..w {
                let secret = hidden.iter().any(|a| inside(a, x, y));
                pixels.extend(if secret { [0, 0, 255, 255] } else { [255; 4] });
            }
        }
        let frame = Frame::from_bgra(w, h, pixels).unwrap();
        for kind in [Kind::Magnify, Kind::Enlarge] {
            let mut edit = Edit::new(frame.rect(), 1);
            edit.crop = area(0, 0, 160, 120);
            edit.set_marks(vec![
                Markup::redaction(hidden[1]),
                Markup::covering(kind, area(100, 20, 60, 80), 2.),
                Markup::covering(kind, area(130, 40, 60, 40), 2.),
                Markup::covering(kind, area(20, 30, 70, 50), 2.),
            ]);
            let seen = edit.render(&frame.clone().into(), 0).unwrap();
            let red = |px: &&[u8; 4]| i32::from(px[2]) - i32::from(px[0]) > 8;
            assert_eq!(
                seen.bgra().as_chunks::<4>().0.iter().filter(red).count(),
                0,
                "{kind:?}"
            );
        }
    }

    /// The same for small copies, where every pixel mixes several. Neither side
    /// shrinks to a whole number here.
    #[test]
    fn a_small_copy_never_shows_what_is_covered() {
        let full = Area::full(97, 61);
        for i in 0..60 {
            let (l, t) = (2. + i as f32 * 0.93, 1. + i as f32 * 0.71);
            let mut mark = Markup::redaction(full);
            mark.points = [(l, t), (l + 20.45, t + 15.35)].into();
            let hidden = mark.cover(0, full).unwrap();
            let mut pixels = vec![];
            for y in 0..full.h {
                for x in 0..full.w {
                    let secret = (hidden.x..hidden.x + hidden.w).contains(&x)
                        && (hidden.y..hidden.y + hidden.h).contains(&y);
                    pixels.extend(if secret { [0, 0, 255, 255] } else { [255; 4] });
                }
            }
            let mut edit = Edit::new(full, 1);
            edit.set_marks(vec![mark]);
            let small = Frame::from_bgra(full.w, full.h, pixels).unwrap().shrink(40);
            let seen = edit.miniature(&small.into(), 0, full).unwrap();
            let clean = |px: &[u8; 4]| px[2] == px[0];
            assert!(seen.bgra().as_chunks::<4>().0.iter().all(clean), "{i}");
        }
    }
}
