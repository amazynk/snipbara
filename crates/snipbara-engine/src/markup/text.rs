//! Lettering for labels and steps. Core Text handles shaping, emoji and
//! missing glyphs on Mac. Other systems use the outlines of the system font.
use super::Point;

/// A caret position before the character at byte `at`.
#[derive(Clone, Copy, Debug)]
pub(super) struct Stop {
    pub at: usize,
    pub row: usize,
    pub x: f32,
}

#[derive(Debug)]
pub(super) struct Typeset {
    /// Size of the text itself. The picture is larger by `pad` on each side.
    pub size: Point,
    pub pad: u32,
    pub w: u32,
    pub h: u32,
    /// Premultiplied BGRA.
    pub pixels: Vec<u8>,
    pub line: f32,
    pub baseline: f32,
    pub cap: f32,
    pub stops: Vec<Stop>,
}

impl Typeset {
    pub fn new(text: &str, size: f32, color: u32) -> Self {
        // Italic overhangs and accents can leave the typographic box.
        let pad = (size * 0.35).ceil() as u32 + 1;
        native::typeset(text, size.max(1.), color, pad)
    }

    /// Break text that was set in a single row into even ones that fit. Only
    /// spaces turn into breaks, so every position in the text stays the same.
    pub fn wrap(&self, text: &str, limit: f32) -> String {
        let mut rows = text.as_bytes().to_vec();
        let total = self.size.0;
        let spaces: Vec<_> = self
            .stops
            .iter()
            .filter(|s| rows.get(s.at) == Some(&b' '))
            .collect();
        for count in (total / limit).ceil() as usize..=spaces.len() + 1 {
            rows = text.as_bytes().to_vec();
            let (mut start, mut widest) = (0., 0f32);
            for row in 1..count {
                let goal = total * row as f32 / count as f32;
                let gap = |s: &&&Stop| (s.x - goal).abs();
                let after = spaces.iter().filter(|s| s.x > start);
                if let Some(space) = after.min_by(|a, b| gap(a).total_cmp(&gap(b))) {
                    rows[space.at] = b'\n';
                    widest = widest.max(space.x - start);
                    start = space.x;
                }
            }
            if widest.max(total - start) <= limit {
                break;
            }
        }
        String::from_utf8(rows).unwrap_or_else(|_| text.into())
    }

    /// Fill each row up to the limit, the way text flows in a box. Only spaces
    /// turn into breaks here as well. A longer word stays whole.
    pub fn flow(&self, text: &str, limit: f32) -> String {
        let mut rows = text.as_bytes().to_vec();
        let (mut row, mut start) = (0, 0.);
        let mut space: Option<usize> = None;
        for (i, stop) in self.stops.iter().enumerate() {
            if stop.row != row {
                (row, start, space) = (stop.row, 0., None);
            }
            let after = rows.get(stop.at).copied();
            let ends = after.is_none_or(|b| b == b' ' || b == b'\n');
            if ends
                && stop.x - start > limit
                && let Some(before) = space.take()
            {
                rows[self.stops[before].at] = b'\n';
                start = self.stops[before + 1].x;
            }
            if after == Some(b' ') {
                space = Some(i);
            }
        }
        String::from_utf8(rows).unwrap_or_else(|_| text.into())
    }

    /// Where a part of the text lies: a start, an end and a row for each line.
    pub fn spans(&self, part: std::ops::Range<usize>) -> Vec<(f32, f32, usize)> {
        let mut spans: Vec<(f32, f32, usize)> = vec![];
        for stop in self
            .stops
            .iter()
            .filter(|s| part.start <= s.at && s.at <= part.end)
        {
            match spans.last_mut().filter(|s| s.2 == stop.row) {
                Some(span) => span.1 = stop.x,
                None => spans.push((stop.x, stop.x, stop.row)),
            }
        }
        spans
    }

