//! What a Linux desktop has around the window: an icon in the tray, a shortcut
//! that works in every app, and the menu that starts Snipbara. All of them
//! want something from the app, and they ask for it here.
use crate::{jobs, media::Wake, note};
use anyhow::Result;
use snipbara_engine::errors::{Note, told};
use std::{
    collections::HashMap,
    ffi::OsString,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, Sender},
};
use zbus::{blocking::Connection, zvariant::Value};

mod door;
pub mod entry;
pub mod files;
pub mod float;
mod keys;
mod letters;
pub mod reading;
mod taskbar;
pub mod taste;
mod tray;
pub mod veil;

pub use keys::{Labels, Watch};
pub use tray::State as Tray;

/// The desktop knows Snipbara by this name. It ties the window, the shortcut
/// and the menu entry together, so all of them have to use it.
pub const ID: &str = "com.amazynk.snipbara";

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Want {
    Show,
    /// Start a capture, or finish the recording that goes on.
    Capture,
    /// Start with a recording, or with a picture.
    Start {
        film: bool,
    },
    /// Copy words from anywhere on the screen.
    Text,
    /// Capture the last area again.
    Again,
    /// Turn the last minute into a recording.
    Last,
    /// Mark a moment of the recording that goes on.
    Mark,
    /// The captures from before.
    Past,
    Settings,
    /// The desktop has started us, and nobody has asked for anything.
    Login,
    Open(Vec<PathBuf>),
    /// Pick a file to open.
    Choose,
    Demo,
    /// Bring back what an interrupted recording left behind.
    Recover,
    /// Clicks reach the pinned pictures again, or all of them go.
    Unlock,
    Unpin,
    /// Something to send along with a bug report.
    ShowLog,
    CopyLog,
    Quit,
}

impl Want {
    fn read(args: impl Iterator<Item = OsString>) -> Self {
        let mut files = vec![];
        for arg in args {
            match arg.to_str() {
                Some("--capture") => return Self::Capture,
                Some("--picture") => return Self::Start { film: false },
                Some("--record") => return Self::Start { film: true },
                Some("--text") => return Self::Text,
                Some("--again") => return Self::Again,
                Some("--last") => return Self::Last,
                Some("--recent") => return Self::Past,
                Some("--settings") => return Self::Settings,
                Some("--login") => return Self::Login,
                Some("--demo") => return Self::Demo,
                _ => files.push(std::path::absolute(&arg).unwrap_or_else(|_| arg.into())),
            }
        }
        if files.is_empty() {
            Self::Show
        } else {
            Self::Open(files)
        }
    }
}

/// What someone wants, and the proof that they have just asked for it. Some
/// desktops only let a window come to the front with that.
pub struct Call {
    pub want: Want,
    pub token: Option<String>,
}

/// Hands a call to the app from any thread.
#[derive(Clone)]
struct Post {
    calls: Sender<Call>,
    wake: Wake,
}

impl Post {
    fn send(&self, want: Want, token: Option<String>) {
        match &want {
            // What someone opens is nobody's business.
            Want::Open(files) => note!("Asked to open files: {}", files.len()),
            want => note!("Asked to {want:?}"),
        }
        let token = token.filter(|t| !t.is_empty());
        told(self.calls.send(Call { want, token }));
        (self.wake)();
    }
}

pub struct Desktop {
    calls: Receiver<Call>,
    /// Snipbara started a second time comes in here.
    door: Option<Connection>,
    taskbar: taskbar::Taskbar,
    keys: keys::Keys,
    /// Not every desktop has a tray.
    tray: Option<tray::Tray>,
    opening: Option<jobs::Job<tray::Tray>>,
    /// What the window was drawn for.
    taste: taste::Taste,
}

impl Desktop {
    /// Nothing if a running Snipbara takes over.
    pub fn enter(wake: Wake) -> Option<Self> {
        let (send, calls) = mpsc::channel();
        let post = Post { calls: send, wake };
        let want = Want::read(std::env::args_os().skip(1));
        let door = match door::enter(&post, &want) {
            Ok(door::Way::First(conn)) => Some(conn),
            Ok(door::Way::Handed) => return None,
            Err(e) => {
                note!("Nobody can find this Snipbara: {e:#}");
                None
            }
        };
        taste::follow(post.wake.clone());
        // The first start is a call like any other.
        if want != Want::Show {
            post.send(want, None);
        }
        entry::write().or_note("No entry in the menu of the desktop");
        let keys = keys::Keys::new(&post);
        let wake = post.wake.clone();
        let opening = jobs::work(wake, move |_| Ok(tray::Tray::show(post)?));
        Some(Self {
            calls,
            door,
            taskbar: Default::default(),
            keys,
            tray: None,
            opening: Some(opening),
            taste: taste::now(),
        })
    }

