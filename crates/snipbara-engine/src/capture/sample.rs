use super::{Duration, Feed, Instant, Result, thread};

// A user-selectable motion sample for trying the controls without authorizing
// screen access. It uses the same crop, clock, encoder and editor as a display.
pub(super) fn run(feed: &Feed, fps: u32) -> Result<()> {
    let (w, h) = (960usize, 540usize);
    let mut base = vec![0u8; w * h * 4];
    for (i, px) in base.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let x = (i % w) as f32 / w as f32;
        let y = (i / w) as f32 / h as f32;
        let t = (x * 4.2 + y * 1.6).sin() * 0.18 + x;
        let band = (y - 0.16 * (x * 5.0).sin()) * 4.0;
        let a = if band > 3.0 {
            0.35
        } else if band > 2.1 {
            0.55
        } else if band > 1.35 {
            0.76
        } else {
            1.
        };
        px.copy_from_slice(&[
            ((180. + 30. * t) * a) as u8,
            ((206. - 55. * t) * a) as u8,
            ((34. + 75. * t) * a) as u8,
            255,
        ]);
    }
    let start = Instant::now();
    while !feed.done() {
        if !feed.needs_pixels() {
            thread::sleep(Duration::from_millis(10));
            continue;
        }
        let t = start.elapsed().as_secs_f32() * 1.2;
        let mut pixels = base.clone();
        let cx = (480. + 300. * t.cos()) as usize;
        let cy = (245. + 125. * (t * 1.7).sin()) as usize;
        for y in cy - 66..=cy + 66 {
            for x in cx - 66..=cx + 66 {
                let r = (x.abs_diff(cx).pow(2) + y.abs_diff(cy).pow(2)) as f32;
                if r < 65. * 65. {
                    let off = 4 * (y * w + x);
                    let p = if r < 54. * 54. {
                        [79, 105, 255, 255]
                    } else {
                        [252, 255, 255, 255]
                    };
                    pixels[off..off + 4].copy_from_slice(&p);
                }
            }
        }
        feed.push(w as u32, h as u32, w * 4, &pixels);
        thread::sleep(Duration::from_secs_f64(1. / fps as f64));
    }
    Ok(())
}
