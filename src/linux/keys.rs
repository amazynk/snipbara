//! The shortcuts that work in any app. On Wayland no app sees the
//! keys of another one, so the desktop watches for them. It asks once whether
//! that is fine and lets people pick other keys.
use super::{ID, Post, Want};
use crate::{jobs, note};
use anyhow::{Context, Result};
use snipbara_engine::{
    errors::Note,
    portal::{self, Greeting, Reply, request},
};
use std::{
    collections::HashMap,
    sync::{Arc, nonpoison::Mutex},
    thread,
    time::Duration,
};
use zbus::{
    blocking::{Connection, Proxy},
    zvariant::{OwnedObjectPath, OwnedValue, Value},
};

const KEYS: &str = "org.freedesktop.portal.GlobalShortcuts";
const REFUSED: &str = "The desktop allows no shortcut";

/// What the desktop watches for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Watch {
    Capture,
    Mark,
    Text,
    Again,
    Last,
}

impl Watch {
    pub const ALL: [Self; std::mem::variant_count::<Self>()] = [
        Self::Capture,
        Self::Mark,
        Self::Text,
        Self::Again,
        Self::Last,
    ];

    /// The desktop remembers the keys under this name.
    const fn id(self) -> &'static str {
        match self {
            Self::Capture => "capture",
            Self::Mark => "mark",
            Self::Text => "text",
            Self::Again => "again",
            Self::Last => "last",
        }
    }

    pub const fn about(self) -> &'static str {
        match self {
            Self::Capture => "New capture, or stop recording",
            Self::Mark => "Mark a moment while recording",
            Self::Text => "Copy text from the screen",
            Self::Again => "Capture the same area again",
            Self::Last => "Keep the last minute",
        }
    }

    /// Not one of KDE's or GNOME's own. Digits don't work together with
    /// Shift, because KDE takes the sign above them for the key.
    const fn usual(self) -> &'static str {
        match self {
            Self::Capture => "LOGO+SHIFT+c",
            Self::Mark => "LOGO+SHIFT+m",
            Self::Text => "LOGO+SHIFT+t",
            // Like the one for a capture. The Mac adds a key there as well.
            Self::Again => "LOGO+ALT+c",
            Self::Last => "LOGO+ALT+Return",
        }
    }

    pub const fn want(self) -> Want {
        match self {
            Self::Capture => Want::Capture,
            Self::Mark => Want::Mark,
            Self::Text => Want::Text,
            Self::Again => Want::Again,
            Self::Last => Want::Last,
        }
    }
}

type Bound = Vec<(String, HashMap<String, OwnedValue>)>;
pub type Labels = [Option<String>; Watch::ALL.len()];

/// What the desktop has told us about the keys so far.
#[derive(Default)]
struct Known {
    /// Which ones someone has a use for.
    wanted: Vec<Watch>,
    /// What it calls them, once it has given us some.
    labels: Labels,
    session: Option<(Connection, OwnedObjectPath)>,
    /// It lets people change them there.
    may_change: bool,
    listening: bool,
}

pub struct Keys {
    known: Arc<Mutex<Known>>,
    post: Post,
}

impl Keys {
    pub fn new(post: &Post) -> Self {
        Self {
            known: Default::default(),
            post: post.clone(),
        }
    }

    /// The desktop asks people about every new one, so only mention those that
    /// do something. Doesn't wait for the answer.
    pub fn ask(&self, wanted: Vec<Watch>) {
        let mut known = self.known.lock();
        // One that nobody needs any more can wait for the next start.
        if !crate::app::wayland() || wanted.iter().all(|watch| known.wanted.contains(watch)) {
            return;
        }
        known.wanted = wanted;
        let (post, all) = (self.post.clone(), self.known.clone());
        if !std::mem::replace(&mut known.listening, true) {
            let ended = all.clone();
            let end = move |result: Result<()>| {
                result.or_note("No shortcut");
                ended.lock().listening = false;
            };
            let task = move || {
                while listen(&post, &all)? {}
                Ok(())
            };
            drop(jobs::run("shortcut", task, end).or_note("No shortcut"));
        } else if let Some((conn, session)) = known.session.take() {
            // One session can only ask once. The next one begins as soon as
            // this one is over.
            let task = move || {
                let end = "org.freedesktop.portal.Session";
                let end = Proxy::new(&conn, "org.freedesktop.portal.Desktop", session, end)?;
                end.call::<_, _, ()>("Close", &())?;
                Ok(conn.close()?)
            };
            let end = |result: Result<()>| {
                result.or_note("The old shortcuts stay");
            };
            drop(jobs::run("shortcuts", task, end).or_note("The old shortcuts stay"));
        }
    }

    pub fn label(&self, watch: Watch) -> Option<String> {
        self.known.lock().labels[watch as usize].clone()
    }

    pub fn may_change(&self) -> bool {
        self.known.lock().may_change
    }

    /// Let the desktop show where people change them.
    pub fn change(&self) {
        let Some((conn, session)) = self.known.lock().session.clone() else {
            return;
        };
        let task = move || {
            let none = HashMap::<&str, Value>::new();
            let portal = portal::open(&conn, KEYS)?;
            portal.call::<_, _, ()>("ConfigureShortcuts", &(session, "", none))?;
            Ok(())
        };
        let end = |result: Result<()>| {
            if result.or_note("No place to change shortcuts").is_none() {
                super::say(
                    "Your desktop didn’t open its shortcuts",
                    "You can change them in its own settings.",
                );
            }
        };
        drop(jobs::run("shortcuts", task, end).or_note("No place to change shortcuts"));
    }
}

