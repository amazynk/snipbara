//! Reads the words in a picture on Linux, with Tesseract. KDE brings it along
//! for its own screenshots. Nothing gets loaded before someone wants to read,
//! and Snipbara works without it, so it is no dependency. Apache-2.0.
#[cfg(target_os = "linux")]
mod library;
#[cfg_attr(
    not(target_os = "linux"),
    expect(dead_code, reason = "Only its test runs here")
)]
mod paper;
#[cfg(target_os = "linux")]
pub use library::{read, there};

use crate::capture::Area;
use std::ops::Range;

/// Tesseract isn’t installed, or has no language.
#[derive(Debug)]
pub struct Missing;

impl std::error::Error for Missing {}

impl std::fmt::Display for Missing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Reading text needs Tesseract and a language for it")
    }
}

/// A line of text in a picture.
pub struct Row {
    pub text: String,
    pub area: Area,
    /// The bytes of each word and where it is.
    pub words: Vec<(Range<usize>, Area)>,
}
