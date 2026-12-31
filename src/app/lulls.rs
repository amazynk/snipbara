//! Cut out the parts of a recording where nothing happens.
use super::*;

impl App {
    /// Start looking for them, or stop if it already does.
    pub(super) fn cut_lulls(&mut self) -> Result<()> {
        let Now::Review(open) = &mut self.now else {
            return Ok(());
        };
        if open.lulls.take().is_some() || open.editor.fps == 0 {
            return Ok(());
        }
        open.editor.finish_typing();
        let second = u64::from(open.editor.fps);
        let (clip, edit) = (open.finished()?, open.editor.edit.clone());
        // What someone wrote a note about has to stay.
        let notes = open.feedback.session.marks().iter();
        let keep: Vec<_> = notes
            .map(|m| m.tick.saturating_sub(second)..m.tick + second)
            .collect();
        self.notice = Notice::Nothing;
        let look = move |work: &jobs::Work| clip.lulls(&edit, &keep, work);
        open.lulls = Some(jobs::work(self.wake.clone(), look));
        Ok(())
    }

    pub(super) fn poll_lulls(&mut self) {
        let Some(open) = self.now.open_mut() else {
            return;
        };
        let Some(result) = jobs::finished(&mut open.lulls) else {
            return;
        };
        self.window.request_redraw();
        let lulls = match result {
            Ok(lulls) => lulls,
            Err(e) => return self.fail(e),
        };
        let Now::Review(open) = &mut self.now else {
            return;
        };
        let (count, less) = open.editor.cut_all(&lulls);
        let cuts = !open.editor.edit.cuts().is_empty();
        if count > 0 {
            self.edited();
        }
        self.notice = match count {
            0 if cuts => Notice::news("No other pauses"),
            0 => Notice::news("No pauses. Something moves or sounds all the time"),
            1 => Notice::news(format!("1 pause cut, {less:.1} s shorter")),
            n => Notice::news(format!("{n} pauses cut, {less:.1} s shorter")),
        };
    }
}
