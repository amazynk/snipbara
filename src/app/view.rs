use super::{limits::Limits, *};
use crate::theme::Theme;
use winit::window::{Icon, WindowAttributes};
#[cfg(not(target_os = "macos"))]
use {crate::settings::Global, winit::window::WindowLevel};

/// The size of the window, in points of the interface.
#[derive(Clone, Copy)]
pub(super) struct Room {
    pub size: (f64, f64),
    /// How small someone can make it. Without this nobody can resize it.
    pub least: Option<(f64, f64)>,
}

/// The editor needs this much for its toolbar and the tools.
const LEAST: Option<(f64, f64)> = Some((880., 480.));
const EDITOR: Room = Room {
    size: (1080., 740.),
    least: LEAST,
};

/// Before there is anything in the window.
pub(super) fn first_size() -> (f64, f64) {
    cfg_select! {
        target_os = "macos" => EDITOR.size,
        _ => crate::ui::Home::size(false),
    }
}

/// The same for the first window and every one after it.
#[cfg(not(target_os = "macos"))]
pub(super) fn smallest(screens: impl IntoIterator<Item = MonitorHandle>) -> Option<MonitorHandle> {
    let high = |m: &MonitorHandle| m.size().to_logical::<u32>(m.scale_factor()).height;
    screens.into_iter().min_by_key(high)
}

pub(super) fn whole(screen: &MonitorHandle) -> LogicalSize<f64> {
    screen.size().to_logical(screen.scale_factor())
}

/// Leave room for the panel and the menu bar, and with a large capture for
/// something of the screen around its editor.
pub(super) fn within(
    wanted: LogicalSize<f64>,
    least: LogicalSize<f64>,
    screen: Option<LogicalSize<f64>>,
) -> LogicalSize<f64> {
    let Some(all) = screen else {
        return wanted;
    };
    let most = |all: f64, rim: f64, usual: f64| (all * 0.88).max(usual).min(all - rim);
    let wide = wanted.width.min(most(all.width, 48., EDITOR.size.0));
    let high = wanted.height.min(most(all.height, 110., EDITOR.size.1));
    LogicalSize::new(wide.max(least.width), high.max(least.height))
}

pub(super) fn attributes(
    size: Option<LogicalSize<f64>>,
    _token: Option<String>,
) -> Result<WindowAttributes> {
    let (rgba, w, h) = draw::logo();
    let mut attributes = Window::default_attributes()
        .with_title("Snipbara")
        .with_visible(false)
        .with_resizable(false)
        .with_window_icon(Some(Icon::from_rgba(rgba, w, h)?));
    if let Some(size) = size {
        attributes = attributes.with_inner_size(size);
    }
    cfg_select! {
        target_os = "macos" => {
            use winit::platform::macos::WindowAttributesExtMacOS;
            // Our toolbar takes the place of the title bar.
            attributes = attributes
                .with_titlebar_transparent(true)
                .with_title_hidden(true)
                .with_fullsize_content_view(true);
        }
        target_os = "linux" => {
            use winit::{
                platform::{
                    startup_notify::WindowAttributesExtStartupNotify,
                    wayland::WindowAttributesExtWayland,
                },
                window::ActivationToken,
            };
            // The desktop finds the icon and the shortcut by this name.
            attributes = attributes.with_name(crate::linux::ID, "snipbara");
            if let Some(token) = _token {
                attributes = attributes.with_activation_token(ActivationToken::from_raw(token));
            }
        }
        _ => {}
    }
    Ok(attributes)
}

impl App {
    /// Nothing while Snipbara waits in the tray.
    pub fn pane(&self) -> Option<&Window> {
        cfg_select! {
            target_os = "macos" => Some(&self.window),
            _ => self.window.get(),
        }
    }

    /// Keep a dialog in front of the window.
    pub(super) fn over(&self, dialog: rfd::FileDialog) -> rfd::FileDialog {
        match self.pane() {
            Some(window) => dialog.set_parent(window),
            None => dialog,
        }
    }

