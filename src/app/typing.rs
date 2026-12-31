//! One line that someone types into something that floats on Linux. The window
//! gets its keys from winit, and these come as numbers and letters.
use crate::{
    caret::{Caret, Stride},
    linux::float::Stroke,
    ui::Written,
};
use winit::{
    keyboard::{KeyCode, PhysicalKey},
    platform::scancode::PhysicalKeyExtScancode,
};

#[derive(Default)]
pub struct Typing {
    pub text: String,
    pub caret: Caret,
}

/// What a key does to it.
#[derive(PartialEq, Eq, Debug)]
pub enum Typed {
    /// Nothing, or the caret moved.
    Nothing,
    Changed,
    /// Enter, or Esc.
    Done(bool),
    /// Take the selected part along to another app.
    Copy(String),
    Paste,
}

impl Typing {
    pub fn written<'a>(&'a self, hint: &'a str) -> Written<'a> {
        Written {
            text: &self.text,
            caret: self.caret,
            hint,
            font: crate::draw::regular(13.),
        }
    }

    pub fn insert(&mut self, typed: &str) {
        self.caret.insert(&mut self.text, typed, false);
    }

    pub fn press(&mut self, stroke: Stroke) -> Typed {
        use KeyCode::*;
        let held = stroke.held.state();
        let (ctrl, shift) = (held.control_key(), held.shift_key());
        // The letter and not its place, which another layout has elsewhere.
        let letter = stroke.letter.filter(|_| !held.alt_key());
        if ctrl && let Some(letter) = letter {
            let part = self.caret.part().map(|part| self.text[part].to_owned());
            match (letter.to_ascii_lowercase(), part) {
                ('a', _) => self.caret = Caret::everything(&self.text),
                ('c', Some(part)) => return Typed::Copy(part),
                ('x', Some(part)) => {
                    self.caret.cut(&mut self.text);
                    return Typed::Copy(part);
                }
                ('v', _) => return Typed::Paste,
                _ => {}
            }
            return Typed::Nothing;
        }
        let by = if ctrl { Stride::Word } else { Stride::Letter };
        let PhysicalKey::Code(key) = PhysicalKey::from_scancode(stroke.key) else {
            return Typed::Nothing;
        };
        match key {
            Enter | NumpadEnter => return Typed::Done(true),
            Escape => return Typed::Done(false),
            Backspace | Delete => {
                self.caret.erase(&mut self.text, key == Delete, by);
                return Typed::Changed;
            }
            ArrowLeft | ArrowRight => {
                self.caret.step(&self.text, key == ArrowRight, by, shift);
            }
            Home | End => {
                self.caret.step(&self.text, key == End, Stride::Line, shift);
            }
            _ => {
                if let Some(letter) = letter {
                    self.insert(letter.encode_utf8(&mut [0; 4]));
                    return Typed::Changed;
                }
            }
        }
        Typed::Nothing
    }
}
