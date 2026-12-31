//! Questions to the desktop portal, which asks the user on Wayland.
use crate::note;
use anyhow::{Context, Result, bail, ensure};
use std::collections::HashMap;
use zbus::{
    blocking::{Connection, Proxy},
    zvariant::{OwnedObjectPath, OwnedValue, Value},
};

pub mod screen;

pub const DESKTOP: &str = "org.freedesktop.portal.Desktop";
pub const PATH: &str = "/org/freedesktop/portal/desktop";
pub type Reply = HashMap<String, OwnedValue>;

pub fn open<'a>(conn: &Connection, name: &'a str) -> Result<Proxy<'a>> {
    Ok(Proxy::new(conn, DESKTOP, PATH, name)?)
}

pub enum Greeting {
    /// Everything asked over this connection comes from the app.
    Known(Connection),
    /// Its menu entry may be only a moment old.
    Later,
    /// Before version 1.20 there was nothing to tell.
    Never,
}

/// Say who asks. A program from a terminal would pass for the terminal
/// otherwise. A connection can say it once, before anything else.
pub fn introduce(app: &str) -> Result<Greeting> {
    let conn = Connection::session()?;
    let known = Proxy::new(&conn, DESKTOP, PATH, "org.freedesktop.host.portal.Registry")?
        .call::<_, _, ()>("Register", &(app, HashMap::<&str, Value>::new()));
    Ok(match known {
        Ok(()) => Greeting::Known(conn),
        Err(zbus::Error::MethodError(name, ..))
            if name
                .as_str()
                .starts_with("org.freedesktop.DBus.Error.Unknown") =>
        {
            Greeting::Never
        }
        Err(e) => {
            note!("The portal doesn’t know Snipbara: {e}");
            Greeting::Later
        }
    })
}

/// Ask something and wait for the answer. `refused` is the error if there is
/// none.
// Subscribe before sending each request. A fast portal may answer before
// the synchronous method returns.
pub fn request(
    conn: &Connection,
    token: &str,
    refused: &'static str,
    call: impl FnOnce() -> zbus::Result<OwnedObjectPath>,
) -> Result<Reply> {
    let sender = conn
        .unique_name()
        .context("Missing bus identity")?
        .as_str()
        .trim_start_matches(':')
        .replace('.', "_");
    let path = format!("{PATH}/request/{sender}/{token}");
    let proxy = Proxy::new(
        conn,
        DESKTOP,
        path.as_str(),
        "org.freedesktop.portal.Request",
    )?;
    let mut responses = proxy.receive_signal("Response")?;
    let actual = call()?;
    ensure!(
        actual.as_str() == path,
        "The desktop returned a different request ID"
    );
    let message = responses.next().context("Desktop picker closed")?;
    let (status, response): (u32, Reply) = message.body().deserialize()?;
    match status {
        0 => Ok(response),
        1 => bail!(crate::capture::CANCELLED),
        _ => bail!(refused),
    }
}
