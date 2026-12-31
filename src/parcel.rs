//! A file on its way to another app. A drag can start before it is written.
use crate::{capture::Frame, jobs::Work};
use anyhow::{Result, anyhow};
use snipbara_engine::errors::Fill;
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicUsize, Ordering},
        nonpoison::{Condvar, Mutex},
    },
};

/// One file on its way out. The worker fills it while a drag may already be
/// in progress.
pub struct Parcel {
    #[cfg_attr(
        target_os = "linux",
        expect(dead_code, reason = "The path has it as well")
    )]
    pub name: String,
    /// What someone sees under the pointer.
    pub picture: OnceLock<Frame>,
    file: Mutex<Option<Result<PathBuf, String>>>,
    ready: Condvar,
    writing: AtomicUsize,
}

/// How a drag ended.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Outcome {
    Dropped,
    Returned,
}

impl Parcel {
    pub fn new(name: String) -> Arc<Self> {
        Arc::new(Self {
            name,
            picture: OnceLock::new(),
            file: Mutex::new(None),
            ready: Condvar::new(),
            writing: AtomicUsize::new(0),
        })
    }

    /// A panic still releases an app waiting for the file.
    pub fn fill(
        &self,
        _: &Work,
        picture: impl FnOnce() -> Result<Frame>,
        file: impl FnOnce() -> Result<PathBuf>,
    ) {
        struct Release<'a>(&'a Parcel);
        impl Drop for Release<'_> {
            fn drop(&mut self) {
                self.0.settle(Err(anyhow!("The export stopped")));
            }
        }
        let release = Release(self);
        // The picture only decorates the pointer. The file matters more.
        if let Ok(frame) = picture() {
            self.picture.fill(frame);
        }
        self.settle(file());
        drop(release);
    }

    fn settle(&self, result: Result<PathBuf>) {
        let mut file = self.file.lock();
        if file.is_none() {
            *file = Some(result.map_err(|e| format!("{e:#}")));
            self.ready.notify_all();
        }
    }

    pub fn file(&self) -> Option<Result<PathBuf>> {
        let file = self.file.lock().clone()?;
        Some(file.map_err(|e| anyhow!(e)))
    }

    /// Another app waits for it, or reads it right now.
    pub fn writing(&self) -> bool {
        self.writing.load(Ordering::Acquire) != 0
    }

    /// Hand it over as soon as it is written. This waits until then, so never
    /// call it on the main thread.
    pub fn deliver(&self, hand: impl FnOnce(&Path) -> Result<(), String>) -> Result<(), String> {
        self.writing.fetch_add(1, Ordering::AcqRel);
        let result = self.wait().and_then(|file| hand(&file));
        self.writing.fetch_sub(1, Ordering::AcqRel);
        result
    }

    fn wait(&self) -> Result<PathBuf, String> {
        let mut file = self.file.lock();
        loop {
            if let Some(result) = &*file {
                return result.clone();
            }
            self.ready.wait(&mut file);
        }
    }
}
