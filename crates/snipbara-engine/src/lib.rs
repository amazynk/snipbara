//! Snipbara's headless capture and editing engine.
//! A session moves into a recorder. Only a finalized clip can be shared.
#![deny(unsafe_op_in_unsafe_fn)]
#![feature(nonpoison_condvar, nonpoison_mutex, oneshot_channel, sync_nonpoison)]
#![cfg_attr(
    test,
    allow(clippy::disallowed_methods, reason = "Nothing waits for a test")
)]

#[cfg(all(target_os = "macos", not(target_arch = "aarch64")))]
compile_error!("Snipbara for Mac requires Apple Silicon.");

mod activity;
mod audio;
pub use audio::{AudioLevels, AudioMix, AudioSources, Source as AudioTrack, TrackLevel};
/// Microphones, and the system's permission for them.
#[cfg(target_os = "macos")]
pub mod microphone {
    pub use crate::audio::macos::{Access, Microphone, access, list, request};
}
pub mod backdrop;
pub mod camera;
pub mod capture;
mod changes;
pub use changes::Changes;
pub mod errors;
pub mod font;
mod frame;
pub mod jobs;
pub mod journal;
mod kept;
#[cfg(any(target_os = "linux", test))]
pub mod letters;
mod margins;
pub use original::Original;
pub mod markup;
pub mod media;
mod original;
pub mod pointer;
#[cfg(target_os = "linux")]
pub mod portal;
pub mod review;
mod turn;
pub use turn::Turn;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FrameRate {
    Fps30,
    Fps60,
}
impl FrameRate {
    pub const fn samples_per_frame(self) -> u64 {
        (audio::RATE / self.fps()) as u64
    }

    pub const fn fps(self) -> u32 {
        match self {
            Self::Fps30 => 30,
            Self::Fps60 => 60,
        }
    }
}