    /// Move each row to the middle.
    pub fn centered(mut self) -> Self {
        let last = self.stops.last().map_or(0, |s| s.row);
        let stride = self.w as usize * 4;
        for row in 0..=last {
            let ends = self.stops.iter().filter(|s| s.row == row);
            let wide = ends.map(|s| s.x).fold(0., f32::max);
            let by = ((self.size.0 - wide) / 2.).round();
            // A row owns the pixels up to the next one, and the first and the
            // last own the space around the text as well.
            let edge = |row: usize| self.pad as usize + (row as f32 * self.line) as usize;
            let top = if row == 0 { 0 } else { edge(row) };
            let bottom = if row == last {
                self.h as usize
            } else {
                edge(row + 1)
            };
            let shift = by as usize * 4;
            for line in self.pixels[top * stride..bottom * stride].chunks_exact_mut(stride) {
                line.copy_within(..stride - shift, shift);
                line[..shift].fill(0);
            }
            for stop in self.stops.iter_mut().filter(|s| s.row == row) {
                stop.x += by;
            }
        }
        self
    }

    pub fn caret(&self, at: usize) -> Stop {
        self.stops
            .iter()
            .rev()
            .find(|s| s.at <= at)
            .copied()
            .unwrap_or(Stop {
                at: 0,
                row: 0,
                x: 0.,
            })
    }

    /// The nearest caret position to a point inside the text.
    pub fn index(&self, (x, y): Point) -> usize {
        let last = self.stops.last().map_or(0, |s| s.row);
        let row = ((y / self.line).max(0.) as usize).min(last);
        self.stops
            .iter()
            .filter(|s| s.row == row)
            .min_by(|a, b| (a.x - x).abs().total_cmp(&(b.x - x).abs()))
            .map_or(0, |s| s.at)
    }
}

#[cfg(target_os = "macos")]
mod native {
    use super::{Stop, Typeset};
    use objc2_core_foundation::{CFAttributedString, CFBoolean, CFDictionary, CFString, CFType};
    use objc2_core_graphics::{
        CGBitmapContextCreate, CGColorSpace, CGContext, CGImageAlphaInfo, CGImageByteOrderInfo,
    };
    use objc2_core_text::{
        CTFont, CTFontUIFontType, CTLine, kCTFontAttributeName,
        kCTForegroundColorFromContextAttributeName,
    };
    use std::ptr;

