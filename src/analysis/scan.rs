use super::*;
use crate::{
    capture::Frame,
    jobs::{self, Job, Work},
    media::{Clip, Edit, Wake},
};
use anyhow::{Result, ensure};
use snipbara_engine::Original;
use std::sync::{
    mpsc::{self, Receiver},
    nonpoison::Mutex,
};

// Dropping a job never waits for a native request. Serialize the tail of a
// cancelled request with its replacement, including rapid mode changes.
pub(super) fn background<T>(work: &Work, task: impl FnOnce() -> Result<T>) -> Result<T> {
    static WORKER: Mutex<()> = Mutex::new(());
    #[cfg(target_os = "macos")]
    objc2::rc::autoreleasepool(|_| {
        use objc2_foundation::{NSQualityOfService, NSThread};
        NSThread::currentThread().setQualityOfService(NSQualityOfService::Utility);
    });
    let _only = WORKER.lock();
    work.check()?;
    task()
}

/// The words in every picture that `look` shows. It reads them from the disk.
pub fn words(
    look: impl FnOnce(&Work, &mut dyn FnMut(Frame) -> Result<()>) -> Result<()> + Send + 'static,
    wake: Wake,
) -> Job<String> {
    jobs::work(wake, move |work| {
        background(work, || {
            let mut all = String::new();
            look(work, &mut |frame| {
                all.push_str(&lines(frame, Batch::default(), work)?);
                all.push('\n');
                Ok(())
            })?;
            Ok(all)
        })
    })
}

fn lines(frame: Frame, codes: Batch, work: &Work) -> Result<String> {
    let mut text = String::new();
    let crop = frame.rect();
    tiles(
        &frame.into(),
        &Edit::new(crop, 1),
        0,
        false,
        codes,
        work,
        |batch| {
            for line in batch.lines {
                if !text.is_empty() {
                    text.push('\n');
                }
                text.push_str(&line.text);
            }
            Ok(())
        },
    )?;
    Ok(text)
}

/// Recognition finds nothing in very wide strips, so read those in columns.
fn band_width(crop: Area) -> u32 {
    if crop.w > 6000 { 2560 } else { crop.w }
}

pub(super) fn band_height(crop: Area) -> u32 {
    (5_000_000 / band_width(crop)).clamp(512, 2048)
}

/// Keep the words that belong to this column. Every column sees whole words,
/// because the overlap is longer than a word.
fn own_words(line: &mut Line, columns: &std::ops::Range<u32>) -> bool {
    line.words
        .retain(|w| columns.contains(&(w.area.x + w.area.w / 2)));
    let (Some(first), Some(last)) = (line.words.first(), line.words.last()) else {
        return false;
    };
    let bytes = first.bytes.start..last.bytes.end;
    line.text = line.text[bytes.clone()].to_owned();
    for word in &mut line.words {
        word.bytes = word.bytes.start - bytes.start..word.bytes.end - bytes.start;
    }
    let areas = line.words.iter().map(|w| w.area);
    line.area = areas.reduce(super::union).unwrap_or(line.area);
    true
}

/// Add a column's lines, and reconnect those that began in an earlier one.
fn join(lines: &mut Vec<Line>, more: Vec<Line>) {
    let before = lines.len();
    for mut line in more {
        let mid = |a: Area| a.y + a.h / 2;
        let start = lines[..before].iter_mut().find(|l| {
            let gap = i64::from(line.area.x) - i64::from(l.area.x + l.area.w);
            let height = i64::from(l.area.h.max(line.area.h));
            i64::from(mid(l.area).abs_diff(mid(line.area))) < height / 3 && gap.abs() < height
        });
        let Some(start) = start else {
            lines.push(line);
            continue;
        };
        start.text.push(' ');
        let offset = start.text.len();
        start.text.push_str(&line.text);
        start.area = super::union(start.area, line.area);
        for word in &mut line.words {
            word.bytes = word.bytes.start + offset..word.bytes.end + offset;
        }
        start.words.append(&mut line.words);
    }
}

