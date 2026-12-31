//! Attach a mark to content that moves. The search decodes the recording on
//! a worker with its own reader.
use super::*;
use snipbara_engine::markup::Markup;

/// What to do with the path once it is found.
pub(super) struct Following {
    started: Instant,
    /// The mark at the moment the search began, already in its place.
    index: usize,
    before: Markup,
    placed: Markup,
}

impl App {
    /// Start, cancel or undo following for the selected mark.
    pub(super) fn follow(&mut self) -> Result<()> {
        let Now::Review(open) = &mut self.now else {
            return Ok(());
        };
        if let Some(search) = &open.following {
            // The second half of a double-click isn't a change of mind.
            if search.with.started.elapsed() > Duration::from_millis(500) {
                open.following = None;
                self.notice = Notice::news("Stopped looking");
            }
            return Ok(());
        }
        let ed = &mut open.editor;
        if ed.fps == 0 {
            return Ok(());
        }
        ed.finish_typing();
        let Some(index) = ed.selected else {
            return Ok(());
        };
        let Some(before) = ed.edit.marks().get(index).cloned() else {
            return Ok(());
        };
        if before.follows() {
            ed.set_mark(index, before.at(ed.frame));
            self.edited();
            return Ok(());
        }
        open.playing = None;
        let (tick, until) = (ed.frame, ed.end_of_source());
        let range = before.span().cloned().unwrap_or(0..until);
        let placed = before.at(tick);
        let clip = open.finished()?;
        let mark = placed.clone();
        self.notice = Notice::Nothing;
        let job = jobs::work(self.wake.clone(), move |work| {
            clip.follow(&mark, tick, range, work)
        });
        open.following = Some(job.with(Following {
            started: Instant::now(),
            index,
            before,
            placed,
        }));
        Ok(())
    }

    pub(super) fn poll_following(&mut self) {
        let Some(open) = self.now.open_mut() else {
            return;
        };
        let Some((result, search)) = jobs::finished_with(&mut open.following) else {
            return;
        };
        self.window.request_redraw();
        let ed = &mut open.editor;
        // The timeline stays usable during the search, and so does the mark.
        if ed.dragging() || ed.edit.marks().get(search.index) != Some(&search.before) {
            self.notice = Notice::news("The mark changed, so it doesn’t follow yet");
            return;
        }
        let found = match result {
            Ok(found) => found,
            Err(e) => {
                self.notice = Notice::news(format!("{e}"));
                return;
            }
        };
        let moves = found.path.len() > 1;
        let mut mark = search.placed;
        mark.set_path(found.path);
        ed.set_mark(search.index, mark);
        // Look at the first doubtful moment instead of trusting the result.
        let gap = found.unsure.iter().find_map(|gap| {
            ed.edit
                .kept()
                .find(|part| part.start < gap.end && gap.start < part.end)
                .map(|part| part.start.max(gap.start))
        });
        let news = if let Some(at) = gap {
            ed.frame = at;
            let time = |tick| crate::ui::stamp(ed.edit.position(tick).seconds(ed.fps));
            format!("Lost track at {}. Check that part before sharing", time(at)).into()
        } else if moves {
            "Follows the content. Play to check".into()
        } else {
            "The content doesn’t move here".into()
        };
        self.edited();
        self.seek();
        self.notice = Notice::News(news);
    }
}
