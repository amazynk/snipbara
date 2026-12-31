//! What captures are called, where they go when someone saves them, and how
//! they get into the trash.
use crate::note;
use anyhow::{Context, Result, ensure};
use snipbara_engine::errors::Note;
use std::{
    os::fd::AsFd,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use zbus::{blocking::Connection, zvariant::Fd};

/// A name that still means something in a chat or a downloads folder. The
/// same as on a Mac.
pub fn capture_title(still: bool, at: SystemTime) -> String {
    let seconds = at.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let time = clock(seconds as libc::time_t);
    let kind = if still { "Screenshot" } else { "Recording" };
    format!(
        "{kind} {:04}-{:02}-{:02} at {:02}.{:02}.{:02}",
        time.tm_year + 1900,
        time.tm_mon + 1,
        time.tm_mday,
        time.tm_hour,
        time.tm_min,
        time.tm_sec
    )
}

/// On the clock of this place.
fn clock(seconds: libc::time_t) -> libc::tm {
    // SAFETY: zeros are a valid `tm`.
    let mut time = unsafe { std::mem::zeroed() };
    // SAFETY: both are ours, and it only writes to the second one.
    unsafe { libc::localtime_r(&raw const seconds, &raw mut time) };
    time
}

/// Where the desktops keep their own screenshots and recordings.
pub fn captures(still: bool) -> Option<PathBuf> {
    let home = std::env::home_dir().filter(|dir| dir.is_absolute())?;
    let config = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from);
    let config = config.filter(|dir| dir.is_absolute());
    let list = config.unwrap_or_else(|| home.join(".config"));
    let list = std::fs::read_to_string(list.join("user-dirs.dirs")).unwrap_or_default();
    Some(place(&list, &home, still))
}

/// People can move and rename these folders, and this list says where to.
fn place(list: &str, home: &Path, still: bool) -> PathBuf {
    let (word, usual, inside) = if still {
        ("XDG_PICTURES_DIR=", "Pictures", "Screenshots")
    } else {
        ("XDG_VIDEOS_DIR=", "Videos", "Screencasts")
    };
    let line = list.lines().find_map(|line| line.trim().strip_prefix(word));
    let path = line.map(|value| value.trim().trim_matches('"'));
    let path = path.map(|value| match value.strip_prefix("$HOME") {
        Some(rest) => home.join(rest.trim_start_matches('/')),
        None => PathBuf::from(value),
    });
    let path = path.filter(|path| path.is_absolute());
    path.unwrap_or_else(|| home.join(usual)).join(inside)
}

/// On many systems `/tmp` is kept in memory, and a long recording would fill it.
/// Nothing from there gets into the trash either.
pub fn work_on_disk() {
    let own = std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from);
    let own = own.filter(|dir| dir.is_absolute());
    let cache = own.or_else(|| Some(std::env::home_dir()?.join(".cache")));
    let Some(folder) = cache.filter(|dir| dir.is_absolute()) else {
        return;
    };
    let folder = folder.join("snipbara");
    let made = std::fs::create_dir_all(&folder).or_note("Large files go to /tmp");
    if made.is_some() && tempfile::env::override_temp_dir(&folder).is_err() {
        note!("Large files go to /tmp");
    }
}

/// The desktop knows where its trash is, also on another disk.
pub fn trash(path: &Path) -> Result<()> {
    // It has to show that we may write to it, or the desktop refuses.
    let file = std::fs::File::options().read(true).write(true).open(path)?;
    let answer = Connection::session()?.call_method(
        Some("org.freedesktop.portal.Desktop"),
        "/org/freedesktop/portal/desktop",
        Some("org.freedesktop.portal.Trash"),
        "TrashFile",
        &(Fd::from(file.as_fd()),),
    );
    let answer: u32 = answer.context("There is no trash")?.body().deserialize()?;
    ensure!(answer == 1, "The desktop refused");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captures_go_where_the_desktop_keeps_its_own() {
        let home = Path::new("/home/ç");
        let list = "# comment\nXDG_VIDEOS_DIR=\"$HOME/Filme\"\nXDG_PICTURES_DIR=\"/data/Bilder\"\n";
        let [stills, films] = [true, false].map(|still| place(list, home, still));
        assert_eq!(stills, Path::new("/data/Bilder/Screenshots"));
        assert_eq!(films, Path::new("/home/ç/Filme/Screencasts"));
        assert_eq!(place("", home, true), home.join("Pictures/Screenshots"));
    }

    #[test]
    fn a_capture_is_called_like_on_a_mac() {
        let title = capture_title(
            true,
            UNIX_EPOCH + std::time::Duration::from_secs(1_800_000_000),
        );
        assert!(title.starts_with("Screenshot 2027-01-1") && title.contains(" at "));
        assert_eq!(title.len(), "Screenshot 2027-01-15 at 09.00.00".len());
    }
}
