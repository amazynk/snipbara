//! Find and copy text, and cover private details. Nothing looks at a capture
//! before someone asks for it.
use super::*;
use crate::{
    analysis::{self, Command, Mode, Panel},
    icons::Icon,
    plan::Aim,
};

impl Open {
    /// Go to what was found.
    fn reveal(&mut self, canvas: &mut Canvas) {
        let (Some(panel), ed) = (&self.panel, &mut self.editor) else {
            return;
        };
        if let Some(hit) = panel.hit()
            && ed.fps > 0
            && hit.tick != ed.frame
        {
            ed.frame = hit.tick;
            ed.follow(false);
            self.seek(canvas);
        } else if ed.document
            && let Some(area) = panel.target()
        {
            let layout = ed.layout(canvas.size());
            let r = ed.image_rect(layout.image, area);
            let (to, from) = (r.mid(), layout.view.mid());
            let way = (to.0 - from.0, to.1 - from.1);
            ed.scroll(layout, Editor::along(layout, way));
        }
    }

    /// The panel beside the picture closes. False if there is none.
    fn end_panel(&mut self) -> bool {
        let there = self.panel.take().is_some();
        if there {
            self.editor.end(false);
        }
        there
    }
}

impl App {
    /// The keys and the pointer belong to what looks for text.
    pub(super) fn inspecting(&self) -> bool {
        match &self.now {
            Now::Selecting(_) => self.reading.is_some(),
            Now::Review(open) => open.panel.is_some(),
            _ => false,
        }
    }

    pub(super) fn tool_enabled(&self, cmd: Command) -> bool {
        match cmd {
            Command::Quick => {
                matches!(self.now, Now::Home | Now::Selecting(_) | Now::Review(_))
            }
            Command::Open(_) => self.now.open().is_some_and(|open| open.clip().is_some()),
            _ => self.inspecting(),
        }
    }

    /// Close what looks for text in the editor. Anywhere else, nobody waits
    /// for the text any more. False if there was nothing to end.
    ///
    /// Text can be on its way from a card while the editor is open. That has
    /// nothing to do with the editor, which once couldn't be closed until then.
    pub(super) fn end_tools(&mut self) -> bool {
        let ended = match &mut self.now {
            Now::Review(open) => open.end_panel(),
            _ => self.reading.take().is_some(),
        };
        if ended {
            self.controls.renew();
            self.window.set_cursor(CursorIcon::Default);
            self.window.request_redraw();
        }
        ended
    }

    fn quick_text(&mut self) -> Result<()> {
        self.notice = Notice::Nothing;
        let Now::Selecting(selecting) = &self.now else {
            #[cfg(target_os = "macos")]
            return self.choose(|p| p.aim(Aim::Text));
            #[cfg(target_os = "linux")]
            {
                self.plan(|p| p.aim(Aim::Text));
                return self.select(false);
            }
        };
        let ed = &selecting.editor;
        ensure!(!ed.dragging(), "Finish selecting the area first");
        let (frame, area) = (selecting.frame.clone(), ed.edit.crop);
        self.read_text(analysis::copy_region(frame, area, self.wake.clone()));
        Ok(())
    }

    pub(super) fn read_text(&mut self, job: Job<String>) {
        self.reading = Some(job.with(Instant::now()));
    }

    /// How long someone has been waiting for text, and how much is done.
    pub(super) fn reading(&self) -> Option<(Duration, u8)> {
        let job = self.reading.as_ref()?;
        Some((job.with.elapsed(), job.percent()))
    }

    /// Most text is there before anyone wonders. After that they see why
    /// nothing happens.
    #[cfg(target_os = "linux")]
    pub(super) fn say_reading(&mut self) -> Option<Duration> {
        const SOON: Duration = Duration::from_millis(500);
        let (time, _) = self.reading()?;
        let left = SOON.saturating_sub(time);
        if left.is_zero() && self.floating.toast.is_none() {
            self.tell(Icon::Copytext, "Reading text…", "", None);
        }
        (!left.is_zero()).then_some(left)
    }

