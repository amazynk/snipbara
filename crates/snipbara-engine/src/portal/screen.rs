//! Asks the desktop for the screen on Wayland. It answers with a dialog of its
//! own, which takes a moment to open and has to list every window. Nobody wants
//! that before each capture, so the choice of a screen is kept.
use super::*;
use crate::{errors::Note, jobs, note};
use std::{
    os::fd::OwnedFd,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use zbus::{blocking::MessageIterator, zvariant::Value};

const REFUSED: &str = "Screen sharing was denied by the desktop";
/// What the portal calls a screen. A region of one counts as well.
const SCREEN: u32 = 1;
const WINDOW: u32 = 2;
/// Until someone takes it back in the settings of the desktop.
const FOR_GOOD: u32 = 2;
/// Nobody answers a dialog this fast. KDE gives back a kept screen in 10 ms.
const BLINK: Duration = Duration::from_millis(200);

/// Where the desktop puts the pointer.
const HIDDEN: u32 = 1;
const WITHIN: u32 = 2;
const BESIDE: u32 = 4;

/// What the dialog of the desktop is for.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Ask {
    /// The screen from last time, without a dialog if that is possible.
    #[default]
    Again,
    /// Another screen.
    Screen,
    /// A window, for this one capture.
    Window,
}

/// What an app wants to capture.
#[derive(Clone, Default)]
pub struct Wish {
    /// Its entry in the menu. The dialog shows this name, and the desktop keeps
    /// the choice under it.
    pub app: Option<&'static str>,
    /// The screen from last time. The desktop doesn't ask again then.
    pub kept: Option<String>,
    pub ask: Ask,
}

impl Wish {
    fn again(&self) -> Option<&str> {
        self.kept.as_deref().filter(|_| self.ask == Ask::Again)
    }

    /// What the dialog offers.
    fn kind(&self) -> u32 {
        match self.ask {
            Ask::Again | Ask::Screen => SCREEN,
            Ask::Window => WINDOW,
        }
    }

    /// Whether the desktop was asked for the one from last time.
    pub fn repeats(&self) -> bool {
        self.again().is_some()
    }

    /// What to go on with next time. It is never a window. That one may be
    /// minimized or gone by then, and either no picture ever comes or the
    /// desktop takes another window that looks similar.
    fn keep(&self, kind: Option<u32>, token: Option<String>) -> Option<String> {
        match kind {
            Some(SCREEN) => token,
            // The old one is used up. It would lead to this window now.
            _ if self.repeats() => None,
            _ => self.kept.clone(),
        }
    }
}

/// The desktop shares something until this goes away.
struct Open {
    portal: Proxy<'static>,
    session: Proxy<'static>,
    /// Someone has ended it there.
    ended: Arc<AtomicBool>,
}

impl Drop for Open {
    fn drop(&mut self) {
        if !self.ended.load(Ordering::Acquire) {
            self.session
                .call::<_, _, ()>("Close", &())
                .or_note("The portal session stays open");
        }
        // This also ends the one that listens for the end.
        let conn = self.session.connection().clone();
        conn.close().or_note("A connection stays open");
    }
}

/// Someone can end it in the desktop. The stream only pauses then, as it does
/// when nothing on the screen moves.
fn listen_for_end(conn: &Connection, session: &OwnedObjectPath) -> Arc<AtomicBool> {
    let ended = Arc::new(AtomicBool::new(false));
    let (path, end) = (session.clone(), ended.clone());
    let messages = MessageIterator::from(conn);
    let listen = move || {
        for message in messages {
            // It is over here as well once nobody uses this share.
            let Ok(message) = message else { break };
            let header = message.header();
            let closed = header.member().is_some_and(|name| name == "Closed");
            if closed && header.path().is_some_and(|at| *at == *path) {
                note!("The desktop no longer shares the screen");
                end.store(true, Ordering::Release);
                break;
            }
        }
        Ok(())
    };
    jobs::run("screen", listen, drop::<Result<()>>).or_note("Nobody hears of the end");
    ended
}

pub struct Shared {
    pub node: u32,
    /// The wish for next time should have this.
    pub kept: Option<String>,
    /// When the desktop closed its dialog, if it has shown one. It fades away
    /// after that, so it is still on the screen.
    pub asked: Option<Instant>,
    /// Where the screen is among the others.
    pub place: Option<(i32, i32)>,
    /// It is one window, without anything in front of it.
    pub window: bool,
    open: Open,
}

impl Shared {
    /// Someone has stopped it in the desktop.
    pub fn ended(&self) -> bool {
        self.open.ended.load(Ordering::Acquire)
    }

    /// A connection of its own, so two streams can come from the same share.
    pub fn remote(&self) -> Result<OwnedFd> {
        let Open {
            portal, session, ..
        } = &self.open;
        let remote: zbus::zvariant::OwnedFd = portal.call(
            "OpenPipeWireRemote",
            &(session.path(), HashMap::<&str, Value>::new()),
        )?;
        Ok(remote.into())
    }
}

