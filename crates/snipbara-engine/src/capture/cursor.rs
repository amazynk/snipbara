//! The pointer on Wayland. The desktop sends it beside the picture, so a
//! screenshot is clean, and a recording gets it drawn on top here.
use super::Area;
use std::sync::Arc;

/// Pixels around the pointer to keep as well. A codec smears it that far.
const SMEAR: u32 = 10;

/// Its picture. The colors are already multiplied with how solid they are.
#[derive(PartialEq)]
pub(crate) struct Image {
    pub w: u32,
    pub h: u32,
    /// From its corner to the point that clicks.
    pub hot: (i32, i32),
    /// Blue, green, red and alpha.
    pub pixels: Vec<[u8; 4]>,
}

impl Image {
    /// Nothing if the desktop sent something else than it said.
    pub fn new(
        (w, h): (u32, u32),
        hot: (i32, i32),
        stride: usize,
        red_first: bool,
        bytes: &[u8],
    ) -> Option<Self> {
        let row = w as usize * 4;
        let sane = (1..=1024).contains(&w) && (1..=1024).contains(&h) && stride >= row;
        if !sane || bytes.len() < stride * (h as usize - 1) + row {
            return None;
        }
        let pixels = bytes
            .chunks(stride)
            .take(h as usize)
            .flat_map(|line| line[..row].as_chunks::<4>().0)
            .map(|&[a, b, c, d]| {
                if red_first {
                    [c, b, a, d]
                } else {
                    [a, b, c, d]
                }
            })
            .collect();
        Some(Self { w, h, hot, pixels })
    }
}

#[derive(Default)]
pub(crate) struct Cursor {
    /// The desktop says where it is. Otherwise it may be in the picture.
    pub known: bool,
    /// Where it clicks, in pixels of the whole source. Nothing if it is
    /// hidden or elsewhere.
    pub at: Option<(i32, i32)>,
    pub image: Option<Arc<Image>>,
}

/// A pointer in one frame, and what it takes to remove it.
pub(crate) struct Spot {
    /// Where it clicks, in pixels of the frame.
    pub at: (i32, i32),
    pub image: Arc<Image>,
    /// The clean pixels under it and around it.
    pub area: Area,
    pub under: Vec<[u8; 4]>,
}

/// What a frame shows of the pointer.
#[derive(Clone, Default)]
pub(crate) enum Pointer {
    /// The desktop didn't say, so it may be part of the picture.
    #[default]
    Unknown,
    /// It is hidden or elsewhere.
    Absent,
    At(Arc<Spot>),
}

fn rows(area: Area, width: u32) -> impl Iterator<Item = std::ops::Range<usize>> {
    (area.y..area.y + area.h).map(move |y| {
        let start = (y as usize * width as usize + area.x as usize) * 4;
        start..start + area.w as usize * 4
    })
}

impl Pointer {
    pub fn is_there(&self) -> bool {
        matches!(self, Self::At(_))
    }

    /// Take it out of a frame of this width again.
    pub fn put_back(&self, width: u32, frame: &mut [u8]) {
        let Self::At(spot) = self else {
            return;
        };
        let kept = spot.under.chunks(spot.area.w as usize);
        for (row, kept) in rows(spot.area, width).zip(kept) {
            frame[row].copy_from_slice(kept.as_flattened());
        }
    }
}

impl Cursor {
    /// Draw it on a frame that has this part of the source.
    pub fn draw(&self, crop: Area, frame: &mut [u8]) -> Pointer {
        if !self.known {
            return Pointer::Unknown;
        }
        let (Some((x, y)), Some(image)) = (self.at, &self.image) else {
            return Pointer::Absent;
        };
        let at = (x - crop.x as i32, y - crop.y as i32);
        // Its corner in the frame. It can stick out on every side.
        let left = i64::from(at.0) - i64::from(image.hot.0);
        let top = i64::from(at.1) - i64::from(image.hot.1);
        let cut = |from: i64, long: u32, more: u32, most: u32| {
            let side = |v: i64| v.clamp(0, i64::from(most)) as u32;
            let start = side(from - i64::from(more));
            (start, side(from + i64::from(long + more)) - start)
        };
        let part = |more| {
            let ((x, w), (y, h)) = (
                cut(left, image.w, more, crop.w),
                cut(top, image.h, more, crop.h),
            );
            Area { x, y, w, h }
        };
        let (area, around) = (part(0), part(SMEAR));
        if area.w == 0 || area.h == 0 {
            return Pointer::Absent;
        }
        let mut under = Vec::with_capacity(around.w as usize * around.h as usize);
        for row in rows(around, crop.w) {
            under.extend_from_slice(frame[row].as_chunks::<4>().0);
        }
        for (line, row) in rows(area, crop.w).enumerate() {
            let from = (i64::from(area.y) - top) as usize + line;
            let start = from * image.w as usize + (i64::from(area.x) - left) as usize;
            let over = &image.pixels[start..start + area.w as usize];
            for (pixel, over) in frame[row].as_chunks_mut::<4>().0.iter_mut().zip(over) {
                let rest = 255 - u32::from(over[3]);
                for (below, over) in pixel.iter_mut().zip(over).take(3) {
                    let mixed = u32::from(*over) + (u32::from(*below) * rest + 127) / 255;
                    *below = mixed.min(255) as u8;
                }
            }
        }
        Pointer::At(Arc::new(Spot {
            at,
            image: image.clone(),
            area: around,
            under,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CROP: Area = Area {
        x: 100,
        y: 50,
        w: 8,
        h: 6,
    };

    fn cursor(at: (i32, i32)) -> Cursor {
        let bytes = [[0, 0, 0, 255u8]; 9].concat();
        Cursor {
            known: true,
            at: Some(at),
            image: Image::new((3, 3), (1, 1), 12, false, &bytes).map(Arc::new),
        }
    }

    /// It moves over a still picture and leaves nothing behind.
    #[test]
    fn a_moving_pointer_leaves_no_trace() {
        let clean: Vec<u8> = (0..8 * 6 * 4).map(|n| (n % 251) as u8).collect();
        // Inside, over each corner of the frame and next to it.
        for at in [(103, 52), (100, 50), (108, 56), (100, 56), (90, 40)] {
            let mut frame = clean.clone();
            let pointer = cursor(at).draw(CROP, &mut frame);
            assert_eq!(pointer.is_there(), at != (90, 40));
            assert_eq!(frame != clean, pointer.is_there());
            pointer.put_back(CROP.w, &mut frame);
            assert_eq!(frame, clean);
        }
    }

    #[test]
    fn it_is_where_it_clicks() {
        let mut frame = vec![255; 8 * 6 * 4];
        cursor((103, 52)).draw(CROP, &mut frame);
        let black = |x: usize, y: usize| frame[(y * 8 + x) * 4] == 0;
        assert!(black(2, 1) && black(4, 3));
        assert!(!black(1, 1) && !black(5, 3) && !black(3, 4));
    }
}