    /// Get the window, the bar and the menus ready for what goes on now.
    pub(super) fn arrange(&mut self) {
        let stage = self.now.stage();
        let before = std::mem::replace(&mut self.arranged, stage);
        self.sync_shortcuts(false);
        #[cfg(target_os = "macos")]
        if stage != Stage::Home {
            self.desk_leaves_home();
        }
        #[cfg(target_os = "macos")]
        if stage != Stage::Recording {
            self.menus.recording(None, false, false);
        }
        #[cfg(target_os = "macos")]
        if self.offered().is_some_and(|offer| !offer.holds(stage)) {
            self.clear_news();
        }
        self.notice = Notice::Nothing;
        self.error = None;
        self.controls.renew();
        self.window.set_cursor(CursorIcon::Default);
        if stage != before {
            note!("{before:?}, now {stage:?}");
        }
        #[cfg(target_os = "linux")]
        if self.window.away() || self.overlaid() {
            return;
        }
        #[cfg(not(target_os = "macos"))]
        self.name_window();
        // Captures leave our windows out, so nobody should see one there
        // either while its editor waits.
        #[cfg(target_os = "macos")]
        {
            let gone = self.vanished();
            crate::macos::chrome::vanish(&self.window, gone);
            if gone {
                self.window.request_redraw();
                return;
            }
        }
        #[cfg(target_os = "macos")]
        if !self.windowed_stage() {
            // The bar shows everything else.
            if self.window.is_visible() != Some(false) {
                (self.desk.leaving, self.occluded) = (true, true);
                (self.wake)();
            }
            self.window.request_redraw();
            return;
        }
        let Some(room) = self.room() else {
            self.window.request_redraw();
            return;
        };
        // The picture of a page needs more room than its first part had.
        let page = self.now.editor().is_some_and(|ed| ed.document);
        let keep = match before {
            // Someone works in it and may have made it this large.
            Stage::Review => stage == Stage::Review,
            Stage::Shooting => stage == Stage::Review && !page,
            _ => false,
        };
        // Later it comes back where someone left it.
        #[cfg(target_os = "macos")]
        let middle = self.desk.placed.then(|| self.window_middle()).flatten();
        #[cfg(target_os = "macos")]
        if self.window.is_visible() == Some(false) {
            crate::macos::chrome::come_here(&self.window);
        }
        // The first screen stays as someone made it, unless it needs more.
        #[cfg(not(target_os = "macos"))]
        let room = match room.least {
            Some((w, h)) if (before, stage) == (Stage::Home, Stage::Home) => {
                let now = self.window.inner_size().to_logical::<f64>(self.density());
                let size = (now.width.max(w), now.height.max(h));
                Room { size, ..room }
            }
            _ => room,
        };
        self.fit(room, keep);
        #[cfg(target_os = "macos")]
        if let Some(middle) = middle {
            self.place_window(Some(middle));
        }
        #[cfg(target_os = "macos")]
        if std::mem::take(&mut self.desk.leaving) {
            // It stayed for this, maybe behind the windows of other apps.
            self.reveal_window(true);
        } else if self.window.is_visible() == Some(false) {
            if !std::mem::replace(&mut self.desk.placed, true) {
                self.place_window(None);
            }
            self.reveal_window(true);
        }
        self.window.request_redraw();
    }

    /// What the taskbar says, and whether the window stays on top.
    #[cfg(not(target_os = "macos"))]
    pub(super) fn name_window(&self) {
        self.window
            .set_window_level(if matches!(self.now, Now::Recording(_)) {
                WindowLevel::AlwaysOnTop
            } else {
                WindowLevel::Normal
            });
        self.window.set_title(match &self.now {
            Now::Recording(live) if live.feedback.active().is_some() => {
                "Snipbara — Mark this frame"
            }
            Now::Recording(live) if live.shot.hides_window() => "Snipbara — Restore to stop",
            Now::Recording(_) => "Snipbara — Recording",
            Now::Choosing(_) => "Snipbara — Choose what to capture",
            Now::Home if self.prefs.is_some() => "Snipbara — Settings",
            _ => "Snipbara",
        });
    }

