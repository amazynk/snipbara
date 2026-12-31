//! The text in an area that someone dragged over.
use super::{
    scan::{background, band_height, coded, codes, tiles},
    *,
};
use crate::{
    capture::Frame,
    jobs::{self, Job, Work},
    media::{Edit, Wake},
};
use anyhow::{Result, ensure};
use snipbara_engine::Original;

/// This many pixels around the area are read as well.
const ROOM: u32 = 64;

/// How the edge of the area meets a word.
enum Met {
    Inside,
    Outside,
    /// Far from both ends of a long one, which is meant.
    Within,
}

/// Recognition needs whole letters, and a drag cuts through them. It starts
/// inside the first letter, or halfway down a line. So read what is around the
/// area as well, and keep the lines and words that are mostly in it.
pub fn copy_region(frame: Frame, crop: Area, wake: Wake) -> Job<String> {
    let frame = Original::from(frame);
    jobs::work(wake, move |work| {
        background(work, || {
            let wide = around(crop, frame.rect());
            let codes = codes(&frame, &Edit::new(wide, 1), 0, work)?;
            let lines = read(&frame, wide, coded(codes, wide, 0, false), work)?;
            keep(&lines, crop, || {
                let area = Area {
                    y: wide.y,
                    h: wide.h,
                    ..crop
                };
                read(&frame, area, Batch::default(), work)
            })
        })
    })
}

/// The words that are mostly in the area. Someone can want a part of a long
/// one, and `again` reads only what is in the area.
fn keep(
    lines: &[Line],
    crop: Area,
    mut again: impl FnMut() -> Result<Vec<Line>>,
) -> Result<String> {
    let mut part = None;
    let mut all = String::new();
    for line in lines {
        let high = shared((line.area.y, line.area.h), (crop.y, crop.h));
        if high * 3 < line.area.h.min(crop.h) {
            continue;
        }
        let (mut text, mut end) = (String::new(), None);
        for word in &line.words {
            let piece = match meet(word.area, crop, line.area.h * 2 / 3) {
                Met::Outside => continue,
                Met::Inside => line.text[word.bytes.clone()].to_owned(),
                Met::Within => {
                    if part.is_none() {
                        part = Some(again()?);
                    }
                    of(word.area, part.as_deref().unwrap_or_default())
                }
            };
            if let Some(end) = end {
                text.push_str(&line.text[end..word.bytes.start]);
            }
            text.push_str(&piece);
            end = Some(word.bytes.end);
        }
        if !text.trim().is_empty() {
            if !all.is_empty() {
                all.push('\n');
            }
            all.push_str(&text);
        }
    }
    ensure!(!all.is_empty(), "No text found. Try a larger selection.");
    Ok(all)
}

/// macOS prepares its recognition once for each app, in three parts of about
/// 17 seconds on an M3 Max: for the first picture, for the first words and for
/// the first ones that are hard to read. This picture needs all of them.
#[cfg(target_os = "macos")]
pub fn prepare(wake: Wake) -> Job<()> {
    jobs::work(wake, |work| {
        background(work, || {
            let file = std::io::Cursor::new(include_bytes!("ready.png"));
            let mut reader = png::Decoder::new(file).read_info()?;
            let (w, h) = reader.info().size();
            let mut grays = vec![0; (w * h) as usize];
            reader.next_frame(&mut grays)?;
            let pixels = grays.iter().flat_map(|v| [*v, *v, *v, 255]).collect();
            let picture = Frame::from_bgra(w, h, pixels)?;
            let found = reader::read(picture, Area::full(w, h), 0, false, work)?;
            ensure!(!found.lines.is_empty(), "Text recognition isn’t ready");
            Ok(())
        })
    })
}

fn read(frame: &Original, area: Area, codes: Batch, work: &Work) -> Result<Vec<Line>> {
    let (mut lines, mut y) = (vec![], 0);
    tiles(
        frame,
        &Edit::new(area, 1),
        0,
        false,
        codes,
        work,
        |mut b| {
            lines.append(&mut b.lines);
            y += band_height(area);
            work.report((u64::from(y.min(area.h)) * 100 / u64::from(area.h)) as u8)
        },
    )?;
    // What stands side by side reads from left to right, although one of them
    // can be a pixel higher.
    let middle = |l: &Line| l.area.y + l.area.h / 2;
    let same = |a: &Line, b: &Line| middle(a).abs_diff(middle(b)) < a.area.h.min(b.area.h) / 3;
    for row in lines.chunk_by_mut(same) {
        row.sort_by_key(|l| l.area.x);
    }
    Ok(lines)
}

fn around(a: Area, all: Area) -> Area {
    let (x, y) = (a.x.saturating_sub(ROOM), a.y.saturating_sub(ROOM));
    Area {
        x,
        y,
        w: (a.x + a.w + ROOM).min(all.w) - x,
        h: (a.y + a.h + ROOM).min(all.h) - y,
    }
}

/// The length that two spans have in common, as start and length.
fn shared(a: (u32, u32), b: (u32, u32)) -> u32 {
    (a.0 + a.1).min(b.0 + b.1).saturating_sub(a.0.max(b.0))
}

/// About a letter too many or too few at the edge is only a loose drag.
fn meet(word: Area, crop: Area, slack: u32) -> Met {
    let inside = shared((word.x, word.w), (crop.x, crop.w));
    let outside = word.w - inside;
    if inside.min(outside) > slack {
        Met::Within
    } else if inside >= outside {
        Met::Inside
    } else {
        Met::Outside
    }
}

/// What a second look at only the area itself says about this word.
fn of(word: Area, lines: &[Line]) -> String {
    let rows = word.y..word.y + word.h;
    let mut found = vec![];
    for line in lines {
        for w in &line.words {
            let a = w.area;
            if rows.contains(&(a.y + a.h / 2)) && shared((a.x, a.w), (word.x, word.w)) * 2 > a.w {
                found.push(&line.text[w.bytes.clone()]);
            }
        }
    }
    found.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every letter is 10 pixels wide and 20 high.
    fn line(text: &str, x: u32, y: u32) -> Line {
        let area = |from: usize, len: usize| Area {
            x: x + from as u32 * 10,
            y,
            w: len as u32 * 10,
            h: 20,
        };
        let words = text.split(' ').map(|word| {
            let from = word.as_ptr() as usize - text.as_ptr() as usize;
            Word {
                bytes: from..from + word.len(),
                area: area(from, word.len()),
                tick: 0,
            }
        });
        Line {
            text: text.into(),
            area: area(0, text.len()),
            words: words.collect(),
            until: u64::MAX,
        }
    }

    /// A drag that cut through letters gave wrong ones or none at all.
    #[test]
    fn a_loose_drag_copies_whole_words() {
        let page = [
            line("river stone lamp", 100, 100),
            line("quiet orange window", 100, 130),
        ];
        let copy = |x, y, w, h| {
            let once = || Ok(vec![line("ange win", 180, 130)]);
            keep(&page, Area { x, y, w, h }, once).unwrap_or_default()
        };
        // From inside the first letter to inside the last one.
        assert_eq!(copy(106, 95, 148, 30), "river stone lamp");
        // Straight across the line, and halfway into the next one.
        assert_eq!(copy(158, 108, 60, 4), "stone");
        assert_eq!(copy(95, 95, 200, 45).lines().count(), 2);
        assert_eq!(copy(95, 95, 200, 38), "river stone lamp");
        // Far from both ends of a word, only this part is meant.
        assert_eq!(copy(180, 128, 80, 24), "ange win");
        assert_eq!(copy(400, 95, 90, 30), "");
    }
}