// Overlap the scan bands so a line at a boundary still has context. Only
// the band containing its centre owns the result. Never copy a whole scroll.
pub(super) fn tiles(
    frame: &Original,
    edit: &Edit,
    tick: u64,
    privacy: bool,
    mut codes: Batch,
    work: &Work,
    mut send: impl FnMut(Batch) -> Result<()>,
) -> Result<()> {
    let crop = edit.crop;
    let step = band_height(crop);
    let bottom = crop.y + crop.h;
    let mut top = crop.y;
    let mut part = edit.clone();
    let detector = privacy.then(reader::Detector::new).transpose()?;
    while top < bottom {
        work.check()?;
        let end = (top + step).min(bottom);
        let y = top.saturating_sub(128).max(crop.y);
        let owns = |a: Area| (top..end).contains(&(a.y + a.h / 2));
        let mut batch = Batch::default();
        for left in (crop.x..crop.x + crop.w).step_by(band_width(crop) as usize) {
            work.check()?;
            let columns = left..(left + band_width(crop)).min(crop.x + crop.w);
            let x = left.saturating_sub(640).max(crop.x);
            part.crop = Area {
                x,
                y,
                w: (columns.end + 640).min(crop.x + crop.w) - x,
                h: (end + 128).min(bottom) - y,
            };
            let mut found =
                reader::read(part.render(frame, tick)?, part.crop, tick, privacy, work)?;
            found.lines.retain(|line| owns(line.area));
            found.masks.retain(|s| owns(s.area));
            if part.crop.w < crop.w {
                found.lines.retain_mut(|line| own_words(line, &columns));
                found
                    .masks
                    .retain(|s| columns.contains(&(s.area.x + s.area.w / 2)));
            }
            join(&mut batch.lines, found.lines);
            batch.masks.append(&mut found.masks);
        }
        if let Some(detector) = &detector {
            for line in batch.lines.drain(..) {
                cover::sensitive(&line, &detector.find(&line.text), &mut batch.masks);
            }
        }
        batch
            .lines
            .extend(codes.lines.extract_if(.., |l| owns(l.area)));
        batch
            .lines
            .sort_by_key(|l| (l.area.y + l.area.h / 2, l.area.x));
        for s in &mut batch.masks {
            let pad = if s.kind == "Face" {
                s.area.h / 6
            } else {
                (letters(s.area) / 5).max(3)
            };
            s.area = wider(s.area, pad, crop);
        }
        batch
            .masks
            .extend(codes.masks.extract_if(.., |s| owns(s.area)));
        batch.masks.sort_by_key(|s| (s.area.y, s.area.x));
        send(batch)?;
        top = end;
    }
    Ok(())
}

/// How large the letters in a box are. Text that runs up or down, as in a
/// picture that was turned, has its length where other text has its height.
fn letters(area: Area) -> u32 {
    area.w.min(area.h)
}

fn wider(area: Area, by: u32, within: Area) -> Area {
    let x = area.x.saturating_sub(by).max(within.x);
    let y = area.y.saturating_sub(by).max(within.y);
    Area {
        x,
        y,
        w: (area.x + area.w + by).min(within.x + within.w) - x,
        h: (area.y + area.h + by).min(within.y + within.h) - y,
    }
}

/// Codes in the crop. They can be far larger than a line of text, so the bands
/// overlap by half, and a code that shows in two of them counts once.
pub(super) fn codes(frame: &Original, edit: &Edit, tick: u64, work: &Work) -> Result<Vec<Code>> {
    const BAND: u32 = 2048;
    let crop = edit.crop;
    let mut found: Vec<Code> = vec![];
    let mut part = edit.clone();
    let starts = |from: u32, size: u32| {
        (from..from + size)
            .step_by(BAND as usize / 2)
            .filter(move |&at| at == from || at + BAND / 2 < from + size)
    };
    for y in starts(crop.y, crop.h) {
        for x in starts(crop.x, crop.w) {
            work.check()?;
            part.crop = Area {
                x,
                y,
                w: BAND.min(crop.x + crop.w - x),
                h: BAND.min(crop.y + crop.h - y),
            };
            for code in reader::codes(part.render(frame, tick)?, part.crop, work)? {
                let mid = (code.area.x + code.area.w / 2, code.area.y + code.area.h / 2);
                let known = found.iter().any(|c| {
                    let a = c.area;
                    c.text == code.text
                        && (a.x..a.x + a.w).contains(&mid.0)
                        && (a.y..a.y + a.h).contains(&mid.1)
                });
                if !known {
                    found.push(code);
                }
            }
        }
    }
    found.sort_by_key(|c| (c.area.y, c.area.x));
    Ok(found)
}

