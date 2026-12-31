//! The editor waits out of sight while someone captures something else, and
//! comes back the way it was, with everything that can be undone.
use super::*;
use crate::macos::chrome;

/// An open capture behind the new one.
pub(super) struct Aside {
    pub open: Box<Open>,
    /// Someone was working in it.
    front: bool,
}

impl App {
    /// Whether a new capture can start now.
    pub(super) fn may_capture(&self) -> bool {
        let free = match &self.now {
            Now::Home => true,
            Now::Review(open) => !open.outbox.dragging(),
            _ => false,
        };
        free && self.confirm_close.is_none()
    }

    /// A full-screen editor has a Space to itself, which would be black
    /// without it. Go back to the desktop first, then capture.
    pub(super) fn leave_full_screen(&mut self, next: Action) -> bool {
        if self.now.open().is_none()
            || self.window.fullscreen().is_none()
            || !chrome::on_this_space(&self.window)
        {
            return false;
        }
        self.upcoming = Some((next, Instant::now()));
        self.window.set_fullscreen(None);
        true
    }

    /// macOS has finished leaving full screen.
    pub(super) fn go_on(&mut self) {
        // Later than this, nobody expects it any more.
        let next = self.upcoming.take();
        if let Some((next, _)) = next.filter(|(_, at)| at.elapsed() < Duration::from_secs(4)) {
            self.act(next);
        }
    }

    /// Make way for a new capture. Returns false if the editor can't leave.
    pub(super) fn set_aside(&mut self) -> bool {
        let Now::Review(open) = &self.now else {
            return matches!(self.now, Now::Home);
        };
        if matches!(open.media, Media::Writing { .. }) {
            self.notice = Notice::Work("One moment, the last recording is still being written…");
            self.window.request_redraw();
            return false;
        }
        self.keep_size();
        self.end_tools();
        self.finish_typing();
        let Some(mut open) = take!(self, Review) else {
            return false;
        };
        open.editor.end(false);
        (open.playing, open.waiting) = (None, None);
        if let Err(e) = open.store_edit() {
            self.now = Now::Review(open);
            self.fail(e.context("Could not keep your edits"));
            return false;
        }
        let front = crate::macos::active();
        self.aside.push(Aside { open, front });
        self.canvas.clear_picture();
        self.arrange();
        true
    }

    /// The new capture is done, or nobody wants it any more. Before that the
    /// editor would take the place of the button that stops it.
    pub(super) fn bring_back(&mut self) {
        if !matches!(self.now, Now::Home) {
            return;
        }
        let Some(Aside { mut open, front }) = self.aside.pop() else {
            return;
        };
        open.show_again(&mut self.canvas);
        let notes = open.feedback.panel_mut().map(|panel| panel.refresh());
        if notes.is_none() {
            open.seek(&mut self.canvas);
        }
        self.go(Now::Review(open));
        if front {
            self.reveal_window(true);
        } else {
            crate::macos::unhide();
        }
        self.window.request_redraw();
    }

    /// Whoever records does it in another app, and stays there.
    pub(super) fn stay_behind(&mut self) {
        for aside in &mut self.aside {
            aside.front = false;
        }
    }

    /// Bring the editor back once nothing about the new capture needs the bar.
    pub(super) fn poll_aside(&mut self) {
        if !self.aside.is_empty() && self.reading.is_none() && !self.capture_shows() {
            self.bring_back();
        }
    }
}
