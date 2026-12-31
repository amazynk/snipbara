//! Write the pointer down while a recording runs. A desktop on Wayland sends
//! it beside the picture, so it is exact and nothing has to be compared.
//! Which button was pressed is something that no desktop there tells.
use super::{NONE, write_moment, write_shape};
use crate::{
    capture::cursor::{Image, Pointer},
    frame::Area,
};
use anyhow::Result;
use std::{
    fs::File,
    io::{BufWriter, Write},
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

/// Owns the side file.
pub(crate) struct Log {
    out: BufWriter<File>,
    /// A shape that changes comes back later, like the busy one.
    shapes: Vec<Arc<Image>>,
    last: Pointer,
    flushed: Instant,
}

impl Log {
    pub fn start(path: PathBuf) -> Result<Self> {
        Ok(Self {
            out: BufWriter::new(File::create_new(path)?),
            shapes: vec![],
            last: Pointer::Unknown,
            flushed: Instant::now(),
        })
    }

    /// The movie shows this pointer from this tick on.
    pub fn written(&mut self, pointer: &Pointer, tick: u64) -> Result<()> {
        let same = match (&self.last, pointer) {
            (Pointer::Absent, Pointer::Absent) => true,
            (Pointer::At(a), Pointer::At(b)) => Arc::ptr_eq(a, b),
            // It only stays that way if the desktop never says anything.
            (_, Pointer::Unknown) => true,
            (_, Pointer::Absent | Pointer::At(_)) => false,
        };
        if same {
            return Ok(());
        }
        self.last = pointer.clone();
        let nothing = Area::full(0, 0);
        match pointer {
            Pointer::At(spot) => {
                let shape = self.shape(&spot.image)?;
                let place = (spot.at.0 as f32, spot.at.1 as f32, shape);
                write_moment(&mut self.out, tick, place, spot.area, &spot.under)?;
            }
            Pointer::Absent | Pointer::Unknown => {
                write_moment(&mut self.out, tick, (0., 0., NONE), nothing, &[])?;
            }
        }
        // A crash costs no more than this.
        if self.flushed.elapsed() > Duration::from_secs(1) {
            self.flushed = Instant::now();
            self.out.flush()?;
        }
        Ok(())
    }

    fn shape(&mut self, image: &Arc<Image>) -> Result<u16> {
        let known = |old: &Arc<Image>| Arc::ptr_eq(old, image) || **old == **image;
        if let Some(index) = self.shapes.iter().position(known) {
            return Ok(index as u16);
        }
        // More than anyone draws. Then the last one has to do.
        if self.shapes.len() < 1000 {
            write_shape(
                &mut self.out,
                (image.w, image.h, &image.pixels),
                (image.w as f32, image.h as f32),
                (image.hot.0 as f32, image.hot.1 as f32),
            )?;
            self.shapes.push(image.clone());
        }
        Ok(self.shapes.len() as u16 - 1)
    }

    pub fn finish(mut self) -> Result<()> {
        Ok(self.out.flush()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        capture::cursor::Cursor,
        pointer::{Look, Track},
    };

    /// What someone hides afterwards is gone, and it can be drawn elsewhere.
    #[test]
    fn a_written_pointer_can_be_removed() {
        let crop = Area {
            x: 40,
            y: 20,
            w: 80,
            h: 60,
        };
        let clean: Vec<u8> = (0..80 * 60 * 4).map(|n| (n / 7 % 251) as u8).collect();
        let black = [[0, 0, 0, 255u8]; 64].concat();
        let image = Image::new((8, 8), (2, 1), 32, false, &black).map(Arc::new);
        let path = std::env::temp_dir().join(format!("snipbara-pointer-{}", std::process::id()));
        let mut log = Log::start(path.clone()).unwrap();
        let mut frames = vec![];
        for (tick, at) in [Some((60, 40)), Some((118, 78)), None]
            .into_iter()
            .enumerate()
        {
            let mut data = clean.clone();
            let cursor = Cursor {
                known: true,
                at,
                image: image.clone(),
            };
            let pointer = cursor.draw(crop, &mut data);
            log.written(&pointer, tick as u64).unwrap();
            // The same picture once more.
            log.written(&pointer, tick as u64).unwrap();
            frames.push(data);
        }
        log.finish().unwrap();
        let track = Track::load(&path, Area::full(80, 60), 30, 3)
            .unwrap()
            .unwrap();
        std::fs::remove_file(path).unwrap();
        assert_eq!(track.position(0), Some((20., 20.)));
        assert_eq!(track.position(2), None);
        let hidden = Look {
            size: 0,
            smooth: false,
            clicks: false,
        };
        for (tick, data) in frames.into_iter().enumerate() {
            assert_eq!(data != clean, tick < 2);
            let mut pixels = data.as_chunks::<4>().0.to_vec();
            if let Some(cursor) = track.cursor(hidden, tick as u64) {
                cursor.paint(Area::full(80, 60), &mut pixels);
            }
            let opaque = |p: &[u8; 4]| [p[0], p[1], p[2]];
            let left = pixels.iter().map(opaque);
            assert!(
                left.eq(clean.as_chunks::<4>().0.iter().map(opaque)),
                "{tick}"
            );
        }
    }
}
