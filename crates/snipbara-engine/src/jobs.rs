//! Work that takes a while. It runs on a thread of its own and wakes the event
//! loop when there is something new, so nothing polls while the UI is idle.
use crate::errors::told;
use anyhow::{Result, anyhow, ensure};
use std::{
    ops::Range,
    panic::{self, AssertUnwindSafe},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU8, Ordering},
        oneshot::{self, Receiver, TryRecvError},
    },
    thread::{self, JoinHandle},
};

/// Called from worker threads when new data is available. A UI can use an
/// event-loop proxy. A headless caller can unpark its waiting thread.
pub type Wake = Arc<dyn Fn() + Send + Sync>;

struct State {
    wanted: AtomicBool,
    percent: AtomicU8,
    wake: Wake,
}

/// Only a thread that may take its time has one. Whatever decodes, recognizes
/// or moves a capture asks for it, so none of that can hold up a window. It
/// also knows when nobody wants the result any more.
pub struct Work {
    state: Arc<State>,
    /// What its reports fill of the whole progress.
    part: Range<u8>,
}

impl Work {
    fn new(wake: Wake) -> Self {
        let state = State {
            wanted: AtomicBool::new(true),
            percent: AtomicU8::new(0),
            wake,
        };
        Self {
            state: Arc::new(state),
            part: 0..100,
        }
    }

    /// The same work for one of several steps. That step counts to 100 by
    /// itself and only fills this part of the whole.
    #[must_use]
    pub fn step(&self, part: Range<u8>) -> Self {
        Self {
            state: self.state.clone(),
            part: self.scaled(part.start)..self.scaled(part.end),
        }
    }

    fn scaled(&self, percent: u8) -> u8 {
        let Range { start, end } = self.part;
        let long = u16::from(end.saturating_sub(start));
        start + (long * u16::from(percent.min(100)) / 100) as u8
    }

    /// For tests and for programs without anything to keep responsive.
    pub fn headless() -> Self {
        Self::new(Arc::new(|| {}))
    }

    pub fn wanted(&self) -> bool {
        self.state.wanted.load(Ordering::Acquire)
    }

    /// Fails once nobody wants the result, to get out of a loop.
    pub fn check(&self) -> Result<()> {
        ensure!(self.wanted(), "Cancelled");
        Ok(())
    }

    /// Say how much is done, in percent. Fails like `check`.
    pub fn report(&self, percent: u8) -> Result<()> {
        let percent = self.scaled(percent);
        if self.state.percent.swap(percent, Ordering::AcqRel) != percent {
            (self.state.wake)();
        }
        self.check()
    }
}

struct Lease(Arc<State>);

impl Lease {
    fn cancel(&self) {
        self.0.wanted.store(false, Ordering::Release);
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        self.cancel();
    }
}

/// Whoever waits for work has one of these. Dropping it cancels the work.
/// What is needed once the result is there can wait `with` it.
pub struct Job<T, W = ()> {
    result: Receiver<Result<T>>,
    lease: Lease,
    pub with: W,
}

impl<T> Job<T> {
    pub fn with<W>(self, with: W) -> Job<T, W> {
        let Self { result, lease, .. } = self;
        Job {
            result,
            lease,
            with,
        }
    }
}

impl<T, W> Job<T, W> {
    /// Go on waiting. The work ends as soon as it notices.
    pub fn cancel(&self) {
        self.lease.cancel();
    }

    pub fn wanted(&self) -> bool {
        self.lease.0.wanted.load(Ordering::Acquire)
    }

    pub fn percent(&self) -> u8 {
        self.lease.0.percent.load(Ordering::Acquire)
    }

    /// The result and what waited for it, or the job again.
    pub fn finish(self) -> std::result::Result<(Result<T>, W), Self> {
        let Self {
            result,
            lease,
            with,
        } = self;
        match result.try_recv() {
            Ok(result) => Ok((result, with)),
            Err(TryRecvError::Empty(result)) => Err(Self {
                result,
                lease,
                with,
            }),
            Err(TryRecvError::Disconnected) => {
                Ok((Err(anyhow!("This stopped unexpectedly")), with))
            }
        }
    }
}

/// Start a thread for something that goes on for a while. `end` hears how it
/// went, after a panic as well, so nobody waits for it in vain.
pub fn run<T, R: Send + 'static>(
    name: &str,
    task: impl FnOnce() -> Result<T> + Send + 'static,
    end: impl FnOnce(Result<T>) -> R + Send + 'static,
) -> Result<JoinHandle<R>> {
    let body = move || {
        // Whatever it was changing at that moment has gone with it.
        let result = panic::catch_unwind(AssertUnwindSafe(task));
        end(result.unwrap_or_else(|_| Err(anyhow!("This stopped unexpectedly"))))
    };
    let thread = thread::Builder::new().name(format!("snipbara-{name}"));
    #[allow(clippy::disallowed_methods, reason = "Every other thread starts here")]
    Ok(thread.spawn(body)?)
}

/// Stay until this is over. How it went was told at its end.
pub fn wait<T>(thread: JoinHandle<T>) {
    drop(thread.join());
}

pub fn work<T: Send + 'static>(
    wake: Wake,
    task: impl FnOnce(&Work) -> Result<T> + Send + 'static,
) -> Job<T> {
    let (tx, result) = oneshot::channel();
    let work = Work::new(wake.clone());
    let lease = Lease(work.state.clone());
    let done = wake.clone();
    let started = run(
        "work",
        move || task(&work),
        move |result| {
            // Nobody may be waiting any more.
            told(tx.send(result));
            done();
        },
    );
    if started.is_err() {
        // The sender is gone, so whoever wakes up can see that nothing comes.
        wake();
    }
    Job {
        result,
        lease,
        with: (),
    }
}

/// Take the result out once it is there. That empties the slot, so nobody can
/// ask twice or wait for work that has ended.
pub fn finished<T>(slot: &mut Option<Job<T>>) -> Option<Result<T>> {
    finished_with(slot).map(|(result, ())| result)
}

/// The same with what waited for it.
pub fn finished_with<T, W>(slot: &mut Option<Job<T, W>>) -> Option<(Result<T>, W)> {
    match slot.take()?.finish() {
        Ok(done) => Some(done),
        Err(job) => {
            *slot = Some(job);
            None
        }
    }
}

/// The window waited for ever for a worker that had panicked.
#[test]
fn a_worker_that_panics_wakes_whoever_waits_for_it() {
    let (tx, rx) = std::sync::mpsc::channel();
    let wake: Wake = Arc::new(move || {
        told(tx.send(()));
    });
    // Without a message in the output of the tests.
    let task = |_: &Work| -> Result<()> { std::panic::resume_unwind(Box::new(())) };
    let mut slot = Some(work(wake, task));
    rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
    assert!(finished(&mut slot).unwrap().is_err());
    assert!(slot.is_none());
}

#[test]
fn a_step_fills_its_part_of_the_whole() {
    let work = Work::headless();
    let step = work.step(20..80);
    let percent = |work: &Work, done| {
        work.report(done).unwrap();
        work.state.percent.load(Ordering::Acquire)
    };
    assert_eq!([0, 50, 100].map(|n| percent(&step, n)), [20, 50, 80]);
    assert_eq!(percent(&step.step(50..100), 0), 50);
    assert_eq!(percent(&work, 100), 100);
}
