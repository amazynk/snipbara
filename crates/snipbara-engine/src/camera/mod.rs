//! The webcam beside a recording. It becomes a movie of its own, so it can be
//! moved, resized or hidden afterwards.
mod face;
#[cfg(target_os = "macos")]
mod macos;
mod sample;

use crate::{
    capture::{Snapshot, SourceFrame},
    jobs,
};
use anyhow::Result;
pub use face::{Bubble, Face, Shape};
#[cfg(target_os = "macos")]
pub use macos::{access, request};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        nonpoison::{Condvar, Mutex},
    },
    time::{Duration, Instant},
};

#[derive(Default)]
struct Latest {
    count: u64,
    frame: Option<(SourceFrame, Instant)>,
    error: Option<String>,
}

pub(crate) struct Feed {
    latest: Mutex<Latest>,
    changed: Condvar,
    stopped: AtomicBool,
    seen: Seen,
}

/// Gets every new picture on the thread of the camera.
type Seen = Box<dyn Fn(&Snapshot) + Send + Sync>;

impl Feed {
    fn done(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }

    fn push(&self, frame: SourceFrame, at: Instant) {
        (self.seen)(&Snapshot(frame.clone()));
        let old = {
            let mut latest = self.latest.lock();
            latest.count += 1;
            latest.frame.replace((frame, at))
        };
        // Releasing a buffer can call back into the camera.
        drop(old);
        self.changed.notify_all();
    }

    fn fail(&self, error: String) {
        self.latest.lock().error = Some(error);
        self.changed.notify_all();
    }
}

struct Running(Arc<Feed>);
impl Drop for Running {
    fn drop(&mut self) {
        self.0.stopped.store(true, Ordering::Release);
        self.0.changed.notify_all();
    }
}

/// A camera that is switched on. It switches off with the last clone.
#[derive(Clone)]
pub struct Camera(Arc<Running>);

impl Camera {
    /// Returns before the first picture. `seen` gets every new one and has to
    /// be quick.
    #[cfg(target_os = "macos")]
    pub fn open(seen: impl Fn(&Snapshot) + Send + Sync + 'static) -> Result<Self> {
        Self::start(Box::new(seen), macos::run)
    }

    /// Moving shapes for trying the controls without a camera.
    pub fn sample(seen: impl Fn(&Snapshot) + Send + Sync + 'static) -> Result<Self> {
        Self::start(Box::new(seen), sample::run)
    }

    fn start(seen: Seen, run: fn(&Arc<Feed>) -> Result<()>) -> Result<Self> {
        let feed = Arc::new(Feed {
            latest: Mutex::default(),
            changed: Condvar::new(),
            stopped: AtomicBool::new(false),
            seen,
        });
        let (worker, broken) = (feed.clone(), feed.clone());
        jobs::run(
            "camera",
            move || run(&worker),
            move |result| {
                if let Err(e) = result {
                    broken.fail(e.to_string());
                }
            },
        )?;
        Ok(Self(Arc::new(Running(feed))))
    }

    /// Why it stopped, or never started.
    pub fn error(&self) -> Option<String> {
        self.0.0.latest.lock().error.clone()
    }

    /// Wait for a picture after number `seen`.
    pub(crate) fn next(&self, seen: u64, wait: Duration) -> Option<(u64, SourceFrame, Instant)> {
        let mut latest = self.0.0.latest.lock();
        let changed = &self.0.0.changed;
        changed.wait_timeout_while(&mut latest, wait, |l| l.count == seen);
        let (frame, at) = latest.frame.clone().filter(|_| latest.count != seen)?;
        Some((latest.count, frame, at))
    }
}

/// Nobody was told, and the movie went on with the last picture.
#[test]
fn a_camera_that_panics_says_so() {
    let broken = |_: &Arc<Feed>| std::panic::resume_unwind(Box::new(()));
    let camera = Camera::start(Box::new(|_| {}), broken).unwrap();
    let start = Instant::now();
    while camera.error().is_none() {
        assert!(start.elapsed() < Duration::from_secs(5));
        std::thread::yield_now();
    }
}
