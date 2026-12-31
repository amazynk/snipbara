use super::*;
#[cfg(target_os = "linux")]
use crate::linux::Watch;
use crate::settings::{Global, Settings, Shortcuts};
#[cfg(target_os = "macos")]
use crate::{
    macos::{
        grant::{self, Need},
        keys,
        settings::{Change, Facts, Panel, Permission, Place},
        welcome::{Press, Step, Welcome},
    },
    prefs::Switch,
    settings::{free, label, risky},
};

/// Returns why it didn't work.
#[cfg(target_os = "macos")]
fn open_at_login(on: bool) -> Option<String> {
    use crate::macos::login::{self, Login};
    match login::set(on) {
        Err(e) => Some(e.to_string()),
        Ok(()) if on && login::state() == Login::Blocked => {
            Some("Allow it in System Settings under General → Login Items.".into())
        }
        Ok(()) => None,
    }
}

impl App {
    /// The commands whose global shortcut applies right now.
    fn wanted(&self) -> Vec<Global> {
        #[cfg(target_os = "macos")]
        if self.settings_window.as_ref().is_some_and(Panel::listening) {
            return vec![];
        }
        if wayland() {
            return vec![];
        }
        match &self.now {
            #[cfg(target_os = "macos")]
            Now::Home | Now::Review(_) => {
                let mut all = vec![Global::Capture, Global::Text, Global::Again];
                // Other apps can have these keys until then.
                all.extend(self.settings.hindsight.then_some(Global::Last));
                all
            }
            #[cfg(target_os = "macos")]
            Now::Counting(_) | Now::Asking(_) => vec![Global::Stop],
            #[cfg(not(windows))]
            Now::Scrolling(_) => vec![Global::Stop],
            #[cfg(target_os = "macos")]
            Now::Picking(_) => vec![],
            #[cfg(target_os = "linux")]
            Now::Home | Now::Review(_) => vec![Global::Capture],
            #[cfg(windows)]
            Now::Home | Now::Review(_) => vec![],
            Now::Recording(_) => vec![Global::Stop, Global::Mark],
            #[cfg(not(target_os = "macos"))]
            Now::Choosing(_) => vec![],
            #[cfg(target_os = "linux")]
            Now::Counting(_) => vec![],
            Now::Opening(_)
            | Now::Waiting(_)
            | Now::Selecting(_)
            | Now::Shooting(_)
            | Now::Recovering(_)
            | Now::Finishing(_) => vec![],
        }
    }

    /// Leave working shortcuts alone. Installing one again while its keys are
    /// down would lose the moment they are released.
    pub(super) fn sync_shortcuts(&mut self, changed: bool) {
        #[cfg(target_os = "linux")]
        self.desktop.watch(self.watches());
        let wanted = self.wanted();
        if changed || wanted != self.shortcuts.wanted {
            self.shortcuts = Shortcuts::default();
            self.shortcuts = Shortcuts::install(&self.settings, wanted);
            #[cfg(target_os = "macos")]
            self.menus.shortcuts(|global| self.settings.key(global));
            self.window.request_redraw();
        }
    }

    /// What the desktop has to watch for.
    #[cfg(target_os = "linux")]
    pub(super) fn watches(&self) -> Vec<Watch> {
        let used = |watch: &Watch| match watch {
            Watch::Capture | Watch::Mark | Watch::Text | Watch::Again => true,
            Watch::Last => self.settings.hindsight,
        };
        Watch::ALL.into_iter().filter(used).collect()
    }

    /// Remember a choice made elsewhere in the app. Losing one is harmless.
    pub(super) fn remember(&mut self, change: impl FnOnce(&mut Settings)) {
        let before = self.settings.clone();
        change(&mut self.settings);
        #[cfg(target_os = "macos")]
        crate::speech::prefer_whisper(self.settings.whisper);
        if self.settings != before
            && let Err(e) = self.settings.save()
        {
            note!("{e:#}");
        }
    }

    pub(super) fn global(&self, id: u32, pressed: bool) -> Option<Action> {
        match self.shortcuts.find(id)? {
            _ if !pressed => None,
            Global::Mark => Some(Mark),
            Global::Stop => Some(Stop),
            #[cfg(target_os = "macos")]
            Global::Text => Some(Inspect(crate::analysis::Command::Quick)),
            #[cfg(not(target_os = "macos"))]
            Global::Text => None,
            #[cfg(target_os = "macos")]
            Global::Again => Some(SameArea),
            #[cfg(target_os = "macos")]
            Global::Last => Some(KeepLast),
            Global::Capture => Some(Select),
        }
    }
}

