//! The settings on Linux and Windows. Between captures they have the window to
//! themselves, and with something in the editor they lie over it.
use super::{view::Room, *};
use crate::{
    prefs::Switch,
    settings::Global,
    ui::settings::{Change, Page, Prefs},
};

#[cfg(target_os = "linux")]
use crate::linux::Watch;

/// The settings are open.
#[derive(Clone, Copy, Default)]
pub(super) struct Shown {
    page: Page,
    /// Someone has to confirm that every recent capture goes.
    #[cfg(not(windows))]
    asking: bool,
}

impl Shown {
    const fn at(page: Page) -> Self {
        Self {
            page,
            #[cfg(not(windows))]
            asking: false,
        }
    }
}

impl App {
    /// Open them, or bring them to the front.
    pub(super) fn open_prefs(&mut self, _token: Option<String>) {
        match &self.now {
            Now::Home | Now::Review(_) => {}
            Now::Opening(_)
            | Now::Waiting(_)
            | Now::Selecting(_)
            | Now::Choosing(_)
            | Now::Shooting(_)
            | Now::Recovering(_)
            | Now::Recording(_)
            | Now::Finishing(_) => return,
            #[cfg(target_os = "linux")]
            Now::Counting(_) | Now::Scrolling(_) => return,
        }
        if self.confirm_close.is_some() {
            return;
        }
        self.finish_typing();
        self.error = None;
        if self.prefs.is_none() {
            self.prefs = Some(Shown::default());
            self.controls.renew();
        }
        #[cfg(target_os = "linux")]
        if !self.window.in_sight() || _token.is_some() {
            self.window.show(_token);
        }
        self.fit_prefs();
    }

    /// The window is as large as they need, unless there is an editor in it.
    fn fit_prefs(&mut self) {
        #[cfg(target_os = "linux")]
        if self.window.away() {
            return;
        }
        if matches!(self.now, Now::Home)
            && let Some(room) = self.room()
        {
            self.fit(room, false);
            self.name_window();
        }
        self.window.request_redraw();
    }

    pub(super) fn close_prefs(&mut self) {
        if self.prefs.take().is_none() {
            return;
        }
        self.controls.renew();
        #[cfg(target_os = "linux")]
        if matches!(self.now, Now::Home) && self.may_rest() {
            // Without a tray nothing else leads back to Snipbara.
            if !self.desktop.tray() {
                self.floating.resting.get_or_insert(Rest::Asked);
            }
            return self.window.go_away();
        }
        self.fit_prefs();
    }

    pub(super) const fn prefs_room() -> Room {
        Room {
            size: Prefs::SIZE,
            least: None,
        }
    }

    /// Returns false if the key is none of theirs.
    pub(super) fn prefs_key(&mut self, key: KeyCode, repeat: bool, cmd: bool) -> bool {
        let Some(shown) = &mut self.prefs else {
            return false;
        };
        match key {
            KeyCode::Escape if self.error.take().is_some() => {}
            #[cfg(not(windows))]
            KeyCode::Escape if std::mem::take(&mut shown.asking) => {}
            KeyCode::Escape => self.close_prefs(),
            KeyCode::KeyW | KeyCode::Comma if cmd => self.close_prefs(),
            KeyCode::KeyQ if cmd => return false,
            KeyCode::Tab => self.controls.tab(self.modifiers.shift_key()),
            KeyCode::ArrowDown | KeyCode::ArrowUp => {
                let at = Page::ALL.iter().position(|page| *page == shown.page);
                let (at, last) = (at.unwrap_or(0), Page::ALL.len() - 1);
                let to = match key {
                    KeyCode::ArrowDown => (at + 1).min(last),
                    _ => at.saturating_sub(1),
                };
                *shown = Shown::at(Page::ALL[to]);
            }
            KeyCode::Space | KeyCode::Enter | KeyCode::NumpadEnter if !repeat => {
                if let Some(action) = self.controls.focus {
                    self.act(action);
                    // The next press changes it back.
                    self.controls.focus = Some(match action {
                        Action::Change(Change::Flip(switch, on)) => {
                            Action::Change(Change::Flip(switch, !on))
                        }
                        other => other,
                    });
                }
            }
            _ => {}
        }
        self.window.request_redraw();
        true
    }