/// Codes can be selected like text, and hidden like other private details.
pub(super) fn coded(codes: Vec<Code>, crop: Area, tick: u64, privacy: bool) -> Batch {
    let mut batch = Batch::default();
    for Code { text, area, kind } in codes {
        if privacy {
            // Partly covered codes can often still be read, so cover the edge.
            let area = wider(area, (letters(area) / 16).max(3), crop);
            batch.masks.push(Suggestion::new(area, kind, &text));
            continue;
        }
        let mut words = vec![];
        for part in text.split_whitespace() {
            let start = part.as_ptr() as usize - text.as_ptr() as usize;
            words.push(Word {
                bytes: start..start + part.len(),
                area,
                tick,
            });
        }
        batch.lines.push(Line {
            text,
            area,
            words,
            until: u64::MAX,
        });
    }
    batch
}

/// Read one picture, with everything that hides something on it.
fn still(
    clip: &Clip,
    edit: &Edit,
    tick: u64,
    privacy: bool,
    work: &Work,
    send: &mut dyn FnMut(Batch) -> Result<()>,
) -> Result<()> {
    let frame = clip.frame_at(tick, work)?;
    let read = |frame: &Original, edit: &Edit, send: &mut dyn FnMut(Batch) -> Result<()>| {
        let codes = codes(frame, edit, tick, work)?;
        let codes = coded(codes, edit.crop, tick, privacy);
        tiles(frame, edit, tick, privacy, codes, work, send)
    };
    if edit.turn().none() {
        return read(&frame, edit, send);
    }
    send(turned(&frame, edit, |frame, edit| {
        let mut all = Batch::default();
        read(frame, edit, &mut |mut batch| {
            all.lines.append(&mut batch.lines);
            all.masks.append(&mut batch.masks);
            Ok(())
        })?;
        Ok(all)
    })?)
}

/// Read it as it is now and as it was captured, because text is only upright in
/// one of them, and nobody knows in which. Text that runs down a picture is cut
/// in two where the bands meet, and in a mirror it says nothing at all. A card
/// number that got lost there would be shown to everyone.
fn turned(
    frame: &Original,
    edit: &Edit,
    read: impl Fn(&Original, &Edit) -> Result<Batch>,
) -> Result<Batch> {
    let (turn, size) = (edit.turn(), frame.rect());
    let mut shown = read(&edit.face(frame), edit)?;
    let mut upright = edit.clone();
    upright.turn_by(turn.back(), size);
    let mut captured = read(frame, &upright)?;
    let better = captured.upright() >= shown.upright();
    captured.turn(|area| turn.area(area, (size.w, size.h)));
    shown.hide(captured.masks);
    if better {
        shown.lines = captured.lines;
    }
    Ok(shown)
}

/// Where a picture shows something that others may not need to see. People and
/// their faces are often the point of a picture, so only the editor asks about
/// those.
pub fn private(clip: Clip, edit: Edit, wake: Wake) -> Job<Vec<Area>> {
    jobs::work(wake, move |work| {
        background(work, || {
            let mut found = vec![];
            still(&clip, &edit, 0, true, work, &mut |batch| {
                let shown = batch.masks.into_iter().filter(|s| s.kind != "Face");
                found.extend(shown.map(|s| s.area));
                Ok(())
            })?;
            Ok(found)
        })
    })
}

/// What it finds arrives while it still looks.
pub(super) type Scan = Job<(), Receiver<Batch>>;

