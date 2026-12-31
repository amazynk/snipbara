use super::*;
use crate::caret::Caret;

#[cfg(not(windows))]
impl record::Live {
    /// Keep what was typed so far.
    pub fn close_note(&mut self, wake: &media::Wake) {
        if let Some((index, note)) = self.note.take() {
            let text = note.poll().unwrap_or_else(|| note.text());
            if !text.is_empty() {
                self.feedback.session.note(index, text, wake.clone());
            }
        }
    }
}

impl App {
    /// Returns when the note closes by itself.
    #[cfg(not(windows))]
    pub(super) fn poll_note(&mut self) -> Option<Duration> {
        let live = self.now.live_mut()?;
        let (_, note) = live.note.as_ref()?;
        if note.poll().is_some() {
            live.close_note(&self.wake);
            (self.wake)();
            return None;
        }
        note.left()
    }

    pub(super) fn mark(&mut self) -> Result<()> {
        let Now::Recording(live) = &mut self.now else {
            return Ok(());
        };
        if live.feedback.active().is_some() || !live.feedback.session.can_add() {
            return Ok(());
        }
        let Some(mark) = live.mark() else {
            return Ok(());
        };
        let frame = live.recording.freeze()?;
        // The mark is kept at once. A note can follow.
        #[cfg(not(windows))]
        if cfg!(target_os = "macos") || live.shot.hides_window() {
            live.close_note(&self.wake);
            let seconds = mark.tick as f64 / f64::from(live.shot.rate.fps());
            let session = &mut live.feedback.session;
            let index = session.append(mark, Moment::Seen(frame), self.wake.clone());
            self.ask_note(index, seconds);
            return Ok(());
        }
        #[cfg(not(target_os = "macos"))]
        {
            let draft = Draft::new(frame, mark);
            live.feedback.begin(draft, self.wake.clone());
            self.canvas.clear_picture();
            self.arrange();
            self.unminimize();
            self.window.focus_window();
        }
        Ok(())
    }

    pub(super) fn end_mark(&mut self, keep: bool) {
        let Now::Recording(live) = &mut self.now else {
            return;
        };
        if keep {
            live.feedback.add(self.wake.clone());
        } else {
            live.feedback.close_editor();
        }
        self.canvas.clear_picture();
        self.arrange();
    }

    pub(super) fn poll_feedback(&mut self) {
        let Some(feedback) = self.now.feedback_mut() else {
            return;
        };
        let preview = feedback.poll_preview();
        let kept = feedback.session.poll(&self.wake);
        if let Some(result) = preview {
            match result {
                // The recording still runs, so nobody covered anything yet.
                Ok(moment) => self.canvas.set_picture(moment.uncovered()),
                Err(e) => self.fail(e),
            }
            self.window.request_redraw();
        }
        if let Some(result) = kept {
            self.window.request_redraw();
            match result {
                Ok(()) => self.marks_kept(),
                Err(e) => {
                    // Show retry in place. A bottom banner would cover the
                    // annotation field or the recorder's stop button.
                    note!("{e:#}");
                    if let Now::Review(open) = &mut self.now {
                        open.noting = None;
                    }
                }
            }
        }
        let Now::Review(open) = &mut self.now else {
            return;
        };
        let Some(panel) = open.feedback.panel_mut() else {
            return;
        };
        let moment = panel.poll();
        let tick = panel.draft.as_ref().map_or(0, |d| d.mark.tick);
        #[cfg(target_os = "macos")]
        let heard = panel.poll_voice();
        #[cfg(target_os = "macos")]
        if let Some(result) = heard {
            self.window.request_redraw();
            if let Err(e) = result {
                self.fail(e);
            }
        }
        if let Some(result) = moment
            && let Now::Review(open) = &mut self.now
        {
            open.shown = None;
            let edit = &open.editor.edit;
            match result.and_then(|moment| edit.patch(&moment, tick, moment.rect())) {
                Ok(frame) => self.canvas.set_picture(&frame),
                Err(e) => self.fail(e),
            }
            self.window.request_redraw();
        }
    }

    fn marks_kept(&mut self) {
        let Now::Review(open) = &mut self.now else {
            return;
        };
        if open.feedback.panel().is_some() {
            open.feedback.close_editor();
            self.return_to_video();
        } else if let Some(state::Fresh { index, before }) = open.noting.take() {
            if let Err(e) = self.open_marks(index) {
                return self.fail(e);
            }
            // Cancel takes back what was added, not only what is written.
            if let Some(panel) = self.now.feedback_mut().and_then(Feedback::panel_mut) {
                panel.before = Some(before);
            }
        }
    }

    fn return_to_video(&mut self) {
        self.controls = Controls::default();
        self.notice = Notice::Nothing;
        if let Now::Review(open) = &mut self.now {
            if let Some(poster) = open.clip().map(|c| c.poster().clone()) {
                open.show(&mut self.canvas, poster, 0);
            }
            open.seek(&mut self.canvas);
        }
        self.window.request_redraw();
    }

    /// Keep the moment under the playhead and open it to write about it.
    pub(super) fn add_note(&mut self) -> Result<()> {
        let Now::Review(open) = &mut self.now else {
            return Ok(());
        };
        if open.busy() || !open.feedback.session.can_add() {
            return Ok(());
        }
        let Some((clip, rate)) = open.media.clip().and_then(|c| Some((c, c.rate()?))) else {
            return Ok(());
        };
        open.editor.finish_typing();
        open.playing = None;
        let tick = open.editor.frame;
        let moment = match open.shown.as_ref().and_then(|s| s.whole(tick)) {
            Some(frame) => Moment::Seen(frame.clone().into()),
            None => Moment::At(clip.clone().into(), tick),
        };
        let mut mark = crate::feedback::Mark::at(Duration::ZERO, rate);
        mark.tick = tick;
        let session = &mut open.feedback.session;
        let before = session.marks().to_vec();
        let index = session.append(mark, moment, self.wake.clone());
        open.noting = Some(state::Fresh { index, before });
        self.edited();
        Ok(())
    }