    fn poll_reading(&mut self) -> Result<()> {
        let Some((result, _)) = jobs::finished_with(&mut self.reading) else {
            return Ok(());
        };
        self.controls.renew();
        self.window.request_redraw();
        let text = result?;
        self.overwrite()?.set_text(&text)?;
        let seen = cfg_select! {
            target_os = "macos" => self.in_sight(),
            _ => self.window.in_sight(),
        };
        if self.now.open().is_some() && seen {
            self.notice = Notice::news("Text copied");
            return Ok(());
        }
        let lines = text.lines().filter(|l| !l.trim().is_empty()).count();
        let what = match lines {
            1 => "Copied".to_owned(),
            n => format!("Copied {n} lines"),
        };
        // Enough to see that it is the right place.
        let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let mut start: String = line.chars().take(46).collect();
        if start.len() < line.len() {
            start.push('…');
        }
        self.tell(Icon::Check, &what, &start, None);
        Ok(())
    }

    /// Have text recognition ready before someone waits for it.
    #[cfg(target_os = "macos")]
    pub(super) fn prepare_reading(&mut self) {
        let system = crate::macos::version();
        if self.settings.reader.as_ref() != Some(&system) {
            self.preparing = Some(analysis::prepare(self.wake.clone()));
        }
    }

    pub(super) fn poll_tools(&mut self) {
        #[cfg(target_os = "macos")]
        if let Some(Ok(())) = jobs::finished(&mut self.preparing) {
            self.remember(|s| s.reader = Some(crate::macos::version()));
        }
        if let Err(e) = self.poll_reading() {
            self.fail(e);
        }
        let Now::Review(open) = &mut self.now else {
            return;
        };
        let Some(panel) = &mut open.panel else {
            return;
        };
        let first = panel.count() == 0;
        if panel.poll() {
            if first && panel.count() > 0 && panel.mode != Mode::Text {
                open.reveal(&mut self.canvas);
            }
            self.window.request_redraw();
        }
    }

    #[cfg(target_os = "macos")]
    pub(super) fn scan_patience(&mut self) -> Option<Duration> {
        let panel = self.now.open_mut()?.panel.as_mut()?;
        let before = panel.preparing;
        let wait = panel.patience();
        if panel.preparing != before {
            self.window.request_redraw();
        }
        wait
    }

    fn inspect(&mut self, cmd: Command) -> Result<()> {
        match cmd {
            // Once more stops it.
            Command::Quick if self.reading.take().is_some() => {
                self.controls.renew();
                Ok(())
            }
            Command::Quick => self.quick_text(),
            Command::Open(mode) => self.open_panel(mode),
            Command::Close => {
                self.end_tools();
                Ok(())
            }
            cmd => self.search(cmd),
        }
    }

    /// What is different from an earlier picture of the same place.
    pub(super) fn show_changes(&mut self) {
        self.act(Inspect(Command::Open(Mode::Changes)));
    }

    fn open_panel(&mut self, mode: Mode) -> Result<()> {
        match mode {
            Mode::Privacy => self.knows(crate::tips::Tip::Private),
            Mode::Changes => self.knows(crate::tips::Tip::Changes),
            #[cfg(target_os = "macos")]
            Mode::Speech => {}
            Mode::Text | Mode::Find => {}
        }
        let Now::Review(open) = &mut self.now else {
            return Ok(());
        };
        let Some(clip) = open.media.clip().cloned() else {
            return Ok(());
        };
        ensure!(!open.busy(), "Finish saving before scanning");
        ensure!(
            mode != Mode::Changes || clip.rate().is_none(),
            "Only pictures can be compared"
        );
        let ed = &mut open.editor;
        ensure!(
            !ed.dragging(),
            "Finish the edit or press Esc before scanning"
        );
        if let Some(panel) = &mut open.panel
            && panel.switch(mode, ed.fps == 0)
        {
            return Ok(());
        }
        open.playing = None;
        ed.clear_tools();
        let query = open
            .panel
            .take()
            .filter(|p| p.mode.searching() && mode.searching())
            .map(|p| p.query)
            .unwrap_or_default();
        let (edit, wake) = (ed.edit.clone(), self.wake.clone());
        open.panel = Some(if mode == Mode::Changes {
            let taken = clip.still().and_then(|still| still.taken());
            Panel::compare(clip, edit, self.past.stills_before(taken), wake)
        } else {
            Panel::open(clip, edit, ed.frame, mode, query, wake)
        });
        // The panel beside the picture shows what it finds.
        self.panel(Some(crate::ui::Tab::Review));
        self.controls.renew();
        Ok(())
    }

