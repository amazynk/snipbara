//! What a whole recording says, for captions and for a coding agent.
use super::Listener;
use crate::{
    jobs::{self, Job, Work},
    media::{Caption, Clip, Edit, Wake, Word as Spoken},
};
use anyhow::{Context, Result, ensure};
#[cfg(target_os = "macos")]
use snipbara_engine::review::{Transcript, VoicePlan};
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    ops::Range,
    path::PathBuf,
    sync::nonpoison::Mutex,
};

/// One at a time is fast enough, and each of them fills the memory with its
/// model.
static ONE: Mutex<()> = Mutex::new(());

/// Listen to the audible tracks and turn what they say into captions.
pub fn captions(clip: Clip, edit: Edit, wake: Wake) -> Job<Vec<Caption>> {
    jobs::work(wake, move |work| {
        ensure!(
            edit.audio.audible(clip.audio_sources()),
            "Unmute a track to write captions"
        );
        listen(&clip, &edit, work)
    })
}

/// What someone said into the microphone. The other track can be a movie or
/// a call, and nobody would tell an agent that.
pub fn said(clip: &Clip, edit: &Edit, work: &Work) -> Result<Vec<Caption>> {
    let mut edit = edit.clone();
    edit.audio.system.muted = true;
    let nobody = !edit.audio.audible(clip.audio_sources()) || edit.heard().is_empty();
    // Where nothing can listen, the button never promised any words.
    if nobody || !super::here() {
        return Ok(vec![]);
    }
    listen(clip, &edit, work)
}

fn listen(clip: &Clip, edit: &Edit, work: &Work) -> Result<Vec<Caption>> {
    let _one = ONE.lock();
    {
        let tracks = clip.audio_sources();
        let speech = Listener::start(work)?;
        let rate = clip.rate().context("Not a recording")?;
        let fps = u64::from(rate.fps());
        let parts = edit.heard();
        let total: u64 = parts.iter().map(|s| s.end - s.start).sum();
        let audible: Vec<_> = tracks
            .tracks()
            .filter(|&t| edit.audio.level(t).gain() > 0)
            .collect();
        let mut words = vec![vec![]; audible.len()];
        let mut seen = 0;
        for part in parts {
            let mut at = part.start;
            while at < part.end {
                work.check()?;
                let from = at.saturating_sub(fps).max(part.start);
                let last = (at + speech.reach() * fps).min(part.end);
                let until = (last + fps).min(part.end);
                let temp = tempfile::tempdir()?;
                let chunk = edit.unhurried(from..until);
                let dir = clip.export_audio_tracks(chunk, temp.path(), work)?;
                let files: Vec<_> = audible.iter().map(|t| dir.join(t.wav_name())).collect();
                // Every track ends this round at the same quiet moment,
                // so no word is split or heard twice.
                let end = if last < part.end {
                    let step = rate.samples_per_frame();
                    let search = (last - 10 * fps - from) * step..(last - from) * step;
                    from + quiet(&files, search)? / step
                } else {
                    part.end
                };
                for (file, words) in files.iter().zip(&mut words) {
                    work.check()?;
                    let heard = speech.sentences(file, work)?;
                    let tick = |time: f64| from + (time * fps as f64).round() as u64;
                    words.extend(
                        heard
                            .into_iter()
                            .map(|h| Spoken {
                                from: tick(h.from),
                                until: tick(h.until).min(part.end),
                                text: h.text,
                            })
                            // Recognizers count part of a pause as the word after
                            // it, so its start can lie on the wrong side.
                            .filter(|w| (at..end).contains(&w.from.midpoint(w.until))),
                    );
                }
                seen += end - at;
                work.report((seen * 100 / total) as u8)?;
                at = end;
            }
        }
        let frames = clip.frames();
        let group = |words: &Vec<_>| Caption::group(words, rate.fps(), frames);
        Ok(words.iter().flat_map(group).collect())
    }
}

/// Fill blank notes with what was said around them.
#[cfg(target_os = "macos")]
pub fn voice_notes(plan: VoicePlan, work: &Work) -> Result<Vec<Transcript>> {
    let speech = Listener::start(work)?;
    plan.run(work, |file| speech.text(file, work))
}

/// The quietest moment of a few WAV files together, in samples.
fn quiet(files: &[PathBuf], search: Range<u64>) -> Result<u64> {
    const HEADER: u64 = 44;
    const WINDOW: usize = 9600;
    let mut sums = vec![0u64; ((search.end - search.start) as usize).div_ceil(WINDOW)];
    for file in files {
        let mut file = File::open(file)?;
        file.seek(SeekFrom::Start(HEADER + search.start * 4))?;
        let mut bytes = vec![];
        let length = (search.end - search.start) * 4;
        file.take(length).read_to_end(&mut bytes)?;
        for (sum, window) in sums.iter_mut().zip(bytes.chunks(WINDOW * 4)) {
            let samples = window.as_chunks::<2>().0.iter();
            *sum += samples
                .map(|s| u64::from(i16::from_le_bytes(*s).unsigned_abs()))
                .sum::<u64>();
        }
    }
    let best = (0..sums.len()).min_by_key(|&i| sums[i]).unwrap_or(0);
    Ok(search.start + (best * WINDOW + WINDOW / 2) as u64)
}
