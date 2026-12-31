//! Work in original source ticks all the way through recognition. The
//! platform recognizer receives only a temporary, microphone-only WAV.
use super::{Edit, Mark, NoteSource};
use crate::{AudioTrack, jobs::Work, media::Clip};
use anyhow::{Context, Result, ensure};
use std::{ops::Range, path::Path};

pub struct Transcript {
    pub index: usize,
    span: Range<u64>,
    text: String,
}

impl Mark {
    pub fn apply_transcript(&mut self, transcript: Transcript) {
        self.source = NoteSource::Microphone(transcript.span);
        self.note = transcript
            .text
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(1000)
            .collect();
    }
}

pub struct VoicePlan {
    clip: Clip,
    edit: Edit,
    spans: Vec<(usize, Range<u64>)>,
}

impl VoicePlan {
    pub fn new(clip: &Clip, edit: Edit, marks: &[Mark]) -> Result<Self> {
        ensure!(
            clip.audio_sources().microphone && edit.audio.microphone.gain() > 0,
            "Unmute the microphone first"
        );
        edit.validate(clip.frames())?;
        let fps = u64::from(clip.rate().context("Missing recording clock")?.fps());
        let spans = voice_spans(marks, &edit, fps);
        ensure!(!spans.is_empty(), "No blank notes in the current edit");
        Ok(Self {
            clip: clip.clone(),
            edit,
            spans,
        })
    }

    pub fn run(
        self,
        work: &Work,
        recognize: impl Fn(&Path) -> Result<String>,
    ) -> Result<Vec<Transcript>> {
        let take = self.clip.recovery().context("No private recording")?;
        let mut notes = vec![];
        let mut failure = None;
        let count = self.spans.len();
        let mut segment = self.edit;
        segment.audio.system.muted = true;
        for (i, (index, span)) in self.spans.into_iter().enumerate() {
            work.report((i * 100 / count) as u8)?;
            let scratch = tempfile::tempdir_in(take.review_dir())?;
            let part = segment.unhurried(span.clone());
            let folder = self.clip.export_audio_tracks(part, scratch.path(), work)?;
            match recognize(&folder.join(AudioTrack::Microphone.wav_name())) {
                Ok(text) if !text.trim().is_empty() => notes.push(Transcript { index, span, text }),
                Ok(_) => {}
                Err(e) => failure = Some(e),
            }
        }
        if notes.is_empty() {
            return Err(
                failure.unwrap_or_else(|| anyhow::anyhow!("No speech heard near the marks"))
            );
        }
        Ok(notes)
    }
}

fn voice_spans(
    marks: &[Mark],
    edit: &crate::media::Edit,
    fps: u64,
) -> Vec<(usize, std::ops::Range<u64>)> {
    // Reordering the list must never retime the audio. Partition on the
    // original clock, including labelled marks as boundaries. Don't jump
    // across a cut or run into the neighbouring note.
    let mut times: Vec<_> = marks.iter().enumerate().map(|(i, m)| (m.tick, i)).collect();
    times.sort_unstable();
    let mut spans = vec![];
    for (i, &(tick, index)) in times.iter().enumerate() {
        let mark = &marks[index];
        if !mark.note.is_empty() || !mark.visible(edit) {
            continue;
        }
        let Some(kept) = edit.heard().into_iter().find(|s| s.contains(&tick)) else {
            continue;
        };
        let boundary = |a: u64, b: u64| b.saturating_sub(2 * fps).max(a.midpoint(b));
        let mut from = tick.saturating_sub(2 * fps).max(kept.start);
        let mut until = tick.saturating_add(10 * fps).min(kept.end);
        if i > 0 {
            from = from.max(boundary(times[i - 1].0, tick));
        }
        if let Some((next, _)) = times.get(i + 1) {
            until = until.min(boundary(tick, *next));
        }
        if from < until {
            spans.push((index, from..until));
        }
    }
    spans
}

#[cfg(test)]
#[test]
fn voice_does_not_cross_cuts_or_follow_display_order() {
    let mut edit = crate::media::Edit::new(crate::capture::Area::full(1, 1), 900);
    edit.remove(200..300).unwrap();
    edit.from = 50;
    let mark = |tick, note: &str| {
        let mut mark = Mark {
            id: tick,
            tick,
            note: note.into(),
            source: NoteSource::Typed,
            strokes: Default::default(),
            bounds: None,
        };
        mark.begin_stroke((0., 0.));
        mark
    };
    let marks = [
        mark(320, ""),
        mark(70, ""),
        mark(112, "typed"),
        mark(170, ""),
        mark(253, ""),
        mark(410, ""),
    ];
    assert_eq!(
        voice_spans(&marks, &edit, 30),
        vec![(1, 50..91), (3, 141..200), (0, 300..365), (5, 365..710)]
    );

    let mut mark = marks[0].clone();
    mark.apply_transcript(Transcript {
        index: 0,
        span: 300..365,
        text: "private speech".into(),
    });
    let mut mark: Mark = serde_json::from_slice(&serde_json::to_vec(&mark).unwrap()).unwrap();
    assert_eq!(mark.shared_note(&edit), "private speech");
    edit.audio.microphone.muted = true;
    assert!(mark.shared_note(&edit).is_empty());
    edit.audio.microphone.muted = false;
    edit.remove(345..360).unwrap();
    assert!(mark.shared_note(&edit).is_empty());
    mark.clear_note();
    mark.note = "typed".into();
    assert_eq!(mark.shared_note(&edit), "typed");
}