    /// Whether someone chose another look for their desktop.
    pub fn restyled(&mut self) -> bool {
        let taste = taste::now();
        std::mem::replace(&mut self.taste, taste) != taste
    }

    pub fn next(&mut self) -> Option<Call> {
        if let Some(tray) = jobs::finished(&mut self.opening) {
            self.tray = tray.or_note("No tray");
        }
        self.calls.try_recv().ok()
    }

    /// Whether someone can get Snipbara back after its window has closed.
    pub fn tray(&self) -> bool {
        self.tray.as_ref().is_some_and(tray::Tray::there)
    }

    /// Let the desktop watch for these. It may have to ask someone first.
    pub fn watch(&self, all: Vec<Watch>) {
        self.keys.ask(all);
    }

    /// The keys that someone presses for this, as the desktop calls them.
    pub fn keys(&self, watch: Watch) -> Option<String> {
        self.keys.label(watch)
    }

    /// Whether the desktop has a place to change them.
    pub fn may_change_keys(&self) -> bool {
        self.keys.may_change()
    }

    pub fn change_keys(&self) {
        self.keys.change();
    }

    /// How far something is that takes a while, in percent.
    pub fn progress(&mut self, percent: Option<u8>) {
        if let Some(line) = &self.door {
            self.taskbar.tell(line, percent);
        }
    }

    /// Bring the tray up to date.
    pub fn tell(&mut self, state: tray::State) {
        if let Some(tray) = &mut self.tray {
            tray.tell(state);
        }
    }
}

/// Say something while there is no window.
pub fn say(title: &str, words: &str) {
    let (title, words) = (title.to_owned(), plain(words));
    let task = move || {
        let hints = HashMap::from([("desktop-entry", Value::from(ID))]);
        Connection::session()?.call_method(
            Some("org.freedesktop.Notifications"),
            "/org/freedesktop/Notifications",
            Some("org.freedesktop.Notifications"),
            "Notify",
            &(
                "Snipbara",
                0u32,
                ID,
                title.as_str(),
                words.as_str(),
                Vec::<&str>::new(),
                hints,
                -1i32,
            ),
        )?;
        Ok(())
    };
    let end = |result: Result<()>| {
        result.or_note("No notification");
    };
    drop(jobs::run("notification", task, end).or_note("No notification"));
}

/// Open the folder of a file with the file selected. Every file manager that
/// comes with a desktop can do that.
pub fn show(path: PathBuf) {
    let place = address(&path);
    let task = move || {
        Connection::session()?.call_method(
            Some("org.freedesktop.FileManager1"),
            "/org/freedesktop/FileManager1",
            Some("org.freedesktop.FileManager1"),
            "ShowItems",
            &(vec![place], ""),
        )?;
        Ok(())
    };
    let end = move |result: Result<()>| {
        if result.or_note("No file manager").is_none() {
            say("No file manager answers", &path.display().to_string());
        }
    };
    drop(jobs::run("files", task, end).or_note("No file manager"));
}

/// Open a page in the browser someone uses. A desktop without the portal has
/// the command that every browser knows.
pub fn browse(address: &'static str) {
    let task = move || {
        let none = HashMap::<&str, Value>::new();
        let portal = Connection::session()?.call_method(
            Some("org.freedesktop.portal.Desktop"),
            "/org/freedesktop/portal/desktop",
            Some("org.freedesktop.portal.OpenURI"),
            "OpenURI",
            &("", address, none),
        );
        if portal.is_err() {
            let done = std::process::Command::new("xdg-open")
                .arg(address)
                .status()?;
            anyhow::ensure!(done.success(), "{done}");
        }
        Ok(())
    };
    let end = move |result: Result<()>| {
        if result.or_note("No browser").is_none() {
            say("No browser answers", address);
        }
    };
    drop(jobs::run("browser", task, end).or_note("No browser"));
}

/// A path as a link. Folders can have any name.
pub fn address(path: &Path) -> String {
    let mut link = String::from("file://");
    for &byte in path.as_os_str().as_encoded_bytes() {
        if byte.is_ascii_alphanumeric() || b"/-_.~".contains(&byte) {
            link.push(byte.into());
        } else {
            link += &format!("%{byte:02X}");
        }
    }
    link
}

/// Desktops read a few tags in it.
fn plain(words: &str) -> String {
    let words = words.replace('&', "&amp;");
    words.replace('<', "&lt;").replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_manager_finds_any_folder() {
        let link = address(Path::new("/home/ç d/50%#1/log.txt"));
        assert_eq!(link, "file:///home/%C3%A7%20d/50%25%231/log.txt");
    }
}
