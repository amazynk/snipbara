use super::*;
use crate::editor::shape::Fit as Shape;
use snipbara_engine::Turn;
#[cfg(target_os = "macos")]
use snipbara_engine::errors::Note;

/// The button of the mouse. macOS reports the first press in a window that
/// wasn't in front twice. The second one would count as a double click, or
/// take the other end of an arrow that was only just begun.
#[derive(Default)]
pub(super) struct Button {
    down: Option<Point>,
}

impl Button {
    /// Whether this is news.
    fn turn(&mut self, pressed: bool, at: Point) -> bool {
        let before = std::mem::replace(&mut self.down, pressed.then_some(at));
        !pressed || before != Some(at)
    }

    /// The window moves along with the pointer, as macOS lets people take it by
    /// its toolbar. That doesn't press the button they took it by.
    fn carry(&self, controls: &mut Controls) {
        if self.down.is_some() {
            controls.pressed = None;
        }
    }
}

impl App {
    pub fn cursor(&mut self, p: Point) {
        #[cfg(not(target_os = "macos"))]
        if matches!(self.now, Now::Choosing(_)) {
            return self.choose_moved(p);
        }
        #[cfg(not(windows))]
        if self.inspecting() {
            self.tool_cursor(p);
            return;
        }
        #[cfg(target_os = "macos")]
        if self.controls.pressed == Some(Share) && self.drag_out(p) {
            return;
        }
        let size = self.canvas.size();
        let ui = &mut self.controls;
        let prev = ui.hit();
        ui.mouse = p;
        ui.moved();
        let button = ui.hit();
        let feedback = self.now.feedback();
        let draft = feedback.and_then(|f| Some((f.active()?, f.image_size(size))));
        let noting = feedback.is_some_and(|f| f.panel().is_some());
        let mut icon = CursorIcon::Default;
        #[cfg(target_os = "macos")]
        let grab = button == Some(Share);
        #[cfg(not(target_os = "macos"))]
        let grab = false;
        if grab {
            icon = CursorIcon::Grab;
        } else if button.is_some_and(|a| !a.grips()) {
            icon = CursorIcon::Pointer;
        } else if draft.is_some() && Controls::field(&self.canvas).contains(p) {
            icon = CursorIcon::Text;
        } else if let Some((draft, size)) = draft
            && draft.image(size).contains(p)
        {
            icon = CursorIcon::Crosshair;
        } else if let Some(ed) = self.now.editor()
            && !ui.covered()
            && !noting
            && self.confirm_close.is_none()
        {
            icon = ed.cursor(p, ed.layout(size));
        }
        self.window.set_cursor(icon);
        if let Some(feedback) = self.now.feedback_mut()
            && (!noting || !feedback.session.busy())
        {
            let size = feedback.image_size(size);
            if let Some(draft) = feedback.active_mut()
                && draft.drag(p, draft.image(size))
            {
                self.window.request_redraw();
            }
        }
        if prev != button {
            self.window.request_redraw();
        }
        if let Some(ed) = self.now.editor_mut()
            && ed.dragging()
        {
            let before = (ed.edit.clone(), ed.frame);
            let (regular, center) = (self.modifiers.shift_key(), self.modifiers.alt_key());
            ed.update(p, ed.layout(size), regular, center);
            let (edited, moved) = (ed.edit != before.0, ed.frame != before.1);
            if moved {
                self.seek();
            }
            if edited {
                self.edited();
            }
            self.window.request_redraw();
        }
    }

    /// The pointer left the window. A drag goes on outside of it.
    pub fn left(&mut self) {
        let dragging = self.now.editor().is_some_and(Editor::dragging);
        if self.controls.pressed.is_none() && !dragging {
            self.controls.mouse = (-1., -1.);
            self.controls.moved();
            self.window.request_redraw();
        }
    }

    /// Move the window by its toolbar, or by any free spot of a small one.
    /// Returns true if that is what this press does.
    #[cfg(target_os = "macos")]
    fn grab(&mut self) -> bool {
        let (_, y) = self.controls.mouse;
        let small = !self.window.is_resizable();
        if self.controls.hit().is_some()
            || self.confirm_close.is_some()
            || !(small || y < crate::ui::TOP)
        {
            return false;
        }
        let now = Instant::now();
        let again = self.grabbed.take().is_some_and(|(at, p)| {
            let (dx, dy) = (p.0 - self.controls.mouse.0, p.1 - self.controls.mouse.1);
            now - at < Duration::from_millis(500) && dx.hypot(dy) < 5.
        });
        if again && !small {
            crate::macos::chrome::zoom(&self.window);
        } else {
            self.grabbed = Some((now, self.controls.mouse));
            self.window
                .drag_window()
                .or_note("The window stays where it is");
        }
        true
    }

