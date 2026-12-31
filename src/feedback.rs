//! Desktop editing gestures and presentation. Pixel geometry, storage and
//! export live in the headless engine.
mod panel;
mod session;
use crate::{
    capture::Snapshot,
    caret::{Caret, Stride},
    draw::{Canvas, Rect, rect},
    editor::Point,
    jobs::{self, Job},
    media::Wake,
};
use anyhow::Result;
pub use panel::Panel;
pub use session::{Moment, ReviewSession};
use snipbara_engine::Original;
pub use snipbara_engine::review::Mark;

#[derive(Default)]
pub struct Feedback {
    pub session: ReviewSession,
    editor: Editor,
}

#[derive(Default)]
enum Editor {
    #[default]
    Closed,
    #[cfg_attr(target_os = "macos", expect(dead_code, reason = "Notes have a panel"))]
    Recording {
        draft: Draft,
        preview: Option<Job<Original>>,
    },
    Review(Panel),
}

pub struct Draft {
    pub frame: Snapshot,
    pub mark: Mark,
    drawing: bool,
    pub caret: Caret,
}

impl Feedback {
    pub fn add(&mut self, wake: Wake) {
        if let Editor::Recording { draft, .. } = std::mem::take(&mut self.editor)
            && draft.has_content()
        {
            let moment = Moment::Seen(draft.frame);
            self.session.append(draft.mark, moment, wake);
        }
    }

    #[cfg(not(target_os = "macos"))]
    pub fn begin(&mut self, draft: Draft, wake: Wake) {
        let frame = draft.frame.clone();
        let preview = Some(jobs::work(wake, move |work| frame.pixels(work)));
        self.editor = Editor::Recording { draft, preview };
    }

    pub fn close_editor(&mut self) {
        self.session.cancel_edits();
        self.editor = Editor::Closed;
    }

    pub fn poll_preview(&mut self) -> Option<Result<Original>> {
        let Editor::Recording { draft, preview } = &mut self.editor else {
            return None;
        };
        let result = jobs::finished(preview)?;
        if let Ok(frame) = &result {
            // Release the capture pool surface as soon as the editor owns pixels.
            draft.frame = frame.clone().into();
        }
        Some(result)
    }

    pub fn panel(&self) -> Option<&Panel> {
        match &self.editor {
            Editor::Review(panel) => Some(panel),
            _ => None,
        }
    }
    pub fn panel_mut(&mut self) -> Option<&mut Panel> {
        match &mut self.editor {
            Editor::Review(panel) => Some(panel),
            _ => None,
        }
    }
    pub fn active(&self) -> Option<&Draft> {
        match &self.editor {
            Editor::Closed => None,
            Editor::Recording { draft, .. } => Some(draft),
            Editor::Review(panel) => panel.draft.as_ref(),
        }
    }
    pub fn active_mut(&mut self) -> Option<&mut Draft> {
        match &mut self.editor {
            Editor::Closed => None,
            Editor::Recording { draft, .. } => Some(draft),
            Editor::Review(panel) => panel.draft.as_mut(),
        }
    }
}

impl Draft {
    pub fn new(frame: Snapshot, mark: Mark) -> Self {
        Self {
            frame,
            caret: Caret::end(&mark.note),
            mark,
            drawing: false,
        }
    }

    pub fn image(&self, (w, h): Point) -> Rect {
        let top = crate::ui::TOP + 14.;
        rect(16., top, w - 32., (h - top - 78.).max(1.))
            .fit(self.frame.size().w, self.frame.size().h)
    }

    pub fn has_content(&self) -> bool {
        self.mark.has_content()
    }
    pub fn has_ink(&self) -> bool {
        self.mark.has_ink()
    }
    pub fn undo(&mut self) {
        self.drawing = false;
        self.mark.undo();
    }

    pub fn type_text(&mut self, text: &str) {
        if self
            .caret
            .part()
            .is_some_and(|p| p.len() == self.mark.note.len())
        {
            self.mark.clear_note();
            self.caret = Caret::default();
        }
        self.caret.insert(&mut self.mark.note, text, false);
    }
    pub fn move_caret(&mut self, right: bool, by: Stride, select: bool) {
        self.caret.step(&self.mark.note, right, by, select);
    }
    pub fn erase(&mut self, right: bool, by: Stride) {
        self.caret.erase(&mut self.mark.note, right, by);
        if self.mark.note.is_empty() {
            self.mark.clear_note();
        }
    }

    pub fn click(&mut self, p: Point, r: Rect, down: bool) {
        self.drawing = down && r.contains(p);
        if self.drawing {
            self.mark.begin_stroke(self.pixel(p, r));
        }
    }

    pub fn drag(&mut self, p: Point, r: Rect) -> bool {
        self.drawing && self.mark.extend_stroke(self.pixel(p, r))
    }

    fn pixel(&self, (x, y): Point, r: Rect) -> Point {
        let to_pixel =
            |n: f32, span: f32, max: u32| (n * max as f32 / span).clamp(0., max as f32 - 1.);
        let size = self.frame.size();
        (
            to_pixel(x - r.x, r.w, size.w),
            to_pixel(y - r.y, r.h, size.h),
        )
    }

    pub fn ink(&self, draw: impl FnMut(Point, Point, f32, u32)) {
        self.mark.ink(self.frame.size(), draw);
    }

    pub fn preview(&self, c: &mut Canvas, r: Rect) {
        c.image(r);
        let scale = r.w / self.frame.size().w as f32;
        let screen = |(x, y): Point| (r.x + x * scale, r.y + y * scale);
        c.clip_overlays(r, |c| {
            self.ink(|a, b, d, color| c.line(screen(a), screen(b), d * scale, color))
        });
    }
}
