//! A working copy lets Escape revert text, pen changes, moves and deletions
//! together. Only the selected mark's full-size pixels are decoded.
use super::{Draft, Editor, Feedback, Mark};
use crate::{
    editor::Point,
    jobs::{self, Job},
    media::Wake,
};
use anyhow::Result;
#[cfg(target_os = "macos")]
use snipbara_engine::review::{Transcript, VoicePlan};
use snipbara_engine::{Original, review::Review};

pub struct Panel {
    pub marks: Vec<Mark>,
    pub index: usize,
    pub draft: Option<Draft>,
    pub message: String,
    /// What there was before the notes in here were added.
    pub before: Option<Vec<Mark>>,
    loading: Option<Job<Original>>,
    review: Review,
    offset: Option<f32>,
    wake: Wake,
    #[cfg(target_os = "macos")]
    pub voice: Option<Job<Vec<Transcript>>>,
}

impl Feedback {
    pub fn open_panel(&mut self, index: usize, wake: Wake) -> Result<()> {
        let mut panel = Panel {
            review: self.session.review()?,
            marks: self.session.marks().to_vec(),
            index,
            offset: None,
            draft: None,
            loading: None,
            wake,
            message: String::new(),
            before: None,
            #[cfg(target_os = "macos")]
            voice: None,
        };
        panel.load();
        self.editor = Editor::Review(panel);
        Ok(())
    }

    pub fn apply(&mut self, wake: Wake) -> bool {
        let Editor::Review(panel) = &mut self.editor else {
            return false;
        };
        panel.flush();
        if panel.marks == self.session.marks() {
            self.close_editor();
            return false;
        }
        let marks = panel.marks.clone();
        self.session.apply(marks, wake);
        true
    }
    pub fn image_size(&self, size: Point) -> Point {
        if self.panel().is_some() {
            Panel::canvas_size(size)
        } else {
            size
        }
    }
}

impl Panel {
    pub fn canvas_size((w, h): Point) -> Point {
        (w - (w * 0.26).clamp(166., 248.), h)
    }
    pub fn list_range(&self, h: f32) -> std::ops::Range<usize> {
        let count = (((h - 196.) / 52.) as usize).max(1);
        let start = self
            .index
            .saturating_sub(count / 2)
            .min(self.marks.len().saturating_sub(count));
        let start = self
            .offset
            .map_or(start, |off| (off / 52.).round() as usize)
            .min(self.marks.len().saturating_sub(count));
        start..(start + count).min(self.marks.len())
    }
    pub fn scroll(&mut self, points: f32, h: f32) {
        let list = self.list_range(h);
        let current = self.offset.unwrap_or(list.start as f32 * 52.);
        let max = self.marks.len().saturating_sub(list.len()) as f32 * 52.;
        self.offset = Some((current + points).clamp(0., max));
    }
    pub fn busy(&self) -> bool {
        #[cfg(target_os = "macos")]
        if self.voice.is_some() {
            return true;
        }
        self.loading.is_some()
    }
    pub fn flush(&mut self) {
        if let Some(draft) = &mut self.draft {
            draft.mark.finish_edit();
            draft.caret.at = draft.caret.at.min(draft.mark.note.len());
            while !draft.mark.note.is_char_boundary(draft.caret.at) {
                draft.caret.at -= 1;
            }
            self.marks[self.index] = draft.mark.clone();
        }
    }
    fn load(&mut self) {
        self.draft = None;
        self.message.clear();
        self.loading = None;
        if let Some(mark) = self.marks.get(self.index) {
            let review = self.review.clone();
            let mark = mark.clone();
            self.loading = Some(jobs::work(self.wake.clone(), move |work| {
                review.frame(&mark, work)
            }));
        }
    }
    /// Read the picture once more, with the note as it is now.
    #[cfg(target_os = "macos")]
    pub fn refresh(&mut self) {
        self.flush();
        self.load();
    }
    pub fn poll(&mut self) -> Option<Result<Original>> {
        let result = jobs::finished(&mut self.loading)?;
        Some(result.inspect(|frame| {
            self.draft = Some(Draft::new(
                frame.clone().into(),
                self.marks[self.index].clone(),
            ));
        }))
    }
    pub fn select(&mut self, next: usize, reorder: bool) {
        if next == self.index || next >= self.marks.len() {
            return;
        }
        self.flush();
        self.offset = None;
        if reorder {
            self.marks.swap(self.index, next);
            self.index = next;
        } else {
            self.index = next;
            self.load();
        }
    }
    pub fn remove(&mut self) {
        if self.index >= self.marks.len() {
            return;
        }
        self.marks.remove(self.index);
        self.offset = None;
        self.index = self.index.min(self.marks.len().saturating_sub(1));
        self.load();
    }
}

#[cfg(target_os = "macos")]
impl Panel {
    pub fn transcribe(
        &mut self,
        clip: &crate::media::Clip,
        edit: crate::media::Edit,
    ) -> Result<()> {
        self.flush();
        let plan = VoicePlan::new(clip, edit, &self.marks)?;
        self.message = "Transcribing on this Mac…".into();
        self.voice = Some(jobs::work(self.wake.clone(), move |work| {
            crate::speech::voice_notes(plan, work)
        }));
        Ok(())
    }
    pub fn poll_voice(&mut self) -> Option<Result<()>> {
        let result = jobs::finished(&mut self.voice)?;
        self.message.clear();
        Some(result.map(|notes| {
            self.message = format!("{} transcribed · Review before saving", notes.len());
            for note in notes {
                let i = note.index;
                self.marks[i].apply_transcript(note);
                if i == self.index
                    && let Some(draft) = &mut self.draft
                {
                    draft.mark = self.marks[i].clone();
                    draft.caret = crate::caret::Caret::end(&draft.mark.note);
                }
            }
        }))
    }
}
