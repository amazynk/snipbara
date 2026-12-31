//! Keep the picture on screen in step with the edit, and type into labels.
use super::*;
use crate::{
    capture::Area,
    caret::{Caret, Stride},
};
use snipbara_engine::markup::Kind;

/// The capture on screen and the edit that has been painted into it.
pub(super) struct Shown {
    frame: Original,
    tick: u64,
    painted: Edit,
    painted_tick: u64,
    /// Size of the recording. A frame from a drag can be smaller.
    full: Area,
}

impl Shown {
    pub(super) const fn frame(&self) -> &Original {
        &self.frame
    }

    pub(super) fn distance(&self, tick: u64) -> u64 {
        self.tick.abs_diff(tick)
    }

    /// The recorded picture of this moment, if it is on screen at full size.
    pub(super) fn whole(&self, tick: u64) -> Option<&Original> {
        (self.tick == tick && self.frame.rect() == self.full).then_some(&self.frame)
    }

    /// The same moment, but at full size.
    pub(super) fn sharper(&self, tick: u64, frame: &Original) -> bool {
        self.tick == tick && self.frame.width() < frame.width()
    }
}

/// Thumbnails for the timeline and for scrubbing.
#[derive(Default)]
pub(super) struct Strip {
    thumbnails: Thumbnails,
    painted: Option<Edit>,
}

impl Strip {
    pub(super) fn new(thumbnails: Thumbnails) -> Self {
        Self {
            thumbnails,
            painted: None,
        }
    }
}

impl Open {
    /// Redactions and marks appear on the timeline once a gesture ends.
    fn paint_strip(&mut self, canvas: &mut Canvas) {
        let (Some(shown), ed) = (&self.shown, &self.editor) else {
            return;
        };
        let current = self.strip.painted.as_ref().is_some_and(|old| {
            old.marks() == ed.edit.marks()
                && old.pointer == ed.edit.pointer
                && old.keys == ed.edit.keys
        });
        if self.strip.thumbnails.is_empty() || current || ed.dragging() || ed.typing.is_some() {
            return;
        }
        let full = shown.full;
        let painted: Result<Vec<_>> = self
            .strip
            .thumbnails
            .iter()
            .map(|(tick, frame)| Ok((*tick, ed.edit.miniature(frame, *tick, full)?)))
            .collect();
        match painted {
            Ok(tiles) => canvas.set_strip(&tiles),
            Err(e) => note!("{e:#}"),
        }
        self.strip.painted = Some(ed.edit.clone());
    }

    pub(super) fn show(&mut self, canvas: &mut Canvas, frame: Original, tick: u64) {
        // `paint` covers what the edit covers before the next draw.
        canvas.set_picture(frame.uncovered());
        // A frame from a drag through a recording can be smaller.
        let known = self.clip().is_some();
        let full = if known {
            self.editor.full()
        } else {
            frame.rect()
        };
        self.shown = Some(Shown {
            painted: Edit::new(full, 1),
            painted_tick: tick,
            full,
            frame,
            tick,
        });
    }

    /// The picture turns with its edit, and while someone compares, an earlier
    /// one takes its place. Whatever changes that, the right one is there with
    /// the next draw.
    fn show_wanted(&mut self, canvas: &mut Canvas) {
        if self.shown.is_none() || self.clip().is_none_or(|clip| clip.rate().is_some()) {
            return;
        }
        #[cfg(not(windows))]
        let earlier = self.panel.as_ref().and_then(|panel| panel.shown()).cloned();
        #[cfg(windows)]
        let earlier = None;
        let Some(wanted) = earlier.or_else(|| self.face()) else {
            return;
        };
        if self.shown.as_ref().is_some_and(|s| s.frame.same(&wanted)) {
            return;
        }
        if self.editor.document {
            canvas.clear_picture();
            self.show_page(wanted);
        } else {
            self.show(canvas, wanted, 0);
        }
    }

    /// A long screenshot goes to the GPU in parts while it scrolls.
    pub(super) fn show_page(&mut self, frame: Original) {
        self.shown = Some(Shown {
            painted: Edit::new(frame.rect(), 1),
            painted_tick: 0,
            full: frame.rect(),
            frame,
            tick: 0,
        });
    }

