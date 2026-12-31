//! What a recording says, for a search.
use super::{Batch, Line, Word};
use crate::{
    capture::Area,
    jobs::Work,
    media::{Clip, Edit},
    speech::{Heard, Listener},
};
use anyhow::{Result, ensure};

pub(super) fn spoken(
    clip: &Clip,
    edit: &Edit,
    work: &Work,
    send: &mut impl FnMut(Batch) -> Result<()>,
) -> Result<()> {
    let tracks = clip.audio_sources();
    ensure!(
        edit.audio.audible(tracks),
        "Unmute a track to search speech"
    );
    let fps = u64::from(clip.rate().unwrap().fps());
    let speech = Listener::start(work)?;
    let mut seen = 0;
    let parts = edit.heard();
    ensure!(!parts.is_empty(), "This clip plays too fast for its sound");
    let total: u64 = parts.iter().map(|s| s.end - s.start).sum();
    for span in parts {
        let mut at = span.start;
        while at < span.end {
            work.check()?;
            // Bound on-disk PCM to one interval. Include context on both
            // sides, never crossing an edit boundary or exporting muted tracks.
            let end = (at + speech.reach() * fps).min(span.end);
            let from = at.saturating_sub(fps).max(span.start);
            let chunk = edit.unhurried(from..(end + fps).min(span.end));
            let temp = tempfile::tempdir()?;
            let dir = clip.export_audio_tracks(chunk.clone(), temp.path(), work)?;
            let mut batch = Batch::default();
            for track in tracks.tracks().filter(|&t| edit.audio.level(t).gain() > 0) {
                work.check()?;
                let parts = speech.words(&dir.join(track.wav_name()), work)?;
                let mut words = Vec::new();
                let mut text = String::new();
                let area = Area::full(0, 0);
                for Heard {
                    text: part, from, ..
                } in parts
                {
                    let tick = chunk.from + (from * fps as f64).round() as u64;
                    if !(at..chunk.until).contains(&tick) || part.is_empty() {
                        continue;
                    }
                    if !text.is_empty() {
                        text.push(' ');
                    }
                    let start = text.len();
                    text.push_str(&part);
                    words.push(Word {
                        bytes: start..text.len(),
                        area,
                        tick,
                    });
                }
                if !words.is_empty() {
                    batch.lines.push(Line {
                        text,
                        area,
                        words,
                        until: end,
                    });
                }
            }
            send(batch)?;
            seen += end - at;
            work.report((seen * 100 / total) as u8)?;
            at = end;
        }
    }
    Ok(())
}
