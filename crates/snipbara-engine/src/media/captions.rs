//! What people say in a recording, shown at the bottom of the picture. Every
//! word keeps its time, so cutting out a mistake removes its words as well.
use std::{borrow::Cow, ops::Range, sync::Arc};

/// Letters that people can read in the time it takes to say them.
const LONGEST: usize = 64;
/// More than anyone says before the caption changes.
const LIMIT: usize = 4096;

/// A recognized word with the punctuation and the space after it.
#[derive(Clone, Debug)]
pub struct Word {
    pub from: u64,
    pub until: u64,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Timed {
    from: u64,
    until: u64,
    /// Where the word ends in the text of its caption.
    end: usize,
}

/// One caption, in source ticks.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Caption {
    pub from: u64,
    pub until: u64,
    text: Arc<str>,
    words: Arc<[Timed]>,
}

impl Caption {
    /// Split what was said into captions that end where a sentence or a pause
    /// does. The words are in order and from one track.
    pub fn group(words: &[Word], fps: u32, frames: u64) -> Vec<Self> {
        let fps = u64::from(fps);
        let ends = |a: &Word, b: &Word| {
            let pause = b.from.saturating_sub(a.until);
            let stop = a
                .text
                .trim_end()
                .ends_with(['.', '?', '!', '…', '。', '？', '！']);
            pause * 10 > fps * 8 || (stop && pause * 10 > fps)
        };
        let mut list: Vec<Self> = words
            .chunk_by(|a, b| !ends(a, b))
            .flat_map(split)
            .filter_map(Self::new)
            .collect();
        for i in 0..list.len() {
            // Stay a little longer, but never into the next one.
            let next = list.get(i + 1).map_or(frames, |n| n.from);
            let now = &mut list[i];
            let wish = (now.until + fps / 2).max(now.from + fps);
            now.until = wish.min(next).max(now.from + 1);
        }
        list.retain(|c| c.until <= frames);
        list
    }

    fn new(words: &[Word]) -> Option<Self> {
        let mut text = String::new();
        let mut timed = vec![];
        for word in words {
            text.push_str(&word.text);
            timed.push(Timed {
                from: word.from,
                until: word.until.max(word.from + 1),
                end: text.len(),
            });
        }
        let length = text.trim_end().len();
        text.truncate(length);
        for word in &mut timed {
            word.end = word.end.min(length);
        }
        (!text.is_empty()).then(|| Self {
            from: words[0].from,
            until: words[words.len() - 1].until,
            text: text.into(),
            words: timed.into(),
        })
    }

    pub(super) fn valid(&self, frames: u64) -> bool {
        let mut last = 0;
        self.from < self.until
            && self.until <= frames
            && self.text.len() <= LIMIT
            && !self.words.is_empty()
            && self.words.iter().all(|w| {
                let start = std::mem::replace(&mut last, w.end);
                w.from < w.until && self.text.get(start..w.end).is_some()
            })
            && last == self.text.len()
    }

    /// The words that can still be heard in these parts of the recording.
    pub(crate) fn text(&self, heard: &[Range<u64>]) -> Cow<'_, str> {
        let mut start = 0;
        let mut left = String::new();
        let mut whole = true;
        for word in &*self.words {
            let middle = word.from.midpoint(word.until);
            if heard.iter().any(|part| part.contains(&middle)) {
                left.push_str(&self.text[start..word.end]);
            } else {
                whole = false;
            }
            start = word.end;
        }
        if whole {
            Cow::Borrowed(&self.text)
        } else {
            Cow::Owned(left.trim().to_owned())
        }
    }

    /// Correct the words that can be heard. The new ones share their time.
    pub fn rewrite(&self, heard: &[Range<u64>], text: &str) -> Self {
        let old: Vec<_> = self
            .words
            .iter()
            .filter(|w| {
                let middle = w.from.midpoint(w.until);
                heard.iter().any(|part| part.contains(&middle))
            })
            .collect();
        let mut end = text.len().min(LIMIT);
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        let text = &text[..end];
        // Each word reaches to the start of the next.
        let mut ends: Vec<usize> = text
            .char_indices()
            .zip(text.chars().skip(1))
            .filter(|((_, a), b)| a.is_whitespace() && !b.is_whitespace())
            .map(|((at, a), _)| at + a.len_utf8())
            .collect();
        ends.push(text.len());
        let (new, all) = (ends.len(), old.len());
        let words = ends.into_iter().enumerate().map(|(i, end)| {
            let first = old[(i * all / new).min(all - 1)];
            let last = old[((i + 1) * all).div_ceil(new) - 1];
            Timed {
                from: first.from,
                until: last.until,
                end,
            }
        });
        if all == 0 {
            return self.clone();
        }
        Self {
            text: text.into(),
            words: words.collect(),
            ..self.clone()
        }
    }
}

/// Parts of about the same length instead of a full one and a leftover.
fn split(words: &[Word]) -> Vec<&[Word]> {
    let length = |words: &[Word]| words.iter().map(|w| w.text.chars().count()).sum::<usize>();
    let total = length(words);
    let count = total.div_ceil(LONGEST);
    let mut parts = vec![];
    let mut start = 0;
    for part in 1..count {
        let goal = total * part / count;
        // A comma is a better place than the exact middle.
        let cost = |i: &usize| {
            let comma = words[i - 1]
                .text
                .trim_end()
                .ends_with([',', ';', ':', '，', '、']);
            length(&words[..*i]).abs_diff(goal) + if comma { 0 } else { 10 }
        };
        if let Some(end) = (start + 1..words.len()).min_by_key(cost) {
            parts.push(&words[start..end]);
            start = end;
        }
    }
    parts.push(&words[start..]);
    parts
}
