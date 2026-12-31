//! What a recording sounds like, and its captions.
use super::*;
use crate::editor::{Layout, captions::Say as S};

impl Controls {
    pub(super) fn sounds(
        &mut self,
        c: &mut Canvas,
        v: &Review<'_>,
        (x, y): Point,
        wide: f32,
    ) -> f32 {
        let t = c.theme;
        let ed = v.editor;
        let mut y = Self::heading(c, (x, y), "Volume");
        if !ed.tracks.enabled() {
            return Self::note(c, (x, y), wide, "Recorded without sound.", t.sub);
        }
        for track in ed.tracks.tracks() {
            let muted = ed.edit.audio.level(track).muted;
            let (icon, name) = match (track, muted) {
                (AudioTrack::Microphone, false) => (Icon::Mic, "Your voice"),
                (AudioTrack::Microphone, true) => (Icon::MicOff, "Your voice"),
                (AudioTrack::System, false) => (Icon::Sound, "This computer"),
                (AudioTrack::System, true) => (Icon::SoundOff, "This computer"),
            };
            let name = if cfg!(target_os = "macos") && track == AudioTrack::System {
                "This Mac"
            } else {
                name
            };
            let r = rect(x - 7., y + 7., 30., 28.);
            let what = if muted { "Unmute" } else { "Mute" };
            let label = format!("{what} {name}");
            self.icon(c, r, Mute(track), icon, (&label, ""), (true, muted));
            let slider = (Slider::Volume(track), name);
            y = self.slider(c, ed, (x + 30., y), wide - 30., slider);
        }
        let label = (None, "Save Only Sound…");
        let enabled = !v.busy && ed.edit.audio.audible(ed.tracks);
        let r = rect(x, y + 2., Self::wide(c, label), 28.);
        self.row_button(c, r, ExportTracks, label, Tone::Plain, enabled)
    }

