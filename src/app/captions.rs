//! Write captions from the sound of a recording, on this computer only.
use super::*;
use snipbara_engine::media::Caption;

impl App {
    /// Start listening, or stop if it already does.
    pub(super) fn write_captions(&mut self) -> Result<()> {
        let Now::Review(open) = &mut self.now else {
            return Ok(());
        };
        if open.captions.take().is_some() {
            self.notice = Notice::news("Stopped listening");
            return Ok(());
        }
        if open.editor.fps == 0 {
            return Ok(());
        }
        open.editor.finish_typing();
        self.notice = Notice::Nothing;
        let (clip, edit) = (open.finished()?, open.editor.edit.clone());
        open.captions = Some(crate::speech::captions(clip, edit, self.wake.clone()));
        Ok(())
    }

    pub(super) fn poll_captions(&mut self) {
        let Some(open) = self.now.open_mut() else {
            return;
        };
        let Some(result) = jobs::finished(&mut open.captions) else {
            return;
        };
        self.window.request_redraw();
        match result {
            Ok(captions) if captions.is_empty() => self.notice = Notice::news("No speech heard"),
            Ok(captions) => self.show_captions(captions),
            Err(e) => self.fail(e),
        }
    }

    fn show_captions(&mut self, captions: Vec<Caption>) {
        let count = captions.len();
        let Now::Review(open) = &mut self.now else {
            return;
        };
        let ed = &mut open.editor;
        // Letting go of a drag would bring back the edit from before.
        ed.end(false);
        ed.set_captions(captions);
        self.edited();
        self.notice = Notice::News(match count {
            1 => "Wrote 1 caption. Check it before sharing".into(),
            n => format!("Wrote {n} captions. Check them before sharing").into(),
        });
    }
}
