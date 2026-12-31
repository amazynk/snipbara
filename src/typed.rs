//! Compares what someone types with what stands on a screen.

/// Text the way people type what they look for: without capitals and accents,
/// and with the quotes and dashes of a keyboard. It only compares with another
/// one, so nobody can look for a word in text that is still as it was.
#[derive(Clone, Default)]
pub struct Typed(String);

impl Typed {
    pub fn new(text: &str) -> Self {
        Self(typed(text))
    }

    pub fn contains(&self, part: &Self) -> bool {
        self.0.contains(&part.0)
    }

    /// Where another one begins in this, in bytes of this.
    pub fn places(&self, part: &Self) -> impl Iterator<Item = usize> {
        self.0.match_indices(&*part.0).map(|(at, _)| at)
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl std::fmt::Display for Typed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

fn typed(text: &str) -> String {
    if text.is_ascii() {
        return text.to_ascii_lowercase();
    }
    let plain: String = text
        .chars()
        .map(|c| match c {
            '‘' | '’' | 'ʼ' => '\'',
            '“' | '”' | '„' => '"',
            '‐' | '‑' | '–' | '—' => '-',
            '\u{a0}' | '\u{202f}' => ' ',
            // The only letter here that isn't one with an accent.
            'ı' => 'i',
            c => c,
        })
        .collect();
    fold(&plain)
}

/// Without capitals and accents. macOS knows them for every script.
#[cfg(target_os = "macos")]
fn fold(text: &str) -> String {
    use objc2_foundation::{NSString, NSStringCompareOptions as Skip};
    let skip = Skip::CaseInsensitiveSearch | Skip::DiacriticInsensitiveSearch;
    NSString::from_str(text)
        .stringByFoldingWithOptions_locale(skip, None)
        .to_string()
}

#[cfg(not(target_os = "macos"))]
fn fold(text: &str) -> String {
    const LETTERS: [(char, &str); 24] = [
        ('a', "àáâãäåāăąǎạảấầẩẫậắằẳẵặ"),
        ('c', "çćĉċč"),
        ('d', "ď"),
        ('e', "èéêëēĕėęěẹẻẽếềểễệ"),
        ('g', "ĝğġģǧ"),
        ('h', "ĥ"),
        ('i', "ìíîïĩīĭįǐỉị"),
        ('j', "ĵ"),
        ('k', "ķ"),
        ('l', "ĺļľ"),
        ('n', "ñńņň"),
        ('o', "òóôõöōŏőǒọỏốồổỗộớờởỡợơ"),
        ('r', "ŕŗř"),
        ('s', "śŝşšș"),
        ('t', "ţťț"),
        ('u', "ùúûüũūŭůűųǔụủứừửữựư"),
        ('w', "ŵ"),
        ('y', "ýÿŷỳỵỷỹ"),
        ('z', "źżž"),
        ('α', "ά"),
        ('ε', "έ"),
        ('ι', "ίϊΐ"),
        ('ο', "ό"),
        ('ω', "ώ"),
    ];
    let bare = |c: char| {
        let known = LETTERS.iter().find(|(_, all)| all.contains(c));
        known.map_or(c, |(letter, _)| *letter)
    };
    // An accent can also be a character of its own.
    let accent = |c: &char| ('\u{300}'..='\u{36f}').contains(c);
    let small = text.chars().flat_map(char::to_lowercase);
    small.filter(|c| !accent(c)).map(bare).collect()
}

/// A keyboard has a straight apostrophe and a screen the curly one. The
/// capital İ became two characters and was never found.
#[test]
fn a_search_ignores_what_people_do_not_type() {
    for (screen, keys) in [
        ("Don’t send it", "don't"),
        ("İSTANBUL Yarın müşteriye", "istanbul yarin musteriye"),
        ("“Maybe” – later", "\"maybe\" - later"),
        ("Crème brûlée", "Crème"),
    ] {
        assert!(Typed::new(screen).contains(&Typed::new(keys)), "{screen}");
    }
    // A place in the text stays the same place.
    let text = "İyi günler, Çağrı’nın notu";
    for (at, _) in text.char_indices() {
        assert!(typed(text).starts_with(&typed(&text[..at])));
    }
}
