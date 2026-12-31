//! The numbers of bank cards.
use std::ops::Range;

/// Numbers with as many digits as a card has and the right check digit.
pub fn find(text: &str) -> Vec<Range<usize>> {
    // Digits side by side, unless they are part of a word.
    let mut groups: Vec<Range<usize>> = vec![];
    for (i, _) in text.match_indices(|c: char| c.is_ascii_digit()) {
        match groups.last_mut() {
            Some(group) if group.end == i => group.end += 1,
            _ => groups.push(i..i + 1),
        }
    }
    let letter = |c: Option<char>| c.is_some_and(char::is_alphabetic);
    groups.retain(|g| {
        let (before, after) = (&text[..g.start], &text[g.end..]);
        !letter(before.chars().next_back()) && !letter(after.chars().next())
    });
    let on = |a: &Range<usize>, b: &Range<usize>| {
        matches!(&text[a.end..b.start], " " | "\u{a0}" | "-" | "–")
    };
    let mut found = vec![];
    for run in groups.chunk_by(on) {
        let mut from = 0;
        while from < run.len() {
            let ends = (from + 1..=run.len()).rev();
            let mut fits = ends.filter(|to| card(text, &run[from..*to], run.len()));
            let Some(to) = fits.next() else {
                from += 1;
                continue;
            };
            found.push(run[from].start..run[to - 1].end);
            from = to;
        }
    }
    found
}

/// Whether these digits are the number of a card. `all` is how many groups
/// there are side by side. The number may be only some of them, because a date
/// or the code from the back can follow it. Then it has to be set like one.
fn card(text: &str, groups: &[Range<usize>], all: usize) -> bool {
    let sizes: Vec<_> = groups.iter().map(Range::len).collect();
    let set = matches!(sizes[..], [_] | [4, 4, 4, 4] | [4, 6, 4 | 5]);
    let digits = groups.iter().flat_map(|g| text[g.clone()].bytes());
    let digits: Vec<_> = digits.map(|b| u32::from(b - b'0')).collect();
    let sum: u32 = digits
        .iter()
        .rev()
        .enumerate()
        .map(|(i, d)| if i % 2 == 0 { *d } else { d * 2 % 10 + d / 5 })
        .sum();
    (set || groups.len() == all) && (13..=19).contains(&digits.len()) && sum.is_multiple_of(10)
}

/// A comma behind the number kept it from being covered, and so did the
/// code from the back of the card. These are test numbers of payment
/// providers.
#[test]
fn a_card_number_in_a_sentence_is_found() {
    let found = |text: &str| -> Vec<String> {
        let all = find(text).into_iter();
        all.map(|bytes| text[bytes].to_owned()).collect()
    };
    let card = "4242 4242 4242 4242";
    assert_eq!(found(card), [card]);
    assert_eq!(found(&format!("Pay with {card}, please")), [card]);
    assert_eq!(found("(4000-0566-5566-5556)."), ["4000-0566-5566-5556"]);
    assert_eq!(found(&format!("{card}, 4000 0566 5566 5556;")).len(), 2);
    for text in ["“#”", "card:#", "# 123", "# 12/27 123", "7 # 08 29", "#…"] {
        assert_eq!(found(&text.replace('#', card)), [card], "{text}");
    }
    assert_eq!(found("378282246310005 1234"), ["378282246310005"]);
    assert_eq!(found("3782 822463 10005 1234"), ["3782 822463 10005"]);
    // Prices and dates aren't cards, whatever they add up to.
    assert!(found("4242 4242, 4242 4242").is_empty());
    assert!(found("4242 4242 4242 4241").is_empty());
    assert!(found("R4242 4242 4242 4242").is_empty());
}