    /// The GPU has let go of this one in the meantime.
    #[cfg(target_os = "macos")]
    pub(super) fn show_again(&mut self, canvas: &mut Canvas) {
        self.strip.painted = None;
        let Some(shown) = self.shown.take() else {
            return;
        };
        if self.editor.document {
            self.show_page(shown.frame);
        } else {
            let full = shown.full;
            self.show(canvas, shown.frame, shown.tick);
            if let Some(shown) = &mut self.shown {
                (shown.full, shown.painted) = (full, Edit::new(full, 1));
            }
        }
    }

    /// Repaint what changed since the last draw. The engine produces the
    /// same pixels as an export.
    pub(super) fn paint(&mut self, canvas: &mut Canvas) {
        self.paint_strip(canvas);
        self.show_wanted(canvas);
        let (Some(shown), ed) = (&mut self.shown, &self.editor) else {
            return;
        };
        if ed.edit == shown.painted && shown.tick == shown.painted_tick {
            return;
        }
        let full = shown.full;
        if shown.frame.rect() != full {
            match ed.edit.miniature(&shown.frame, shown.tick, full) {
                Ok(small) => canvas.set_picture(&small),
                Err(e) => note!("{e:#}"),
            }
            shown.painted = ed.edit.clone();
            shown.painted_tick = shown.tick;
            return;
        }
        let loaded = canvas.loaded();
        for area in ed
            .edit
            .damage(shown.tick, &shown.painted, shown.painted_tick, full)
        {
            let (left, top) = (area.x.max(loaded.x), area.y.max(loaded.y));
            let right = (area.x + area.w).min(loaded.x + loaded.w);
            let bottom = (area.y + area.h).min(loaded.y + loaded.h);
            if left < right && top < bottom {
                let area = Area {
                    x: left,
                    y: top,
                    w: right - left,
                    h: bottom - top,
                };
                match ed.edit.patch(&shown.frame, shown.tick, area) {
                    Ok(pixels) => canvas.patch(area, &pixels),
                    Err(e) => note!("{e:#}"),
                }
            }
        }
        shown.painted = ed.edit.clone();
        shown.painted_tick = shown.tick;
    }
}

/// Change a part, or let go of it. Only a recording has a timeline, but marks
/// are on a picture as well. Returns what to say, or nothing if the action is
/// for something else.
fn on_part(ed: &mut Editor, action: Action, size: Point) -> Option<Notice> {
    match (action, ed.layout(size).timeline) {
        (Done, _) => ed.clear_tools(),
        (_, None) => return None,
        (Cut, Some(strip)) => {
            if !ed.cut(strip) {
                return Some(Notice::news("Some of the recording has to stay"));
            }
        }
        (Faster, Some(strip)) => ed.hurry(strip),
        (Pace(percent), Some(_)) => ed.set_pace(percent),
        (ZoomIn, Some(strip)) => ed.zoom_in(strip),
        (ZoomClicks, Some(_)) => ed.zoom_on_clicks(),
        (ZoomFollows, Some(_)) => ed.toggle_zoom_follows(),
        (TakeBack, Some(_)) => ed.drop_part(),
        (Pick(part), Some(_)) => ed.pick(part),
        (Loop, Some(_)) => ed.looping = !ed.looping,
        (_, Some(_)) => return None,
    }
    Some(Notice::Nothing)
}

impl App {
    /// Input methods open only while a label takes text.
    pub(super) fn sync_input_method(&mut self) {
        let open = self.now.open().filter(|o| o.feedback.panel().is_none());
        let caret = open.and_then(|open| {
            let ed = &open.editor;
            let (p, height) = ed.typing_caret()?;
            let image = ed.layout(self.canvas.size()).image;
            let (x, y) = ed.to_screen(image, p);
            let (_, bottom) = ed.to_screen(image, (p.0, p.1 + height));
            Some((x, y, bottom - y))
        });
        if caret.is_some() != self.composing {
            self.composing = caret.is_some();
            self.window.set_ime_allowed(self.composing);
        }
        if let Some((x, y, height)) = caret {
            let size = self.enlarged() as f32;
            self.window.set_ime_cursor_area(
                winit::dpi::LogicalPosition::new(x * size, y * size),
                LogicalSize::new(2., height * size),
            );
        }
    }

