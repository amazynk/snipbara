//! Wayland, the graphics driver and PipeWire print their last words to the
//! terminal, which nobody sees after a start from the menu. All of it passes
//! through here into the journal.
use super::JOURNAL;
use crate::{errors::Fill, jobs};
use std::{
    fs::File,
    io::{self, BufRead, BufReader, Write},
    mem,
    os::fd::{AsFd, AsRawFd},
    ptr,
    sync::{
        OnceLock,
        atomic::{AtomicI32, Ordering},
    },
};

/// Where the terminal really is.
static TERMINAL: OnceLock<File> = OnceLock::new();
/// The journal, for a handler that may not do much.
static FILE: AtomicI32 = AtomicI32::new(-1);
/// Who had these signals before. Rust finds a full stack with one of them.
static EARLIER: OnceLock<[libc::sigaction; CRASHES.len()]> = OnceLock::new();
const CRASHES: [libc::c_int; 5] = [
    libc::SIGSEGV,
    libc::SIGBUS,
    libc::SIGILL,
    libc::SIGFPE,
    libc::SIGABRT,
];
const GOODBYES: [libc::c_int; 3] = [libc::SIGTERM, libc::SIGINT, libc::SIGHUP];

pub(super) fn terminal() -> Option<&'static File> {
    TERMINAL.get()
}

pub(super) fn watch(journal: &File) -> io::Result<()> {
    TERMINAL.fill(File::from(io::stderr().as_fd().try_clone_to_owned()?));
    let (reader, writer) = io::pipe()?;
    // SAFETY: Both are open, and nothing else owns the second one.
    if unsafe { libc::dup2(writer.as_raw_fd(), libc::STDERR_FILENO) } < 0 {
        return Err(io::Error::last_os_error());
    }
    let pass_on = move || {
        for line in BufReader::new(reader).split(b'\n') {
            let line = line?;
            if let Some(journal) = JOURNAL.get() {
                journal.write(format_args!("| {}", String::from_utf8_lossy(&line)));
            }
            if let Some(mut terminal) = terminal() {
                drop(terminal.write_all(&[&line, &b"\n"[..]].concat()));
            }
        }
        Ok(())
    };
    // It goes on until the app ends.
    drop(jobs::run("journal", pass_on, drop).map_err(io::Error::other)?);
    FILE.store(journal.as_raw_fd(), Ordering::Release);
    signals()
}

fn signals() -> io::Result<()> {
    // The first call loads a library, which no handler may do.
    #[cfg(target_env = "gnu")]
    {
        let mut one = [ptr::null_mut(); 1];
        // SAFETY: It writes at most one address.
        unsafe { libc::backtrace(one.as_mut_ptr(), 1) };
    }
    // SAFETY: All zeros is a valid action.
    let mut earlier = [unsafe { mem::zeroed::<libc::sigaction>() }; CRASHES.len()];
    for (signal, before) in CRASHES.into_iter().zip(&mut earlier) {
        // SAFETY: It only fills in `before`.
        unsafe { libc::sigaction(signal, ptr::null(), before) };
    }
    EARLIER.fill(earlier);
    let crash: extern "C" fn(libc::c_int) = crashed;
    let goodbye: extern "C" fn(libc::c_int) = asked;
    let all = CRASHES.map(|s| (s, crash));
    for (signal, handler) in all.into_iter().chain(GOODBYES.map(|s| (s, goodbye))) {
        // SAFETY: All zeros is a valid action, and the handlers only make
        // calls that are allowed in one.
        let failed = unsafe {
            let mut action = mem::zeroed::<libc::sigaction>();
            // `nohup` wants it to go on without its terminal.
            libc::sigaction(signal, ptr::null(), &mut action);
            if action.sa_sigaction == libc::SIG_IGN {
                continue;
            }
            action = mem::zeroed();
            action.sa_sigaction = handler as *const () as usize;
            action.sa_flags = libc::SA_ONSTACK;
            libc::sigaction(signal, &action, ptr::null_mut()) < 0
        };
        if failed {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

/// Nothing in here may ask for memory or wait for a lock.
fn put(words: &[u8]) {
    for file in [
        FILE.load(Ordering::Acquire),
        terminal().map_or(2, AsRawFd::as_raw_fd),
    ] {
        // SAFETY: The bytes are there, and a closed file only returns an error.
        unsafe { libc::write(file, words.as_ptr().cast(), words.len()) };
    }
}

/// In one piece, or a line from another thread ends up in the middle.
fn put_signal<const N: usize>(words: &[u8; N], signal: libc::c_int) {
    let signal = signal.clamp(0, 99) as u8;
    let mut line = *words;
    line[N - 3] = b'0' + signal / 10;
    line[N - 2] = b'0' + signal % 10;
    put(&line);
}

extern "C" fn crashed(signal: libc::c_int) {
    // If something in here gets stuck, that ends the app.
    // SAFETY: Allowed in a handler.
    unsafe { libc::alarm(5) };
    put_signal(b"=== Crashed with signal 00\n", signal);
    #[cfg(target_env = "gnu")]
    {
        let mut places = [ptr::null_mut(); 64];
        // SAFETY: It writes at most as many addresses as there is room for,
        // and has loaded what it needs before.
        unsafe {
            let count = libc::backtrace(places.as_mut_ptr(), places.len() as libc::c_int);
            for file in [
                FILE.load(Ordering::Acquire),
                terminal().map_or(2, AsRawFd::as_raw_fd),
            ] {
                libc::backtrace_symbols_fd(places.as_ptr(), count, file);
            }
        }
    }
    // Another thread still passes on what the driver said last.
    let moment = libc::timespec {
        tv_sec: 0,
        tv_nsec: 50_000_000,
    };
    // SAFETY: These are allowed in a handler. After it the same thing happens
    // again, and then whoever was here before ends the app.
    unsafe {
        libc::nanosleep(&moment, ptr::null_mut());
        libc::alarm(0);
        let place = CRASHES.iter().position(|s| *s == signal);
        if let Some(before) = EARLIER.get().zip(place).map(|(all, i)| &all[i]) {
            libc::sigaction(signal, before, ptr::null_mut());
        } else {
            libc::signal(signal, libc::SIG_DFL);
        }
    }
}

/// Logging out or Ctrl+C is no crash.
extern "C" fn asked(signal: libc::c_int) {
    put_signal(b"=== Ended by signal 00\n", signal);
    // SAFETY: Allowed in a handler. It ends the app once this returns.
    unsafe {
        libc::signal(signal, libc::SIG_DFL);
        libc::raise(signal);
    }
}
