//! The name of what someone clicked.
use super::{Line, scan::background};
use crate::{
    capture::{Area, Frame},
    jobs::Work,
    macos::vision,
};
use anyhow::Result;
use std::ops::Range;

/// The words at a pixel, or beside it on the same button.
pub fn label(part: &Frame, at: (u32, u32), work: &Work) -> Result<Option<String>> {
    let lines = background(work, || vision::upright(part.clone(), work))?;
    Ok(pick(&lines, at, |a, b| alike(part.color(a), part.color(b))))
}

fn alike(a: u32, b: u32) -> bool {
    let part = |c: u32, by: u32| (c >> by & 255).cast_signed();
    [0, 8, 16]
        .iter()
        .all(|by| (part(a, *by) - part(b, *by)).abs() <= 12)
}

/// Where a line has letters, as far as they stand close together. Vision puts
/// a whole menu in one line and draws its boxes around the gaps as well, so
/// this looks at the pixels.
fn groups(line: Area, alike: impl Fn((u32, u32), (u32, u32)) -> bool) -> Vec<Range<u32>> {
    let mut groups: Vec<Range<u32>> = vec![];
    for x in line.x..line.x + line.w {
        if (line.y..line.y + line.h).all(|y| alike((x, line.y), (x, y))) {
            continue;
        }
        match groups.last_mut() {
            Some(group) if (x - group.end) * 10 < line.h * 7 => group.end = x + 1,
            _ => groups.push(x..x + 1),
        }
    }
    groups
}

/// The words next to a pixel. `same` says if two pixels look the same.
fn pick(
    lines: &[Line],
    (x, y): (u32, u32),
    same: impl Fn((u32, u32), (u32, u32)) -> bool,
) -> Option<String> {
    let away = |group: &Range<u32>, x: u32| x.clamp(group.start, group.end).abs_diff(x);
    let mut best: Option<(u32, String)> = None;
    for line in lines {
        let tall = line.area.h;
        if y + tall / 2 < line.area.y || y > line.area.y + tall + tall / 2 {
            continue;
        }
        let groups = groups(line.area, &same);
        let nearest = |x: u32| groups.iter().min_by_key(|g| away(g, x));
        let Some(group) = nearest(x) else {
            continue;
        };
        let edge = x.clamp(group.start.saturating_sub(1), group.end);
        let far = edge.abs_diff(x);
        // Nothing but the ground of the button lies in between.
        let reaches = || (x.min(edge)..x.max(edge)).all(|step| same((step, y), (x, y)));
        if far > tall / 2 && (far > 500 || !reaches()) {
            continue;
        }
        let mut words = line.words.iter().filter(|w| {
            // Of a box with a gap in front, the end is right.
            nearest(w.area.x + w.area.w * 3 / 4) == Some(group)
        });
        if let Some(first) = words.next()
            && best.as_ref().is_none_or(|(least, _)| far < *least)
        {
            let last = words.next_back().unwrap_or(first);
            let name = &line.text[first.bytes.start..last.bytes.end];
            best = Some((far, name.into()));
        }
    }
    let (_, name) = best?;
    let name = name.trim_matches(|c: char| !c.is_alphanumeric() && !"()?!€$%".contains(c));
    // A check mark reads like a letter.
    let name = name.strip_suffix(" v").unwrap_or(name);
    let mut short: String = name.chars().take(48).collect();
    if short.len() < name.len() {
        short = format!("{}…", short.trim_end());
    }
    (!short.is_empty()).then_some(short)
}

#[cfg(test)]
mod tests {
    use super::{super::Word, *};

    /// Every line is twenty tall. A word has a place and a width.
    fn line(text: &str, words: &[(&str, u32, u32)], y: u32) -> Line {
        let area = |x, w| Area { x, y, w, h: 20 };
        let words: Vec<_> = words
            .iter()
            .map(|(word, x, w)| {
                let start = text.find(word).unwrap();
                Word {
                    bytes: start..start + word.len(),
                    area: area(*x, *w),
                    tick: 0,
                }
            })
            .collect();
        Line {
            text: text.into(),
            area: area(0, 800),
            words,
            until: 0,
        }
    }

    #[test]
    #[ignore = "macOS takes half a minute to get its reader ready for a new program"]
    fn half_a_line_does_not_turn_the_name_of_a_button() {
        let file = std::io::Cursor::new(include_bytes!("button.png"));
        let mut reader = png::Decoder::new(file);
        reader.set_transformations(png::Transformations::EXPAND);
        let mut reader = reader.read_info().unwrap();
        let (w, h) = reader.info().size();
        let mut rgb = vec![0; (w * h * 3) as usize];
        reader.next_frame(&mut rgb).unwrap();
        let (pixels, _) = rgb.as_chunks::<3>();
        let pixels = pixels.iter().flat_map(|&[r, g, b]| [b, g, r, 255]);
        let part = Frame::from_bgra(w, h, pixels.collect()).unwrap();
        // It may not know the name, but it must not make one up.
        let name = label(&part, (300, 120), &Work::headless()).unwrap();
        assert!(name.as_deref().is_none_or(|n| n == "Pay now"), "{name:?}");
    }

    #[test]
    fn a_click_is_named_after_its_own_button() {
        // Vision gives the last entry of this menu all of the gap before it.
        let menu = [("Plants", 100, 60), ("Care", 170, 170), ("guides", 350, 60)];
        let lines = [
            line("Plants Care guides", &menu, 40),
            line(
                "Place order",
                &[("Place", 600, 50), ("order", 660, 50)],
                200,
            ),
        ];
        // Letters are stripes, and the button of the second line ends at 440.
        let ink = [
            (100, 160, 40),
            (300, 340, 40),
            (350, 410, 40),
            (600, 710, 200),
        ];
        let color = |(x, y): (u32, u32)| {
            let on = |&(from, to, top): &(u32, u32, u32)| {
                (from..to).contains(&x) && (top..top + 20).contains(&y) && y % 4 < 2
            };
            if ink.iter().any(on) {
                0
            } else if y > 190 && x > 440 {
                1
            } else {
                2
            }
        };
        let name = |at| pick(&lines, at, |a, b| color(a) == color(b));
        assert_eq!(name((120, 50)).as_deref(), Some("Plants"));
        // A gap ends one entry of a menu, and a space does not.
        assert_eq!(name((320, 45)).as_deref(), Some("Care guides"));
        // Beside the words, on the same button or on another one.
        assert_eq!(name((480, 211)).as_deref(), Some("Place order"));
        assert_eq!(name((420, 211)), None);
        assert_eq!(name((620, 120)), None);
    }
}
