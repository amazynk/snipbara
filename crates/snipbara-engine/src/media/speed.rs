//! Parts of a recording that play faster or slower.
use crate::audio::{FASTEST, Stretch};
use std::ops::Range;

/// Source ticks that don't play at the recorded speed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Speed {
    pub from: u64,
    pub until: u64,
    pub percent: u16,
}

impl Speed {
    /// What the editor offers besides the recorded speed.
    pub const CHOICES: [u16; 5] = [50, 150, 200, 400, 800];

    pub(super) fn valid(self, frames: u64) -> bool {
        self.from < self.until && self.until <= frames && Self::CHOICES.contains(&self.percent)
    }
}

/// A stretch of the edited clip that plays at one speed. Its ticks are counted
/// from where the source of the whole piece starts.
#[derive(Clone, Debug)]
pub(crate) struct Piece {
    pub source: Range<u64>,
    percent: u64,
    pub shown: Range<u64>,
}

impl Piece {
    pub fn new(source: Range<u64>, percent: u16) -> Self {
        let mut piece = Self {
            source,
            percent: percent.into(),
            shown: 0..0,
        };
        piece.shown.end = piece.after(piece.source.end);
        piece
    }

    pub fn len(&self) -> u64 {
        self.shown.end - self.shown.start
    }

    pub fn retimed(&self) -> bool {
        self.percent != 100
    }

    pub fn silent(&self) -> bool {
        self.percent > FASTEST
    }

    /// The source tick on show.
    pub fn tick(&self, at: u64) -> u64 {
        (self.source.start + at * self.percent / 100).min(self.source.end - 1)
    }

    /// The first tick of this piece that shows a source tick or a later one.
    pub fn after(&self, tick: u64) -> u64 {
        let ahead = tick.clamp(self.source.start, self.source.end) - self.source.start;
        (ahead * 100).div_ceil(self.percent)
    }

    /// Only some of its ticks, counted like `shown`.
    pub fn part(&self, shown: Range<u64>) -> Self {
        Self {
            shown,
            ..self.clone()
        }
    }

    pub fn stretch(&self, step: u64) -> Stretch {
        Stretch {
            source: self.source.start * step..self.source.end * step,
            percent: self.percent,
            shown: self.shown.start * step..self.shown.end * step,
        }
    }
}
