//! The caret of a text being typed. Notes and labels share its rules.
use std::ops::Range;

#[derive(Clone, Copy, Default, Debug)]
pub struct Caret {
    /// Byte offset of the next character.
    pub at: usize,
    /// Where the selection began. The next key replaces what is selected.
    from: Option<usize>,
}

/// How far a key moves.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Stride {
    Letter,
    Word,
    Line,
    Text,
}

impl Caret {
    pub const fn at(at: usize) -> Self {
        Self { at, from: None }
    }

    pub const fn end(text: &str) -> Self {
        Self::at(text.len())
    }

    pub const fn everything(text: &str) -> Self {
        Self {
            at: text.len(),
            from: Some(0),
        }
    }

    /// The word around this place.
    pub fn word(text: &str, at: usize) -> Self {
        let inside = |c: char| c.is_alphanumeric() || c == '_';
        let edge = |(i, c): (usize, char)| (!inside(c)).then_some(i + c.len_utf8());
        let start = text[..at].char_indices().rev().find_map(edge).unwrap_or(0);
        let end = text[at..]
            .find(|c| !inside(c))
            .map_or(text.len(), |i| at + i);
        Self {
            at: end,
            from: Some(start).filter(|s| *s < end),
        }
    }

    /// What is selected, if anything.
    pub fn part(&self) -> Option<Range<usize>> {
        let from = self.from.filter(|from| *from != self.at)?;
        Some(from.min(self.at)..from.max(self.at))
    }

    /// Select from where the caret was, or go on with that.
    pub fn reach(&mut self, at: usize) {
        self.from.get_or_insert(self.at);
        self.at = at;
    }

    /// Take the selected part out of the text.
    pub fn cut(&mut self, text: &mut String) -> bool {
        let part = self.part();
        self.from = None;
        if let Some(part) = &part {
            self.at = part.start;
            text.replace_range(part.clone(), "");
        }
        part.is_some()
    }

    pub fn insert(&mut self, text: &mut String, typed: &str, lines: bool) {
        self.cut(text);
        let room = 1000usize.saturating_sub(text.chars().count());
        let typed: String = typed
            .replace("\r\n", "\n")
            .chars()
            .map(|c| match c {
                '\n' | '\r' if lines => '\n',
                c if c.is_whitespace() => ' ',
                c => c,
            })
            .filter(|c| !c.is_control() || *c == '\n')
            .take(room)
            .collect();
        text.insert_str(self.at, &typed);
        self.at += typed.len();
    }

    fn next(self, text: &str, right: bool, by: Stride) -> usize {
        let (before, after) = text.split_at(self.at);
        let inside = |c: char| c.is_alphanumeric() || c == '_';
        match (by, right) {
            (Stride::Text, true) => text.len(),
            (Stride::Text, false) => 0,
            (Stride::Line, true) => after.find('\n').map_or(text.len(), |i| self.at + i),
            (Stride::Line, false) => before.rfind('\n').map_or(0, |i| i + 1),
            (Stride::Word, true) => {
                let word = after.find(inside).unwrap_or(after.len());
                let rest = &after[word..];
                self.at + word + rest.find(|c| !inside(c)).unwrap_or(rest.len())
            }
            (Stride::Word, false) => {
                let word = before.trim_end_matches(|c| !inside(c));
                word.trim_end_matches(inside).len()
            }
            (Stride::Letter, true) => self.at + after.chars().next().map_or(0, char::len_utf8),
            (Stride::Letter, false) => before.char_indices().next_back().map_or(0, |(i, _)| i),
        }
    }

    /// Move, or select up to there.
    pub fn step(&mut self, text: &str, right: bool, by: Stride, select: bool) {
        let part = self.part();
        if select {
            self.reach(self.next(text, right, by));
        } else {
            // A letter from a selection only leaves it.
            self.at = match part {
                Some(part) if by == Stride::Letter => [part.start, part.end][usize::from(right)],
                _ => self.next(text, right, by),
            };
            self.from = None;
        }
    }

    pub fn erase(&mut self, text: &mut String, right: bool, by: Stride) {
        if self.part().is_none() {
            self.from = None;
            self.reach(self.next(text, right, by));
        }
        self.cut(text);
    }
}