    /// Something about what was found, or about what to look for.
    fn search(&mut self, cmd: Command) -> Result<()> {
        let Now::Review(open) = &mut self.now else {
            return Ok(());
        };
        let Some(panel) = &mut open.panel else {
            return Ok(());
        };
        match cmd {
            Command::Copy if panel.mode == Mode::Text && panel.can_copy() => {
                let text = panel.copy_text();
                self.overwrite()?.set_text(text)?;
                self.end_tools();
                self.notice = Notice::news("Text copied");
            }
            Command::Copy if panel.mode.searching() && !panel.query.is_empty() => {
                let text = panel.query.clone();
                self.overwrite()?.set_text(text)?;
            }
            Command::Next | Command::Previous => {
                panel.navigate(cmd == Command::Previous);
                open.reveal(&mut self.canvas);
            }
            Command::Toggle => panel.toggle(),
            Command::Turn(back) => panel.turn(back),
            Command::Beside if panel.count() > 0 => {
                if let Some(found) = panel.since.take().and_then(|since| since.found) {
                    self.end_tools();
                    self.place_before(found.before)?;
                }
            }
            Command::Apply if panel.mode == Mode::Changes && panel.count() > 0 => {
                let count = panel.count();
                if let Some(found) = panel.since.take().and_then(|since| since.found) {
                    open.editor.outline(&found.before);
                }
                self.end_tools();
                self.edited();
                self.notice = Notice::news(match count {
                    1 => "Outlined. Undo takes it back.".to_owned(),
                    n => format!("Outlined {n}. Undo takes them back."),
                });
            }
            Command::Pick(index) => {
                panel.pick(index);
                open.reveal(&mut self.canvas);
            }
            Command::Cover(kind) => panel.cover = kind,
            Command::All => panel.select_all(),
            Command::Clear => {
                panel.replace = true;
                panel.type_text("", true);
            }
            Command::Listen => {
                self.end_tools();
                self.play();
            }
            Command::Apply
                if panel.mode == Mode::Privacy
                    && panel.progress().is_none()
                    && panel.selected().next().is_some() =>
            {
                let count = panel.selected().count();
                open.editor.cover_selected(panel.selected(), panel.cover)?;
                self.end_tools();
                self.edited();
                self.notice = Notice::news(format!("Covered {count}. Undo takes it back."));
            }
            // Nothing to copy or to cover yet.
            Command::Copy | Command::Apply | Command::Beside => {}
            // `inspect` does these.
            Command::Open(_) | Command::Quick | Command::Close => {}
        }
        Ok(())
    }

    pub(super) fn tool_action(&mut self, action: Action) -> bool {
        let cmd = match action {
            Inspect(cmd) if !self.tool_enabled(cmd) => return true,
            Inspect(cmd) => cmd,
            _ if !self.inspecting() => return false,
            Copy => Command::Copy,
            Back => Command::Close,
            Wake | Global(..) => return true,
            // Anything else goes on with the picture.
            _ => {
                self.end_tools();
                return false;
            }
        };
        if let Err(e) = self.inspect(cmd) {
            self.fail(e);
        }
        self.window.request_redraw();
        true
    }

