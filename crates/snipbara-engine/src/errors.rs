//! Errors that change nothing for anyone. Clippy refuses `let _ =` and a bare
//! `.ok()` on a result, so whoever passes over one says here why that is fine.
use std::{
    cell::OnceCell,
    fmt::Display,
    io,
    sync::{OnceLock, mpsc},
};

/// The other side of a channel is gone.
pub trait Unheard {}
// `oneshot` uses this one too.
impl<T> Unheard for mpsc::SendError<T> {}
impl<T> Unheard for mpsc::TrySendError<T> {}
impl Unheard for mpsc::RecvTimeoutError {}
impl Unheard for mpsc::RecvError {}

/// Whoever wanted to know may have left. Nothing else can go wrong here, and
/// the type says so: this takes no other error.
pub fn told<T>(result: Result<T, impl Unheard>) {
    drop(result);
}

/// Nobody needs the file any more, and it may be gone already.
pub fn swept(result: io::Result<()>) {
    if let Err(e) = result
        && e.kind() != io::ErrorKind::NotFound
    {
        crate::note!("A file was left behind: {e}");
    }
}

/// The first value stays.
pub trait Fill<T> {
    fn fill(&self, value: T);
}

impl<T> Fill<T> for OnceCell<T> {
    fn fill(&self, value: T) {
        drop(self.set(value));
    }
}

impl<T> Fill<T> for OnceLock<T> {
    fn fill(&self, value: T) {
        drop(self.set(value));
    }
}

pub trait Note<T> {
    /// It also works without this, but the log says what was missing.
    fn or_note(self, missing: &str) -> Option<T>;
}

impl<T, E: Display> Note<T> for Result<T, E> {
    fn or_note(self, missing: &str) -> Option<T> {
        self.inspect_err(|e| crate::note!("{missing}: {e:#}")).ok()
    }
}
