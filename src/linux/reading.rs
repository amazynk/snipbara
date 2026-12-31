//! What Tesseract reads, for the search, copying text and private details.
//! Faces, codes and speech need something of their own, which Linux hasn't.
use crate::{
    analysis::{Batch, Code, Line, Word},
    capture::{Area, Frame},
    jobs::Work,
    secret,
};
use anyhow::Result;
use snipbara_engine::letters;
use std::ops::Range;

/// Nothing here can read text yet, but it is one command away.
#[derive(Debug)]
pub struct Missing {
    pub command: Option<&'static str>,
}

impl Missing {
    fn new() -> Self {
        let about = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
        Self {
            command: command(&about),
        }
    }

    pub const fn why(&self) -> &'static str {
        match self.command {
            Some(_) => "Reading text needs Tesseract",
            None => "Reading text needs Tesseract with English. Install both and try again.",
        }
    }

    /// Where a line has little room.
    pub fn lines(&self) -> String {
        match self.command {
            Some(command) => format!("To look inside pictures, install Tesseract:\n{command}"),
            None => self.why().into(),
        }
    }
}

impl std::error::Error for Missing {}

impl std::fmt::Display for Missing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.why())?;
        match self.command {
            Some(command) => write!(f, ". Install it with: {command}"),
            None => Ok(()),
        }
    }
}

/// How this kind of Linux installs it. `about` is its `os-release`, which
/// names itself and what it is made from.
fn command(about: &str) -> Option<&'static str> {
    let names = about
        .lines()
        .filter_map(|line| line.strip_prefix("ID=").or(line.strip_prefix("ID_LIKE=")))
        .flat_map(|names| names.trim_matches('"').split(' '));
    names.into_iter().find_map(|name| {
        Some(match name {
            "debian" | "ubuntu" => "sudo apt install tesseract-ocr",
            "fedora" | "rhel" => "sudo dnf install tesseract tesseract-langpack-eng",
            "arch" => "sudo pacman -S tesseract tesseract-data-eng",
            "suse" | "opensuse" => {
                "sudo zypper install tesseract-ocr tesseract-ocr-traineddata-english"
            }
            _ => return None,
        })
    })
}

pub fn read(frame: Frame, tile: Area, tick: u64, _: bool, work: &Work) -> Result<Batch> {
    let here = |a: Area| Area {
        x: a.x + tile.x,
        y: a.y + tile.y,
        ..a
    };
    let lines = letters::read(&frame, work).map_err(|e| {
        if e.is::<letters::Missing>() {
            Missing::new().into()
        } else {
            e
        }
    })?;
    let lines = lines.into_iter().map(|row| Line {
        area: here(row.area),
        words: row
            .words
            .into_iter()
            .map(|(bytes, area)| Word {
                bytes,
                area: here(area),
                tick,
            })
            .collect(),
        text: row.text,
        until: u64::MAX,
    });
    Ok(Batch {
        lines: lines.collect(),
        masks: vec![],
    })
}

pub fn codes(_: Frame, _: Area, _: &Work) -> Result<Vec<Code>> {
    Ok(vec![])
}

/// No service of the system knows these shapes, so our own rules look for them.
pub struct Detector;

impl Detector {
    pub fn new() -> Result<Self> {
        Ok(Self)
    }

    pub fn find(&self, text: &str) -> Vec<(Range<usize>, &'static str)> {
        let phones = secret::phone::find(text).into_iter().map(|r| (r, "Phone"));
        let places = secret::place::find(text)
            .into_iter()
            .map(|r| (r, "Address"));
        phones.chain(places).collect()
    }
}

#[test]
fn every_kind_of_linux_gets_its_own_command() {
    let neon = "NAME=\"KDE neon\"\nID=neon\nID_LIKE=\"ubuntu debian\"\n";
    assert_eq!(command(neon), Some("sudo apt install tesseract-ocr"));
    assert!(command("ID=arch\n").is_some_and(|c| c.contains("pacman")));
    assert!(command("ID=nixos\nVERSION_ID=\"26.11\"\n").is_none());
}
