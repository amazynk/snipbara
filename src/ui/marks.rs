use super::*;
use crate::{
    caret::Caret,
    feedback::{Draft, Panel},
};

impl Controls {
    pub fn field(c: &Canvas) -> Rect {
        let (w, h) = c.size();
        rect(16., h - 50., w - 174., 36.)
    }

    fn written<'a>(c: &Canvas, draft: &'a Draft) -> (Written<'a>, Rect) {
        let r = Self::field(c);
        let note = Written {
            text: &draft.mark.note,
            caret: draft.caret,
            hint: "Add a note",
            font: BODY,
        };
        (note, rect(r.x + 13., r.y, r.w - 30., r.h))
    }

    pub fn place_caret(&self, c: &Canvas, draft: &mut Draft) -> bool {
        if !Self::field(c).contains(self.mouse) {
            return false;
        }
        let (note, r) = Self::written(c, draft);
        draft.caret = Caret::at(note.at(c, r, self.mouse.0));
        true
    }

    pub(super) fn note_field(&mut self, c: &mut Canvas, draft: &Draft) {
        let t = c.theme;
        let field = Self::field(c);
        self.field = Some(field);
        c.fill(field, 8., t.control);
        c.border(field, 8., 1.5, t.glow);
        let (note, r) = Self::written(c, draft);
        let inks = Inks {
            text: t.ink,
            hint: t.faint,
            caret: t.glow,
            chosen: t.tint,
        };
        note.draw(c, r, &inks);
    }

    pub fn marks(&mut self, c: &mut Canvas, p: &Panel, ed: &Editor, saving: bool, retry: bool) {
        let t = c.theme;
        let (w, h) = c.size();
        let size = Panel::canvas_size(c.size());
        let split = size.0;
        let busy = saving || p.busy();
        let count = p.marks.len();
        let top = TOP / 2. - 15.;
        let cancel = rect(self.lead, top, 70., 30.);
        self.button(
            c,
            cancel,
            CancelMark,
            (None, "Cancel"),
            Tone::Plain,
            !saving,
        );
        let title = line((cancel.right() + 14., TOP / 2.), 80.);
        c.text("Notes", title, TITLE, t.ink);
        let ink = !busy && p.draft.as_ref().is_some_and(Draft::has_ink);
        self.icon(
            c,
            rect(w - 78., top, 32., 30.),
            Undo,
            Icon::Undo,
            ("Undo drawing", keys!("⌘Z", "Ctrl+Z")),
            (ink, false),
        );
        self.icon(
            c,
            rect(w - 44., top, 32., 30.),
            RemoveMark,
            Icon::Trash,
            ("Delete this note", ""),
            (!busy && count > 0, false),
        );
        #[cfg(target_os = "macos")]
        if ed.tracks.microphone && count > 0 {
            let running = p.voice.is_some();
            let label = if running {
                "Stop"
            } else {
                "Write notes from the mic"
            };
            let label = (Some(Icon::Mic), label);
            let wide = Self::wide(c, label);
            let ready = running || (!busy && ed.edit.audio.microphone.gain() != 0);
            let r = rect(w - 90. - wide, top, wide, 30.);
            self.button(c, r, Transcribe, label, Tone::Bare, ready);
        }
        c.fill(rect(0., TOP, split, h - TOP - 64.), 0., t.canvas);
        Self::rule(c, TOP);
        c.fill(rect(split, TOP, 1., h - TOP - 64.), 0., t.line);
        Self::rule(c, h - 64.);
        if let Some(draft) = &p.draft {
            let r = draft.image(size);
            draft.preview(c, r);
            let crop = ed.selection(r);
            c.clip_overlays(r, |c| {
                for outside in [
                    rect(r.x, r.y, r.w, crop.y - r.y),
                    rect(r.x, crop.bottom(), r.w, r.bottom() - crop.bottom()),
                    rect(r.x, crop.y, crop.x - r.x, crop.h),
                    rect(crop.right(), crop.y, r.right() - crop.right(), crop.h),
                ] {
                    c.fill(outside, 0., t.canvas);
                }
            });
            self.note_field(c, draft);
        } else {
            c.center(
                if count == 0 {
                    "No marks left. Cancel brings them back."
                } else if p.busy() {
                    "Opening…"
                } else {
                    "This picture can’t be opened"
                },
                rect(0., TOP, split, h - TOP - 64.),
                BODY,
                t.sub,
            );
        }
        let left = split + 10.;
        let span = w - left - 10.;
        let list = p.list_range(h);
        let status = if saving {
            "Saving…".to_owned()
        } else if retry {
            "Not saved yet".into()
        } else if !p.message.is_empty() {
            p.message.clone()
        } else if count == 0 {
            "No marks".into()
        } else {
            format!("{} of {}", p.index + 1, count)
        };
        let head = line((left + 4., TOP + 20.), span - 8.);
        c.cut(&status, head, SMALL, t.sub);
        for (row, index) in list.enumerate() {
            let current = index == p.index;
            let m = if current {
                p.draft.as_ref().map(|d| &d.mark).unwrap_or(&p.marks[index])
            } else {
                &p.marks[index]
            };
            let r = rect(left, TOP + 36. + row as f32 * 52., span, 48.);
            let name = format!("Note {}", index + 1);
            let over = !busy && self.add(r, EditMarks(index), &name, "");
            if !busy {
                self.last(|i| i.on = Some(current));
            }
            self.chosen(c, r, EditMarks(index), over, current);
            let included = m.visible(&ed.edit);
            let label = if m.shared_note(&ed.edit) != m.note {
                "Voice left out".into()
            } else if included {
                stamp(ed.edit.position(m.tick).seconds(ed.fps))
            } else {
                "Cut out".into()
            };
            let first = line((r.x + 10., r.y + 15.), r.w - 20.);
            let number = c.text(&(index + 1).to_string(), first, bold(12.), t.ink);
            let ink = if included { t.glow } else { t.faint };
            c.text(&label, first.after(number, 8.), SMALL.even(), ink);
            let note = if m.note.is_empty() {
                "No note"
            } else {
                &m.note
            };
            let ink = if m.note.is_empty() { t.faint } else { t.ink };
            let second = line((r.x + 10., r.y + 33.), r.w - 20.);
            c.cut(note, second, BODY, ink);
        }
        for (i, up, icon, name, ready) in [
            (
                0.,
                false,
                Icon::Up,
                ("Move up", keys!("⌘↑", "Ctrl+↑")),
                p.index > 0,
            ),
            (
                1.,
                true,
                Icon::Down,
                ("Move down", keys!("⌘↓", "Ctrl+↓")),
                p.index + 1 < count,
            ),
        ] {
            let r = rect(left + 34. * i, h - 100., 32., 30.);
            self.icon(c, r, MoveMark(up), icon, name, (!busy && ready, false));
        }
        let label = if retry {
            "Save again"
        } else if count == 0 {
            "Delete all"
        } else {
            "Done"
        };
        self.button(
            c,
            rect(w - 146., h - 50., 130., 36.),
            AddMark,
            (None, label),
            Tone::Main,
            !busy,
        );
    }
}
