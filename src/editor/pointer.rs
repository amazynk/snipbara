//! Change how a recorded pointer looks. Each choice is one undo step.
use super::Editor;
use snipbara_engine::{media::Edit, pointer::Look};

/// Looks the same as the recording, so there is nothing to draw.
const PLAIN: Look = Look {
    size: 100,
    smooth: false,
    clicks: false,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Show {
    Shown,
    Smooth,
    Clicks,
    /// The shortcuts that were pressed.
    Keys,
}

impl Editor {
    /// Whether this recording kept its pointer apart from the picture.
    pub fn has_pointer(&self) -> bool {
        self.tools && self.edit.trail().is_some_and(|t| t.separable())
    }

    /// Whether anything was clicked, as far as the recording knows.
    pub fn has_clicks(&self) -> bool {
        let mut trail = self.edit.trail().into_iter();
        self.tools && trail.any(|t| t.presses().next().is_some())
    }

    /// Whether shortcuts were recorded.
    pub fn has_keys(&self) -> bool {
        self.tools && self.edit.trail().is_some_and(|t| t.has_keys())
    }

    pub fn pointer(&self) -> Look {
        self.edit.pointer.unwrap_or(PLAIN)
    }

    pub(super) fn set_pointer_size(&mut self, size: u16) {
        let look = Look {
            size,
            ..self.pointer()
        };
        self.edit.pointer = (look != PLAIN).then_some(look);
    }

    pub fn show_pointer(&mut self, show: Show) {
        if !self.has_pointer() && !self.has_keys() {
            return;
        }
        self.finish_typing();
        let mut look = self.pointer();
        match show {
            // It comes back the way it was.
            Show::Shown if look.size == 0 => look.size = self.pointer_size,
            Show::Shown => (self.pointer_size, look.size) = (look.size, 0),
            Show::Smooth => look.smooth = !look.smooth,
            Show::Clicks => look.clicks = !look.clicks,
            Show::Keys => {}
        }
        let before = self.edit.clone();
        if show == Show::Keys {
            self.edit.keys = !self.edit.keys;
        }
        self.edit.pointer = (look != PLAIN).then_some(look);
        self.remember(before);
    }

    /// The finished recording knows more than its preview did.
    pub fn complete(&mut self, original: &Edit) {
        let attach = |edit: &mut Edit| {
            edit.belong_to(original);
            edit.keys = original.keys;
            edit.face = original.face;
        };
        attach(&mut self.source);
        attach(&mut self.opened);
        attach(&mut self.edit);
        self.undo.iter_mut().chain(&mut self.redo).for_each(attach);
        if let Some(drag) = &mut self.drag {
            attach(&mut drag.before);
        }
    }
}