    /// Write down everything that was clicked, to read and to correct.
    pub(super) fn note_clicks(&mut self) -> Result<()> {
        let Now::Review(open) = &mut self.now else {
            return Ok(());
        };
        if open.busy() || open.feedback.session.busy() || open.feedback.session.failed() {
            return Ok(());
        }
        let Some(clip) = open.media.clip() else {
            return Ok(());
        };
        let clip = clip.clone();
        open.editor.finish_typing();
        open.playing = None;
        let edit = open.editor.edit.clone();
        let session = &mut open.feedback.session;
        let before = session.marks().to_vec();
        if let Some(index) = session.note_deeds(clip, edit, self.wake.clone()) {
            open.noting = Some(state::Fresh { index, before });
            self.edited();
        }
        Ok(())
    }

    pub(super) fn open_marks(&mut self, index: usize) -> Result<()> {
        let Now::Review(open) = &mut self.now else {
            return Ok(());
        };
        if open.busy()
            || open.clip().is_none()
            || index >= open.feedback.session.marks().len()
            || open.editor.dragging()
        {
            return Ok(());
        }
        (open.playing, open.waiting) = (None, None);
        self.controls = Controls::default();
        open.feedback.open_panel(index, self.wake.clone())
    }

    /// What the buttons beside the marks do. Returns false if they are closed.
    pub(super) fn panel_action(&mut self, a: Action) -> bool {
        let Now::Review(open) = &mut self.now else {
            return false;
        };
        let busy = open.feedback.session.busy();
        let Some(panel) = open.feedback.panel_mut() else {
            return false;
        };
        self.window.request_redraw();
        if busy {
            return true;
        }
        match a {
            CancelMark => {
                let before = panel.before.take();
                open.feedback.close_editor();
                if let Some(before) = before {
                    open.feedback.session.apply(before, self.wake.clone());
                }
                self.return_to_video();
            }
            #[cfg(target_os = "macos")]
            Transcribe => {
                if panel.voice.take().is_some() {
                    panel.message = "Transcription stopped".into();
                } else if !panel.busy()
                    && let Some(clip) = open.media.clip()
                    && let Err(e) = panel.transcribe(clip, open.editor.edit.clone())
                {
                    self.fail(e);
                }
            }
            _ if panel.busy() => {}
            AddMark => {
                if !open.feedback.apply(self.wake.clone()) {
                    self.return_to_video();
                }
            }
            RemoveMark => panel.remove(),
            MoveMark(down) => panel.select(
                if down {
                    panel.index + 1
                } else {
                    panel.index.saturating_sub(1)
                },
                true,
            ),
            EditMarks(index) => panel.select(index, false),
            Undo => {
                if let Some(draft) = &mut panel.draft {
                    draft.undo();
                }
            }
            Quit | Back => panel.message = "Done saves · Esc cancels".into(),
            _ => {}
        }
        true
    }

    /// Notes are being saved or packed.
    #[cfg(target_os = "macos")]
    pub(super) fn noting_busily(&self) -> bool {
        self.now.open().is_some_and(|open| {
            let panel = open.feedback.panel();
            panel.is_some_and(|panel| panel.busy() || open.feedback.session.busy())
        })
    }

    pub(super) fn note_key(
        &mut self,
        key: KeyCode,
        repeat: bool,
        text: Option<&str>,
        cmd: bool,
        shift: bool,
    ) {
        use KeyCode::*;
        let Some(feedback) = self.now.feedback() else {
            return;
        };
        if feedback.panel().is_some() && feedback.session.busy() {
            return;
        }
        if key == Escape {
            self.act(CancelMark);
            return;
        }
        if let Some(panel) = feedback.panel() {
            if panel.busy() {
                return;
            }
            if matches!(key, ArrowUp | ArrowDown) {
                let down = key == ArrowDown;
                let index = if down {
                    panel.index + 1
                } else {
                    panel.index.saturating_sub(1)
                };
                self.act(if cmd {
                    MoveMark(down)
                } else {
                    EditMarks(index)
                });
                return;
            }
            if matches!(key, Enter | NumpadEnter) && !repeat {
                self.act(AddMark);
                return;
            }
        }
        let stride = self.stride(key);
        let Some(draft) = self.now.feedback_mut().and_then(Feedback::active_mut) else {
            return;
        };
        match key {
            Enter if cmd && shift => self.stop(),
            Enter | NumpadEnter if !repeat && draft.has_content() => self.act(AddMark),
            KeyZ if cmd => draft.undo(),
            KeyA if cmd => draft.caret = Caret::everything(&draft.mark.note),
            KeyV if cmd => {
                if let Ok(paste) = arboard::Clipboard::new().and_then(|mut c| c.get_text()) {
                    draft.type_text(&paste);
                }
            }
            #[cfg(not(target_os = "macos"))]
            KeyW if cmd => self.close(Leave::Editor),
            #[cfg(not(target_os = "macos"))]
            KeyQ if cmd => self.close(Leave::App),
            Backspace | Delete => draft.erase(key == Delete, stride),
            ArrowLeft | ArrowRight | Home | End => {
                draft.move_caret(matches!(key, ArrowRight | End), stride, shift);
            }
            _ if !cmd && !self.modifiers.control_key() => {
                if let Some(text) = text {
                    draft.type_text(text);
                }
            }
            _ => {}
        }
        self.window.request_redraw();
    }
}
