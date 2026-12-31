//! What went wrong and when, in a file that someone can send along with a bug
//! report. It never says what was captured: no recognized text, no pictures.
use crate::errors::Fill;
use std::{
    backtrace::Backtrace,
    fmt,
    fs::{self, File, OpenOptions},
    hash::{DefaultHasher, Hash, Hasher},
    io::{self, Read, Seek, SeekFrom, Write},
    panic,
    path::Path,
    sync::{
        OnceLock,
        atomic::{AtomicU64, Ordering},
    },
    thread,
    time::{Instant, SystemTime, UNIX_EPOCH},
};

#[cfg(target_os = "linux")]
mod linux;

/// Write a line to the journal and to the terminal, if there is one. Unlike
/// this, `eprintln!` ends the app when its terminal is closed or the disk is
/// full.
#[macro_export]
macro_rules! note {
    ($($words:tt)*) => {
        $crate::journal::note(format_args!($($words)*))
    };
}

/// An app that has a lot to say starts a new file after this many bytes.
const ENOUGH: u64 = 1 << 20;
/// No matter how much goes wrong, the disk doesn't fill up.
const MOST: u64 = 4 << 20;
const MARK: &str = "=== ";
const ENDED: &str = "=== Ended";

struct Journal {
    file: File,
    start: Instant,
    written: AtomicU64,
    /// What it said last, and how often it has said it again since then.
    last: AtomicU64,
    again: AtomicU64,
}

static JOURNAL: OnceLock<Journal> = OnceLock::new();

impl Journal {
    fn new(file: File) -> Self {
        Self {
            file,
            start: Instant::now(),
            written: AtomicU64::new(0),
            last: AtomicU64::new(0),
            again: AtomicU64::new(0),
        }
    }

    /// A driver can repeat itself with every picture. That must not push out
    /// what a bug report is about, so it only counts then, in ever larger
    /// steps. No lock, because a panic can come from anywhere.
    fn write(&self, words: fmt::Arguments<'_>) {
        let words = words.to_string();
        let mut hasher = DefaultHasher::new();
        words.hash(&mut hasher);
        let hash = hasher.finish();
        if self.last.swap(hash, Ordering::Relaxed) != hash {
            self.again.store(0, Ordering::Relaxed);
            return self.line(&words);
        }
        let again = self.again.fetch_add(1, Ordering::Relaxed) + 1;
        if again.is_power_of_two() {
            self.line(&format!("(the same {again} more times)"));
        }
    }

    /// Whatever came before, there is room for this.
    fn reason(&self, words: fmt::Arguments<'_>) {
        self.written.store(0, Ordering::Relaxed);
        self.write(words);
    }

    fn line(&self, words: &str) {
        let time = self.start.elapsed().as_secs_f64();
        let line = format!("{time:9.3} {words}\n");
        let before = self.written.fetch_add(line.len() as u64, Ordering::Relaxed);
        if before < MOST {
            self.put(&line);
        }
    }

    /// One call, so lines from two threads never mix.
    fn put(&self, line: &str) {
        // Nothing is left to complain to.
        drop((&self.file).write_all(line.as_bytes()));
    }
}

/// `note!` is easier to write.
pub fn note(words: fmt::Arguments<'_>) {
    if let Some(journal) = JOURNAL.get() {
        journal.write(words);
    }
    say(format_args!("{words}\n"));
}

/// The terminal may be gone.
fn say(words: fmt::Arguments<'_>) {
    #[cfg(target_os = "linux")]
    if let Some(mut terminal) = linux::terminal() {
        return drop(terminal.write_fmt(words));
    }
    drop(io::stderr().write_fmt(words));
}

/// How the time before this one ended.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Before {
    /// As it should. Nobody can tell while another Snipbara still writes.
    Fine,
    /// In the middle of something.
    Broken,
}

/// Keep a journal from now on. It has everything that `note!` gets, every
/// panic and, on Linux, what other libraries print and where a crash was.
pub fn keep(path: &Path, about: fmt::Arguments<'_>) -> io::Result<Before> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let mut file = open(path)?;
    if file.try_lock().is_err() {
        return Ok(Before::Fine);
    }
    let before = ending(&mut file)?;
    if file.metadata()?.len() > ENOUGH {
        fs::rename(path, path.with_extension("old.txt"))?;
        file = open(path)?;
        file.try_lock()?;
    }
    let journal = Journal::new(file);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |t| t.as_secs());
    journal.put(&format!("{MARK}{about}, {}\n", date(now)));
    JOURNAL.fill(journal);
    panic::set_hook(Box::new(|panic| {
        let words = panic.payload_as_str().unwrap_or("no reason");
        let place = panic.location().map(ToString::to_string);
        let thread = thread::current();
        let words = format!(
            "Panic in {} at {}: {words}\n{}",
            thread.name().unwrap_or("a thread"),
            place.as_deref().unwrap_or("an unknown place"),
            Backtrace::force_capture()
        );
        if let Some(journal) = JOURNAL.get() {
            journal.reason(format_args!("{words}"));
        }
        say(format_args!("{words}\n"));
    }));
    #[cfg(target_os = "linux")]
    if let Some(journal) = JOURNAL.get() {
        linux::watch(&journal.file)?;
    }
    Ok(before)
}

