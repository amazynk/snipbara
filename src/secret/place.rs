//! Street addresses, for systems that have no service that knows them. They
//! have a number and the word for a street in one of a few languages.
use std::ops::Range;

/// The end of a street in English. The number stands in front.
const STREETS: [&str; 27] = [
    "street",
    "st",
    "avenue",
    "ave",
    "road",
    "rd",
    "lane",
    "ln",
    "drive",
    "dr",
    "boulevard",
    "blvd",
    "court",
    "ct",
    "square",
    "sq",
    "way",
    "terrace",
    "crescent",
    "parkway",
    "pkwy",
    "highway",
    "hwy",
    "quay",
    "alley",
    "gardens",
    "grove",
];
/// The end of the name itself, with the number behind it.
const ENDS: [&str; 18] = [
    "straße", "strasse", "str", "weg", "platz", "allee", "gasse", "damm", "ufer", "gatan", "vägen",
    "gata", "vej", "gade", "straat", "laan", "gracht", "plein",
];
/// The beginning, with the number on either side.
const STARTS: [&str; 13] = [
    "rue", "via", "viale", "piazza", "calle", "avenida", "plaza", "rua", "paseo", "corso",
    "chemin", "quai", "ulica",
];

struct Word<'a> {
    text: &'a str,
    bytes: Range<usize>,
    /// Something ends here.
    ends: bool,
}

/// Where they are, in bytes, up to the city if that follows.
pub fn find(text: &str) -> Vec<Range<usize>> {
    let words: Vec<_> = text
        .split_whitespace()
        .filter_map(|part| {
            let start = part.as_ptr() as usize - text.as_ptr() as usize;
            let mark = |c: char| !c.is_alphanumeric();
            let bare = part.trim_matches(mark);
            let start = start + part.find(bare)?;
            Some(Word {
                text: bare,
                bytes: start..start + bare.len(),
                ends: part.ends_with([',', ';', ':']),
            })
        })
        .collect();
    let mut found: Vec<Range<usize>> = vec![];
    let mut next = 0;
    while next < words.len() {
        let Some(range) = street(&words, next) else {
            next += 1;
            continue;
        };
        next = range.end;
        let bytes = words[range.start].bytes.start..words[range.end - 1].bytes.end;
        let mut end = bytes.end + super::city(&text[bytes.end..]);
        if end == bytes.end && words[range.end - 1].ends {
            // Only the name of a city, without a code.
            let names = words[next..].iter().take(3);
            let names = names.take_while(|w| w.text.starts_with(char::is_uppercase));
            end = names.map(|w| w.bytes.end).last().unwrap_or(end);
        }
        next += words[next..]
            .iter()
            .take_while(|w| w.bytes.start < end)
            .count();
        found.push(bytes.start..end);
    }
    found
}

/// The words of a street and its number that begin at this one.
fn street(words: &[Word<'_>], at: usize) -> Option<Range<usize>> {
    let here = &words[at..];
    let name = |w: &Word<'_>| w.text.starts_with(char::is_uppercase);
    let is = |w: &Word<'_>, list: &[&str]| list.contains(&w.text.to_lowercase().as_str());
    let first = here.first()?;
    // 14 Harbour Lane, 221B Baker Street, 5 Fifth Ave.
    if number(first.text) && !first.ends {
        let names = here[1..].iter().take(4);
        let long = names.take_while(|w| name(w) || number(w.text)).count();
        let end = (2..=long).rev().find(|n| is(&here[*n], &STREETS));
        if let Some(end) = end {
            return Some(at..at + end + 1);
        }
        // 12 rue de la Paix
        if here.get(1).is_some_and(|w| is(w, &STARTS)) {
            let rest = here[2..].iter().take(4);
            let end = rest.enumerate().filter(|(_, w)| name(w)).map(|(n, _)| n);
            return Some(at..at + end.max()? + 3);
        }
        return None;
    }
    if !name(first) {
        return None;
    }
    // Calle Mayor 5, Via Roma, 12
    if is(first, &STARTS) {
        let n = here.iter().take(6).position(|w| number(w.text))?;
        return (n >= 2 && here[1..n].iter().any(name)).then_some(at..at + n + 1);
    }
    // Hauptstraße 5, Lange Str. 12a
    let ends = |w: &Word<'_>| {
        let low = w.text.to_lowercase();
        ENDS.iter().any(|end| {
            low.strip_suffix(end)
                .is_some_and(|name| name.chars().count() > 2)
        })
    };
    let two = here.get(1).is_some_and(|w| is(w, &ENDS)) && !first.ends;
    let n = if two { 2 } else { 1 };
    let last = &here[n - 1];
    let fits = (two || ends(first)) && !last.ends && here.get(n).is_some_and(|w| number(w.text));
    fits.then_some(at..at + n + 1)
}

/// The number of a house, such as 14, 221B or 5-7.
fn number(word: &str) -> bool {
    let digits = word.bytes().take_while(u8::is_ascii_digit).count();
    let rest = &word[digits..];
    let more = rest.strip_prefix(['-', '–', '/']);
    let pair = more.is_some_and(|m| m.len() <= 3 && m.bytes().all(|b| b.is_ascii_alphanumeric()));
    let letter = rest.len() <= 1 && rest.bytes().all(|b| b.is_ascii_alphabetic());
    (1..=5).contains(&digits) && (letter || pair)
}

#[test]
fn addresses_are_found_and_ordinary_sentences_are_not() {
    let say =
        |text: &'static str| -> Vec<&str> { find(text).into_iter().map(|r| &text[r]).collect() };
    for (text, address) in [
        (
            "14 Harbour Lane, 211 20 Malmö",
            "14 Harbour Lane, 211 20 Malmö",
        ),
        ("Address 14 Harbour Lane, Malmö", "14 Harbour Lane, Malmö"),
        ("14 Harbour Lane, then left", "14 Harbour Lane"),
        ("I live at 221B Baker Street now", "221B Baker Street"),
        ("1600 Pennsylvania Ave.", "1600 Pennsylvania Ave"),
        ("Hauptstraße 5, 10115 Berlin", "Hauptstraße 5, 10115 Berlin"),
        ("Lange Str. 12a", "Lange Str. 12a"),
        ("Vasagatan 11 in Stockholm", "Vasagatan 11"),
        ("12 rue de la Paix", "12 rue de la Paix"),
        ("Calle Mayor 5", "Calle Mayor 5"),
    ] {
        assert_eq!(say(text), [address], "{text}");
    }
    for other in [
        "2 new captures by the way",
        "Drive 5 km down the road",
        "Order 4711 Place order",
        "Spring 2026, String 5",
        "30 Dec 2026 04:29",
        "3 Things to do on the Way",
        "",
    ] {
        assert_eq!(say(other), [""; 0], "{other}");
    }
}
