//! Predict the size of an export from short samples. Most of a screen
//! recording stands still and a few seconds make up nearly all of the file, so
//! samples go where the picture changes instead of being spread over time.
use super::*;
use std::{
    io::{Read, Seek, SeekFrom},
    sync::atomic::{AtomicUsize, Ordering},
};

/// Every tick keeps a small chance, because an edit can add changes that the
/// recording doesn't know about.
const LEAST: f64 = 0.05;

/// A short stretch of the output.
struct Sample {
    index: u64,
    /// Its bytes count this many times.
    scale: f64,
}

impl Clip {
    /// Expected size of an export in bytes. Longer recordings encode a few
    /// samples next to `scratch`.
    pub fn estimate(&self, edit: &Edit, scratch: &Path, work: &Work) -> Result<u64> {
        let original = || Ok::<_, anyhow::Error>(fs::metadata(self.path())?.len());
        if self.unchanged(edit) {
            return original();
        }
        edit.crop
            .checked(self.poster.width(), self.poster.height())?;
        edit.validate(self.frames())?;
        let Some(rate) = self.rate() else {
            let mut size = Count(0);
            let picture = edit.finish(&self.poster, None, 0)?;
            image::save(&picture, edit.format, &mut size)?;
            return Ok(size.0);
        };
        let total = edit.length().ticks();
        if self.stretches(edit)?.is_some() {
            return Ok((original()? as f64 / self.frames() as f64 * total as f64) as u64);
        }
        // One group of pictures, so every sample of a movie has a keyframe.
        let length = u64::from(rate.fps() / 3);
        if edit.format.gif {
            self.estimate_gif(edit, length, work)
        } else {
            self.estimate_movie(edit, length, scratch, work)
        }
    }

    fn estimate_movie(&self, edit: &Edit, length: u64, scratch: &Path, work: &Work) -> Result<u64> {
        // The encoder holds a steady rate. Spread the samples evenly over
        // time, so it sees the same mix of still and busy moments.
        const SAMPLES: u64 = 12;
        let total = edit.length().ticks();
        let parts: Vec<_> = if total <= length * SAMPLES {
            edit.pieces()
        } else {
            (0..SAMPLES)
                .flat_map(|i| {
                    let start = (total - length) * (2 * i + 1) / (2 * SAMPLES);
                    source(edit, start..start + length)
                })
                .collect()
        };
        let sampled: u64 = parts.iter().map(Piece::len).sum();
        let stage = Staging::new(scratch)?;
        self.movie(edit, &parts, &stage.path, work)?;
        let size = fs::metadata(&stage.path)?.len();
        Ok((size as f64 * total as f64 / sampled as f64) as u64)
    }

    fn estimate_gif(&self, edit: &Edit, length: u64, work: &Work) -> Result<u64> {
        let total = edit.length().ticks();
        let fps = u64::from(
            self.rate()
                .context("This capture is not a recording")?
                .fps(),
        );
        let pixels = self.poster.width() as usize * self.poster.height() as usize;
        // Large pictures take long to decode.
        let count = if pixels > 8_300_000 { 12 } else { 24 };
        let samples = choose(&self.activity(edit), length, count);
        // Neighbors share the work of getting there.
        let runs: Vec<&[Sample]> = samples
            .chunk_by(|a, b| a.index + 1 == b.index)
            .flat_map(|run| run.chunks(4))
            .collect();
        let measure = |run: &[Sample]| -> Result<f64> {
            let start = run[0].index * length;
            let end = (start + run.len() as u64 * length).min(total);
            // Start a few pictures early. Small differences need a moment to
            // add up to something the GIF has to draw.
            let lead = (5 * edit.format.step(fps)).min(start);
            let parts = source(edit, start - lead..end);
            let (_, pictures) = self.animate(edit, &parts, Count(0), start > 0, work)?;
            let mut size = 0.;
            for (i, sample) in run.iter().enumerate() {
                let time = |i| (lead + i as u64 * length) * 100 / fps;
                let span = time(i)..time(i + 1);
                let bytes = pictures.iter().filter(|(at, _)| span.contains(at));
                size += bytes.map(|(_, b)| b).sum::<u64>() as f64 * sample.scale;
            }
            Ok(size)
        };
        // Every worker holds a few full pictures.
        let workers = (90_000_000 / pixels).clamp(2, 8);
        let next = AtomicUsize::new(0);
        let sizes = thread::scope(|scope| {
            let jobs: Vec<_> = (0..workers)
                .map(|_| {
                    scope.spawn(|| {
                        let mut size = 0.;
                        while let Some(run) = runs.get(next.fetch_add(1, Ordering::Relaxed)) {
                            size += measure(run)?;
                        }
                        Ok(size)
                    })
                })
                .collect();
            jobs.into_iter()
                .map(|j| {
                    j.join()
                        .unwrap_or_else(|_| Err(anyhow!("Could not sample the clip")))
                })
                .collect::<Result<Vec<f64>>>()
        })?;
        Ok(sizes.iter().sum::<f64>() as u64)
    }

    /// How much each output tick probably adds to a file, up to about one.
    fn activity(&self, edit: &Edit) -> Vec<f64> {
        let recorded = self.changes().unwrap_or_default();
        let mut out = Vec::with_capacity(edit.length().ticks() as usize);
        for part in edit.pieces() {
            let mut before = None;
            let mut next = part.source.start as usize;
            for tick in part.shown.clone().map(|at| part.tick(at)) {
                let view = edit.view(tick);
                // A cut or a moving zoom changes the entire picture.
                let whole = before != Some(view) && !out.is_empty();
                let change = if whole {
                    1.
                } else {
                    // Pictures that a fast part skips still leave a change.
                    let skipped = recorded.get(next.min(tick as usize)..=tick as usize);
                    skipped.map_or(1., |all| all.iter().copied().fold(0., f64::max))
                };
                out.push(LEAST + change);
                before = Some(view);
                next = tick as usize + 1;
            }
        }
        out
    }