    /// The window has another place.
    pub fn carried(&mut self) {
        self.button.carry(&mut self.controls);
    }

    pub fn click(&mut self, pressed: bool) {
        if !self.button.turn(pressed, self.controls.mouse) {
            return;
        }
        #[cfg(target_os = "macos")]
        if pressed && self.error.is_none() && self.grab() {
            return;
        }
        #[cfg(not(windows))]
        if self.inspecting() {
            self.tool_click(pressed);
            return;
        }
        #[cfg(not(target_os = "macos"))]
        if matches!(self.now, Now::Choosing(_)) {
            return self.choose_click(pressed);
        }
        let action = self.controls.hit().filter(|a| !a.grips());
        self.controls.focus = None;
        self.controls.keyed = false;
        if (!pressed || action.is_none()) && self.draw_note(pressed) {
            return;
        }
        let noting = self.now.feedback().is_some_and(|f| f.panel().is_some());
        if pressed {
            if self.error.take().is_some() && self.controls.mouse.1 >= self.canvas.size().1 - 65. {
                self.window.request_redraw();
                return;
            }
            self.controls.pressed = action;
            #[cfg(target_os = "macos")]
            if action == Some(Share)
                && let Err(e) = self.prepare_drag()
            {
                self.fail(e);
            }
            if let Some(Slide(slider)) = action
                && let Some(rail) = self.controls.rail(slider)
                && let Some(ed) = self.now.editor_mut()
            {
                let old = ed.edit.clone();
                ed.begin_slide(slider, rail, self.controls.mouse);
                if ed.edit != old {
                    self.edited();
                }
            } else if action.is_none()
                && !self.controls.covered()
                && !noting
                && self.confirm_close.is_none()
            {
                self.press_picture();
            }
        } else {
            if !noting && let Some(ed) = self.now.editor_mut() {
                let before = ed.edit.clone();
                let scrubbed = ed.dragging_timeline();
                #[cfg(not(windows))]
                let drawn = ed.dragging() && !scrubbed;
                ed.end(false);
                self.style = ed.style;
                if ed.edit != before {
                    self.edited();
                }
                if scrubbed {
                    // The drag may have ended on a smaller picture.
                    self.seek();
                }
                #[cfg(not(windows))]
                if drawn {
                    self.covered();
                }
            }
            match self.controls.pressed.take() {
                Some(Slide(slider)) => self.controls.focus = Some(Slide(slider)),
                Some(a) if action == Some(a) => {
                    self.act(if a == CopyReview && self.modifiers.shift_key() {
                        ShareReview
                    } else {
                        a
                    });
                }
                _ => {}
            }
        }
        self.window.request_redraw();
    }

    /// The pen on the picture of a note. Returns true if the press put the
    /// caret into its text instead.
    fn draw_note(&mut self, pressed: bool) -> bool {
        let (canvas, mouse) = (self.canvas.size(), self.controls.mouse);
        // Only what the crop keeps takes ink.
        let part = self.now.open().and_then(|open| {
            let r = open
                .feedback
                .active()?
                .image(open.feedback.image_size(canvas));
            Some(open.editor.selection(r))
        });
        let Some(feedback) = self.now.feedback_mut() else {
            return false;
        };
        let panel = feedback.panel();
        if panel.is_some_and(|p| p.busy() || feedback.session.busy()) {
            return false;
        }
        let size = feedback.image_size(canvas);
        let Some(draft) = feedback.active_mut() else {
            return false;
        };
        if pressed && self.controls.place_caret(&self.canvas, draft) {
            self.window.request_redraw();
            return true;
        }
        if !pressed || part.is_none_or(|part| part.contains(mouse)) {
            draft.click(mouse, draft.image(size), pressed);
        }
        false
    }

    /// Whatever a press on the picture or on the timeline begins.
    fn press_picture(&mut self) {
        if let Now::Review(open) = &mut self.now {
            open.playing = None;
        }
        let Some(ed) = self.now.editor_mut() else {
            return;
        };
        let (before, old) = (ed.edit.clone(), ed.frame);
        let (now, p) = (Instant::now(), self.controls.mouse);
        let again = self.clicked.is_some_and(|(at, q)| {
            now - at < Duration::from_millis(500) && (p.0 - q.0).hypot(p.1 - q.1) < 5.
        });
        self.clicked = Some((now, p));
        ed.clicks = if again { ed.clicks % 3 + 1 } else { 1 };
        let layout = ed.layout(self.canvas.size());
        ed.begin(p, layout, self.modifiers.shift_key());
        let (edited, moved) = (ed.edit != before, ed.frame != old);
        // The panel follows with the settings of the camera.
        if ed.tool == Tool::Camera {
            self.tab = crate::ui::Tab::Look;
        }
        if edited {
            self.edited();
        }
        if moved {
            self.seek();
        }
    }

