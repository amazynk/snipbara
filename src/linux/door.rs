//! Only one Snipbara runs at a time. It waits in the tray, so starting it from
//! the menu has to bring that one back and not add another icon.
use super::{ID, Post, Want};
use anyhow::Result;
use std::{
    os::unix::ffi::{OsStrExt, OsStringExt},
    path::PathBuf,
    time::Duration,
};
use zbus::{
    blocking::{Connection, Proxy, connection::Builder},
    fdo::RequestNameFlags,
};

pub enum Way {
    /// This is the only one. Others find it as long as this is open.
    First(Connection),
    /// Another one takes care of it.
    Handed,
}

struct Door(Post);

/// The other side can be an older or a newer version, so it says what it wants
/// in words, and an unknown one shows the window.
#[zbus::interface(name = "com.amazynk.snipbara")]
impl Door {
    fn ask(&self, want: &str, files: Vec<Vec<u8>>, token: String) {
        let want = match want {
            "capture" => Want::Capture,
            "picture" => Want::Start { film: false },
            "record" => Want::Start { film: true },
            "text" => Want::Text,
            "again" => Want::Again,
            "last" => Want::Last,
            "recent" => Want::Past,
            "settings" => Want::Settings,
            "login" => Want::Login,
            "demo" => Want::Demo,
            "open" => {
                let path = |bytes| PathBuf::from(std::ffi::OsString::from_vec(bytes));
                Want::Open(files.into_iter().map(path).collect())
            }
            _ => Want::Show,
        };
        self.0.send(want, Some(token));
    }
}

pub fn enter(post: &Post, want: &Want) -> Result<Way> {
    let conn = Builder::session()?
        .serve_at("/", Door(post.clone()))?
        .build()?;
    // Without this flag, waiting for the name would count as having it.
    match conn.request_name_with_flags(ID, RequestNameFlags::DoNotQueue.into()) {
        Ok(_) => return Ok(Way::First(conn)),
        Err(zbus::Error::NameTaken) => {}
        Err(e) => return Err(e.into()),
    }
    // If the other one hangs, this one has to do.
    let conn = Builder::session()?
        .method_timeout(Duration::from_secs(3))
        .build()?;
    let (word, files) = match want {
        Want::Capture => ("capture", vec![]),
        Want::Start { film: false } => ("picture", vec![]),
        Want::Start { film: true } => ("record", vec![]),
        Want::Text => ("text", vec![]),
        Want::Again => ("again", vec![]),
        Want::Last => ("last", vec![]),
        Want::Past => ("recent", vec![]),
        Want::Settings => ("settings", vec![]),
        Want::Login => ("login", vec![]),
        Want::Demo => ("demo", vec![]),
        Want::Open(files) => {
            let bytes = files.iter().map(|f| f.as_os_str().as_bytes().to_vec());
            ("open", bytes.collect())
        }
        // Only the tray and the shortcuts ask for the others.
        Want::Show
        | Want::Choose
        | Want::Recover
        | Want::Mark
        | Want::Unlock
        | Want::Unpin
        | Want::ShowLog
        | Want::CopyLog
        | Want::Quit => ("show", vec![]),
    };
    let token = std::env::var("XDG_ACTIVATION_TOKEN").unwrap_or_default();
    Proxy::new(&conn, ID, "/", ID)?.call::<_, _, ()>("Ask", &(word, files, token))?;
    Ok(Way::Handed)
}