    /// The compressed size of a recorded picture tells how much it changed.
    fn changes(&self) -> Option<Vec<f64>> {
        let Content::Video { track, .. } = &self.content else {
            return None;
        };
        let packets = packets(self.path()).ok()?;
        let keys = packets.iter().filter(|p| p.1).count();
        if packets.len() as u64 != track.pictures() || keys == 0 {
            return None;
        }
        let whole = packets.iter().filter(|p| p.1).map(|p| p.0).sum::<u64>() / keys as u64;
        let mut out = vec![0.; self.frames() as usize];
        let mut last = 0.;
        for ((size, key), span) in packets.into_iter().zip(track.spans()) {
            // Keyframes are complete whether anything changed or not.
            if !key {
                // Scrolling is cheap to record but not to save as a GIF, so
                // lift the low end.
                last = (size as f64 / whole.max(1) as f64).sqrt().min(1.);
            }
            out[span.start as usize] = last;
        }
        Some(out)
    }
}

/// Pick stretches at even steps through the activity instead of through time.
/// The first one always counts for itself, because a GIF draws everything
/// there.
fn choose(activity: &[f64], length: u64, count: usize) -> Vec<Sample> {
    let blocks: Vec<f64> = activity
        .chunks(length as usize)
        .map(|b| b.iter().sum())
        .collect();
    let sample = |index, scale| Sample {
        index: index as u64,
        scale,
    };
    if blocks.len() <= count + 1 {
        return (0..blocks.len()).map(|i| sample(i, 1.)).collect();
    }
    let mut samples = vec![sample(0, 1.)];
    let step = blocks[1..].iter().sum::<f64>() / count as f64;
    let (mut index, mut end) = (1, blocks[1]);
    for i in 0..count {
        let at = (i as f64 + 0.5) * step;
        while end < at && index + 1 < blocks.len() {
            index += 1;
            end += blocks[index];
        }
        let scale = step / blocks[index];
        match samples.last_mut() {
            Some(last) if last.index == index as u64 => last.scale += scale,
            _ => samples.push(sample(index, scale)),
        }
    }
    samples
}

/// What is behind a stretch of the output.
fn source(edit: &Edit, out: Range<u64>) -> Vec<Piece> {
    let mut at = 0;
    let pieces = edit.pieces().into_iter();
    pieces
        .filter_map(|piece| {
            let start = at;
            at += piece.len();
            let (from, until) = (out.start.max(start), out.end.min(at));
            (from < until).then(|| piece.part(from - start..until - start))
        })
        .collect()
}

/// Contents of the boxes of one kind.
fn boxes<'a>(mut data: &'a [u8], kind: &'a [u8; 4]) -> impl Iterator<Item = &'a [u8]> {
    std::iter::from_fn(move || {
        loop {
            let (head, _) = data.split_first_chunk::<8>()?;
            let size = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
            let (this, rest) = data.split_at_checked(size.max(8))?;
            data = rest;
            if this[4..8] == *kind {
                return Some(&this[8..]);
            }
        }
    })
}

/// Size of every video picture and whether it is a keyframe, from the index
/// of an MP4. This reads none of the pictures.
fn packets(path: &Path) -> Result<Vec<(u64, bool)>> {
    let mut file = fs::File::open(path)?;
    let mut at = 0;
    let index = loop {
        file.seek(SeekFrom::Start(at))?;
        let mut head = [0; 16];
        file.read_exact(&mut head[..8])?;
        let mut size = u64::from(u32::from_be_bytes(*head.first_chunk().unwrap()));
        if size == 1 {
            file.read_exact(&mut head[8..])?;
            size = u64::from_be_bytes(*head.last_chunk().unwrap());
        }
        ensure!(size >= 8, "Invalid MP4");
        if head[4..8] == *b"moov" {
            ensure!(size <= 1 << 28, "The MP4 index is too large");
            let mut index = vec![0; size as usize - 8];
            file.read_exact(&mut index)?;
            break index;
        }
        at = at.checked_add(size).context("Invalid MP4")?;
    };
    let table = boxes(&index, b"trak")
        .flat_map(|t| boxes(t, b"mdia"))
        .filter(|m| boxes(m, b"hdlr").any(|h| h.get(8..12) == Some(b"vide")))
        .flat_map(|m| boxes(m, b"minf"))
        .flat_map(|m| boxes(m, b"stbl"))
        .next()
        .context("No video in the MP4")?;
    let numbers = |kind| -> Option<Vec<u32>> {
        let (numbers, _) = boxes(table, kind).next()?.as_chunks::<4>();
        Some(numbers.iter().map(|n| u32::from_be_bytes(*n)).collect())
    };
    let sizes = numbers(b"stsz").context("No picture sizes in the MP4")?;
    ensure!(
        sizes.len() >= 3 && sizes[1] == 0 && sizes.len() - 3 == sizes[2] as usize,
        "Unknown picture sizes"
    );
    let mut out: Vec<_> = sizes[3..].iter().map(|&s| (u64::from(s), false)).collect();
    for key in numbers(b"stss").into_iter().flatten().skip(2) {
        if let Some(packet) = out.get_mut((key as usize).wrapping_sub(1)) {
            packet.1 = true;
        }
    }
    Ok(out)
}
