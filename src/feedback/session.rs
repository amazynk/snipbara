//! Serialize disk operations without making input or recording wait for PNG
//! compression. Only a successful write advances the visible review.
use crate::{
    capture::Snapshot,
    jobs::{self, Job, Work},
    media::{Clip, Edit, Recovery, Wake},
};
use anyhow::{Context, Result};
use snipbara_engine::review::{Mark, Review};

/// What a note belongs to.
#[derive(Clone)]
pub enum Moment {
    Seen(Snapshot),
    /// It isn't on the screen at full size, so it still has to be decoded.
    At(Box<Clip>, u64),
}

impl Moment {
    fn picture(self, work: &Work) -> Result<Snapshot> {
        Ok(match self {
            Self::Seen(picture) => picture,
            Self::At(clip, tick) => clip.frame_at(tick, work)?.into(),
        })
    }
}

#[derive(Clone)]
enum Change {
    Restore(u64),
    Append(Mark, Moment),
    Apply(Vec<Mark>),
    /// A note for everything that was clicked.
    Deeds(Box<(Clip, Edit)>),
}

#[derive(Default)]
enum State {
    #[default]
    Ready,
    /// Keep the change even if the worker ends without a result.
    Running(Job<Review, Change>),
    Failed(Change),
}

#[derive(Default)]
pub struct ReviewSession {
    current: Option<Review>,
    state: State,
    // At most one additional moment can wait behind the writer.
    queued: Option<(Mark, Moment)>,
    /// Notes for marks that are kept already, by their place in the list.
    notes: Vec<(usize, String)>,
    exported: Option<Edit>,
    /// Someone added or changed a mark since it opened.
    touched: bool,
}

impl ReviewSession {
    pub fn start(&mut self, take: Recovery) {
        *self = Self {
            current: Some(Review::new(take)),
            ..Self::default()
        };
    }

    pub fn restore(&mut self, take: Recovery, frames: u64, wake: Wake) {
        self.start(take);
        self.run(Change::Restore(frames), wake);
    }

    pub fn review(&self) -> Result<Review> {
        self.current.clone().context("Review folder unavailable")
    }

    pub fn marks(&self) -> &[Mark] {
        self.current.as_ref().map_or(&[], Review::marks)
    }

    /// Only a recording made here has a folder that can keep notes.
    pub fn ready(&self) -> bool {
        self.current.is_some()
    }

    pub fn can_add(&self) -> bool {
        self.current.is_some()
            && self.queued.is_none()
            && match &self.state {
                State::Ready => true,
                State::Running(job) => !matches!(job.with, Change::Restore(_)),
                State::Failed(_) => false,
            }
    }

    pub fn busy(&self) -> bool {
        matches!(self.state, State::Running(_))
    }

    pub fn failed(&self) -> bool {
        matches!(self.state, State::Failed(_))
    }

