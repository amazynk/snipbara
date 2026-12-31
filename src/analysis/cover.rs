//! What in a line of text others may not need to see.
use super::{Line, Suggestion, Word, union};
use crate::{capture::Area, secret};
use std::ops::Range;

/// `known` is what a system or a rule found, in bytes, and what it is. Cards
/// and passwords come from us everywhere.
pub fn sensitive(line: &Line, known: &[(Range<usize>, &'static str)], out: &mut Vec<Suggestion>) {
    let mut own = vec![];
    // Whole words, because half of one can still say it.
    let covers = |bytes: &Range<usize>| {
        let on = |w: &&Word| w.bytes.start < bytes.end && w.bytes.end > bytes.start;
        let mut words = line.words.iter().filter(on);
        let first = words.next()?;
        let last = words.next_back().unwrap_or(first);
        let area = line.words.iter().filter(on).map(|w| w.area).reduce(union)?;
        Some((area, &line.text[first.bytes.start..last.bytes.end]))
    };
    for (bytes, kind) in known {
        if let Some((area, text)) = covers(bytes) {
            own.push(Suggestion::new(area, kind, text));
        }
    }
    for bytes in secret::card::find(&line.text) {
        if let Some((area, _)) = covers(&bytes) {
            // Some of them look like phone numbers.
            own.retain(|s| s.kind != "Phone" || !overlaps(s.area, area));
            own.push(Suggestion::new(area, "Card number", &line.text[bytes]));
        }
    }
    for bytes in secret::find(&line.text) {
        if let Some((area, _)) = covers(&bytes) {
            own.retain(|s| !overlaps(s.area, area));
            own.push(Suggestion::new(area, "Password or key", &line.text[bytes]));
        }
    }
    // Recognition sometimes drops punctuation in domains, leaving a partial
    // address.
    for (i, w) in line.words.iter().enumerate() {
        let text = &line.text[w.bytes.clone()];
        if !text.contains('@') || own.iter().any(|s| s.area == w.area) {
            continue;
        }
        if text.contains(char::is_alphanumeric) {
            own.push(Suggestion::new(w.area, "Email", text));
            continue;
        }
        // Alone it is a round sign with something in it, unless both ends of
        // an address stand beside it.
        if let Some(before) = i.checked_sub(1).and_then(|i| line.words.get(i))
            && let Some(after) = line.words.get(i + 1)
            && line.text[after.bytes.clone()]
                .trim_end_matches('.')
                .contains('.')
        {
            let area = union(union(before.area, w.area), after.area);
            let text = &line.text[before.bytes.start..after.bytes.end];
            own.push(Suggestion::new(area, "Email", text));
        }
    }
    out.append(&mut own);
}

fn overlaps(a: Area, b: Area) -> bool {
    a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
}

/// The number of things in a cart, in a circle, was read as `@` and covered.
#[test]
fn a_round_sign_is_no_address() {
    let found = |text: &str| -> Vec<String> {
        let mut at = 0;
        let mut words = vec![];
        for (i, word) in text.split(' ').enumerate() {
            let area = Area {
                x: i as u32 * 100,
                y: 0,
                w: 90,
                h: 20,
            };
            let bytes = at..at + word.len();
            words.push(Word {
                bytes,
                area,
                tick: 0,
            });
            at += word.len() + 1;
        }
        let line = Line {
            area: Area::full(1000, 20),
            words,
            text: text.into(),
            until: u64::MAX,
        };
        let mut out = vec![];
        sensitive(&line, &[], &mut out);
        out.into_iter().map(|s| s.text).collect()
    };
    assert_eq!(found("Cart @"), [""; 0]);
    assert_eq!(found("Meet @ noon."), [""; 0]);
    assert_eq!(found("Email maya@example"), ["maya@example"]);
    assert_eq!(found("Email maya @ example.com"), ["maya @ example.com"]);
}
