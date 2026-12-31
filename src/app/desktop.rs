//! Snipbara on a Linux desktop: closing into the tray, coming back from it,
//! and whatever else someone wants from there.
use super::{pane::Wish, *};
use crate::analysis::Command;
use crate::linux::{self, Call, Want as Asked, Watch};

impl App {
    /// Let the window go or put another one in its place.
    pub fn attend(&mut self, events: &ActiveEventLoop) {
        match self.window.wish() {
            None => {}
            Some(Wish::Away) => {
                note!("The window goes away");
                self.drop_window();
            }
            Some(wish @ (Wish::Anew(_) | Wish::Cover(_))) => {
                if let Err(e) = self.renew(events, wish) {
                    note!("No new window: {e:#}");
                    if self.window.away() {
                        linux::say("Snipbara can’t open its window", &e.to_string());
                    }
                }
            }
        }
    }

    pub(super) fn drop_window(&mut self) {
        self.canvas.leave();
        self.window.close();
    }

    fn renew(&mut self, events: &ActiveEventLoop, wish: Wish) -> Result<()> {
        let (token, cover) = match wish {
            Wish::Anew(token) => (token, None),
            Wish::Cover(screen) => (None, Some(winit::window::Fullscreen::Borderless(screen))),
            Wish::Away => return Ok(()),
        };
        // Brought to the front, it stays as someone made it.
        let old = self.window.get().filter(|w| w.is_resizable());
        let old = old.map(|w| w.inner_size().to_logical::<f64>(w.scale_factor()));
        let (room, k) = (self.room(), self.enlarged());
        let least = room.and_then(|room| room.least);
        // The editor still needs more room than what was there before it.
        let keep = old.filter(|old| {
            self.now.open().is_some()
                && least.is_none_or(|(w, h)| old.width >= w * k && old.height >= h * k)
        });
        let size = keep.or_else(|| {
            let room = room?;
            let scaled = |(w, h): (f64, f64)| LogicalSize::new(w * k, h * k);
            let screen = view::smallest(events.available_monitors());
            let screen = screen.as_ref().map(view::whole);
            #[cfg(target_os = "linux")]
            let screen = self.floating.room().or(screen);
            Some(match room.least {
                Some(least) => view::within(scaled(room.size), scaled(least), screen),
                None => scaled(room.size),
            })
        });
        let attributes = view::attributes(size, token)?.with_fullscreen(cover);
        let window = Arc::new(events.create_window(attributes)?);
        self.canvas.enter(window.clone())?;
        // The one before has to go before its window does.
        self.reader = crate::access::Reader::new(events, &window, &self.wake);
        self.window = pane::Pane::new(window);
        note!("Another window");
        self.occluded = false;
        self.modifiers = ModifiersState::empty();
        self.composing = false;
        self.controls.renew();
        self.name_window();
        if let Some(room) = room {
            self.fit(room, keep.is_some());
        }
        self.window.request_redraw();
        Ok(())
    }

    pub fn close_window(&mut self) {
        if self.prefs.is_some() {
            self.close_prefs();
            if matches!(self.now, Now::Home) && self.may_rest() {
                return;
            }
        }
        let editing = self.now.open().is_some();
        self.close(Leave::window(editing, self.may_rest(), self.desktop.tray()));
    }

    pub(super) fn rest(&mut self) {
        self.window.go_away();
        if !std::mem::replace(&mut self.rested, true) {
            let keys = self.desktop.keys(Watch::Capture);
            let start = keys.map_or("Click its icon".into(), |keys| {
                format!("Press {keys} or click its icon")
            });
            linux::say(
                "Snipbara is still there",
                &format!("{start} in the tray to capture something. Quit is in its menu."),
            );
        }
    }

