//! Drawings that go right into the pictures of a recording. Nobody can move
//! them later, and in return there is nothing left to encode at the end. What
//! was drawn where is kept beside the recording, for whoever wants to know what
//! someone pointed at.
use super::Edit;
#[cfg(any(target_os = "linux", test))]
use crate::frame::Frame;
use crate::{capture::Area, markup::Markup};
use anyhow::Result;
use std::{
    fs::{self, File},
    path::Path,
    sync::{Arc, nonpoison::Mutex},
};

pub(super) const FILE: &str = "drawn";

/// More would be a file that isn’t ours.
const MOST: u64 = 64 << 20;

#[derive(Clone, Default)]
pub(super) struct Inked(Arc<Mutex<Vec<Markup>>>);

impl Inked {
    pub fn set(&self, marks: Vec<Markup>) {
        *self.0.lock() = marks;
    }

    pub fn at(&self, tick: u64) -> Vec<Markup> {
        let marks = self.0.lock();
        marks.iter().filter(|m| m.active(tick)).cloned().collect()
    }

    /// For later, as far as the recording goes.
    pub fn keep(&self, dir: &Path, frames: u64) -> Result<()> {
        let mut marks = self.0.lock().clone();
        for mark in &mut marks {
            let span = mark.span().cloned().unwrap_or(0..frames);
            mark.set_span(Some(span.start..span.end.min(frames)));
        }
        marks.retain(|mark| mark.span().is_some_and(|span| !span.is_empty()));
        if !marks.is_empty() {
            fs::write(dir.join(FILE), serde_json::to_vec(&marks)?)?;
        }
        Ok(())
    }
}

pub(super) fn load(dir: &Path) -> Result<Arc<[Markup]>> {
    let path = dir.join(FILE);
    if !path.try_exists()? {
        return Ok(Arc::default());
    }
    anyhow::ensure!(fs::metadata(&path)?.len() <= MOST, "Too many drawings");
    let marks: Vec<Markup> = serde_json::from_reader(std::io::BufReader::new(File::open(path)?))?;
    Ok(marks.into())
}

/// Draw them over rows of pixels, each `pitch` bytes long. Only what lies under
/// them is touched, because a whole screen 60 times a second is a lot.
pub(super) fn paint(marks: &[Markup], full: Area, tick: u64, pixels: &mut [u8], pitch: usize) {
    let covers = marks.iter().filter_map(|mark| {
        let area = mark.cover(tick, full)?;
        // Its shadow reaches further.
        let more = (mark.size() * 3.).ceil() as u32 + 2;
        let (x, y) = (area.x.saturating_sub(more), area.y.saturating_sub(more));
        let right = (area.x + area.w + more).min(full.w);
        let bottom = (area.y + area.h + more).min(full.h);
        Some((x, y, right, bottom))
    });
    let all = covers.reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)));
    let Some((x, y, right, bottom)) = all else {
        return;
    };
    let part = Area {
        x,
        y,
        w: right - x,
        h: bottom - y,
    };
    let wide = part.w as usize * 4;
    let row = |y: usize| {
        let from = (part.y as usize + y) * pitch + part.x as usize * 4;
        from..from + wide
    };
    let mut patch = Vec::with_capacity(wide * part.h as usize);
    for y in 0..part.h as usize {
        patch.extend_from_slice(&pixels[row(y)]);
    }
    let mut edit = Edit::new(full, u64::MAX);
    edit.set_marks(marks.to_vec());
    edit.ink(full, tick, part, &mut patch);
    for (y, line) in patch.chunks_exact(wide).enumerate() {
        pixels[row(y)].copy_from_slice(line);
    }
}

/// The same on a picture of its own. The test builds it on every system,
/// because this once kept the release from compiling on Linux only.
#[cfg(any(target_os = "linux", test))]
pub(super) fn painted(marks: &[Markup], tick: u64, frame: &Frame) -> Frame {
    let mut frame = frame.clone();
    let (full, pitch) = (frame.rect(), frame.w as usize * 4);
    let pixels = Arc::make_mut(&mut frame.pixels);
    paint(marks, full, tick, pixels, pitch);
    frame
}

/// The recorder still shows the picture without it to whoever looks at it.
#[test]
fn a_drawing_goes_on_a_copy_of_the_picture() {
    let white = Frame::from_bgra(200, 100, vec![255; 200 * 100 * 4]).unwrap();
    let mut mark = Markup::ink(&[(40., 50.), (160., 50.)], 0xFF3B_30FF, 8.);
    mark.set_span(Some(10..20));
    let marks = [mark];
    let drawn = painted(&marks, 15, &white);
    assert_eq!(drawn.color((100, 50)), 0xFF_3B30);
    assert_eq!(drawn.color((100, 95)), 0xFF_FFFF);
    assert_eq!(white.color((100, 50)), 0xFF_FFFF);
    assert_eq!(painted(&marks, 25, &white).bgra(), white.bgra());
}