    pub(super) fn captions(
        &mut self,
        c: &mut Canvas,
        v: &Review<'_>,
        (x, y): Point,
        wide: f32,
    ) -> f32 {
        let t = c.theme;
        let ed = v.editor;
        let mut y = Self::heading(c, (x, y), "Captions");
        if let Some(percent) = v.listening {
            let label = (None, "Cancel");
            let long = Self::wide(c, label);
            let r = rect(x + wide - long, y, long, 28.);
            self.button(c, r, Say(S::Listen), label, Tone::Plain, true);
            let words = line((x, y + 14.), wide).before(r, 8.);
            c.text("Listening…", words, BODY, t.sub);
            let rail = rect(x, y + 36., wide, 4.);
            c.fill(rail, 2., t.press);
            let done = rail.w * f32::from(percent) / 100.;
            c.fill(rect(rail.x, rail.y, done, 4.), 2., t.accent);
            return rail.bottom() + 8.;
        }
        if ed.edit.captions().is_empty() {
            let heard = ed.edit.audio.audible(ed.tracks);
            let text = if !ed.tracks.enabled() {
                "Captions need sound."
            } else if !cfg!(target_os = "macos") {
                "Snipbara can write them on a Mac."
            } else if heard {
                "Snipbara listens on this Mac and writes them for you. You can fix any word."
            } else {
                "Turn the sound on to write captions."
            };
            y = Self::note(c, (x, y), wide, text, t.sub) + 6.;
            if cfg!(target_os = "macos") && ed.tracks.enabled() {
                let label = (None, "Write Captions");
                let r = rect(x, y, Self::wide(c, label), 28.);
                y = self.row_button(c, r, Say(S::Listen), label, Tone::Plain, heard);
            }
            return y;
        }
        let r = rect(x, y, wide, 26.);
        let about = "Hidden ones aren’t saved";
        let label = ("Show captions", about);
        y = self.switch(c, r, Say(S::Shown), label, ed.edit.captioned) + 2.;
        let typing = ed.typing.as_ref().and_then(|t| Some((t.caption()?, t)));
        for (i, caption) in ed.edit.captions().iter().enumerate() {
            let text = ed.edit.caption_text(i);
            let cut = !(ed.edit.from..ed.edit.until).contains(&caption.from);
            if cut || text.is_empty() && typing.is_none_or(|(index, _)| index != i) {
                continue;
            }
            let at = stamp(ed.edit.position(caption.from).seconds(ed.fps));
            let small = regular(11.).even();
            let left = x + c.width("00:00", small).max(c.width(&at, small)) + 8.;
            let caret = typing.filter(|(index, _)| *index == i);
            let rows = wrap(c, &text, x + wide - left, BODY);
            let r = rect(x - 8., y, wide + 16., rows.len() as f32 * 17. + 8.);
            let now = (caption.from..caption.until).contains(&ed.frame);
            let field = rect(left - 4., r.y, r.right() - left, r.h);
            let over = self.add(field, Say(S::Edit(i)), &text, "");
            let jump = rect(r.x, r.y, left - 4. - r.x, 25.);
            let on = self.add(jump, Say(S::Go(i)), &format!("Go to {at}"), "");
            if now {
                c.fill(r, 8., t.tint);
            } else if over || on {
                c.fill(r, 8., t.hover);
            }
            if caret.is_some() {
                c.border(field.inset(-1.), 6., 2., t.glow);
            }
            let ink = if on { t.glow } else { t.sub };
            c.text(&at, line((x, r.y + 12.5), left - 8. - x), small, ink);
            for (row, part) in rows.iter().enumerate() {
                let mid = r.y + 12.5 + row as f32 * 17.;
                let words = &text[part.clone()];
                if let Some((_, typing)) = caret {
                    let last = row + 1 == rows.len();
                    let here = |at: usize| at >= part.start && (at < part.end || last);
                    let at = |at: usize| {
                        let end = at.clamp(part.start, part.end);
                        left + c.width(&text[part.start..end], BODY)
                    };
                    if let Some(chosen) = typing.caret.part() {
                        let (from, until) = (at(chosen.start), at(chosen.end));
                        c.fill(rect(from, mid - 8., until - from, 16.), 2., t.tint);
                    } else if here(typing.caret.at) {
                        let caret = rect(at(typing.caret.at), mid - 8., 1.5, 16.);
                        c.fill(caret, 0., t.glow);
                    }
                }
                let room = line((left, mid), x + wide - left);
                c.cut(words.trim_end(), room, BODY, t.ink);
            }
            y = r.bottom() + 1.;
        }
        let label = (None, "Delete Captions");
        let r = rect(x, y + 8., Self::wide(c, label), 28.);
        self.row_button(c, r, Say(S::Remove), label, Tone::Plain, true)
    }

    /// A frame around the caption that is selected.
    pub(super) fn caption_frame(c: &mut Canvas, ed: &Editor, layout: Layout) {
        let image = layout.image;
        let mut all = ed.edit.captions_at(ed.frame).into_iter();
        if let Some((_, mark)) = all.find(|(i, _)| ed.caption() == Some(*i)) {
            let [l, t, r, b] = mark.outline();
            let (x, y) = ed.to_screen(image, (l, t));
            let (right, bottom) = ed.to_screen(image, (r, b));
            let frame = rect(x, y, right - x, bottom - y).inset(-4.);
            c.border(frame, 5., 3., 0x0a0c0f66);
            c.border(frame.inset(0.75), 4.5, 1.5, MINT);
        }
        if let Some(mark) = ed.typed() {
            Self::caret(c, ed, image, &mark);
        }
    }
}

/// Where each line of a text starts and ends if it has to fit this width.
pub(super) fn wrap(c: &Canvas, text: &str, wide: f32, font: Type) -> Vec<std::ops::Range<usize>> {
    let mut rows = vec![];
    let (mut start, mut end) = (0, 0);
    for word in text.split_inclusive(' ') {
        let next = end + word.len();
        if end > start && c.width(text[start..next].trim_end(), font) > wide {
            rows.push(start..end);
            start = end;
        }
        end = next;
    }
    rows.push(start..end);
    rows
}

/// The same with room for only so many lines. The last one has the rest.
pub(super) fn lines(
    c: &Canvas,
    text: &str,
    wide: f32,
    font: Type,
    most: usize,
) -> Vec<std::ops::Range<usize>> {
    let mut rows = wrap(c, text, wide, font);
    rows.truncate(most);
    if let Some(last) = rows.last_mut() {
        last.end = text.len();
    }
    rows
}
