//! Choose what surrounds the picture. Each choice is one undo step.
use super::Editor;
use snipbara_engine::backdrop::{Backdrop, CORNERS, Fill, SHADOW, Wall};

pub const COLORS: [[u32; 2]; 8] = [
    [0x0c4a55ff, 0x6fc4b1ff],
    [0x20344fff, 0xe9a779ff],
    [0x2f4a3cff, 0xb9cf8fff],
    [0x3b2747ff, 0xd78aa0ff],
    [0x4e8fd0ff, 0xd8ecf7ff],
    [0xd9b48aff, 0xf6ead7ff],
    [0x10191dff, 0x2b3a41ff],
    [0xffffffff, 0xeef1f1ff],
];
pub const RATIOS: [Option<(u8, u8)>; 5] = [
    None,
    Some((1, 1)),
    Some((4, 3)),
    Some((16, 9)),
    Some((9, 16)),
];

pub const DEFAULT: Backdrop = Backdrop {
    fill: Fill::Colors,
    colors: COLORS[0],
    padding: 8.,
    corners: CORNERS,
    shadow: SHADOW,
    ratio: None,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    None,
    Colors(usize),
    /// The capture itself, blurred.
    Capture,
    /// Somebody's own picture. Choosing it twice asks for another one.
    Picture,
    Ratio(Option<(u8, u8)>),
    /// One of those that someone kept.
    Saved(usize),
    /// Keep this one to use it again.
    Save,
    Forget(usize),
    /// Put this one behind every new picture, or none.
    Always(bool),
}

impl Editor {
    pub fn look(&mut self, look: Look) {
        self.finish_typing();
        let mut next = self.edit.backdrop.unwrap_or(self.style.backdrop);
        match look {
            Look::None => {
                self.set_backdrop(None);
                return;
            }
            Look::Colors(i) => (next.fill, next.colors) = (Fill::Colors, COLORS[i]),
            Look::Capture => next.fill = Fill::Capture,
            Look::Picture => next.fill = Fill::Picture,
            Look::Ratio(ratio) => next.ratio = ratio,
            // The app has these, see `App::hang`.
            Look::Saved(_) | Look::Save | Look::Forget(_) | Look::Always(_) => return,
        }
        if next.fill == Fill::Picture && self.wall.is_none() {
            next.fill = Fill::Colors;
        }
        // They stand for the picture where there is no room for it.
        if next.fill == Fill::Picture
            && let Some(wall) = &self.wall
        {
            next.colors = wall.colors();
        }
        self.style.backdrop = next;
        self.set_backdrop(Some(next));
    }

    /// Take over what is around another capture.
    pub fn wear(&mut self, backdrop: Backdrop, wall: Option<Wall>) {
        self.finish_typing();
        if wall.is_some() {
            self.wall = wall;
        }
        self.style.backdrop = backdrop;
        self.set_backdrop(Some(backdrop));
    }

    fn set_backdrop(&mut self, backdrop: Option<Backdrop>) {
        let before = self.edit.clone();
        self.edit.backdrop = backdrop;
        let hung = backdrop.is_some_and(|b| b.fill == Fill::Picture);
        self.edit.wall = self.wall.clone().filter(|_| hung);
        self.remember(before);
    }
}
