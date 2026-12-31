//! Phone numbers, for systems that have no service that knows them.
use std::ops::Range;

/// What stands in front of one that looks like any other number.
const NAMES: [&str; 11] = [
    "tel", "phone", "mobile", "mobil", "cell", "call", "fax", "fon", "handy", "whatsapp", "sms",
];

/// Where they are, in bytes.
pub fn find(text: &str) -> Vec<Range<usize>> {
    let part = |c: char| c.is_ascii_digit() || "+()-./ \u{a0}".contains(c);
    let mut found = vec![];
    let mut at = 0;
    for run in text.split_inclusive(|c| !part(c)) {
        let start = at;
        at += run.len();
        // Two spaces are a gap between columns.
        let (mut from, body) = (start, run.trim_end_matches(|c| !part(c)));
        for piece in body.split("  ") {
            let here = from;
            from += piece.len() + 2;
            let Some(first) = piece.find(|c: char| c.is_ascii_digit() || "+(".contains(c)) else {
                continue;
            };
            let Some(last) = piece.rfind(|c: char| c.is_ascii_digit()) else {
                continue;
            };
            if first > last {
                continue;
            }
            let bytes = here + first..here + last + 1;
            let (before, after) = (&text[..bytes.start], &text[bytes.end..]);
            let joins =
                |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || ":%€$£_#=@".contains(c));
            if !joins(before.chars().next_back())
                && !joins(after.chars().next())
                && fits(&text[bytes.clone()], before)
            {
                found.push(bytes);
            }
        }
    }
    found
}

fn fits(number: &str, before: &str) -> bool {
    let groups: Vec<_> = number
        .split(|c: char| !c.is_ascii_digit())
        .filter(|g| !g.is_empty())
        .collect();
    let sizes: Vec<_> = groups.iter().map(|g| g.len()).collect();
    let all: usize = sizes.iter().sum();
    // A date and maybe a time, or the version of something.
    let date = matches!(sizes[..], [1 | 2, 1 | 2, 4, ..] | [4, 1 | 2, 1 | 2, ..]);
    if number.starts_with('+') {
        return (8..=15).contains(&all);
    }
    let american = match sizes[..] {
        [3, 3, 4] => groups[0] > "200",
        [1, 3, 3, 4] => groups[0] == "1" && groups[1] > "200",
        _ => false,
    };
    let trunk = number.trim_start_matches('(').starts_with('0');
    let single = sizes.iter().filter(|n| **n == 1).count();
    let near = before.trim_end_matches(|c: char| !c.is_alphabetic());
    let word = near.rfind(|c: char| !c.is_alphabetic()).map_or(0, |i| {
        i + near[i..].chars().next().map_or(1, char::len_utf8)
    });
    let close = before.len() - near.len() <= 3;
    let named = close && {
        let word = near[word..].to_lowercase();
        NAMES
            .iter()
            .any(|name| word.starts_with(name) || word.ends_with(name))
    };
    american
        || trunk && !date && single == 0 && (9..=13).contains(&all) && groups.len() <= 6
        || named && (5..=15).contains(&all)
}

#[test]
fn phone_numbers_are_found_and_other_numbers_are_not() {
    let say =
        |text: &'static str| -> Vec<&str> { find(text).into_iter().map(|r| &text[r]).collect() };
    for (text, number) in [
        ("Call me at +46 70 123 45 67, please", "+46 70 123 45 67"),
        ("+49 (0) 170 1234567", "+49 (0) 170 1234567"),
        ("(415) 555-0132", "(415) 555-0132"),
        ("1-800-555-0199 is free", "1-800-555-0199"),
        ("Tel. 040 22 33 44", "040 22 33 44"),
        ("Telefon: 030/1234567", "030/1234567"),
        ("01701234567", "01701234567"),
        ("Phone 555 0132", "555 0132"),
    ] {
        assert_eq!(say(text), [number], "{text}");
    }
    for other in [
        "30.12.2026 04:29",
        "2026-12-30 04:29:11",
        "02-03-2026",
        "Order 4711, total 70.40 €",
        "1,234,567.89",
        "inet 10.0.2.15/24 scope 0",
        "192.168.178.24",
        "0  4096  1080  1920",
        "0 1 2 3 4 5 6 7 8 9",
        "4242 4242 4242 4242",
        "00:00:00:00:00:00",
        "build 0ff00f4b2c 0123456789ab",
        "Rust 1.94.0 and 120 fps",
        "",
    ] {
        assert_eq!(say(other), [""; 0], "{other}");
    }
}
