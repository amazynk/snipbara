//! Files that other apps got from us, for as long as they may read them.
use super::*;
use tempfile::TempDir;

/// Apps that upload a file can read it long after the drop.
const KEEP: Duration = Duration::from_secs(60 * 60);

/// Counts what was copied, by anyone.
#[cfg(target_os = "macos")]
pub(super) fn copies() -> isize {
    crate::macos::copies()
}

/// Nobody tells us when another app copies something. So a copied file stays
/// until the next one of ours, or until Snipbara quits.
#[cfg(target_os = "linux")]
pub(super) const fn copies() -> isize {
    0
}

/// Folders of files that other apps may still read.
#[derive(Default)]
pub(super) struct Sent {
    folders: Vec<(Instant, TempDir)>,
    /// A file that was copied, and what the clipboard counted then. It can be
    /// pasted for as long as nothing else has been copied.
    copied: Option<(isize, PathBuf)>,
    /// Writes the end of that file.
    #[cfg(target_os = "macos")]
    finishing: Option<Job<(), Instant>>,
}

impl Sent {
    pub fn copied(&mut self, file: PathBuf) {
        self.copied = Some((copies(), file));
    }

    #[cfg(target_os = "macos")]
    pub fn finish(&mut self, job: Option<Job<(), Instant>>) {
        self.finishing = job;
    }

    pub fn park(&mut self, folders: impl IntoIterator<Item = TempDir>) {
        let copied = self.copied.take();
        self.copied = copied.filter(|(count, _)| *count == copies());
        let pastes = |folder: &TempDir| {
            let copied = self.copied.as_ref();
            copied.is_some_and(|(_, file)| file.starts_with(folder.path()))
        };
        self.folders
            .retain(|(at, folder)| at.elapsed() < KEEP || pastes(folder));
        let folders = folders.into_iter().map(|folder| (Instant::now(), folder));
        self.folders.extend(folders);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Someone copies a recording, has lunch, sends another card away and
    /// pastes. The file was gone by then.
    #[test]
    fn a_copied_file_stays_until_something_else_is_copied() -> Result<()> {
        let Some(long_ago) = Instant::now().checked_sub(KEEP * 2) else {
            // This computer has only just started.
            return Ok(());
        };
        let mut sent = Sent::default();
        let folder = || tempfile::tempdir().map(|folder| (long_ago, folder));
        sent.folders = vec![folder()?, folder()?];
        let [other, copied] = [0, 1].map(|i| sent.folders[i].1.path().to_owned());
        sent.copied(copied.join("Recording.mp4"));
        sent.park([]);
        assert!(copied.exists() && !other.exists());
        sent.copied = Some((copies() - 1, copied.join("Recording.mp4")));
        sent.park([]);
        assert!(!copied.exists());
        Ok(())
    }
}