    /// Get out of the picture.
    #[cfg_attr(
        target_os = "macos",
        expect(clippy::disallowed_methods, reason = "`unminimize` undoes it")
    )]
    pub(super) fn minimize(&mut self) {
        cfg_select! {
            target_os = "macos" => self.window.set_minimized(true),
            _ => self.window.minimize(),
        }
    }

    /// Be there again after a capture.
    #[cfg_attr(
        target_os = "macos",
        expect(clippy::disallowed_methods, reason = "This always works on a Mac")
    )]
    pub(super) fn unminimize(&mut self) {
        cfg_select! {
            target_os = "macos" => self.window.set_minimized(false),
            _ => self.window.unminimize(),
        }
    }

    /// Hide the window once nothing else is about to use it. macOS hides an
    /// app a moment later, so it would take away what came in the meantime.
    #[cfg(target_os = "macos")]
    pub(super) fn settle_window(&mut self) {
        if self.desk.leaving && !matches!(self.now, Now::Opening(_)) {
            self.desk.leaving = false;
            crate::macos::chrome::go_away(&self.window);
            crate::macos::step_back(false);
        }
    }

    /// Whether the main window has something to show. Everything around a
    /// capture is on the bar.
    #[cfg(target_os = "macos")]
    pub(super) fn windowed_stage(&self) -> bool {
        match &self.now {
            Now::Selecting(_) | Now::Review(_) => true,
            Now::Home
            | Now::Opening(_)
            | Now::Waiting(_)
            | Now::Picking(_)
            | Now::Counting(_)
            | Now::Shooting(_)
            | Now::Scrolling(_)
            | Now::Recovering(_)
            | Now::Asking(_)
            | Now::Recording(_)
            | Now::Finishing(_) => false,
        }
    }

    /// How much larger than usual our text and controls are. Nothing gets so
    /// large that a part of it leaves the screen.
    pub fn enlarged(&self) -> f64 {
        let size = f64::from(self.settings.size) / 100.;
        #[cfg(target_os = "macos")]
        let size = size.min(crate::macos::bar::largest());
        #[cfg(target_os = "linux")]
        let size = size.min(self.floating.largest().max(1.));
        size
    }

    /// Physical pixels in a point of the interface.
    pub fn density(&self) -> f64 {
        self.window.scale_factor() * self.enlarged()
    }

    /// The editor is as large as someone made it, or as the capture needs.
    fn editor_room(&self) -> Room {
        let size = match (self.settings.editor, &self.now) {
            (Some((w, h)), _) => (f64::from(w), f64::from(h)),
            (None, Now::Review(open)) => {
                let (w, h) = open.editor.comfortable(self.coming_density() as f32);
                let (least_w, least_h) = EDITOR.size;
                (f64::from(w).max(least_w), f64::from(h).max(least_h))
            }
            (None, _) => EDITOR.size,
        };
        Room { size, ..EDITOR }
    }

    /// Someone resized the editor, so it stays like that from now on.
    pub(super) fn keep_size(&mut self) {
        let size = self.window.inner_size().to_logical::<f64>(self.density());
        let Some(asked) = self.asked_size.take() else {
            return;
        };
        let same = |a: f64, b: f64| (a - b).abs() < 2.;
        let full = self.window.fullscreen().is_some() || self.window.is_maximized();
        if full || same(size.width, asked.width) && same(size.height, asked.height) {
            return;
        }
        self.remember(|s| s.editor = Some((size.width as u16, size.height as u16)));
    }

    /// The same as `density`, also before there is a window.
    fn coming_density(&self) -> f64 {
        #[cfg(target_os = "linux")]
        if self.window.away()
            && let Some((_, pixels)) = self.floating.smallest()
        {
            return pixels * self.enlarged();
        }
        self.density()
    }

    #[cfg(target_os = "macos")]
    fn room(&self) -> Option<Room> {
        self.windowed_stage().then(|| self.editor_room())
    }

    /// Some stages keep the one from before.
    #[cfg(not(target_os = "macos"))]
    pub(super) fn room(&self) -> Option<Room> {
        let bar = |w| Room {
            size: (w, 60.),
            least: None,
        };
        Some(match &self.now {
            Now::Selecting(_) | Now::Review(_) => self.editor_room(),
            Now::Home if self.prefs.is_some() => Self::prefs_room(),
            Now::Home => {
                let pending = !self.pending.is_empty();
                Room {
                    size: crate::ui::Home::size(pending),
                    least: Some(crate::ui::Home::least(pending)),
                }
            }
            Now::Recording(live) if live.feedback.active().is_some() => Room {
                size: (1000., 700.),
                least: LEAST,
            },
            Now::Recording(live) if live.shot.audio.enabled() => bar(446.),
            Now::Recording(_) => bar(364.),
            Now::Finishing(_) | Now::Recovering(_) => bar(404.),
            Now::Opening(_) | Now::Waiting(_) | Now::Choosing(_) | Now::Shooting(_) => return None,
            #[cfg(target_os = "linux")]
            Now::Counting(_) | Now::Scrolling(_) => return None,
        })
    }

    pub(super) fn fit(&mut self, room: Room, keep: bool) {
        if self.window.fullscreen().is_some() {
            if room.least.is_none() || self.arranged == Stage::Home {
                self.window.set_fullscreen(None);
            }
            let now = self.window.inner_size();
            let density = self.density() as f32;
            self.canvas.resize(now.width, now.height, density);
            return;
        }
        let size = self.enlarged();
        let scaled = |(w, h): (f64, f64)| LogicalSize::new(w * size, h * size);
        let mut wanted = scaled(room.size);
        let least = room.least.map(scaled);
        let limits = least.map_or(Limits::Exactly(wanted), Limits::AtLeast);
        cfg_select! {
            target_os = "macos" => limits.apply(&*self.window),
            _ => self.window.limit(limits),
        }
        if keep {
            return;
        }
        let screen = self.window.current_monitor();
        // On Wayland nobody says where a new window is.
        #[cfg(not(target_os = "macos"))]
        let screen = screen.or_else(|| smallest(self.window.screens()));
        let screen = screen.as_ref().map(whole);
        #[cfg(target_os = "linux")]
        let screen = self.floating.room().or(screen);
        if let Some(least) = least {
            wanted = within(wanted, least, screen);
        }
        let now = self
            .window
            .request_inner_size(wanted)
            .unwrap_or_else(|| self.window.inner_size());
        self.canvas
            .resize(now.width, now.height, self.density() as f32);
        // Without a new size yet it comes with an event.
        let given = now.to_logical(self.density());
        let near = |a: f64, b: f64| (a - b).abs() < 2.;
        let there = near(given.width, wanted.width / size) || cfg!(target_os = "macos");
        self.asked_size = least.is_some().then_some(if there {
            given
        } else {
            LogicalSize::new(wanted.width / size, wanted.height / size)
        });
    }

    /// Show everything at a new size right away.
    #[cfg(target_os = "macos")]
    pub(super) fn enlarge(&mut self) {
        if let Some(room) = self.room() {
            self.fit(room, false);
        }
        self.controls.renew();
        self.window.request_redraw();
    }

    /// Menus stay usable from the menu bar while every window is hidden.
    #[cfg(target_os = "macos")]
    pub(super) fn sync_menus(&mut self) {
        if let Now::Recording(live) = &self.now {
            let time = live.clock.elapsed().map(|t| t.as_secs_f64());
            let time = time.map(crate::ui::stamp);
            let (paused, offline) = (live.clock.paused(), live.offline.enabled());
            self.menus.recording(time.as_deref(), paused, offline);
        }
        let home = matches!(self.now, Now::Home);
        let open = self.now.open();
        let ed = open.map(|open| &open.editor);
        let film = ed.is_some_and(|ed| ed.fps > 0);
        let session = open.map(|open| &open.feedback.session);
        let noting = open.is_some_and(|open| open.feedback.panel().is_some());
        let draft = self.now.feedback().and_then(Feedback::active);
        let tool = self.inspecting();
        let typing = ed.is_some_and(|ed| ed.typing.is_some()) || draft.is_some() || tool;
        let fresh = self.may_capture();
        // For other apps, once the last file is finished.
        let ready = open.is_some_and(|open| open.export.is_none() && !open.editor.dragging());
        let noted = || {
            let session = session.filter(|s| !s.busy() && !s.failed());
            let mut marks = session.into_iter().flat_map(|s| s.marks());
            marks.any(|m| ed.is_some_and(|ed| m.visible(&ed.edit)))
        };
        // Its pictures come from the original, and that has to be one of ours.
        let taken = || session.is_some_and(|s| s.ready() && !s.busy() && !s.failed());
        let enabled = |a| match a {
            CloseWindow | Leave | ShowLog | Browse(_) => true,
            Select | Start(..) | Open | Inspect(crate::analysis::Command::Quick) => fresh,
            SameArea => fresh && self.settings.area.is_some(),
            KeepLast => fresh,
            Captures | Recent(_) => fresh && self.has_recents(),
            _ => {
                self.confirm_close.is_none()
                    && (!noting || a == Undo)
                    && (!tool || matches!(a, Inspect(_) | Copy))
                    && match a {
                        ShowFile => open.is_some_and(|open| open.saved_file.is_some()),
                        Recover => home && !self.pending.is_empty(),
                        Inspect(cmd) => self.tool_enabled(cmd),
                        Demo | Welcome => home,
                        Inspector(Some(crate::ui::Tab::Sound)) => film,
                        Fit(crate::editor::shape::Fit::Turn(_)) => ed.is_some() && !film,
                        Inspector(_) | Choose | Draw(_) | Fit(_) => ed.is_some(),
                        Cut | Faster | ZoomIn => film,
                        Duplicate | Restack(_) => ed.is_some_and(|ed| ed.selected.is_some()),
                        Erase => {
                            ed.is_some_and(|ed| ed.selected.is_some() || ed.picked().is_some())
                        }
                        Paste => home || self.may_add(),
                        AddPicture => self.may_add(),
                        SaveProject => self.may_pack(),
                        ShareReview | CopyReview => ready && film && taken(),
                        SaveGuide | CopyGuide => ready && noted(),
                        Copy | Save | SaveNow | Share | Format(_) => ready,
                        PinPicture => ready && !film,
                        ExportTracks => {
                            ready && ed.is_some_and(|ed| ed.edit.audio.audible(ed.tracks))
                        }
                        Undo => {
                            draft.is_some_and(Draft::has_ink)
                                || !noting && self.now.editor().is_some_and(Editor::can_undo)
                        }
                        Redo => self.now.editor().is_some_and(Editor::can_redo),
                        _ => false,
                    }
            }
        };
        let chosen = |a| {
            ed.is_some_and(|ed| match a {
                Inspector(None) => ed.inspector,
                Inspector(Some(tab)) => ed.inspector && tab == self.tab,
                Choose => ed.tool == Tool::Select,
                Draw(kind) => ed.tool == Tool::Mark(kind),
                Fit(crate::editor::shape::Fit::Open) => ed.tool == Tool::Shape,
                _ => false,
            })
        };
        self.menus.update(|a| (enabled(a), chosen(a)), typing);
    }

    pub fn draw(&mut self) {
        #[cfg(target_os = "macos")]
        {
            self.sync_menus();
            if self.vanished() {
                // The last picture of the editor stays in the window.
                return;
            }
        }
        if self.occluded || self.pane().is_none() {
            return;
        }
        // It is about to go, or behind what someone looks at.
        #[cfg(target_os = "linux")]
        let still = match &self.now {
            Now::Waiting(waiting) => waiting.brief().is_some(),
            Now::Shooting(job) => job.with.hides_window(),
            Now::Counting(_) | Now::Scrolling(_) => true,
            _ => self.overlaid(),
        };
        #[cfg(target_os = "linux")]
        if still {
            return;
        }
        #[cfg(target_os = "linux")]
        let way_to_stop = self.way_to_stop();
        #[cfg(target_os = "macos")]
        let folder = self
            .now
            .open()
            .filter(|open| open.editor.tool == Tool::Format)
            .and_then(|_| self.save_folder(true))
            .and_then(|f| Some(f.file_name()?.to_string_lossy().into_owned()))
            .unwrap_or_default();
        if let Now::Review(open) = &mut self.now {
            if open.feedback.panel().is_none() {
                open.paint(&mut self.canvas);
            }
            open.editor.playing = open.playing.is_some();
            #[cfg(not(windows))]
            {
                open.editor.inspecting = open.panel.is_some();
            }
        }
        self.sync_input_method();
        let face = self.draw_face();
        let weight = self.weigh();
        #[cfg(target_os = "linux")]
        let past = self.may_show_past();
        self.dress();
        #[cfg(target_os = "macos")]
        let latest: Vec<_> = self.latest.iter().map(|kept| &*kept.title).collect();
        #[cfg(not(target_os = "macos"))]
        let choice = if let Now::Choosing(choosing) = &mut self.now {
            let (w, h) = self.canvas.size();
            choosing.chooser.fit((w.into(), h.into()));
            true
        } else {
            false
        };
        #[cfg(not(target_os = "macos"))]
        let (items, hint) = match &self.now {
            Now::Choosing(choosing) if choice => self.choice(choosing),
            _ => (vec![], vec![]),
        };
        #[cfg(not(target_os = "macos"))]
        let one = self.window.picture();
        if let Now::Review(open) = &mut self.now {
            open.even_out();
        }
        let ui = &mut self.controls;
        let c = &mut self.canvas;
        c.heard = self.reader.active().then(Vec::new);
        ui.begin(c);
        match &self.now {
            #[cfg(not(target_os = "macos"))]
            Now::Choosing(choosing) => {
                let area = choosing.area();
                let choice = crate::ui::Choice {
                    chooser: &choosing.chooser,
                    aim: self.settings.plan.aim,
                    film: self.settings.plan.film,
                    #[cfg(target_os = "linux")]
                    hides: false,
                    size: area.map(|a| (a.w, a.h)),
                    frame: &choosing.frame,
                    items: &items,
                    hint: &hint,
                    #[cfg(target_os = "linux")]
                    newest: None,
                    step: self.beat.step(Instant::now(), one),
                };
                if ui.desk(c, &choice) {
                    self.window.request_redraw();
                } else {
                    self.beat.rest();
                }
            }
            Now::Selecting(selecting) => {
                let shot = &selecting.shot;
                let area = crate::ui::Selection {
                    editor: &selecting.editor,
                    sample: shot.sample(),
                    audio: shot.audio,
                    #[cfg(target_os = "linux")]
                    way_to_stop: &way_to_stop,
                    #[cfg(target_os = "macos")]
                    camera: shot.film,
                };
                ui.selection(c, &area);
                #[cfg(not(windows))]
                if self.reading.is_some() {
                    ui.reading(c);
                }
            }
            Now::Review(open) if let Some(panel) = open.feedback.panel() => {
                let session = &open.feedback.session;
                ui.marks(c, panel, &open.editor, session.busy(), session.failed());
            }
            Now::Review(open) => {
                let poster = open.clip().map(Clip::poster);
                // An earlier picture can be in its place.
                let shown = open.shown.as_ref().map(markup::Shown::frame);
                let shown = shown.or(poster);
                let poster = if open.editor.fps == 0 { shown } else { poster };
                let session = &open.feedback.session;
                let view = Review {
                    #[cfg(not(windows))]
                    panel: open.panel.as_ref(),
                    #[cfg(target_os = "macos")]
                    waiting: open.waiting.is_some(),
                    editor: &open.editor,
                    title: &open.title,
                    tab: self.tab,
                    looks: &self.settings.looks,
                    dress: self.settings.dressed.then_some(&self.settings.dress),
                    even: open.even.as_ref().and_then(|even| even.found),
                    copied: self.notice == Notice::Copied,
                    #[cfg(target_os = "macos")]
                    folder: &folder,
                    #[cfg(target_os = "macos")]
                    latest: &latest,
                    page: shown.filter(|_| open.editor.document),
                    poster,
                    playing: open.playing.is_some(),
                    following: open.following.as_ref().map(Job::percent),
                    face,
                    listening: open.captions.as_ref().map(Job::percent),
                    pausing: open.lulls.as_ref().map(Job::percent),
                    busy: open.busy(),
                    // An error comes up in the same place.
                    message: if self.error.is_some() {
                        ""
                    } else {
                        self.notice.text()
                    },
                    weight,
                    #[cfg(target_os = "macos")]
                    // The File menu keeps the command after this message.
                    saved_file: open.saved_file.is_some()
                        && matches!(self.notice, Notice::Saved(_)),
                    #[cfg(target_os = "macos")]
                    finishing: poster.is_none(),
                    notes: session.marks(),
                    noting: session.noting(),
                    waves: &open.waves,
                    unsaved_notes: session.trouble(),
                    can_note: session.ready(),
                };
                ui.review(c, &view);
            }
            // The bar shows everything else.
            #[cfg(target_os = "macos")]
            Now::Home
            | Now::Opening(_)
            | Now::Waiting(_)
            | Now::Picking(_)
            | Now::Counting(_)
            | Now::Shooting(_)
            | Now::Scrolling(_)
            | Now::Recovering(_)
            | Now::Asking(_)
            | Now::Recording(_)
            | Now::Finishing(_) => {}
            #[cfg(not(target_os = "macos"))]
            Now::Home => {
                let home = crate::ui::Home {
                    #[cfg(target_os = "linux")]
                    asks: wayland() && self.settings.screen.is_none(),
                    #[cfg(not(target_os = "linux"))]
                    asks: false,
                    pending: &self.pending,
                    #[cfg(target_os = "linux")]
                    past,
                };
                ui.home(c, &home);
            }
            #[cfg(target_os = "linux")]
            Now::Counting(_) | Now::Scrolling(_) => {}
            #[cfg(not(target_os = "macos"))]
            Now::Opening(_) | Now::Waiting(_) => ui.status(c, "Opening capture…", true),
            #[cfg(not(target_os = "macos"))]
            Now::Shooting(_) => ui.status(c, "Preparing screenshot…", false),
            #[cfg(not(target_os = "macos"))]
            Now::Recovering(Recovering { job, again, .. }) => {
                let message = match job.percent() {
                    _ if !job.wanted() => "Cancelling recovery…".into(),
                    0 | 100 if *again => "Opening recording…".into(),
                    0 => "Checking recording…".into(),
                    100 => "Preparing timeline…".into(),
                    p if *again => format!("Opening recording   {p}%"),
                    p => format!("Recovering recording   {p}%"),
                };
                ui.status(c, &message, job.wanted());
            }
            #[cfg(not(target_os = "macos"))]
            Now::Recording(live) if let Some(draft) = live.feedback.active() => {
                let number = live.feedback.session.marks().len() + 1;
                let time = draft.mark.tick as f64 / f64::from(live.shot.rate.fps());
                ui.annotate(c, draft, number, &crate::ui::stamp(time));
            }
            #[cfg(not(target_os = "macos"))]
            Now::Recording(live) => {
                let session = &live.feedback.session;
                let bar = crate::ui::RecordingBar {
                    elapsed: live.clock.elapsed().map(|t| t.as_secs_f64()),
                    paused: live.clock.paused(),
                    over: live.over.is_some(),
                    shortcut: self.shortcuts.label(Global::Stop),
                    mark_shortcut: self.shortcuts.label(Global::Mark),
                    audio: live.shot.audio,
                    offline: live.offline,
                    levels: live.levels,
                    sample: live.shot.sample(),
                    mark_count: session.marks().len(),
                    can_mark: session.can_add(),
                    retry_mark: session.failed(),
                };
                ui.recording(c, bar);
            }
            #[cfg(not(target_os = "macos"))]
            Now::Finishing(_) => ui.status(c, "Finishing clip…", false),
        }
        #[cfg(not(target_os = "macos"))]
        self.draw_prefs();
        let (c, ui) = (&mut self.canvas, &mut self.controls);
        if let Some(msg) = &self.error {
            ui.error(c, msg);
        }
        if self.confirm_close.is_some() {
            let open = self.now.open();
            let about = |ask: fn(&Open) -> bool| open.is_some_and(ask);
            ui.confirm(
                c,
                open.is_none(),
                about(|open| open.feedback.session.unsaved(&open.editor.edit)),
                about(|open| open.feedback.session.restoring()),
                about(Open::kept),
            );
        }
        ui.finish(c);
        cfg_select! {
            target_os = "macos" => c.present(&self.window),
            _ => {
                if let Some(window) = self.window.get() {
                    c.present(window);
                }
            }
        }
        if c.tidy() {
            self.window.request_redraw();
        }
        self.read_out();
    }

    /// Follow the system's colors and keep the window's buttons in line with
    /// the toolbar.
    fn dress(&mut self) {
        #[cfg(not(target_os = "linux"))]
        let dark = self.window.theme() == Some(winit::window::Theme::Dark);
        #[cfg(target_os = "macos")]
        {
            self.canvas.theme = Theme::new(dark, crate::macos::chrome::contrast());
            let full = self.window.fullscreen().is_some();
            if !full {
                let tall = f64::from(crate::ui::TOP) * self.enlarged();
                crate::macos::chrome::settle(&self.window, tall);
            }
            // The window's own buttons keep their size.
            let buttons = 88. / self.enlarged() as f32;
            self.controls.lead = if full { 14. } else { buttons };
        }
        #[cfg(target_os = "linux")]
        {
            // The window library doesn't know it on Wayland.
            let taste = crate::linux::taste::now();
            let theme = match taste.dark {
                true => winit::window::Theme::Dark,
                false => winit::window::Theme::Light,
            };
            if self.window.theme() != Some(theme) {
                // It draws the frame where the desktop doesn't.
                self.window.set_theme(theme);
            }
            self.canvas.theme = Theme::new(taste.dark, taste.contrast);
            self.controls.lead = 14.;
        }
        #[cfg(windows)]
        {
            self.canvas.theme = Theme::new(dark, false);
            self.controls.lead = 14.;
        }
    }

    /// The tip under the pointer appears after a moment.
    pub(super) fn tip_patience(&self) -> Option<Duration> {
        let due = self.controls.tip_due()?;
        let left = due.saturating_duration_since(Instant::now());
        if left.is_zero() && !self.occluded {
            self.window.request_redraw();
            return None;
        }
        Some(left.max(Duration::from_millis(1)))
    }
}

/// Every capture opened in a small window, so a whole screen was hard to see.
#[test]
fn the_editor_gets_the_room_that_a_capture_needs() {
    let size = |w, h| LogicalSize::new(w, h);
    let least = size(880., 480.);
    let fit = |w, h, screen| within(size(w, h), least, Some(screen));
    let desk = size(2560., 1440.);
    assert_eq!(fit(1300., 900., desk), size(1300., 900.));
    // Something of the screen stays visible around a large one.
    let whole = fit(2600., 1600., desk);
    assert!(whole.width < 2300. && whole.height < 1300.);
    // On a small screen it still gets its usual size, if that fits.
    let laptop = fit(1600., 1200., size(1280., 800.));
    assert_eq!(laptop, size(1126.4, 690.));
    assert_eq!(fit(1080., 740., size(800., 560.)), least);
}