#[cfg(target_os = "macos")]
impl App {
    pub(super) fn open_settings(&mut self) {
        // A selection covers the screen.
        if matches!(self.now, Now::Picking(_) | Now::Counting(_)) {
            return;
        }
        // Activating the app would also bring back a closed main window.
        self.summoned = !crate::macos::active();
        if let Some(panel) = &self.settings_window {
            panel.front();
            return;
        }
        let panel = Panel::open(&self.settings, &self.facts(), self.wake.clone());
        self.settings_window = Some(panel);
        self.refresh_settings(self.trouble());
    }

    /// Returns false if the main window should close instead.
    pub(super) fn close_settings(&mut self) -> bool {
        let panel = self.settings_window.as_ref().filter(|p| p.focused());
        panel.inspect(|p| p.close()).is_some()
    }

    /// Who else has these keys?
    fn holder(&self, key: HotKey) -> Option<String> {
        if keys::reserved(key) {
            Some(format!("macOS uses {}", label(key)))
        } else if self.shortcuts.find(key.id()).is_none() && !free(key) {
            Some(format!("Another app uses {}", label(key)))
        } else {
            None
        }
    }

    /// The first saved shortcut that can't work.
    fn trouble(&self) -> Option<(Place, String)> {
        Global::ALL.into_iter().find_map(|g| {
            let holder = self.holder(self.settings.key(g)?)?;
            Some((Place::Key(g), format!("{holder}. Choose other keys.")))
        })
    }

    fn facts(&self) -> Facts {
        let mut folders: Vec<_> = crate::macos::screenshot_folder().into_iter().collect();
        if let Some(home) = std::env::home_dir() {
            folders.extend(["Desktop", "Downloads", "Movies", "Pictures"].map(|f| home.join(f)));
        }
        Facts {
            microphones: snipbara_engine::microphone::list(),
            folders,
            kept: self.kept_so_far(),
        }
    }

    /// Show everything as it is now.
    pub(super) fn refresh_settings(&self, problem: Option<(Place, String)>) {
        if let Some(panel) = &self.settings_window {
            panel.show(&self.settings, &self.facts());
            panel.say(problem.as_ref().map(|(at, text)| (*at, text.as_str())));
        }
    }

    fn objection(&self, global: Global, key: HotKey) -> Option<String> {
        if risky(key) {
            return Some(format!(
                "Use ⌘ or ⌃ and one more modifier. Other apps need {}.",
                label(key)
            ));
        }
        let mut others = Global::ALL.into_iter().filter(|&g| g != global);
        if let Some(other) = others.find(|&g| self.settings.key(g) == Some(key)) {
            return Some(format!("{} is taken by “{}”.", label(key), other.title()));
        }
        let holder = self.holder(key)?;
        Some(format!("{holder}. Press different keys."))
    }

    pub(super) fn poll_settings(&mut self) {
        while let Some(panel) = &self.settings_window
            && let Some(change) = panel.next()
        {
            match change {
                Change::Closed => {
                    self.settings_window = None;
                    self.sync_shortcuts(false);
                }
                Change::Listen => {
                    if panel.listening() {
                        panel.say(None);
                    }
                    self.sync_shortcuts(false);
                }
                Change::Look => {
                    if !panel.listening() {
                        self.refresh_settings(self.trouble());
                    }
                }
                Change::Key(global, key) => {
                    if let Some(problem) = key.and_then(|k| self.objection(global, k)) {
                        panel.say(Some((Place::Key(global), &problem)));
                    } else {
                        let mut next = self.settings.clone();
                        next.set(global, key);
                        self.adopt(next);
                    }
                }
                Change::Flip(Switch::Login, on) => {
                    let problem = open_at_login(on);
                    self.refresh_settings(problem.map(|p| (Place::Login, p)));
                }
                Change::Flip(switch, on) => self.remember(|s| switch.set(s, on)),
                Change::Side(side) => self.remember(|s| s.side = side),
                Change::After(after) => self.remember(|s| s.after = after),
                Change::Rate(rate) => {
                    self.rate = rate;
                    self.remember(|s| s.rate = rate);
                    self.refresh_settings(None);
                }
                Change::Microphone(id) => self.remember(|s| s.microphone = id),
                Change::Gif(gif) => self.remember(|s| s.gif = gif),
                Change::Folder(folder) => {
                    self.remember(|s| s.folder = folder);
                    self.refresh_settings(None);
                }
                Change::ChooseFolder => {
                    let mut dialog = rfd::FileDialog::new().set_title("Save Captures In");
                    if let Some(now) = self.save_folder(true) {
                        dialog = dialog.set_directory(now);
                    }
                    if let Some(folder) = dialog.pick_folder() {
                        self.remember(|s| s.folder = Some(folder));
                    }
                    self.refresh_settings(None);
                }
                Change::Empty => {
                    if let Err(e) = self.delete_all() {
                        self.fail(e);
                    }
                    self.refresh_settings(None);
                }
                Change::Log => self.act(ShowLog),
                Change::Browse(site) => self.act(Browse(site)),
                Change::Allow(permission) => self.allow(permission),
                Change::Size(size) => {
                    self.remember(|s| s.size = size);
                    self.enlarge();
                }
                Change::Restore => {
                    let mut next = self.settings.clone();
                    next.restore_keys();
                    self.adopt(next);
                }
            }
        }
    }

