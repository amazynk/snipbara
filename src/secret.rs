//! Passwords and keys in a line of text. They have no shape that a system
//! service would know, but most services give theirs a beginning of its own.
pub mod card;
#[cfg(any(target_os = "linux", test))]
pub mod phone;
#[cfg(any(target_os = "linux", test))]
pub mod place;
use std::ops::Range;

/// How keys of well-known services begin.
const STARTS: [&str; 29] = [
    "sk-",
    "sk_live_",
    "sk_test_",
    "rk_live_",
    "pk_live_",
    "whsec_",
    "ghp_",
    "gho_",
    "ghs_",
    "ghu_",
    "github_pat_",
    "glpat-",
    "xoxb-",
    "xoxp-",
    "xoxa-",
    "xapp-",
    "AKIA",
    "ASIA",
    "AIza",
    "ya29.",
    "eyJ",
    "hf_",
    "npm_",
    "pypi-",
    "SG.",
    "dop_v1_",
    "shpat_",
    "sbp_",
    "vercel_",
];
/// What stands in front of others.
const NAMES: [&str; 9] = [
    "password",
    "passwort",
    "passphrase",
    "secret",
    "token",
    "api key",
    "api_key",
    "apikey",
    "access key",
];

/// Where they are, in bytes.
pub fn find(line: &str) -> Vec<Range<usize>> {
    let ends = |c: char| c.is_whitespace() || "\"'`“”‘’,;=()<>[]{}|".contains(c);
    let mut found: Vec<Range<usize>> = vec![];
    let mut at = 0;
    for part in line.split_inclusive(ends) {
        let start = at;
        at += part.len();
        let word = part.trim_end_matches(ends);
        let word = word.trim_end_matches(['.', ':']);
        // `Bearer:eyJ…` has no space.
        let skip = word.rfind(':').map_or(0, |i| i + 1);
        let value = &word[skip..];
        if known(value) || random(value) || named(&line[..start + skip]) && chosen(value) {
            found.push(start + skip..start + word.len());
        }
    }
    found
}

fn known(word: &str) -> bool {
    word.len() >= 16
        && word.bytes().any(|b| b.is_ascii_digit())
        && STARTS.iter().any(|start| word.starts_with(start))
}

/// Long and without any order. Hashes of files and commits are hexadecimal,
/// and those are no secret.
fn random(word: &str) -> bool {
    let class = |is: fn(&u8) -> bool| word.bytes().filter(is).count() >= 4;
    word.len() >= 32
        && word
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"+/_-=".contains(&b))
        && class(u8::is_ascii_uppercase)
        && class(u8::is_ascii_lowercase)
        && class(u8::is_ascii_digit)
        && !word.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
}

/// The text before it ends with a name and a sign between them.
fn named(before: &str) -> bool {
    let before = before.trim_end_matches(|c: char| c.is_whitespace() || "\"'`“‘".contains(c));
    let Some(name) = before.strip_suffix([':', '=']) else {
        return false;
    };
    let name = name.trim_end_matches(|c: char| c.is_whitespace() || "\"'`”’".contains(c));
    let name = name.to_lowercase();
    NAMES.iter().any(|known| name.ends_with(known))
}

/// Not only a word like *required*, and not dots.
fn chosen(value: &str) -> bool {
    let count = value.chars().count();
    let letters = value.chars().filter(|c| c.is_alphabetic()).count();
    count >= 4 && letters < count && value.chars().any(char::is_alphanumeric)
}

/// Many addresses end with a code and a city, which macOS often leaves out.
/// `rest` is what follows the street. Returns how much of it belongs to it.
pub fn city(rest: &str) -> usize {
    let after = rest.trim_start_matches([' ', ',', '·', '\u{a0}']);
    let code = after.chars().take_while(|c| c.is_ascii_alphanumeric());
    let numbers = code.filter(char::is_ascii_digit).count();
    let end = after.find([';', '|', '(']).unwrap_or(after.len());
    let short = after[..end].chars().count() <= 48;
    if numbers >= 2 && short && after.len() < rest.len() {
        rest.len() - after.len() + after[..end].trim_end().len()
    } else {
        0
    }
}

#[test]
fn an_address_goes_on_to_its_city() {
    let ends = |rest: &'static str| &rest[..city(rest)];
    assert_eq!(ends(", 211 20 Malmö"), ", 211 20 Malmö");
    assert_eq!(ends(", 10115 Berlin (Mitte)"), ", 10115 Berlin");
    assert_eq!(ends(" is where we meet at 10"), "");
    assert_eq!(ends(""), "");
}

#[test]
fn keys_and_passwords_are_found_and_ordinary_words_are_not() {
    let say =
        |line: &'static str| -> Vec<&str> { find(line).into_iter().map(|r| &line[r]).collect() };
    let key = "sk-proj-4fT9xLq20ZbWn7Rk";
    assert_eq!(say("OPENAI_API_KEY=sk-proj-4fT9xLq20ZbWn7Rk"), [key]);
    assert_eq!(say("const key = \"sk-proj-4fT9xLq20ZbWn7Rk\";"), [key]);
    assert_eq!(
        say("Authorization: Bearer eyJhbGciOiJIUzI1NiJ9.abc"),
        ["eyJhbGciOiJIUzI1NiJ9.abc"]
    );
    assert_eq!(say("Password: hunter2!"), ["hunter2!"]);
    assert_eq!(say("password = \"tr0ub4dor\""), ["tr0ub4dor"]);
    assert_eq!(
        say("session Zm9vYmFyMTIzNDU2Nzg5MEFCQ0RFRkdISg"),
        ["Zm9vYmFyMTIzNDU2Nzg5MEFCQ0RFRkdISg"]
    );
    for ordinary in [
        "Password: required",
        "Password ••••••••",
        "Forgot your password? Reset it here",
        "commit 0ff00f4b2c9d8e7f6a5b4c3d2e1f0a9b8c7d6e5f",
        "https://example.com/a-long-article-about-tokens-and-keys-2026",
        "Order 4711, total: 70.40",
    ] {
        assert_eq!(say(ordinary), [""; 0], "{ordinary}");
    }
}