    pub(super) fn timeline(&self) -> Option<crate::draw::Rect> {
        #[cfg(not(windows))]
        if self.inspecting() {
            return None;
        }
        let open = self.now.open()?;
        if open.feedback.panel().is_some() || self.confirm_close.is_some() {
            return None;
        }
        open.editor.layout(self.canvas.size()).timeline
    }

    /// Pinch over the timeline to magnify around the pointer. Anywhere else
    /// and from the keyboard, magnify around the playhead.
    pub fn magnify(&mut self, factor: f64) {
        if let Some(bar) = self.timeline()
            && let Some(ed) = self.now.editor_mut()
        {
            let mouse = self.controls.mouse;
            let x = if ed.deck_area(bar).contains(mouse) {
                mouse.0
            } else {
                ed.time_x(bar, ed.frame)
            };
            ed.magnify(bar, factor, x);
            self.window.request_redraw();
        }
    }

    /// Positive values move toward the start, like the platform's wheel.
    pub fn wheel(&mut self, dx: f32, dy: f32) {
        let mouse = self.controls.mouse;
        if let Some(bar) = self.timeline()
            && let Some(ed) = self.now.editor_mut()
            && ed.deck_area(bar).contains(mouse)
        {
            let zoom = if cfg!(target_os = "macos") {
                self.modifiers.super_key()
            } else {
                self.modifiers.control_key()
            };
            let rows = ed.rows(bar).contains(mouse) && dy.abs() > dx.abs();
            if zoom {
                self.magnify(f64::from(dy * 0.01).exp());
            } else if rows && ed.scroll_rows(-dy) {
                self.window.request_redraw();
            } else if ed.magnified() {
                ed.pan(bar, if dx.abs() > dy.abs() { -dx } else { -dy });
                self.window.request_redraw();
            }
            return;
        }
        if self.controls.scroll_side(-dy) {
            self.window.request_redraw();
            return;
        }
        // A wide page moves with either axis of the wheel.
        let wide = self.now.editor().is_some_and(|ed| {
            let layout = ed.layout(self.canvas.size());
            dx.abs() > dy.abs() && Editor::along(layout, (1., 0.)) > 0.
        });
        self.scroll_page(if wide { -dx } else { -dy });
    }

    pub fn scroll_page(&mut self, points: f32) {
        let panel = self.now.feedback_mut().and_then(Feedback::panel_mut);
        if let Some(panel) = panel {
            panel.scroll(points, self.canvas.size().1);
            self.window.request_redraw();
            return;
        }
        if self.confirm_close.is_none()
            && let Some(ed) = self.now.editor_mut()
            && ed.document
        {
            ed.scroll(ed.layout(self.canvas.size()), points);
            self.window.request_redraw();
        }
    }