    pub fn typeset(text: &str, size: f32, color: u32, pad: u32) -> Typeset {
        // SAFETY: every object is retained here. The context draws into
        // `pixels`, which has the stated size and outlives the context.
        unsafe {
            let font = CTFont::new_ui_font_for_language(
                CTFontUIFontType::EmphasizedSystem,
                f64::from(size),
                None,
            )
            .expect("the system font always exists");
            let (ascent, descent) = (font.ascent() as f32, font.descent() as f32);
            let height = ((ascent + descent) * 1.04).ceil();
            let from_context = CFBoolean::new(true);
            let attributes = CFDictionary::<CFString, CFType>::from_slices(
                &[
                    kCTFontAttributeName,
                    kCTForegroundColorFromContextAttributeName,
                ],
                &[font.as_ref(), from_context.as_ref()],
            );
            let mut stops = vec![];
            let mut lines = vec![];
            let mut width = 0f32;
            let mut start = 0;
            for (row, part) in text.split('\n').enumerate() {
                let string = CFAttributedString::new(
                    None,
                    Some(&CFString::from_str(part)),
                    Some(attributes.as_opaque()),
                )
                .expect("valid attributes");
                let line = CTLine::with_attributed_string(&string);
                let advance =
                    line.typographic_bounds(ptr::null_mut(), ptr::null_mut(), ptr::null_mut());
                width = width.max(advance as f32);
                let mut units = 0;
                for (at, ch) in part.char_indices().chain([(part.len(), '\0')]) {
                    stops.push(Stop {
                        at: start + at,
                        row,
                        x: line.offset_for_string_index(units, ptr::null_mut()) as f32,
                    });
                    units += ch.len_utf16() as isize;
                }
                start += part.len() + 1;
                lines.push(line);
            }
            let content = (width.ceil(), height * lines.len() as f32);
            let (w, h) = (content.0 as u32 + 2 * pad, content.1 as u32 + 2 * pad);
            let mut pixels = vec![0; w as usize * h as usize * 4];
            // Bytes stay untagged like the captured pixels.
            let space = CGColorSpace::new_device_rgb();
            let context = CGBitmapContextCreate(
                pixels.as_mut_ptr().cast(),
                w as usize,
                h as usize,
                8,
                w as usize * 4,
                space.as_deref(),
                CGImageAlphaInfo::PremultipliedFirst.0 | CGImageByteOrderInfo::Order32Little.0,
            );
            if let Some(context) = context.as_deref() {
                let [r, g, b, _] = color.to_be_bytes().map(|v| f64::from(v) / 255.);
                CGContext::set_rgb_fill_color(Some(context), r, g, b, 1.);
                CGContext::set_should_smooth_fonts(Some(context), false);
                for (row, line) in lines.iter().enumerate() {
                    let y = h as f32 - pad as f32 - ascent - row as f32 * height;
                    CGContext::set_text_position(
                        Some(context),
                        f64::from(pad),
                        f64::from(y.round()),
                    );
                    line.draw(context);
                }
            }
            drop(context);
            Typeset {
                size: content,
                pad,
                w,
                h,
                pixels,
                line: height,
                baseline: ascent,
                cap: font.cap_height() as f32,
                stops,
            }
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod native {
    use super::{Stop, Typeset};
    use ab_glyph::{Font, FontArc, ScaleFont, point};
    use std::sync::OnceLock;

    pub fn typeset(text: &str, size: f32, color: u32, pad: u32) -> Typeset {
        static FONT: OnceLock<Option<FontArc>> = OnceLock::new();
        let font = FONT.get_or_init(|| crate::font::system().ok());
        let rows = text.split('\n').count();
        let Some(font) = font else {
            let line = (size * 1.25).ceil();
            let (w, h) = (2 * pad, line as u32 * rows as u32 + 2 * pad);
            return Typeset {
                size: (0., line * rows as f32),
                pad,
                w,
                h,
                pixels: vec![0; (w * h * 4) as usize],
                line,
                baseline: size,
                cap: size * 0.7,
                stops: vec![],
            };
        };
        let scale = size * font.height_unscaled() / font.units_per_em().unwrap_or(1000.);
        let scaled = font.as_scaled(scale);
        let line = (scaled.height() * 1.04).ceil();
        let mut stops = vec![];
        let mut glyphs = vec![];
        let mut width = 0f32;
        let mut start = 0;
        for (row, part) in text.split('\n').enumerate() {
            let mut x = 0.;
            let mut last = None;
            for (at, ch) in part.char_indices() {
                let id = scaled.glyph_id(ch);
                if let Some(last) = last {
                    x += scaled.kern(last, id);
                }
                last = Some(id);
                stops.push(Stop {
                    at: start + at,
                    row,
                    x,
                });
                let y = scaled.ascent() + row as f32 * line;
                glyphs.push(
                    id.with_scale_and_position(
                        scale,
                        point(pad as f32 + x, pad as f32 + y.round()),
                    ),
                );
                x += scaled.h_advance(id);
            }
            stops.push(Stop {
                at: start + part.len(),
                row,
                x,
            });
            width = width.max(x);
            start += part.len() + 1;
        }
        let content = (width.ceil(), line * rows as f32);
        let (w, h) = (content.0 as u32 + 2 * pad, content.1 as u32 + 2 * pad);
        let mut pixels = vec![0; w as usize * h as usize * 4];
        let [r, g, b, _] = color.to_be_bytes();
        for outline in glyphs.into_iter().filter_map(|g| font.outline_glyph(g)) {
            let bounds = outline.px_bounds();
            outline.draw(|x, y, a| {
                let (x, y) = (
                    bounds.min.x as i32 + x as i32,
                    bounds.min.y as i32 + y as i32,
                );
                if x >= 0 && y >= 0 && x < w as i32 && y < h as i32 {
                    let k = (y as usize * w as usize + x as usize) * 4;
                    let a = a.clamp(0., 1.);
                    for (dst, src) in pixels[k..k + 4].iter_mut().zip([b, g, r, 255]) {
                        *dst = (*dst).max((f32::from(src) * a).round() as u8);
                    }
                }
            });
        }
        Typeset {
            size: content,
            pad,
            w,
            h,
            pixels,
            line,
            baseline: scaled.ascent(),
            cap: size * 0.72,
            stops,
        }
    }
}
