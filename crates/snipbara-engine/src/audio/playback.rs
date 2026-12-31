use super::{AudioMix, Sound, Splice, Stereo, Stretch, platform, sample_time, tracks::Gains};
use crate::errors::Fill;
use crate::jobs::{self, Wake};
use anyhow::{Result, anyhow};
use std::{
    cell::{Cell, RefCell},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, AtomicU16, Ordering},
    },
    time::Instant,
};

impl Sound {
    pub(crate) fn play(&self, parts: Vec<Stretch>, mix: AudioMix, wake: Wake) -> Result<Player> {
        let gains = mix.gains();
        let state = Arc::new(State {
            gains: AtomicU16::new(u16::from_ne_bytes(gains.0)),
            ..State::default()
        });
        let splice = Splice::new(self.clone(), parts);
        let mut output = Output {
            previous: Cell::new(gains),
            sound: self.clone(),
            length: splice.len(),
            splice: RefCell::new(splice),
            state: state.clone(),
            wake: wake.clone(),
        };
        let broken = state.clone();
        jobs::run(
            "audio-playback",
            move || platform::play(&mut output),
            move |result| {
                if let Err(e) = result {
                    broken.error.fill(e.to_string());
                    wake();
                }
            },
        )?;
        Ok(Player(state))
    }
}

#[derive(Default)]
struct State {
    stopped: AtomicBool,
    gains: AtomicU16,
    epoch: OnceLock<Instant>,
    error: OnceLock<String>,
}

/// Dropping the handle immediately requests playback cancellation.
pub struct Player(Arc<State>);
impl Player {
    /// Apply both levels at the next buffer without changing the playback clock.
    pub fn set_mix(&self, mix: AudioMix) {
        self.0
            .gains
            .store(u16::from_ne_bytes(mix.gains().0), Ordering::Relaxed);
    }
    pub fn started(&self) -> Result<Option<Instant>> {
        if let Some(error) = self.0.error.get() {
            return Err(anyhow!("{error}"));
        }
        Ok(self.0.epoch.get().copied())
    }
}
impl Drop for Player {
    fn drop(&mut self) {
        self.0.stopped.store(true, Ordering::Release);
    }
}

#[derive(Clone)]
pub(super) struct Output {
    sound: Sound,
    previous: Cell<Gains>,
    splice: RefCell<Splice>,
    length: u64,
    state: Arc<State>,
    wake: Wake,
}
impl Output {
    pub(super) fn start(&self) {
        if self.state.epoch.set(Instant::now()).is_ok() {
            (self.wake)();
        }
    }
    pub(super) fn stopped(&self) -> bool {
        self.state.stopped.load(Ordering::Acquire)
            || self
                .state
                .epoch
                .get()
                .is_some_and(|t| t.elapsed() >= sample_time(self.length))
    }
    pub(super) fn read(&self, offset: u64, count: usize) -> Result<Vec<Stereo>> {
        if offset >= self.length || count == 0 {
            return Ok(Vec::new());
        }
        let next = Gains(self.state.gains.load(Ordering::Relaxed).to_ne_bytes());
        let fetch = |at, count| {
            let previous = self.previous.replace(next);
            self.sound.render(at, count, previous, next)
        };
        self.splice.borrow_mut().read(offset, count, &fetch)
    }
}
