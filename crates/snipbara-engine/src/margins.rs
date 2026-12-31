//! The plain space around what a picture shows. Someone who drags over a part
//! of the screen never hits the same distance on every side.
use crate::frame::{Area, Frame};

/// Colors this close look the same. A JPG and the end of a soft shadow waver.
const ALIKE: u8 = 6;
/// Nobody sees a difference of so few pixels.
const FINE: u32 = 2;

/// How much space is on each side: left, top, right and bottom.
type Sides = [u32; 4];

/// The part of `crop` with the same space on every side that has some. A side
/// that something reaches stays, and so does the one across from it. `keep` is
/// what may not be cut off. Returns nothing if it is even already.
pub(crate) fn even(picture: &Frame, crop: Area, keep: &[Area]) -> Option<Area> {
    let (right, bottom) = (crop.x + crop.w - 1, crop.y + crop.h - 1);
    let mut colors = [
        (crop.x, crop.y),
        (right, crop.y),
        (crop.x, bottom),
        (right, bottom),
    ]
    .map(|(x, y)| picture.pixels.as_chunks::<4>().0[(y * picture.w + x) as usize])
    .to_vec();
    colors.sort_unstable();
    colors.dedup();
    // A bar at the top has another color than the page below it.
    let found = colors.into_iter().filter_map(|c| space(picture, crop, c));
    let mut sides = found.max_by_key(|sides| sides.iter().filter(|n| **n > 0).count())?;
    for area in keep {
        let ends = [
            area.x.saturating_sub(crop.x),
            area.y.saturating_sub(crop.y),
            (crop.x + crop.w).saturating_sub(area.x + area.w),
            (crop.y + crop.h).saturating_sub(area.y + area.h),
        ];
        for (side, end) in sides.iter_mut().zip(ends) {
            *side = end.min(*side);
        }
    }
    let [left, top, right, bottom] = sides;
    let wide = left.min(right) > 0;
    let high = top.min(bottom) > 0;
    let loose: Vec<u32> = [(wide, left), (wide, right), (high, top), (high, bottom)]
        .into_iter()
        .filter_map(|(on, side)| on.then_some(side))
        .collect();
    let (least, most) = (*loose.iter().min()?, *loose.iter().max()?);
    if most - least <= FINE {
        return None;
    }
    let cut = |on: bool, side: u32| if on { side - least } else { 0 };
    Some(Area {
        x: crop.x + cut(wide, left),
        y: crop.y + cut(high, top),
        w: crop.w - cut(wide, left) - cut(wide, right),
        h: crop.h - cut(high, top) - cut(high, bottom),
    })
}

/// How far this color goes from each side. Nothing if there is nothing else.
fn space(picture: &Frame, crop: Area, ground: [u8; 4]) -> Option<Sides> {
    let pixels = picture.pixels.as_chunks::<4>().0;
    let plain = |px: &[u8; 4]| px.iter().zip(ground).all(|(a, b)| a.abs_diff(b) <= ALIKE);
    let row = |y: u32| {
        let start = ((crop.y + y) * picture.w + crop.x) as usize;
        &pixels[start..start + crop.w as usize]
    };
    let empty = |y: &u32| row(*y).iter().all(plain);
    let top = (0..crop.h).take_while(empty).count() as u32;
    if top == crop.h {
        return None;
    }
    let bottom = (0..crop.h).rev().take_while(empty).count() as u32;
    let (mut left, mut right) = (crop.w, crop.w);
    for y in top..crop.h - bottom {
        let row = row(y);
        // Only as far as every row before.
        let from = |n: u32, plain: usize| n.min(plain as u32);
        left = from(
            left,
            row[..left as usize].iter().take_while(|p| plain(p)).count(),
        );
        let last = &row[(crop.w - right) as usize..];
        right = from(right, last.iter().rev().take_while(|p| plain(p)).count());
    }
    Some([left, top, right, bottom])
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: [u8; 4] = [250, 250, 250, 255];

    /// A page with one dark box on it.
    fn page(w: u32, h: u32, dark: Area) -> Frame {
        let mut bytes = PAGE.repeat((w * h) as usize);
        for y in dark.y..dark.y + dark.h {
            for x in dark.x..dark.x + dark.w {
                bytes[((y * w + x) * 4) as usize..][..4].copy_from_slice(&[20, 30, 40, 255]);
            }
        }
        Frame::from_bgra(w, h, bytes).unwrap()
    }

    fn area(x: u32, y: u32, w: u32, h: u32) -> Area {
        Area { x, y, w, h }
    }

    #[test]
    fn the_space_around_a_box_becomes_even() {
        let mut picture = page(200, 120, area(50, 20, 100, 60));
        // Faint dirt, like in a JPG.
        std::sync::Arc::make_mut(&mut picture.pixels)[4 * 7] = 246;
        let all = picture.rect();
        // It has 50, 20, 50 and 40.
        assert_eq!(even(&picture, all, &[]), Some(area(30, 0, 140, 100)));
        let done = area(30, 0, 140, 100);
        assert_eq!(even(&picture, done, &[]), None);
        // The box reaches the left side of this part, so only its height has
        // space on both sides.
        assert_eq!(
            even(&picture, area(60, 0, 140, 120), &[]),
            Some(area(60, 0, 140, 100))
        );
        // An arrow that someone drew into the space stays whole.
        let arrow = [area(10, 40, 40, 4)];
        assert_eq!(even(&picture, all, &arrow), Some(area(0, 10, 160, 80)));
        assert_eq!(
            even(&page(40, 40, area(0, 0, 0, 0)), area(0, 0, 40, 40), &[]),
            None
        );
    }
}