    fn tool_pointer(&mut self, press: Option<bool>) {
        let Now::Review(open) = &mut self.now else {
            return;
        };
        let (Some(panel), ed) = (&mut open.panel, &mut open.editor) else {
            return;
        };
        let pos = self.controls.mouse;
        let layout = ed.layout(self.canvas.size());
        let on_time = layout
            .timeline
            .is_some_and(|b| ed.deck_area(b).contains(pos));
        let before = ed.frame;
        if press == Some(true) && on_time {
            // What was found in one picture says nothing about another one.
            let ends = !panel.mode.searching();
            if ends {
                open.end_panel();
            }
            open.editor.begin(pos, layout, false);
            open.seek(&mut self.canvas);
            if ends {
                self.controls.renew();
            }
        } else if ed.dragging() {
            if press == Some(false) {
                ed.end(false);
            } else {
                ed.update(pos, layout, false, false);
                if ed.frame != before {
                    open.seek(&mut self.canvas);
                }
            }
        } else if !(press == Some(true) && ed.begin_scroll(pos, layout))
            && !panel.pointer(ed, layout, pos, press)
        {
            return;
        }
        self.window.request_redraw();
    }

    pub(super) fn tool_cursor(&mut self, p: Point) {
        let old = self.controls.hit();
        self.controls.mouse = p;
        let button = self.controls.hit();
        let panel = self.now.open().and_then(|open| open.panel.as_ref());
        self.window.set_cursor(if button.is_some() {
            CursorIcon::Pointer
        } else if panel.is_some_and(|p| p.mode == Mode::Text) {
            CursorIcon::Text
        } else {
            CursorIcon::Default
        });
        if button != old {
            self.window.request_redraw();
        }
        self.tool_pointer(None);
    }

    pub(super) fn tool_click(&mut self, pressed: bool) {
        let button = self.controls.hit();
        self.controls.focus = None;
        if pressed {
            self.controls.pressed = button;
            if button.is_none() && !self.controls.covered() {
                self.tool_pointer(Some(true));
            }
        } else {
            self.tool_pointer(Some(false));
            if let Some(a) = self.controls.pressed.take()
                && Some(a) == button
            {
                if a == Copy {
                    // The button is about the picture, whatever is selected.
                    self.end_tools();
                }
                self.act(a);
            }
        }
        self.window.request_redraw();
    }

    pub(super) fn tool_key(&mut self, key: KeyCode, text: Option<&str>, cmd: bool, shift: bool) {
        use Command as C;
        use KeyCode::*;
        use Mode as M;
        let panel = self.now.open().and_then(|open| open.panel.as_ref());
        let mode = panel.map(|p| p.mode);
        let searching = mode.is_some_and(M::searching);
        let action = match key {
            Escape => C::Close,
            KeyF if cmd => C::Open(M::Find),
            KeyT if cmd => C::Open(M::Text),
            KeyC if cmd => C::Copy,
            KeyA if cmd => C::All,
            Tab => {
                self.controls.tab(shift);
                self.window.request_redraw();
                return;
            }
            Enter | NumpadEnter if let Some(a) = self.controls.focus => return self.act(a),
            Enter | NumpadEnter if cmd && matches!(mode, Some(M::Privacy | M::Changes)) => C::Apply,
            Enter | NumpadEnter if mode == Some(M::Text) => C::Copy,
            Enter | NumpadEnter | KeyG if key != KeyG || cmd => {
                if shift {
                    C::Previous
                } else {
                    C::Next
                }
            }
            ArrowUp => C::Previous,
            ArrowDown => C::Next,
            Space if matches!(mode, Some(M::Privacy | M::Changes)) => C::Toggle,
            PageUp | PageDown => {
                return self
                    .scroll_page(self.canvas.size().1 * if key == PageUp { -0.6 } else { 0.6 });
            }
            _ if searching && (!cmd || key == KeyV) => {
                let pasted;
                let value = if cmd {
                    let Ok(value) = self.clipboard().and_then(|c| Ok(c.get_text()?)) else {
                        return;
                    };
                    pasted = value;
                    pasted.as_str()
                } else if key == Backspace {
                    ""
                } else if let Some(s) = text {
                    s
                } else {
                    return;
                };
                self.controls.focus = None;
                if let Some(panel) = self.now.open_mut().and_then(|open| open.panel.as_mut()) {
                    panel.type_text(value, key == Backspace);
                }
                self.window.request_redraw();
                return;
            }
            _ => return,
        };
        self.act(Inspect(action));
    }
}