fn open(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true).append(true).create(true);
    // It has the names of files.
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)
}

/// Nothing went wrong until here.
pub fn end() {
    if let Some(journal) = JOURNAL.get() {
        journal.put(&format!("{ENDED}\n"));
    }
}

/// The last part of the journal, to send along.
pub fn recent(path: &Path) -> io::Result<String> {
    tail(&mut File::open(path)?)
}

fn tail(file: &mut File) -> io::Result<String> {
    let from = file.metadata()?.len().saturating_sub(64 << 10);
    file.seek(SeekFrom::Start(from))?;
    let mut bytes = vec![];
    file.read_to_end(&mut bytes)?;
    let text = String::from_utf8_lossy(&bytes);
    // The first line has lost its beginning.
    let whole = if from == 0 {
        &text
    } else {
        text.split_once('\n').map_or("", |(_, rest)| rest)
    };
    Ok(whole.to_owned())
}

fn ending(file: &mut File) -> io::Result<Before> {
    let text = tail(file)?;
    let last = text.lines().rfind(|line| line.starts_with(MARK));
    Ok(match last {
        Some(line) if line.starts_with(ENDED) => Before::Fine,
        // It had so much to say that its beginning is far away.
        None if !text.is_empty() => Before::Broken,
        None => Before::Fine,
        Some(_) => Before::Broken,
    })
}

/// Like 2026-12-28 16:35 UTC.
fn date(seconds: u64) -> String {
    let (days, rest) = (seconds / 86_400, seconds % 86_400);
    // Years start in March here, so a leap day is the last one of its year.
    let days = days + 719_468;
    let (era, day) = (days / 146_097, days % 146_097);
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let day = day - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    let year = year + era * 400 + u64::from(month <= 2);
    let (hour, minute) = (rest / 3600, rest % 3600 / 60);
    format!("{year}-{month:02}-{day:02} {hour:02}:{minute:02} UTC")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_are_right() {
        assert_eq!(date(0), "1970-01-01 00:00 UTC");
        assert_eq!(date(1_709_164_800), "2024-02-29 00:00 UTC");
        assert_eq!(date(1_798_475_700), "2026-12-28 16:35 UTC");
        assert_eq!(date(4_102_444_799), "2099-12-31 23:59 UTC");
    }

    #[test]
    fn a_noisy_driver_leaves_room_for_the_reason() {
        let mut file = tempfile::tempfile().unwrap();
        let journal = Journal::new(file.try_clone().unwrap());
        for _ in 0..100_000 {
            journal.write(format_args!("The same with every picture"));
        }
        assert!(tail(&mut file).unwrap().lines().count() < 20);
        // Two of them take turns, so none of them repeats itself.
        for i in 0..MOST / 100 {
            journal.write(format_args!("{:200}", i % 2));
        }
        journal.reason(format_args!("Panic in main"));
        assert!(tail(&mut file).unwrap().ends_with("Panic in main\n"));
        assert!(file.metadata().unwrap().len() < MOST + 1000);
    }

    #[test]
    fn a_journal_without_an_end_tells_of_a_crash() {
        let mut file = tempfile::tempfile().unwrap();
        for (more, before) in [
            ("", Before::Fine),
            ("=== Snipbara 1\n    0.001 Home\n", Before::Broken),
            ("=== Ended\n", Before::Fine),
            ("=== Snipbara 1\n", Before::Broken),
            ("=== Crashed with signal 11\n", Before::Broken),
            ("=== Snipbara 1\n=== Ended by signal 15\n", Before::Fine),
            ("=== Snipbara 1\n", Before::Broken),
            (&"    0.002 A driver\n".repeat(9000), Before::Broken),
        ] {
            file.write_all(more.as_bytes()).unwrap();
            assert_eq!(
                ending(&mut file).unwrap(),
                before,
                "after {:?}",
                more.get(..30)
            );
        }
    }
}