    /// Nobody finds a shortcut that nobody mentions. This comes once, as soon as
    /// the desktop has said which keys it is, and never on top of other news.
    fn greet(&mut self) {
        if self.settings.welcomed
            || !matches!(self.now, Now::Home)
            || self.floating.resting.is_none()
            || self.floating.toast.is_some()
        {
            return;
        }
        if let Some(keys) = self.desktop.keys(Watch::Capture) {
            self.remember(|s| s.welcomed = true);
            let text = format!("Press {keys} in any app to bring this back");
            self.tell(crate::icons::Icon::Keyboard, &text, "", None);
        }
    }

    pub(super) fn poll_desktop(&mut self) {
        if self.desktop.restyled() {
            self.window.request_redraw();
        }
        self.greet();
        while !self.exit
            && let Some(Call { want, token }) = self.desktop.next()
        {
            match want {
                Asked::Show => self.come_back(token),
                Asked::Capture => self.capture_now(token),
                Asked::Mark => self.act(Mark),
                Asked::Start { film } => self.start_with(film, token),
                Asked::Text if self.records() => {}
                Asked::Text => self.capture(Inspect(Command::Quick), token),
                // It also ends a recording that it began.
                Asked::Again => self.capture(SameArea, token),
                Asked::Last if self.records() => {}
                Asked::Last => self.act(KeepLast),
                Asked::Past => self.show_past(),
                Asked::Demo => self.let_in(token, |app| app.act(Demo)),
                Asked::Choose if matches!(self.now, Now::Home) => self.act(Open),
                Asked::Choose => self.let_in(token, |app| app.act(Open)),
                Asked::Recover => self.act(Recover),
                Asked::Settings => self.open_prefs(token),
                // Without a tray the window has to stay somewhere.
                Asked::Login if !self.window.away() => self.minimize(),
                Asked::Login => {}
                Asked::Open(files) if matches!(self.now, Now::Home) && self.may_rest() => {
                    // The editor comes with the file, at once in its full size.
                    self.window.keep(token);
                    for file in files.into_iter().filter(|file| file.is_file()) {
                        self.drop_file(file);
                    }
                }
                Asked::Open(files) => self.let_in(token, |app| {
                    // Several pictures end up side by side, like a drop.
                    for file in files.into_iter().filter(|file| file.is_file()) {
                        app.drop_file(file);
                    }
                }),
                Asked::Unlock => self.shelf.unlock_pins(),
                Asked::Unpin => self.shelf.remove_pins(),
                Asked::ShowLog => self.act(ShowLog),
                Asked::CopyLog => self.copy_log(),
                Asked::Quit => {
                    self.close(Leave::App);
                    if self.exit {
                        continue;
                    }
                    if self.shelf.busy() && matches!(self.now, Now::Home) {
                        let text = "Snipbara quits when your captures are saved";
                        self.tell(crate::icons::Icon::Timer, text, "", None);
                    } else {
                        // It says why.
                        self.come_back(token);
                    }
                }
            }
        }
        let percent = match &self.now {
            Now::Recovering(recovering) => Some(recovering.job.percent()),
            Now::Review(open) => open.export.as_ref().map(Job::percent),
            Now::Home
            | Now::Opening(_)
            | Now::Waiting(_)
            | Now::Selecting(_)
            | Now::Choosing(_)
            | Now::Counting(_)
            | Now::Shooting(_)
            | Now::Scrolling(_)
            | Now::Recording(_)
            | Now::Finishing(_) => None,
        };
        self.desktop.progress(percent);
        let state = linux::Tray {
            recording: matches!(self.now, Now::Recording(_)),
            past: self.may_show_past(),
            cut: matches!(self.now, Now::Home) && !self.pending.is_empty(),
            pinned: self.shelf.pinned(),
            area: self.settings.area.is_some(),
            last: self.settings.hindsight,
            keys: Watch::ALL.map(|watch| self.desktop.keys(watch)),
        };
        self.desktop.tell(state);
    }