/// The desktop wants to know whose shortcut this is, and a menu entry that is
/// only a moment old is not known yet.
fn introduce() -> Result<Connection> {
    for pause in [0, 1, 3] {
        thread::sleep(Duration::from_secs(pause));
        match portal::introduce(ID)? {
            Greeting::Known(conn) => return Ok(conn),
            Greeting::Later => {}
            Greeting::Never => break,
        }
    }
    Ok(Connection::session()?)
}

/// Everything that belongs to the shortcuts ends with this.
fn begin(conn: &Connection, portal: &Proxy<'_>, token: &str) -> Result<OwnedObjectPath> {
    let mut created = request(conn, token, REFUSED, || {
        // KDE remembers the keys under the second name if it knows no other.
        portal.call(
            "CreateSession",
            &(HashMap::from([
                ("handle_token", Value::from(token)),
                ("session_handle_token", Value::from("snipbara")),
            ]),),
        )
    })?;
    let session = created
        .remove("session_handle")
        .context("Missing portal session")?;
    Ok(OwnedObjectPath::try_from(String::try_from(session)?)?)
}

/// The desktop only asks about the ones that it doesn't know yet.
fn bind(
    conn: &Connection,
    portal: &Proxy<'_>,
    session: &OwnedObjectPath,
    all: &[Watch],
) -> Result<Bound> {
    let mut bound = request(conn, "bind", REFUSED, || {
        let all = all.iter().map(|watch| {
            let about = HashMap::from([
                ("description", Value::from(watch.about())),
                ("preferred_trigger", Value::from(watch.usual())),
            ]);
            (watch.id(), about)
        });
        let options = HashMap::from([("handle_token", Value::from("bind"))]);
        portal.call(
            "BindShortcuts",
            &(session, all.collect::<Vec<_>>(), "", options),
        )
    })?;
    let bound = bound.remove("shortcuts").context("Missing shortcuts")?;
    Ok(Bound::try_from(bound)?)
}

/// The ones that someone has allowed before.
fn allowed(conn: &Connection, portal: &Proxy<'_>, session: &OwnedObjectPath) -> Result<Vec<Watch>> {
    let mut listed = request(conn, "list", REFUSED, || {
        let options = HashMap::from([("handle_token", Value::from("list"))]);
        portal.call("ListShortcuts", &(session, options))
    })?;
    let listed = listed.remove("shortcuts").context("Missing shortcuts")?;
    let listed = Bound::try_from(listed)?;
    let there = |watch: &Watch| listed.iter().any(|(id, _)| id == watch.id());
    Ok(Watch::ALL.into_iter().filter(there).collect())
}

/// Whether there is more to ask for.
fn listen(post: &Post, known: &Mutex<Known>) -> Result<bool> {
    let wanted = known.lock().wanted.clone();
    let conn = introduce()?;
    let portal = portal::open(&conn, KEYS)?;
    let mut session = begin(&conn, &portal, "keys")?;
    let signals = portal.receive_all_signals()?;
    let old = allowed(&conn, &portal, &session).or_note("No list of shortcuts");
    note!("Shortcuts from before: {old:?}");
    let bound = match (bind(&conn, &portal, &session, &wanted), old) {
        // Someone doesn't want the new ones. The others go on as before.
        (Err(e), Some(old))
            if !old.is_empty() && wanted.iter().any(|watch| !old.contains(watch)) =>
        {
            note!("No new shortcuts: {e:#}");
            session = begin(&conn, &portal, "keys2")?;
            bind(&conn, &portal, &session, &old)?
        }
        (bound, _) => bound?,
    };
    let set = |bound: Bound| {
        let names = names(bound);
        note!("Shortcuts: {names:?}");
        known.lock().labels = names;
        (post.wake)();
    };
    set(bound);
    // Older portals have no way to change them.
    let may_change = portal.get_property::<u32>("version").unwrap_or(1) > 1;
    let mut now = known.lock();
    if now.wanted != wanted {
        // That happened during the question.
        return Ok(true);
    }
    now.may_change = may_change;
    now.session = Some((conn.clone(), session.clone()));
    drop(now);
    (post.wake)();
    for signal in signals {
        let body = signal.body();
        match signal.header().member().map(|m| m.as_str()) {
            Some("Activated") => {
                type Pressed = (OwnedObjectPath, String, u64, Reply);
                let (from, id, _, mut about): Pressed = body.deserialize()?;
                if from == session
                    && let Some(watch) = Watch::ALL.into_iter().find(|w| w.id() == id)
                {
                    let token = about.remove("activation_token");
                    let token = token.and_then(|t| String::try_from(t).or_note("No token"));
                    post.send(watch.want(), token);
                }
            }
            Some("ShortcutsChanged") => {
                let (from, bound): (OwnedObjectPath, Bound) = body.deserialize()?;
                if from == session {
                    set(bound);
                }
            }
            _ => {}
        }
    }
    let known = known.lock();
    Ok(known.session.is_none() && known.wanted != wanted)
}

/// Nothing if someone took the keys away.
fn names(mut bound: Bound) -> Labels {
    Watch::ALL.map(|watch| {
        let (_, about) = bound.iter_mut().find(|(id, _)| id == watch.id())?;
        let name = String::try_from(about.remove("trigger_description")?);
        name.or_note("No name for the keys")
            .filter(|n| !n.is_empty())
    })
}