/// Returns nothing if nobody waits for it any more.
pub fn share(wish: &Wish, done: impl Fn() -> bool) -> Result<Option<Shared>> {
    let known = wish.app.map(introduce).transpose()?;
    let conn = match known {
        Some(Greeting::Known(conn)) => conn,
        // It works without a name as well.
        Some(Greeting::Later | Greeting::Never) | None => Connection::session()?,
    };
    let portal = open(&conn, "org.freedesktop.portal.ScreenCast")?;
    let token = format!("snipbara_{}", std::process::id());
    let mut created = request(&conn, "create", REFUSED, || {
        portal.call(
            "CreateSession",
            &(HashMap::from([
                ("handle_token", Value::from("create")),
                ("session_handle_token", Value::from(token.as_str())),
            ]),),
        )
    })?;
    let handle = created
        .remove("session_handle")
        .context("Missing portal session")?;
    let session = OwnedObjectPath::try_from(String::try_from(handle)?)?;
    let path = session.clone();
    let open = Open {
        portal,
        session: Proxy::new(&conn, DESKTOP, path, "org.freedesktop.portal.Session")?,
        ended: listen_for_end(&conn, &session),
    };
    let portal = &open.portal;

    let types: u32 = portal.get_property("AvailableSourceTypes")?;
    let modes: u32 = portal.get_property("AvailableCursorModes").unwrap_or(1);
    // Beside the picture if possible, or in it.
    let pointer = [BESIDE, WITHIN].into_iter().find(|mode| modes & mode != 0);
    let pointer = pointer.unwrap_or(HIDDEN);
    let version: u32 = portal.get_property("version").unwrap_or(1);
    let mut options = HashMap::from([
        ("handle_token", Value::from("select")),
        ("types", Value::from(types & wish.kind())),
        ("multiple", Value::from(false)),
        ("cursor_mode", Value::from(pointer)),
    ]);
    if version >= 4 {
        options.insert("persist_mode", Value::from(FOR_GOOD));
        if let Some(token) = wish.again() {
            options.insert("restore_token", Value::from(token));
        }
    }
    request(&conn, "select", REFUSED, || {
        portal.call("SelectSources", &(&session, options))
    })?;
    if done() {
        return Ok(None);
    }
    note!("Asked for a screen, the same again: {}", wish.repeats());
    // The token may be refused, so only the time says if there was a dialog.
    let before = Instant::now();
    let mut start = request(&conn, "start", REFUSED, || {
        let options = HashMap::from([("handle_token", Value::from("start"))]);
        portal.call("Start", &(&session, "", options))
    })?;
    let asked = (before.elapsed() > BLINK).then(Instant::now);
    let streams = start
        .remove("streams")
        .context("Missing PipeWire streams")?;
    let mut streams = Vec::<(u32, Reply)>::try_from(streams)?;
    ensure!(!streams.is_empty(), "No source selected");
    let (node, mut about) = streams.swap_remove(0);
    let place = about.remove("position");
    let place = place.and_then(|at| <(i32, i32)>::try_from(at).or_note("No place"));
    let kind = about.remove("source_type");
    let kind = kind.and_then(|kind| u32::try_from(kind).or_note("No kind of source"));
    let token = start.remove("restore_token");
    let token = token.and_then(|token| String::try_from(token).or_note("No token"));
    let kept = wish.keep(kind, token);
    note!(
        "Got a source of kind {kind:?}, kept: {}, after a dialog: {}",
        kept.is_some(),
        asked.is_some()
    );
    Ok(Some(Shared {
        node,
        kept,
        asked,
        place,
        window: kind == Some(WINDOW),
        open,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_screen_is_kept() {
        let token = |s: &str| Some(s.to_owned());
        let first = Wish::default();
        assert_eq!(first.keep(Some(SCREEN), token("a")), token("a"));
        assert_eq!(first.keep(Some(WINDOW), token("a")), None);
        // Someone has unchecked the box in the dialog.
        assert_eq!(first.keep(Some(SCREEN), None), None);

        let mut wish = Wish {
            kept: token("old"),
            ..first
        };
        assert_eq!(wish.keep(Some(SCREEN), token("new")), token("new"));
        // The screen is gone, so the desktop has asked and got a window.
        assert_eq!(wish.keep(Some(WINDOW), token("old")), None);
        // A window for once doesn't cost the screen.
        wish.ask = Ask::Window;
        assert_eq!(wish.again(), None);
        assert_eq!(wish.keep(Some(WINDOW), token("b")), token("old"));
        assert_eq!(wish.keep(Some(SCREEN), token("b")), token("b"));
    }
}