    pub fn compose(&mut self, event: winit::event::Ime) {
        use winit::event::Ime;
        let Some(ed) = self.now.editor_mut() else {
            return;
        };
        match event {
            Ime::Preedit(text, _) => ed.compose(&text),
            Ime::Commit(typed) => {
                ed.type_with(|text, caret| caret.insert(text, &typed, true));
            }
            _ => return,
        }
        self.window.request_redraw();
    }

    pub(super) fn finish_typing(&mut self) {
        if self.now.editor_mut().is_some_and(Editor::finish_typing) {
            self.edited();
        }
    }

    /// How far a key moves in a text with what is held down.
    pub(super) fn stride(&self, key: KeyCode) -> Stride {
        let (ctrl, alt) = (self.modifiers.control_key(), self.modifiers.alt_key());
        let mac = cfg!(target_os = "macos");
        if matches!(key, KeyCode::Home | KeyCode::End) || mac && self.modifiers.super_key() {
            Stride::Line
        } else if if mac { alt } else { ctrl } {
            Stride::Word
        } else {
            Stride::Letter
        }
    }

    /// Returns false for keys that act on the capture instead.
    pub(super) fn type_key(
        &mut self,
        key: KeyCode,
        text: Option<&str>,
        cmd: bool,
        shift: bool,
    ) -> bool {
        use KeyCode::*;
        let (word, stride) = (self.modifiers.control_key(), self.stride(key));
        let ed = self.now.editor_mut().filter(|ed| ed.typing.is_some());
        let Some(ed) = ed else {
            return false;
        };
        match key {
            Escape => {
                ed.finish_typing();
            }
            Enter | NumpadEnter if shift => {
                ed.type_with(|text, caret| caret.insert(text, "\n", true));
            }
            Enter | NumpadEnter => {
                ed.finish_typing();
            }
            KeyA if cmd => ed.type_with(|text, caret| *caret = Caret::everything(text)),
            KeyX if cmd => {
                if let Some(part) = ed.typed_part() {
                    let copied = arboard::Clipboard::new().and_then(|mut c| c.set_text(part));
                    if let Err(e) = copied {
                        // It would be gone.
                        self.fail(e.into());
                        return true;
                    }
                    ed.type_with(|text, caret| _ = caret.cut(text));
                }
            }
            KeyV if cmd => {
                if let Ok(paste) = arboard::Clipboard::new().and_then(|mut c| c.get_text()) {
                    ed.type_with(|text, caret| caret.insert(text, &paste, true));
                }
            }
            Backspace | Delete => {
                ed.type_with(|text, caret| caret.erase(text, key == Delete, stride));
            }
            ArrowLeft | ArrowRight | Home | End => {
                let right = matches!(key, ArrowRight | End);
                ed.type_with(|text, caret| caret.step(text, right, stride, shift));
            }
            ArrowUp | ArrowDown if cmd => ed.type_with(|text, caret| {
                caret.step(text, key == ArrowDown, Stride::Text, shift);
            }),
            ArrowUp | ArrowDown => ed.type_row(key == ArrowDown, shift),
            _ if cmd => {
                self.finish_typing();
                return false;
            }
            _ if word => {}
            _ => {
                if let Some(typed) = text {
                    ed.type_with(|text, caret| caret.insert(text, typed, true));
                }
            }
        }
        self.edited();
        self.window.request_redraw();
        true
    }

    /// Esc puts a tool down. With nothing in hand it closes a capture that
    /// someone only looked at. Their work takes more than a key that is easily
    /// pressed once too often.
    pub(super) fn step_out(&mut self) {
        let Now::Review(open) = &mut self.now else {
            return;
        };
        if open.editor.tool != Tool::Select {
            open.editor.clear_tools();
            self.notice = Notice::Nothing;
        } else if open.untouched() {
            return self.close(Leave::Editor);
        } else {
            let how = crate::bar::keys!("⌘W closes the editor", "Ctrl+W closes the editor");
            self.notice = Notice::news(how);
        }
        self.window.request_redraw();
    }