    pub fn key(&mut self, key: KeyCode, repeat: bool, text: Option<&str>) {
        use KeyCode::*;
        let cmd = if cfg!(target_os = "macos") {
            self.modifiers.super_key()
        } else {
            self.modifiers.control_key()
        };
        let shift = self.modifiers.shift_key();
        #[cfg(not(target_os = "macos"))]
        if matches!(self.now, Now::Choosing(_)) && self.error.is_none() {
            return self.choose_key(key, text);
        }
        #[cfg(not(target_os = "macos"))]
        if self.confirm_close.is_none() && self.prefs_key(key, repeat, cmd) {
            return;
        }
        // Both together belong to macOS, like ⌃⌘F for full screen.
        #[cfg(target_os = "macos")]
        if cmd && self.modifiers.control_key() {
            return;
        }
        // Before any text field, so that closing a window never quits.
        #[cfg(target_os = "macos")]
        if cmd && matches!(key, KeyW | KeyQ) {
            let dragging = self.now.editor().is_some_and(Editor::dragging);
            if repeat || dragging || self.confirm_close.is_some() || self.noting_busily() {
                return;
            }
            return if key == KeyW {
                self.close_window()
            } else {
                self.leave()
            };
        }
        #[cfg(not(windows))]
        if self.inspecting() {
            self.tool_key(key, text, cmd, shift);
            return;
        }
        let feedback = self.now.feedback();
        if feedback.is_some_and(|f| f.active().is_some() || f.panel().is_some()) {
            self.note_key(key, repeat, text, cmd, shift);
            return;
        }
        let review = self.now.open().is_some();
        if review && self.confirm_close.is_none() && self.type_key(key, text, cmd, shift) {
            return;
        }
        if repeat
            && !matches!(
                key,
                ArrowUp | ArrowDown | ArrowLeft | ArrowRight | PageUp | PageDown
            )
        {
            return;
        }
        if key == Escape && self.error.take().is_some() {
            self.window.request_redraw();
            return;
        }
        if let Some(ed) = self.now.editor_mut()
            && ed.dragging()
        {
            if key == Escape {
                let sliding = ed.sliding();
                ed.end(true);
                self.controls.pressed = None;
                if sliding {
                    self.edited();
                } else {
                    self.seek();
                }
                self.window.request_redraw();
            }
            return;
        }
        if key == Tab {
            self.controls.tab(shift);
            self.window.request_redraw();
            return;
        }
        if let Some(Slide(slider)) = self.controls.focus
            && !cmd
        {
            let step = if shift { 0.1 } else { 0.01 };
            let delta = match key {
                ArrowLeft | ArrowDown => Some(-step),
                ArrowRight | ArrowUp => Some(step),
                Home => Some(-1.),
                End => Some(1.),
                _ => None,
            };
            if let Some(delta) = delta {
                self.turn(slider, delta);
                self.window.request_redraw();
                return;
            }
            if key == Escape {
                self.controls.focus = None;
                self.window.request_redraw();
                return;
            }
        }
        if !cmd
            && let Some(a) = self.controls.focus
            && self.time_key(a, key, shift)
        {
            return;
        }
        if matches!(key, Space | Enter)
            && !cmd
            && let Some(a) = self.controls.focus
            && !matches!(a, Slide(_))
        {
            self.act(a);
            if matches!(a, Mute(_)) || a.grips() {
                self.controls.focus = Some(a);
            }
            return;
        }
        if self.confirm_close.is_some() {
            if key == Escape {
                self.act(Keep);
            }
            return;
        }
        if cmd {
            match key {
                #[cfg(not(windows))]
                KeyF => self.act(Inspect(crate::analysis::Command::Open(
                    crate::analysis::Mode::Find,
                ))),
                #[cfg(not(windows))]
                KeyT => self.act(Inspect(crate::analysis::Command::Open(
                    crate::analysis::Mode::Text,
                ))),
                KeyO if shift => self.act(AddPicture),
                KeyO => self.act(Action::Open),
                KeyV => self.act(Action::Paste),
                KeyS if self.modifiers.alt_key() => self.act(SaveProject),
                KeyS if shift => self.act(Format(crate::editor::format::Pick::Open)),
                #[cfg(target_os = "macos")]
                KeyS => self.act(SaveNow),
                #[cfg(not(target_os = "macos"))]
                KeyS => self.act(Save),
                KeyC if shift => self.act(CopyReview),
                KeyC => self.act(Action::Copy),
                KeyX if review => self.act(Action::Cut),
                KeyD if review => self.act(Duplicate),
                KeyR if review => self.act(Fit(Shape::Turn(Turn::RIGHT))),
                KeyL if review => self.act(Fit(Shape::Turn(Turn::LEFT))),
                BracketRight if review => self.act(Restack(true)),
                BracketLeft if review => self.act(Restack(false)),
                KeyI if self.modifiers.alt_key() => self.act(Inspector(None)),
                Equal | NumpadAdd => self.magnify(1.5),
                Minus | NumpadSubtract => self.magnify(1. / 1.5),
                Digit0 | Numpad0 => self.magnify(0.),
                KeyZ => self.act(if shift { Redo } else { Action::Undo }),
                KeyY => self.act(Redo),
                #[cfg(not(target_os = "macos"))]
                KeyW if review => self.close(Leave::Editor),
                #[cfg(not(target_os = "macos"))]
                KeyW => self.close_window(),
                #[cfg(not(target_os = "macos"))]
                KeyQ => self.close(Leave::App),
                #[cfg(not(target_os = "macos"))]
                Comma => self.act(Settings),
                Enter if shift => self.stop(),
                _ => {}
            }
            return;
        }
        if review && self.mark_key(key, shift) {
            return;
        }
        match (key, self.now.stage()) {
            #[cfg(target_os = "macos")]
            (Escape, Stage::Scrolling) => self.act(Back),
            #[cfg(target_os = "macos")]
            (Enter | NumpadEnter, Stage::Scrolling) => self.stop(),
            #[cfg(target_os = "macos")]
            (Space, Stage::Scrolling) => self.act(AutoScroll),
            (PageUp | PageDown | Home | End, Stage::Review) => {
                let step = self.now.editor().map_or(50., |ed| {
                    let layout = ed.layout(self.canvas.size());
                    0.85 * Editor::along(layout, (layout.view.w, layout.view.h))
                });
                self.scroll_page(match key {
                    PageUp => -step,
                    PageDown => step,
                    Home => -f32::MAX,
                    _ => f32::MAX,
                });
            }
            (KeyM, Stage::Review) => self.act(EditMarks(0)),
            (Escape, Stage::Review) => self.step_out(),
            (Escape, Stage::Recording) => self.stop(),
            (Escape, Stage::SelectArea | Stage::Loading | Stage::Recovering) => self.act(Back),
            #[cfg(target_os = "macos")]
            (Space, Stage::Home) => self.act(ChooseWindow),
            (Enter | NumpadEnter, Stage::Home) => self.act(Action::Select),
            (Enter | NumpadEnter, Stage::SelectArea) => self.act(Record),
            (Enter | NumpadEnter, Stage::Recording) => self.stop(),
            (Enter | NumpadEnter, Stage::Review) => self.act(Action::Copy),
            (KeyS, Stage::SelectArea) => self.act(Still),
            (KeyM, Stage::Recording) => self.act(Action::Mark),
            (Space, Stage::Recording) => self.act(Action::Pause),
            (KeyR, Stage::Recording) => self.act(Action::StartOver),
            (Space, Stage::Review) => self.act(Play),
            (BracketLeft | BracketRight, Stage::Review) => {
                if let Now::Review(open) = &mut self.now
                    && open.editor.fps > 0
                {
                    open.playing = None;
                    open.editor.mark(key == BracketLeft);
                    self.edited();
                    self.window.request_redraw();
                }
            }
            (ArrowUp | ArrowDown | ArrowLeft | ArrowRight, Stage::SelectArea | Stage::Review) => {
                let step = if shift { 10 } else { 1 };
                self.arrow(match key {
                    ArrowLeft => (-step, 0),
                    ArrowRight => (step, 0),
                    ArrowUp => (0, -step),
                    _ => (0, step),
                });
            }
            _ => {}
        }
    }

