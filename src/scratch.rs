//! Private files that last as long as the app. A crash leaves its folder
//! behind, so the next launch clears folders that nobody holds a lock on.
use anyhow::Result;
use snipbara_engine::errors::swept;
use std::{
    fs::{self, File},
    path::Path,
    time::Duration,
};

const PREFIX: &str = "snipbara-";
const LOCK: &str = "lock";

pub struct Scratch {
    // Fields drop in order. Windows cannot delete a file that is still open.
    _lock: File,
    dir: tempfile::TempDir,
}

impl Scratch {
    pub fn new() -> Result<Self> {
        #[cfg(target_os = "linux")]
        crate::linux::files::work_on_disk();
        let mut builder = tempfile::Builder::new();
        builder.prefix(PREFIX);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            builder.permissions(fs::Permissions::from_mode(0o700));
        }
        let dir = builder.tempdir()?;
        let lock = File::create_new(dir.path().join(LOCK))?;
        lock.try_lock()?;
        let tidy = || {
            sweep();
            Ok(())
        };
        crate::jobs::run("sweep", tidy, |_| {})?;
        Ok(Self { _lock: lock, dir })
    }

    pub fn path(&self) -> &Path {
        self.dir.path()
    }
}

fn sweep() {
    let Ok(entries) = fs::read_dir(tempfile::env::temp_dir()) else {
        return;
    };
    for entry in entries.flatten() {
        if !entry.file_name().to_string_lossy().starts_with(PREFIX)
            || !entry.file_type().is_ok_and(|t| t.is_dir())
        {
            continue;
        }
        let abandoned = match File::open(entry.path().join(LOCK)) {
            Ok(lock) => lock.try_lock().is_ok(),
            // Not locked yet, or from a version that had no lock.
            Err(_) => entry.metadata().and_then(|m| m.modified()).is_ok_and(|at| {
                at.elapsed()
                    .is_ok_and(|age| age > Duration::from_secs(3600))
            }),
        };
        if abandoned {
            swept(fs::remove_dir_all(entry.path()));
        }
    }
}
