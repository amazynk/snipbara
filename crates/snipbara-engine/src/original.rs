//! What was recorded, before anyone edited it.
use crate::{
    Turn,
    frame::{Area, Frame},
};
use std::sync::Arc;

/// A picture as it was recorded. It still shows what its edit covers, cuts out
/// or crops away. So nothing that copies, shares, shows or reads a picture
/// takes one of these, and only an [`Edit`](crate::media::Edit) makes a
/// [`Frame`] of it. Marking a frame as an original is always safe.
#[derive(Clone, Debug)]
pub struct Original {
    frame: Frame,
    /// How it is turned against the capture. An edit that turns it needs one
    /// that is turned the same way, see [`Edit::face`](crate::media::Edit::face).
    turn: Turn,
}

impl From<Frame> for Original {
    fn from(frame: Frame) -> Self {
        Self::turned(frame, Turn::default())
    }
}

impl Original {
    /// This frame is turned already.
    pub(crate) const fn turned(frame: Frame, turn: Turn) -> Self {
        Self { frame, turn }
    }

    pub const fn turn(&self) -> Turn {
        self.turn
    }

    /// The same picture turned like this.
    pub(crate) fn facing(&self, turn: Turn) -> Self {
        if self.turn == turn {
            return self.clone();
        }
        let by = self.turn.back().then(turn);
        Self::turned(by.frame(&self.frame), turn)
    }

    pub const fn width(&self) -> u32 {
        self.frame.width()
    }

    pub const fn height(&self) -> u32 {
        self.frame.height()
    }

    pub fn rect(&self) -> Area {
        self.frame.rect()
    }

    /// Some of it is see-through.
    pub const fn translucent(&self) -> bool {
        self.frame.translucent()
    }

    /// The same pixels in memory, so there is nothing new to show.
    pub fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.frame.pixels, &other.frame.pixels)
    }

    /// Everything that was recorded. Whoever asks for it has to cover what the
    /// edit covers, before anyone else can see it.
    pub const fn uncovered(&self) -> &Frame {
        &self.frame
    }

    /// The same without keeping the original.
    pub(crate) fn into_uncovered(self) -> Frame {
        self.frame
    }
}
