//! Shows the webcam of a recording. It has a decoder of its own and draws
//! exactly what an export will have, at the size it has on screen.
use super::*;
use crate::draw::{Rect, rect};
use snipbara_engine::camera::Face;

pub(super) struct Lens {
    decoder: Decoder,
    clip: Clip,
    frames: u64,
    size: (u32, u32),
    frame: Original,
    tick: u64,
    wanted: u64,
    /// The camera can stop before the recording does.
    moment: u64,
    /// What the canvas has right now, and where.
    drawn: Option<(Face, (u32, u32), Original)>,
    at: (i32, i32),
}

impl Lens {
    pub fn open(clip: &Clip, wake: media::Wake) -> Option<Self> {
        let camera = clip.camera()?;
        let frame = camera.poster().clone();
        Some(Self {
            decoder: Decoder::open(camera.clone(), wake),
            clip: clip.clone(),
            frames: camera.frames(),
            size: (frame.width(), frame.height()),
            frame,
            tick: 0,
            wanted: 0,
            moment: 0,
            drawn: None,
            at: (0, 0),
        })
    }

    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    pub fn seek(&mut self, tick: u64, scrubbing: bool) {
        self.moment = tick;
        // The last picture stays if the camera stopped early.
        let tick = tick.min(self.frames - 1);
        if tick == self.wanted {
            return;
        }
        self.wanted = tick;
        if scrubbing {
            self.decoder.scrub(tick);
        } else {
            self.decoder.seek(tick);
        }
    }

    /// Returns whether there is a new picture. A camera has fewer of them than
    /// the recording has ticks.
    pub fn poll(&mut self) -> bool {
        let Some(Ok((tick, frame))) = self.decoder.poll() else {
            return false;
        };
        if tick.abs_diff(self.wanted) > self.tick.abs_diff(self.wanted) {
            return false;
        }
        let new = !frame.same(&self.frame);
        (self.tick, self.frame) = (tick, frame);
        new
    }
}

impl App {
    /// Prepare the camera for the next picture. Returns where it goes.
    pub(super) fn draw_face(&mut self) -> Option<Rect> {
        let open = self.now.open_mut()?;
        let Media::Ready {
            lens: Some(lens), ..
        } = &mut open.media
        else {
            return None;
        };
        let (ed, face) = (&open.editor, open.editor.edit.face?);
        if lens.clip.camera_hidden(lens.moment) {
            return None;
        }
        let crop = ed.layout(self.canvas.size()).crop;
        let scale = self.canvas.scale;
        let pixels = |v: f32| (v * scale).round().max(1.) as u32;
        let size = (pixels(crop.w), pixels(crop.h));
        let same = lens.drawn.as_ref().is_some_and(|(shape, room, seen)| {
            (*shape, *room) == (face, size) && seen.same(&lens.frame)
        });
        if !same {
            let bubble = face.bubble(&lens.frame, size);
            self.canvas.set_bubble(&bubble.frame);
            lens.at = (bubble.x, bubble.y);
            lens.drawn = Some((face, size, lens.frame.clone()));
        }
        let (w, h) = self.canvas.bubble_size();
        Some(rect(
            ((crop.x * scale).round() + lens.at.0 as f32) / scale,
            ((crop.y * scale).round() + lens.at.1 as f32) / scale,
            w as f32 / scale,
            h as f32 / scale,
        ))
    }
}