    /// Someone opens a file or the sample with another start of Snipbara. That
    /// never ends a recording, and unlike a drop on the editor it never adds
    /// anything to what is open.
    fn let_in(&mut self, token: Option<String>, open: impl FnOnce(&mut Self)) {
        match &self.now {
            Now::Home | Now::Opening(_) => {
                self.window.show(token);
                open(self);
            }
            Now::Selecting(_) | Now::Review(_) => {
                self.come_back(token);
                self.notice = Notice::news("Close this capture before opening another");
                self.window.request_redraw();
            }
            Now::Waiting(_)
            | Now::Choosing(_)
            | Now::Counting(_)
            | Now::Shooting(_)
            | Now::Scrolling(_)
            | Now::Recovering(_)
            | Now::Recording(_)
            | Now::Finishing(_) => {
                linux::say(
                    "Snipbara is busy with a capture",
                    "Open this again when it is finished.",
                );
            }
        }
    }

    fn come_back(&mut self, token: Option<String>) {
        match &self.now {
            // The same as restoring it, and what the tray says a click does.
            Now::Recording(_) | Now::Scrolling(_) => self.stop(),
            // It would be in the picture, and it comes by itself.
            Now::Waiting(_)
            | Now::Choosing(_)
            | Now::Counting(_)
            | Now::Shooting(_)
            | Now::Finishing(_) => {}
            Now::Home if self.may_rest() => self.show_bar(),
            // The bar says how far it is, or the window comes in a moment.
            Now::Recovering(_) | Now::Opening(_) if self.may_rest() => {}
            Now::Home
            | Now::Opening(_)
            | Now::Selecting(_)
            | Now::Recovering(_)
            | Now::Review(_) => self.window.show(token),
        }
    }

    /// Someone asked for one or the other. That never ends a recording.
    fn start_with(&mut self, film: bool, token: Option<String>) {
        if self.records() {
            return;
        }
        self.plan(|p| p.film(film));
        self.capture_now(token);
    }

    /// Whether something else has to end first. It says so.
    fn records(&self) -> bool {
        let on = matches!(self.now, Now::Recording(_));
        if on {
            linux::say("Snipbara is recording", "Stop that first.");
        }
        on
    }

    /// The shortcut starts a capture and ends it.
    pub(super) fn capture_now(&mut self, token: Option<String>) {
        self.capture(Select, token);
    }

    fn capture(&mut self, start: Action, token: Option<String>) {
        if self.confirm_close.is_some() {
            return self.come_back(token);
        }
        match &self.now {
            Now::Recording(_) | Now::Scrolling(_) => self.stop(),
            Now::Home => self.act(start),
            Now::Review(_) => {
                self.close(Leave::Editor);
                if matches!(self.now, Now::Home) {
                    self.act(start);
                } else {
                    // Something would be lost, and it asks about that.
                    self.come_back(token);
                }
            }
            Now::Selecting(_) => self.come_back(token),
            // Like the end of a recording that has not begun.
            Now::Counting(_) => self.home(),
            Now::Opening(_)
            | Now::Waiting(_)
            | Now::Choosing(_)
            | Now::Shooting(_)
            | Now::Recovering(_)
            | Now::Finishing(_) => {}
        }
    }

    pub(super) fn copy_log(&mut self) {
        let copied = journal()
            .and_then(|path| Ok(snipbara_engine::journal::recent(&path)?))
            .and_then(|log| Ok(self.overwrite()?.set_text(log)?));
        match copied {
            Ok(()) => linux::say("Log copied", "Paste it into your bug report."),
            Err(e) => self.fail(e.context("Could not copy the log")),
        }
    }

    /// How to end a recording while the window is minimized.
    pub(super) fn way_to_stop(&self) -> String {
        match self.desktop.keys(Watch::Capture) {
            Some(keys) => format!("{keys} stops recording"),
            None if self.desktop.tray() => "The tray icon stops recording".into(),
            None => "Restore this window to stop".into(),
        }
    }
}