    pub(super) fn change_setting(&mut self, change: Change) -> Result<()> {
        let Some(shown) = &mut self.prefs else {
            return Ok(());
        };
        match change {
            Change::Page(page) => *shown = Shown::at(page),
            #[cfg(target_os = "linux")]
            Change::Flip(Switch::Login, on) => crate::linux::entry::start_at_login(on)?,
            #[cfg(target_os = "linux")]
            Change::Flip(
                switch @ (Switch::Copy
                | Switch::Private
                | Switch::Hindsight
                | Switch::Loose
                | Switch::Tips
                | Switch::Adjust
                | Switch::Dress),
                on,
            ) => {
                self.remember(|s| switch.set(s, on));
            }
            #[cfg(windows)]
            Change::Flip(switch @ (Switch::Adjust | Switch::Dress), on) => {
                self.remember(|s| switch.set(s, on))
            }
            #[cfg(not(windows))]
            Change::Side(side) => self.remember(|s| s.side = side),
            #[cfg(not(windows))]
            Change::After(after) => self.remember(|s| s.after = after),
            Change::Size(size) => {
                self.remember(|s| s.size = size);
                self.resized(self.window.inner_size());
                self.fit_prefs();
                #[cfg(target_os = "linux")]
                {
                    self.floating.rest = None;
                }
            }
            Change::Rate(rate) => {
                self.rate = rate;
                self.remember(|s| s.rate = rate);
            }
            #[cfg(not(windows))]
            Change::Gif(gif) => self.remember(|s| s.gif = gif),
            #[cfg(not(windows))]
            Change::Folder => {
                let mut dialog = rfd::FileDialog::new().set_title("Save Captures In");
                if let Some(now) = self.save_folder(true).filter(|folder| folder.is_dir()) {
                    dialog = dialog.set_directory(now);
                }
                if let Some(folder) = self.over(dialog).pick_folder() {
                    self.remember(|s| s.folder = Some(folder));
                }
            }
            #[cfg(not(windows))]
            Change::UsualFolder => self.remember(|s| s.folder = None),
            #[cfg(target_os = "linux")]
            Change::Keys => self.desktop.change_keys(),
            #[cfg(not(windows))]
            Change::Empty => shown.asking = true,
            #[cfg(not(windows))]
            Change::Keep => shown.asking = false,
            #[cfg(not(windows))]
            Change::Emptied => {
                shown.asking = false;
                self.empty_past()?;
            }
            #[cfg(target_os = "linux")]
            Change::CopyLog => self.copy_log(),
            Change::Close => self.close_prefs(),
        }
        Ok(())
    }

    /// The keys that work in every app, and what for.
    fn global_keys(&self) -> Vec<(&'static str, String)> {
        #[cfg(target_os = "linux")]
        if wayland() {
            let line = |watch: Watch| {
                let keys = self.desktop.keys(watch);
                (watch.about(), keys.unwrap_or_else(|| "None".into()))
            };
            return self.watches().into_iter().map(line).collect();
        }
        let label = |g| self.settings.key(g).map(crate::settings::label);
        let all = [
            #[cfg(target_os = "linux")]
            ("New capture", label(Global::Capture)),
            ("Finish a recording", label(Global::Stop)),
            ("Mark a moment while recording", label(Global::Mark)),
        ];
        all.map(|(name, keys)| (name, keys.unwrap_or_else(|| "None".into())))
            .into()
    }

    /// Draw them, if they are open. Returns whether they are all there is.
    pub(super) fn draw_prefs(&mut self) -> bool {
        let Some(shown) = self.prefs else {
            return false;
        };
        let alone = matches!(self.now, Now::Home);
        let keys = self.global_keys();
        #[cfg(not(windows))]
        let folder = self.folder_words();
        let view = Prefs {
            page: shown.page,
            values: &self.settings,
            keys: &keys,
            #[cfg(target_os = "linux")]
            desktop_keys: self.desktop.may_change_keys(),
            #[cfg(not(windows))]
            folder: &folder,
            #[cfg(not(windows))]
            kept: self.kept_so_far(),
            #[cfg(not(windows))]
            asking: shown.asking,
            alone,
        };
        self.controls.settings(&mut self.canvas, &view);
        alone
    }

    /// Where Save puts captures, as short as someone would write it.
    #[cfg(not(windows))]
    fn folder_words(&self) -> String {
        let home = std::env::home_dir();
        let short = |path: PathBuf| match home.as_ref().and_then(|h| path.strip_prefix(h).ok()) {
            Some(rest) if rest.as_os_str().is_empty() => "Your home folder".into(),
            Some(rest) => rest.display().to_string(),
            None => path.display().to_string(),
        };
        let [still, film] = [true, false].map(|still| self.save_folder(still).map(short));
        match (still, film) {
            (Some(still), Some(film)) if still != film => format!("{still} and {film}"),
            (Some(one), _) | (None, Some(one)) => one,
            (None, None) => String::new(),
        }
    }
}
