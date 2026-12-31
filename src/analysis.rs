//! Disposable, in-memory tools for the open capture. The recorder and the
//! playback decoder have no callbacks into this module.
mod cover;
#[cfg(target_os = "macos")]
mod hear;
#[cfg(target_os = "macos")]
mod label;
mod panel;
mod region;
mod scan;
mod since;
use crate::capture::Area;
#[cfg(target_os = "macos")]
pub use label::label;
pub use panel::Panel;
pub use region::copy_region;
#[cfg(target_os = "macos")]
pub use region::prepare;
pub use scan::{private, words};

use snipbara_engine::markup::Kind;
use std::ops::Range;

// What reads here. Every system brings the same three parts.
cfg_select! {
    target_os = "macos" => {
        use crate::macos::vision as reader;
    }
    _ => {
        use crate::linux::reading as reader;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Text,
    Find,
    #[cfg(target_os = "macos")]
    Speech,
    Privacy,
    /// What is different from an earlier picture.
    Changes,
}

impl Mode {
    /// It is about the words in the capture.
    pub fn reading(self) -> bool {
        match self {
            Self::Text | Self::Find => true,
            #[cfg(target_os = "macos")]
            Self::Speech => true,
            Self::Privacy | Self::Changes => false,
        }
    }

    pub fn searching(self) -> bool {
        match self {
            Self::Find => true,
            #[cfg(target_os = "macos")]
            Self::Speech => true,
            Self::Text | Self::Privacy | Self::Changes => false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Open(Mode),
    Quick,
    Close,
    Copy,
    All,
    Previous,
    Next,
    Toggle,
    Apply,
    Clear,
    Listen,
    /// Go to this match, or keep or skip this suggestion.
    Pick(usize),
    /// What the suggestions get covered with.
    Cover(Kind),
    /// Show the earlier picture, or the capture again.
    Turn(bool),
    /// Put both of them next to each other.
    Beside,
}

#[derive(Default)]
pub struct Batch {
    pub lines: Vec<Line>,
    pub masks: Vec<Suggestion>,
}

impl Batch {
    /// Everything somewhere else.
    fn turn(&mut self, place: impl Fn(Area) -> Area) {
        for line in &mut self.lines {
            line.area = place(line.area);
            for word in &mut line.words {
                word.area = place(word.area);
            }
        }
        for mask in &mut self.masks {
            mask.area = place(mask.area);
        }
    }

    /// How much text runs from side to side in it.
    fn upright(&self) -> usize {
        let lines = self.lines.iter().filter(|l| l.area.w >= l.area.h);
        lines.map(|line| line.text.len()).sum()
    }

    /// Hide what another reading of the same picture found as well.
    fn hide(&mut self, more: Vec<Suggestion>) {
        let inside = |a: Area, b: Area| {
            let (x, y) = (b.x + b.w / 2, b.y + b.h / 2);
            (a.x..a.x + a.w).contains(&x) && (a.y..a.y + a.h).contains(&y)
        };
        for mask in more {
            let known = self.masks.iter_mut().find(|known| {
                let same = inside(known.area, mask.area) || inside(mask.area, known.area);
                same && known.kind == mask.kind
            });
            match known {
                Some(known) => known.area = union(known.area, mask.area),
                None => self.masks.push(mask),
            }
        }
    }
}

pub struct Word {
    pub bytes: Range<usize>,
    pub area: Area,
    pub tick: u64,
}

pub struct Line {
    pub text: String,
    pub area: Area,
    pub words: Vec<Word>,
    // Speech may include trailing words from the next chunk to complete a
    // phrase, but only the owning chunk may report the start of a match.
    pub until: u64,
}

/// A QR code or barcode.
pub struct Code {
    pub text: String,
    pub area: Area,
    pub kind: &'static str,
}

pub struct Suggestion {
    pub area: Area,
    pub kind: &'static str,
    /// What it says, if it is something to read.
    pub text: String,
    pub selected: bool,
}

impl Suggestion {
    pub fn new(area: Area, kind: &'static str, text: &str) -> Self {
        Self {
            area,
            kind,
            text: text.to_owned(),
            selected: true,
        }
    }
}

pub fn union(a: Area, b: Area) -> Area {
    let x = a.x.min(b.x);
    let y = a.y.min(b.y);
    Area {
        x,
        y,
        w: (a.x + a.w).max(b.x + b.w) - x,
        h: (a.y + a.h).max(b.y + b.h) - y,
    }
}
