use super::Feed;
use crate::capture::{Frame, SourceFrame};
use anyhow::Result;
use std::{
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

/// A simple face that looks around.
pub(super) fn run(feed: &Arc<Feed>) -> Result<()> {
    const SIZE: (usize, usize) = (1280, 720);
    let start = Instant::now();
    let mut count = 0;
    while !feed.done() {
        let t = start.elapsed().as_secs_f32();
        let look = ((t * 1.3).sin() * 90., (t * 0.9).cos() * 30.);
        let mut pixels = vec![0; SIZE.0 * SIZE.1 * 4];
        for (i, px) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let x = (i % SIZE.0) as f32 - 640.;
            let y = (i / SIZE.0) as f32 - 380.;
            let near = |cx: f32, cy: f32, r: f32| (x - cx).hypot(y - cy) < r;
            *px = if near(look.0 - 75., look.1 - 40., 24.) || near(look.0 + 75., look.1 - 40., 24.)
            {
                [60, 40, 30, 255]
            } else if near(look.0, look.1 + 40., 90.)
                && !near(look.0, look.1 + 25., 90.)
                && y > look.1 + 60.
            {
                [70, 60, 200, 255]
            } else if near(0., 0., 250.) {
                [120, 190, 250, 255]
            } else {
                [(170. - y / 6.) as u8, (140. - y / 8.) as u8, 90, 255]
            };
        }
        let frame = Frame::from_bgra(SIZE.0 as u32, SIZE.1 as u32, pixels)?;
        feed.push(SourceFrame::Packed(frame), Instant::now());
        count += 1;
        let next = start + Duration::from_secs(1) * count / 30;
        thread::sleep(next.saturating_duration_since(Instant::now()));
    }
    Ok(())
}