    /// Move what is selected, the playhead or a long page.
    fn arrow(&mut self, (dx, dy): (i32, i32)) {
        if let Now::Review(open) = &mut self.now {
            open.playing = None;
        }
        let Some(ed) = self.now.editor_mut() else {
            return;
        };
        let marked = ed.selected.is_some() || ed.framing();
        if ed.fps > 0 && dx != 0 && !marked {
            ed.step(i64::from(dx));
            self.seek();
        } else if ed.nudge(dx, dy, self.modifiers.alt_key()) {
            self.edited();
        } else {
            self.scroll_page((dx + dy) as f32 * 40.);
        }
        self.window.request_redraw();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::markup::Style;
    use snipbara_engine::{AudioSources, capture::Area, markup::Kind, media::Edit};

    /// An arrow pointed back to where it began, and undoing it left a speck.
    #[test]
    fn a_press_that_arrives_twice_counts_once() {
        let size = (1000., 700.);
        let picture = Edit::new(Area::full(1600, 900), 1);
        let mut ed = Editor::new(picture, 0, AudioSources::default());
        ed = ed.marking(Style::default(), false);
        ed.choose(Kind::Arrow);
        let (from, to) = ((300., 300.), (600., 420.));
        let mut button = Button::default();
        for (pressed, at) in [(true, from), (true, from), (false, to)] {
            if !button.turn(pressed, at) {
                continue;
            }
            if pressed {
                ed.begin(at, ed.layout(size), false);
            } else {
                ed.update(at, ed.layout(size), false, false);
                ed.end(false);
            }
        }
        let image = ed.layout(size).image;
        let ends = ed.edit.marks()[0].handles();
        assert_eq!(ends[0], ed.to_source(image, from));
        assert_eq!(ends[1], ed.to_source(image, to));
        ed.undo(false);
        assert!(ed.edit.marks().is_empty());
        // The next one at the same place is a press of its own.
        assert!(button.turn(true, from));
    }

    /// Taking the window by the undo button also undid something.
    #[test]
    fn moving_the_window_by_a_button_does_not_press_it() {
        let (mut button, mut controls) = (Button::default(), Controls::default());
        controls.pressed = Some(Undo);
        // The window also moves by itself, for example to another display.
        button.carry(&mut controls);
        assert_eq!(controls.pressed, Some(Undo));
        button.turn(true, (760., 26.));
        button.carry(&mut controls);
        assert_eq!(controls.pressed, None);
    }
}