    /// What to say until saving works.
    pub fn trouble(&self) -> Option<&'static str> {
        match self.state {
            State::Failed(Change::Restore(_)) => {
                Some("Your notes can’t be read. The recording is safe")
            }
            State::Failed(_) => Some("Your latest note isn’t saved yet"),
            _ => None,
        }
    }

    pub fn restoring(&self) -> bool {
        matches!(self.change(), Some(Change::Restore(_)))
    }

    /// What isn't on the disk yet.
    fn change(&self) -> Option<&Change> {
        match &self.state {
            State::Ready => None,
            State::Running(job) => Some(&job.with),
            State::Failed(change) => Some(change),
        }
    }

    pub fn unsaved(&self, edit: &Edit) -> bool {
        !matches!(self.state, State::Ready)
            || (!self.marks().is_empty() && self.exported.as_ref() != Some(edit))
    }

    pub const fn touched(&self) -> bool {
        self.touched
    }

    pub fn exported(&mut self, edit: Edit) {
        self.exported = Some(edit);
    }

    /// Returns the place that the mark will have in the list.
    pub fn append(&mut self, mark: Mark, moment: Moment, wake: Wake) -> usize {
        self.touched = true;
        let coming = matches!(self.change(), Some(Change::Append(..)));
        let index = self.marks().len() + usize::from(coming);
        if matches!(self.state, State::Ready) {
            self.run(Change::Append(mark, moment), wake);
        } else {
            // A prior write can fail while the next draft is being drawn.
            // Keep its place in line until the failed write is retried.
            debug_assert!(self.queued.is_none());
            self.queued = Some((mark, moment));
        }
        index
    }

    /// Add a note for everything that was clicked and has none. Returns the
    /// place of the first one.
    pub fn note_deeds(&mut self, clip: Clip, edit: Edit, wake: Wake) -> Option<usize> {
        let marks = self.marks();
        let first = Review::unnoted(marks, &edit).first()?.tick;
        let later = marks.iter().position(|m| m.tick > first);
        let index = later.unwrap_or(marks.len());
        self.touched = true;
        self.run(Change::Deeds(Box::new((clip, edit))), wake);
        Some(index)
    }

    /// How far these are, in percent.
    pub fn noting(&self) -> Option<u8> {
        match &self.state {
            State::Running(job) if matches!(job.with, Change::Deeds(_)) => Some(job.percent()),
            _ => None,
        }
    }

    /// The mark can still be on its way to the disk.
    #[cfg(not(windows))]
    pub fn note(&mut self, index: usize, text: String, wake: Wake) {
        self.touched = true;
        self.notes.push((index, text));
        self.write_notes(wake);
    }

    fn write_notes(&mut self, wake: Wake) {
        if self.notes.is_empty() || !matches!(self.state, State::Ready) {
            return;
        }
        let mut marks = self.marks().to_vec();
        for (index, text) in self.notes.drain(..) {
            if let Some(mark) = marks.get_mut(index) {
                mark.clear_note();
                mark.note = text;
            }
        }
        self.run(Change::Apply(marks), wake);
    }

    pub fn apply(&mut self, marks: Vec<Mark>, wake: Wake) {
        self.touched = true;
        self.cancel_edits();
        self.run(Change::Apply(marks), wake);
    }

    pub fn cancel_edits(&mut self) {
        if matches!(self.state, State::Failed(Change::Apply(_))) {
            self.state = State::Ready;
        }
    }

    pub fn retry(&mut self, wake: Wake) {
        if let State::Failed(change) = &self.state {
            self.run(change.clone(), wake);
        }
    }

    fn run(&mut self, change: Change, wake: Wake) {
        let current = self.review();
        // Pictures and strokes share storage with the worker.
        let request = change.clone();
        let job = jobs::work(wake, move |work| {
            let current = current?;
            match request {
                Change::Restore(frames) => current
                    .restore(frames, work)
                    .context("Could not restore marks"),
                Change::Apply(marks) => current
                    .update(marks, work)
                    .context("Could not update marks"),
                Change::Append(mark, moment) => current
                    .append(mark, &moment.picture(work)?, work)
                    .context("Could not save mark"),
                Change::Deeds(movie) => {
                    let (clip, edit) = &*movie;
                    #[cfg(target_os = "macos")]
                    let name = crate::analysis::label;
                    #[cfg(not(target_os = "macos"))]
                    let name = |_: &_, _, _: &_| Ok(None);
                    current
                        .note_deeds(clip, edit, name, work)
                        .context("Could not write down the clicks")
                }
            }
        });
        self.state = State::Running(job.with(change));
    }

    pub fn poll(&mut self, wake: &Wake) -> Option<Result<()>> {
        let job = match std::mem::take(&mut self.state) {
            State::Running(job) => job,
            other => {
                self.state = other;
                return None;
            }
        };
        let (result, change) = match job.finish() {
            Ok(done) => done,
            Err(job) => {
                self.state = State::Running(job);
                return None;
            }
        };
        match result {
            Ok(review) => {
                self.current = Some(review);
                self.exported = None;
                if let Some((mark, moment)) = self.queued.take() {
                    self.run(Change::Append(mark, moment), wake.clone());
                }
                self.write_notes(wake.clone());
                Some(Ok(()))
            }
            Err(error) => {
                self.state = State::Failed(change);
                Some(Err(error))
            }
        }
    }
}

#[test]
fn failed_write_keeps_both_marks_and_failed_restore_protects_the_take() -> Result<()> {
    use crate::capture::Frame;
    use snipbara_engine::FrameRate;
    use std::{
        fs,
        sync::{Arc, mpsc},
        time::Duration,
    };

    // Only the recovery lease and real sidecar writer are needed here.
    let root = tempfile::tempdir()?;
    let dir = root.path().join("take-test");
    fs::create_dir(&dir)?;
    fs::write(dir.join("take"), "Snipbara1 2 2 30 false false")?;
    fs::write(dir.join("Snipbara.mp4"), [])?;
    let take = Recovery::discover(root.path())?.pop().unwrap();
    let frame = Frame::from_bgra(2, 2, vec![255; 16])?;
    let edit = Edit::new(frame.rect(), 30);
    let (tx, rx) = mpsc::channel();
    let wake: Wake = Arc::new(move || {
        snipbara_engine::errors::told(tx.send(()));
    });
    let finish = |session: &mut ReviewSession| {
        rx.recv_timeout(Duration::from_secs(5)).unwrap();
        session.poll(&wake).unwrap()
    };

    let mut session = ReviewSession::default();
    session.start(take.clone());
    let review = dir.join("review");
    fs::write(&review, "blocked")?;
    for text in ["first", "second"] {
        let mut mark = Mark::at(Duration::ZERO, FrameRate::Fps30);
        mark.note = text.into();
        session.append(mark, Moment::Seen(frame.clone().into()), wake.clone());
    }
    finish(&mut session).unwrap_err();
    assert!(session.failed() && session.unsaved(&edit) && !session.can_add());
    fs::remove_file(&review)?;
    session.retry(wake.clone());
    finish(&mut session)?;
    finish(&mut session)?;
    let saved = session.review()?.restore(30, &Work::headless())?;
    assert_eq!(
        saved
            .marks()
            .iter()
            .map(|m| m.note.as_str())
            .collect::<Vec<_>>(),
        ["first", "second"]
    );

    fs::write(review.join("marks-v1.json"), "{")?;
    session.restore(take, 30, wake.clone());
    finish(&mut session).unwrap_err();
    assert!(session.failed() && session.restoring() && session.unsaved(&edit));
    Ok(())
}