    /// Tools, colors and sizes from the keyboard.
    pub(super) fn mark_key(&mut self, key: KeyCode, shift: bool) -> bool {
        use KeyCode::*;
        if matches!(key, Enter | NumpadEnter)
            && self.now.editor_mut().is_some_and(Editor::type_selected)
        {
            self.window.request_redraw();
            return true;
        }
        let Some(ed) = self.now.editor_mut() else {
            return false;
        };
        let action = match key {
            KeyV => Choose,
            // The one somebody likes best.
            KeyA => Draw(ed.member(0)),
            KeyR => Draw(Kind::Rectangle),
            KeyO => Draw(Kind::Ellipse),
            KeyL => Draw(Kind::Line),
            KeyP => Draw(Kind::Pen),
            KeyH => Draw(Kind::Highlight),
            KeyT => Draw(Kind::Text),
            KeyN => Draw(Kind::Step),
            KeyB => Draw(Kind::Blur),
            KeyX => Draw(Kind::Pixelate),
            KeyS => Draw(Kind::Spotlight),
            KeyG => Draw(ed.glass()),
            KeyC => Fit(crate::editor::shape::Fit::Open),
            KeyI => AddPicture,
            KeyZ if ed.fps > 0 => ZoomIn,
            KeyW if ed.can_caption() => Inspector(Some(crate::ui::Tab::Sound)),
            Enter | NumpadEnter if let Some(index) = ed.caption() => {
                Say(crate::editor::captions::Say::Edit(index))
            }
            Delete | Backspace if ed.selected.is_some() => Erase,
            Delete | Backspace if ed.picked().is_some() => TakeBack,
            Enter | NumpadEnter if ed.tool == Tool::Shape => Fit(crate::editor::shape::Fit::Open),
            Escape if ed.tool == Tool::Shape => {
                ed.uncrop();
                self.edited();
                self.window.request_redraw();
                return true;
            }
            Escape if ed.picked().is_some() => Done,
            _ => {
                let digits = [Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7];
                let color = digits.iter().position(|d| *d == key);
                match color {
                    Some(i) if ed.target().is_some_and(Kind::colored) => {
                        Ink(crate::editor::markup::COLORS[i])
                    }
                    _ => return false,
                }
            }
        };
        if shift
            && matches!(
                action,
                Draw(_) | Choose | AddPicture | Fit(_) | ZoomIn | Inspector(_)
            )
        {
            return false;
        }
        self.act(action);
        true
    }

    /// Open the panel beside the picture, at a part of it, or close it.
    pub(super) fn panel(&mut self, tab: Option<crate::ui::Tab>) {
        let Now::Review(open) = &mut self.now else {
            return;
        };
        let ed = &mut open.editor;
        ed.inspector = tab.is_some() || !ed.inspector;
        self.tab = tab.unwrap_or(self.tab);
        let open = ed.inspector;
        self.remember(|s| s.inspector = open);
        self.window.request_redraw();
    }

    /// Whatever changes a part of the recording.
    fn time_action(&mut self, action: Action) -> bool {
        let size = self.canvas.size();
        let Now::Review(open) = &mut self.now else {
            return false;
        };
        let Some(news) = on_part(&mut open.editor, action, size) else {
            return false;
        };
        if action != Loop {
            open.playing = None;
            self.edited();
            self.seek();
            self.notice = news;
        }
        self.window.request_redraw();
        true
    }