/// The pixels stay inside. Only what they say and where leaves the worker.
pub(super) fn scan(clip: Clip, edit: Edit, current: u64, mode: Mode, wake: Wake) -> Scan {
    let (tx, batches) = mpsc::sync_channel(2);
    {
        let job = jobs::work(wake.clone(), move |work| {
            background(work, || {
                let mut bytes = 0;
                let mut send = |batch: Batch| {
                    work.check()?;
                    bytes += batch
                        .lines
                        .iter()
                        .map(|l| {
                            size_of::<Line>() + l.text.len() + l.words.len() * size_of::<Word>()
                        })
                        .sum::<usize>()
                        + batch.masks.len() * size_of::<Suggestion>();
                    ensure!(
                        bytes <= 32 * 1024 * 1024,
                        "Search limit reached. Narrow the crop or trim."
                    );
                    if !batch.lines.is_empty() || !batch.masks.is_empty() {
                        tx.send(batch).map_err(|_| anyhow::anyhow!("Cancelled"))?;
                        wake();
                    }
                    Ok(())
                };
                match mode {
                    #[cfg(target_os = "macos")]
                    Mode::Speech => super::hear::spoken(&clip, &edit, work, &mut send),
                    Mode::Find if clip.rate().is_some() => screen(&clip, &edit, work, &mut send),
                    _ => {
                        let mut y = 0;
                        let h = edit.crop.h;
                        let privacy = mode == Mode::Privacy;
                        still(&clip, &edit, current, privacy, work, &mut |batch| {
                            send(batch)?;
                            y += band_height(edit.crop);
                            work.report(((y.min(h) as u64 * 100) / h as u64) as u8)
                        })
                    }
                }
            })
        });
        job.with(batches)
    }
}

fn screen(
    clip: &Clip,
    edit: &Edit,
    work: &Work,
    send: &mut impl FnMut(Batch) -> Result<()>,
) -> Result<()> {
    let step = clip.rate().unwrap().fps() as usize;
    let total: u64 = edit.kept().map(|s| s.end - s.start).sum();
    let mut seen = 0;
    for span in edit.kept() {
        let mut previous = std::collections::HashSet::new();
        for tick in (span.start..span.end - 1)
            .step_by(step)
            .chain([span.end - 1])
        {
            work.check()?;
            let mut now = std::collections::HashSet::new();
            let codes = Batch::default();
            tiles(
                &clip.frame_at(tick, work)?,
                edit,
                tick,
                false,
                codes,
                work,
                |mut batch| {
                    // One stop per appearance of a line, instead of a stop for
                    // every second an unchanged window stays on screen.
                    batch.lines.retain(|l| {
                        let key = (l.text.clone(), l.area.x / 16, l.area.y / 16);
                        let new = !previous.contains(&key);
                        now.insert(key);
                        new
                    });
                    send(batch)
                },
            )?;
            previous = now;
            work.report(((seen + tick - span.start + 1) * 100 / total) as u8)?;
        }
        seen += span.end - span.start;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use snipbara_engine::Turn;

    /// Nothing was found in a picture that someone had flipped, because nobody
    /// can read text in a mirror. Its card number went out uncovered.
    #[test]
    fn what_is_private_is_found_however_a_picture_was_turned() {
        // The only dark spot of this picture is what a reader knows.
        let card = Area {
            x: 12,
            y: 30,
            w: 40,
            h: 6,
        };
        let (w, h) = (90, 60);
        let dark = |i: u32| {
            let (x, y) = (i % w, i / w);
            (card.x..card.x + card.w).contains(&x) && (card.y..card.y + card.h).contains(&y)
        };
        let pixels = (0..w * h).flat_map(|i| [if dark(i) { 0 } else { 255 }; 4]);
        let frame = Original::from(Frame::from_bgra(w, h, pixels.collect()).unwrap());
        for turn in [Turn::RIGHT, Turn::LEFT, Turn::ACROSS, Turn::DOWN] {
            let mut edit = Edit::new(frame.rect(), 1);
            edit.turn_by(turn, frame.rect());
            let found = turned(&frame, &edit, |_, edit| {
                let mut batch = Batch::default();
                if edit.turn().none() {
                    batch.masks.push(Suggestion::new(card, "Card", "4111"));
                }
                Ok(batch)
            });
            let found = found.unwrap().masks;
            assert_eq!(found.len(), 1);
            let seen = edit.face(&frame).uncovered().crop(found[0].area).unwrap();
            assert!(seen.bgra().iter().all(|&v| v == 0), "{turn:?}");
            assert_eq!(seen.bgra().len() as u32, card.w * card.h * 4);
        }
    }
}
