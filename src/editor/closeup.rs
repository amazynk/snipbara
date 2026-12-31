//! Zoom into parts of a recording. The frame of the selected one lies on the
//! picture and its time under the filmstrip.
use super::{Drag, Editor, Gesture, Layout, Tool, timeline::Part};
use crate::draw::{Rect, rect};
use snipbara_engine::media::{self, Closeup};

type Point = (f32, f32);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Aim {
    Center,
    Corner,
}

impl Editor {
    /// The close-up that is selected.
    pub fn closeup(&self) -> Option<usize> {
        match self.part {
            Some(Part::Zoom(index)) if index < self.edit.closeups().len() => Some(index),
            _ => None,
        }
    }

    /// Whether the picture appears the way it will be saved. Drawing and
    /// cropping need all of it.
    pub(super) fn zoomed(&self) -> Option<media::View> {
        let working = matches!(self.tool, Tool::Mark(_) | Tool::Shape)
            || matches!(self.part, Some(Part::Zoom(_) | Part::Caption(_)))
            || self.selected.is_some()
            || self.cropping()
            || self.inspecting;
        if working && !self.playing {
            return None;
        }
        self.edit.view(self.frame)
    }

    pub fn can_suggest(&self) -> bool {
        !self.suggestions().is_empty()
    }

    fn suggestions(&self) -> Vec<Closeup> {
        let Some(trail) = self.edit.trail() else {
            return vec![];
        };
        let mut found = media::suggest(
            trail,
            self.edit.crop,
            self.source.until,
            u64::from(self.fps),
        );
        let old = self.edit.closeups();
        found.retain(|c| old.iter().all(|o| c.until <= o.from || o.until <= c.from));
        found
    }

    /// Add a close-up for every place where something was clicked.
    pub fn zoom_on_clicks(&mut self) {
        self.finish_typing();
        let before = self.edit.clone();
        let mut list = before.closeups().to_vec();
        list.extend(self.suggestions());
        list.sort_by_key(|c| c.from);
        self.edit.set_closeups(list);
        self.remember(before);
    }

    pub(super) fn refocus(&mut self, index: usize, change: impl FnOnce(&mut Closeup)) {
        let mut list = self.edit.closeups().to_vec();
        if let Some(closeup) = list.get_mut(index) {
            change(closeup);
            self.edit.set_closeups(list);
        }
    }

    /// What the selected close-up will show.
    pub fn closeup_frame(&self, image: Rect) -> Option<Rect> {
        let shot = self.edit.shot(self.closeup()?, self.frame)?;
        let view = shot.view(self.edit.crop);
        let [x, y, w, h] = view.map(|v| v as f32);
        let (left, top) = self.to_screen(image, (x, y));
        let (right, bottom) = self.to_screen(image, (x + w, y + h));
        Some(rect(left, top, right - left, bottom - top))
    }

    pub(super) fn hit_closeup(&self, p: Point, layout: Layout) -> Option<Aim> {
        let r = self.closeup_frame(layout.image)?;
        if !self.selection(layout.image).inset(-4.).contains(p) {
            return None;
        }
        let near = |a: f32, b: f32| (a - b).abs() < 11.;
        let corner = [r.x, r.right()].iter().any(|x| near(*x, p.0))
            && [r.y, r.bottom()].iter().any(|y| near(*y, p.1));
        Some(if corner { Aim::Corner } else { Aim::Center })
    }

    /// Pressing outside the frame brings it here.
    pub(super) fn begin_closeup(&mut self, aim: Aim, p: Point, layout: Layout) {
        let frame = self.closeup_frame(layout.image);
        if aim == Aim::Center
            && frame.is_some_and(|r| !r.contains(p))
            && let Some(index) = self.closeup()
        {
            let at = self.to_source(layout.image, p);
            self.refocus(index, |c| (c.at, c.follow) = (at, false));
        }
    }

    pub(super) fn aim(&mut self, aim: Aim, p: Point, layout: Layout) {
        let crop = self.edit.crop;
        let Some(Drag {
            start, origin_view, ..
        }) = &self.drag
        else {
            return;
        };
        let (start, origin) = (*start, *origin_view);
        match aim {
            Aim::Center => {
                let (Some(i), Some(origin)) = (self.closeup(), origin) else {
                    return;
                };
                let from = self.to_source(layout.image, start);
                let to = self.to_source(layout.image, p);
                // Start from what is visible, not from a center beyond it.
                let [x, y, w, h] = origin.view(crop).map(|v| v as f32);
                let at = (x + w / 2. + to.0 - from.0, y + h / 2. + to.1 - from.1);
                // Whoever moves it wants it there and not at the pointer.
                self.refocus(i, |c| (c.at, c.follow) = (at, false));
            }
            Aim::Corner => {
                let (Some(i), Some(origin)) = (self.closeup(), origin) else {
                    return;
                };
                let [x, y, w, h] = origin.view(crop).map(|v| v as f32);
                let mid = (x + w / 2., y + h / 2.);
                let to = self.to_source(layout.image, p);
                let across = 2. * (to.0 - mid.0).abs() / crop.w as f32;
                let down = 2. * (to.1 - mid.1).abs() / crop.h as f32;
                let scale = 1. / across.max(down).max(0.01);
                let scale = scale.clamp(1.2, *Closeup::SCALE.end());
                self.refocus(i, |c| (c.scale, c.at) = (scale, mid));
            }
        }
    }

    pub(super) fn origin_view(&self, kind: Gesture) -> Option<Closeup> {
        let i = match kind {
            Gesture::Aim(_) => self.closeup()?,
            _ => return None,
        };
        self.edit.shot(i, self.frame)
    }

    /// Whether the selected close-up follows the pointer. Nothing if it can't.
    pub fn zoom_follows(&self) -> Option<bool> {
        let follows = self.edit.closeups()[self.closeup()?].follow;
        let known = self.edit.trail().is_some_and(|t| t.located());
        known.then_some(follows)
    }

    /// Let it follow the pointer, or stay where it is now.
    pub fn toggle_zoom_follows(&mut self) {
        let (Some(index), Some(follows)) = (self.closeup(), self.zoom_follows()) else {
            return;
        };
        let before = self.edit.clone();
        let here = before.shot(index, self.frame).map(|s| s.at);
        self.refocus(index, |c| {
            c.follow = !follows;
            c.at = here.unwrap_or(c.at);
        });
        self.remember(before);
    }
}