    /// Arrow keys on something in the timeline. Shift goes further, or moves
    /// the end of a bar, and Option moves its start.
    pub(super) fn time_key(&mut self, action: Action, key: KeyCode, shift: bool) -> bool {
        use KeyCode::*;
        let way = match key {
            ArrowLeft | ArrowDown => -1,
            ArrowRight | ArrowUp => 1,
            _ => return false,
        };
        let alt = self.modifiers.alt_key();
        let Now::Review(open) = &mut self.now else {
            return false;
        };
        let ed = &mut open.editor;
        let second = i64::from(ed.fps);
        let little = (second / 10).max(1);
        let far = way * if shift { second } else { little };
        match action {
            Trim(start) => ed.trim(start, far),
            Edge(start) => {
                if let Some(part) = ed.picked() {
                    ed.push(part, if start { -1 } else { 1 }, far);
                }
            }
            Pick(part) if part.on_strip() => ed.push(part, 0, far),
            Pick(part) => {
                let edge = if alt { -1 } else { i8::from(shift) };
                ed.push(part, edge, way * little);
            }
            _ => return false,
        }
        open.playing = None;
        self.edited();
        self.seek();
        self.window.request_redraw();
        true
    }

    /// What somebody chose from the colors of the system. They only stay open
    /// beside the editor.
    #[cfg(target_os = "macos")]
    pub(super) fn poll_colors(&mut self) {
        let Now::Review(open) = &mut self.now else {
            self.colors = None;
            return;
        };
        let ed = &mut open.editor;
        if let Some(color) = self.colors.as_ref().and_then(|c| c.next()) {
            ed.tint(color);
            self.style = ed.style;
            self.edited();
            self.window.request_redraw();
        }
    }

    pub(super) fn mark_action(&mut self, action: Action) -> bool {
        if let Inspector(tab) = action
            && self.now.open().is_some()
        {
            self.panel(tab);
            return true;
        }
        if let Look(look) = action
            && self.hang(look)
        {
            return true;
        }
        if self.time_action(action) {
            return true;
        }
        let Now::Review(open) = &mut self.now else {
            return false;
        };
        let ed = &mut open.editor;
        match action {
            Draw(kind) => {
                open.playing = None;
                ed.choose(kind);
            }
            Choose => {
                ed.finish_typing();
                ed.clear_tools();
            }
            Restack(front) => ed.restack(front),
            Ink(color) => ed.set_color(color),
            #[cfg(target_os = "macos")]
            AnyInk => {
                if let Some(own) = ed.own() {
                    ed.set_color(own);
                }
                let color = ed.color();
                let wake = self.wake.clone();
                self.colors
                    .get_or_insert_with(|| crate::macos::colors::Colors::new(wake))
                    .open(color);
            }
            Weight(weight) => ed.set_weight(weight),
            Fill => ed.toggle_fill(),
            Look(look) => ed.look(look),
            Format(pick) => ed.format(pick),
            Fit(fit) => ed.fit(fit, ed.layout(self.canvas.size())),
            Pointer(show) => ed.show_pointer(show),
            Say(crate::editor::captions::Say::Listen) => return false,
            Say(say) => ed.say(say),
            Film(cam) => ed.film(cam),
            Erase => {
                ed.delete_mark();
            }
            Duplicate => ed.duplicate_mark(),
            Follow => {
                if let Err(e) = self.follow() {
                    self.fail(e);
                }
                self.window.request_redraw();
                return true;
            }
            _ => return false,
        }
        self.style = ed.style;
        if matches!(action, Say(_)) {
            open.playing = None;
            open.seek(&mut self.canvas);
        }
        self.edited();
        self.window.request_redraw();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use snipbara_engine::{AudioSources, capture::Area};

    /// In a picture Esc never let go of a mark.
    #[test]
    fn a_mark_on_a_picture_can_be_let_go() {
        let size = (1000., 700.);
        for fps in [0, 30] {
            let source = Edit::new(Area::full(1600, 900), 100);
            let mut ed = Editor::new(source, fps, AudioSources::default());
            ed = ed.marking(Default::default(), false);
            ed.choose(Kind::Arrow);
            ed.begin((300., 200.), ed.layout(size), false);
            ed.update((600., 320.), ed.layout(size), false, false);
            ed.end(false);
            assert!(ed.picked().is_some());
            assert!(on_part(&mut ed, Done, size).is_some());
            assert!(ed.picked().is_none() && ed.tool == Tool::Select);
        }
    }
}