    /// Turn a permission on. macOS asks about the microphone and the camera
    /// itself, once. Everything else happens in System Settings.
    pub(super) fn allow(&mut self, permission: Permission) {
        use snipbara_engine::{camera, microphone};
        let open = microphone::Access::Open;
        let wake = self.wake.clone();
        match permission {
            Permission::Microphone if microphone::access() == open => {
                self.granting = Some(jobs::work(wake, microphone::request));
            }
            Permission::Camera if camera::access() == open => {
                self.granting = Some(jobs::work(wake, camera::request));
            }
            Permission::Microphone => grant::open_settings("Privacy_Microphone"),
            Permission::Camera => grant::open_settings("Privacy_Camera"),
            Permission::Screen => {
                self.screen_refused();
            }
            Permission::Shortcuts => self.send_to_settings(Need::Shortcuts),
            Permission::Scroll => self.send_to_settings(Need::Scroll),
        }
    }

    fn send_to_settings(&mut self, need: Need) {
        grant::open_settings(need.pane());
        self.show_guide(need);
    }

    /// Someone answered a question from macOS.
    pub(super) fn poll_granting(&mut self) {
        if let Some(answer) = jobs::finished(&mut self.granting) {
            if let Err(e) = answer {
                self.fail(e);
            }
            self.refresh_settings(None);
            if let Some(welcome) = &self.welcome {
                welcome.refresh();
            }
        }
    }

    // --------------------------------------------------------- the first run

    /// From the beginning, or where it was before macOS had to reopen us.
    pub(super) fn open_welcome(&mut self, again: bool) {
        if let Some(welcome) = &self.welcome {
            return welcome.front();
        }
        let step = match (again, self.settings.asked) {
            (false, true) if crate::macos::may_capture() => Step::Keys,
            (false, true) => Step::Screen,
            _ => Step::Hello,
        };
        self.summoned = !crate::macos::active();
        self.put_away();
        let keys = self.settings.key(Global::Capture);
        let keys = keys.map_or(vec![], |key| {
            let mut keys: Vec<_> = crate::settings::symbols(key.mods)
                .chars()
                .map(String::from)
                .collect();
            keys.push(keys::name(key.key));
            keys
        });
        self.welcome = Some(Welcome::open(step, keys, self.wake.clone()));
    }

    pub(super) fn poll_welcome(&mut self) {
        while let Some(press) = self.welcome.as_ref().and_then(Welcome::next) {
            match press {
                Press::Allow(permission) => self.allow(permission),
                Press::Try => self.act(Select),
                Press::Login(on) => {
                    let problem = open_at_login(on);
                    if let Some(welcome) = &self.welcome {
                        welcome.login(problem);
                    }
                }
                Press::Closed => {
                    self.end_welcome();
                    crate::macos::step_back(self.in_sight());
                }
            }
        }
    }

    pub(super) fn end_welcome(&mut self) {
        if self.welcome.take().is_some() {
            self.remember(|s| s.welcomed = true);
        }
    }

    /// Returns false if another window should close instead.
    pub(super) fn close_welcome(&mut self) -> bool {
        let welcome = self.welcome.as_ref().filter(|w| w.focused());
        welcome.inspect(|w| w.close()).is_some()
    }

    fn adopt(&mut self, next: Settings) {
        let saved = next.save();
        self.settings = next;
        if let Some(panel) = &self.settings_window {
            panel.done();
        }
        self.sync_shortcuts(true);
        let problem = match saved {
            Ok(()) => self.trouble(),
            Err(e) => Some((
                Place::Key(Global::Capture),
                format!("{e:#}. This lasts until Snipbara quits."),
            )),
        };
        self.refresh_settings(problem);
    }
}
