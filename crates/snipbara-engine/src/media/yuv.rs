//! Limited-range BT.601 for the Windows NV12 and Linux I420 codec inputs.
//! Chroma is averaged inside the crop. Odd edges use black for padding.
use super::Video;
use crate::capture::Frame;
use anyhow::{Result, ensure};

pub(super) fn len(video: Video) -> usize {
    let (w, h) = video.size();
    w as usize * h as usize * 3 / 2
}

pub(super) fn encode<const NV12: bool>(src: &Frame, v: Video, out: &mut [u8]) -> Result<()> {
    let a = v.area.checked(src.w, src.h)?;
    let (w, h) = v.size();
    let (w, h) = (w as usize, h as usize);
    ensure!(out.len() == len(v), "Wrong input buffer size");
    let (y, uv) = out.split_at_mut(w * h);
    let stride = src.w as usize * 4;
    let start = a.y as usize * stride + a.x as usize * 4;
    let row = |i: usize| -> &[u8] {
        if i >= a.h as usize {
            return &[];
        }
        let offset = start + i * stride;
        &src.pixels[offset..offset + a.w as usize * 4]
    };
    for line in (0..h).step_by(2) {
        let top = row(line);
        let bottom = row(line + 1);
        for x in (0..w).step_by(2) {
            let mut r = 0;
            let mut g = 0;
            let mut b = 0;
            for (dy, pixels) in [top, bottom].into_iter().enumerate() {
                for dx in 0..2 {
                    let off = (x + dx) * 4;
                    let (red, green, blue) = if off + 3 <= pixels.len() {
                        (
                            pixels[off + 2] as i32,
                            pixels[off + 1] as i32,
                            pixels[off] as i32,
                        )
                    } else {
                        (0, 0, 0)
                    };
                    r += red;
                    g += green;
                    b += blue;
                    y[(line + dy) * w + x + dx] =
                        (((66 * red + 129 * green + 25 * blue + 128) >> 8) + 16) as u8;
                }
            }
            let u = (((-38 * r - 74 * g + 112 * b + 512) >> 10) + 128) as u8;
            let v = (((112 * r - 94 * g - 18 * b + 512) >> 10) + 128) as u8;
            let n = (line / 2) * (w / 2) + x / 2;
            if NV12 {
                uv[n * 2] = u;
                uv[n * 2 + 1] = v;
            } else {
                uv[n] = u;
                uv[n + w * h / 4] = v;
            }
        }
    }
    Ok(())
}

pub(super) fn decode<const NV12: bool>(
    video: Video,
    planes: [&[u8]; 3],
    strides: [usize; 3],
) -> Result<Frame> {
    let (w, h) = (video.area.w, video.area.h);
    let (width, height) = video.size();
    for i in 0..if NV12 { 2 } else { 3 } {
        let cols = if i == 0 || NV12 { width } else { width / 2 } as usize;
        let rows = if i == 0 { height } else { height / 2 } as usize;
        ensure!(
            strides[i] >= cols && planes[i].len() >= strides[i] * rows,
            "Short decoded video plane"
        );
    }
    let mut pixels = Vec::with_capacity(w as usize * h as usize * 4);
    let rgb = |x: i32| ((x + 128) >> 8).clamp(0, 255) as u8;
    for line in 0..h as usize {
        let row = &planes[0][line * strides[0]..][..w as usize];
        let chroma = (line / 2) * strides[1];
        for (x, &luma) in row.iter().enumerate() {
            let (u, v) = if NV12 {
                let i = chroma + (x & !1);
                (planes[1][i], planes[1][i + 1])
            } else {
                (
                    planes[1][chroma + x / 2],
                    planes[2][line / 2 * strides[2] + x / 2],
                )
            };
            let (c, d, e) = (
                298 * (i32::from(luma) - 16),
                i32::from(u) - 128,
                i32::from(v) - 128,
            );
            pixels.extend_from_slice(&[
                rgb(c + 516 * d),
                rgb(c - 100 * d - 208 * e),
                rgb(c + 409 * e),
                255,
            ]);
        }
    }
    Ok(Frame {
        w,
        h,
        translucent: false,
        pixels: pixels.into(),
    })
}
