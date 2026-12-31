//! How large the result is, in pixels and on the disk.
use super::*;

/// Size of the finished file, once somebody asks for it.
#[derive(Clone, Copy)]
pub enum Weight {
    Measuring,
    About(u64),
    Unknown,
}

pub fn amount(bytes: u64) -> String {
    match bytes as f64 / 1000. {
        kb if kb < 1. => format!("{bytes} bytes"),
        kb if kb < 999.5 => format!("{kb:.0} KB"),
        kb if kb < 9950. => format!("{:.1} MB", kb / 1000.),
        kb if kb < 999_500. => format!("{:.0} MB", kb / 1000.),
        kb => format!("{:.1} GB", kb / 1_000_000.),
    }
}

pub(super) fn dimensions(ed: &Editor) -> String {
    let (across, down) = ed.edit.output();
    format!("{across} × {down}")
}

impl Weight {
    pub(super) fn text(self) -> String {
        match self {
            Self::Measuring => "Estimating…".into(),
            Self::About(bytes) => format!("about {}", amount(bytes)),
            Self::Unknown => String::new(),
        }
    }
}
