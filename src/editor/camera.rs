//! Place the webcam on the recording. It can be dragged with no tool in hand
//! or with the camera tool.
use super::{Editor, Gesture, Layout, Point, Tool, rect};
use crate::{draw::Rect, media::Edit};
use snipbara_engine::camera::{Face, Shape};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cam {
    Shown,
    Shape(Shape),
    Mirror,
}

impl Editor {
    /// The recording also has pictures of this size from a camera.
    pub fn set_lens(&mut self, lens: Option<(u32, u32)>) {
        self.lens = lens;
    }

    pub fn has_camera(&self) -> bool {
        self.tools && self.lens.is_some()
    }

    /// Where the camera is on screen.
    pub fn face_rect(&self, layout: Layout) -> Option<Rect> {
        self.edit
            .face
            .and_then(|face| self.placed_face(face, layout))
    }

    fn placed_face(&self, face: Face, layout: Layout) -> Option<Rect> {
        let r = layout.crop;
        let size = (f64::from(r.w), f64::from(r.h));
        let [x, y, w, h] = face.place(size, self.lens?).map(|v| v as f32);
        Some(rect(r.x + x, r.y + y, w, h))
    }

    /// The whole camera, or a corner of its frame that changes the size.
    pub(super) fn hit_face(&self, p: Point, layout: Layout) -> Option<Gesture> {
        if !matches!(self.tool, Tool::Select | Tool::Camera) || self.inspecting {
            return None;
        }
        let r = self.face_rect(layout).filter(|_| self.tools)?;
        let corner = |x: f32, y: f32| (p.0 - x).hypot(p.1 - y) < 11.;
        if self.tool == Tool::Camera
            && [r.x, r.right()]
                .iter()
                .any(|&x| corner(x, r.y) || corner(x, r.bottom()))
        {
            return Some(Gesture::Face(true));
        }
        r.contains(p).then_some(Gesture::Face(false))
    }

    /// Follow the pointer with the center, or with a corner.
    pub(super) fn drag_face(
        &mut self,
        before: &Edit,
        start: Point,
        p: Point,
        layout: Layout,
        corner: bool,
    ) {
        let Some(old) = before.face else { return };
        let Some(from) = self.placed_face(old, layout) else {
            return;
        };
        let crop = layout.crop;
        let mid = from.mid();
        let mut face = old;
        if corner {
            let wide = 2. * (p.0 - mid.0).abs() * from.h / from.w;
            let high = (2. * (p.1 - mid.1).abs()).max(wide);
            let percent = (high / crop.w.min(crop.h) * 100.).round() as u8;
            face.size = percent.clamp(*Face::SIZE.start(), *Face::SIZE.end());
        }
        let to = if corner {
            mid
        } else {
            (mid.0 + p.0 - start.0, mid.1 + p.1 - start.1)
        };
        let part = |to: f32, from: f32, all: f32| ((to - from) / all).clamp(0., 1.);
        face.at = (part(to.0, crop.x, crop.w), part(to.1, crop.y, crop.h));
        // Remember where it ended up, not where the pointer went beyond that.
        if let Some(r) = self.placed_face(face, layout) {
            let (x, y) = r.mid();
            face.at = (part(x, crop.x, crop.w), part(y, crop.y, crop.h));
        }
        self.edit.face = Some(face);
    }

    pub fn film(&mut self, cam: Cam) {
        if !self.has_camera() {
            return;
        }
        self.finish_typing();
        let before = self.edit.clone();
        let mut face = self.face();
        match cam {
            Cam::Shape(shape) => face.shape = shape,
            Cam::Mirror => face.mirrored = !face.mirrored,
            Cam::Shown => {}
        }
        self.edit.face = (cam != Cam::Shown || self.edit.face.is_none()).then_some(face);
        if self.edit.face.is_none() {
            // Bring it back the way it was.
            self.hidden = Some(face);
        }
        self.remember(before);
    }

    /// How the camera looks, or would look.
    pub fn face(&self) -> Face {
        let usual = || self.source.face.unwrap_or_default();
        self.edit.face.or(self.hidden).unwrap_or_else(usual)
    }
}
