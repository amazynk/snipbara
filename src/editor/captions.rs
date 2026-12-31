//! Captions for what is said in a recording. Correcting one is typing on the
//! picture, like a label.
use super::{Editor, Layout, Point, Tool, rect, timeline::Part};
use snipbara_engine::{markup::Markup, media::Caption};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Say {
    /// Write captions from the sound, or stop doing that.
    Listen,
    Shown,
    /// Go to one of them.
    Go(usize),
    /// Correct one of them.
    Edit(usize),
    Remove,
}

impl Editor {
    /// Whether there is anything to listen to or to show.
    pub fn can_caption(&self) -> bool {
        self.tools
            && (self.tracks.enabled() && crate::speech::here() || !self.edit.captions().is_empty())
    }

    /// The caption that is selected.
    pub fn caption(&self) -> Option<usize> {
        match self.part {
            Some(Part::Caption(index)) => Some(index),
            _ => None,
        }
    }

    pub fn say(&mut self, say: Say) {
        self.finish_typing();
        let before = self.edit.clone();
        match say {
            Say::Listen => return,
            Say::Shown => {
                self.edit.captioned = !self.edit.captioned;
                self.part = None;
            }
            Say::Go(index) => {
                if let Some(caption) = self.edit.captions().get(index) {
                    self.frame = caption.from.clamp(self.edit.from, self.edit.until - 1);
                    self.snap();
                    self.follow(false);
                }
                return;
            }
            Say::Edit(index) => {
                self.pick(Part::Caption(index));
                if self.caption().is_some() {
                    self.type_caption(index, None);
                }
                return;
            }
            Say::Remove => {
                self.edit.set_captions(vec![]);
                self.edit.captioned = false;
                self.part = None;
            }
        }
        self.remember(before);
    }

    /// Take over what was heard as one undo step.
    pub fn set_captions(&mut self, captions: Vec<Caption>) {
        self.finish_typing();
        let before = self.edit.clone();
        self.edit.set_captions(captions);
        self.edit.captioned = true;
        self.part = None;
        self.remember(before);
    }

    /// The caption on the picture under the pointer.
    pub(super) fn hit_caption(&self, p: Point, layout: Layout) -> Option<(usize, Markup)> {
        if !self.tools || self.tool != Tool::Select || self.inspecting {
            return None;
        }
        // They keep their place while everything else is enlarged.
        let crop = self.edit.crop;
        let (sx, sy) = (layout.crop.w / crop.w as f32, layout.crop.h / crop.h as f32);
        let image = rect(
            layout.crop.x - crop.x as f32 * sx,
            layout.crop.y - crop.y as f32 * sy,
            self.full().w as f32 * sx,
            self.full().h as f32 * sy,
        );
        let at = self.to_source(image, p);
        let mut all = self.edit.captions_at(self.frame).into_iter();
        all.find(|(_, mark)| mark.hit(at, 4. / sx))
    }

    pub(super) fn under(&self, p: Point, layout: Layout) -> Option<Part> {
        self.hit_caption(p, layout).map(|(i, _)| Part::Caption(i))
    }

    /// A click selects a caption, and one more corrects it.
    pub(super) fn click_caption(&mut self, index: usize, p: Point, layout: Layout) {
        if self.part != Some(Part::Caption(index)) {
            self.pick(Part::Caption(index));
            return;
        }
        let at = self.to_source(layout.image, p);
        let mark = self.hit_caption(p, layout).map(|(_, mark)| mark);
        self.type_caption(index, mark.map(|m| m.text_index(at)));
    }
}
