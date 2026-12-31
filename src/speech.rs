//! Who turns speech into text on this computer. Whisper is there for people who
//! installed it, on every system. The Mac has something of its own as well.
mod hear;
mod whisper;

use crate::jobs::Work;
#[cfg(not(target_os = "macos"))]
use anyhow::Context;
use anyhow::Result;
use std::{
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        nonpoison::Mutex,
    },
    time::{Duration, Instant},
};

#[cfg(target_os = "macos")]
pub use hear::voice_notes;
pub use hear::{captions, said};
use whisper::Whisper;

/// A word or a few that belong together, in seconds from the start.
pub struct Heard {
    pub text: String,
    pub from: f64,
    pub until: f64,
}

/// Someone wants Whisper where there is something else too.
static WHISPER: AtomicBool = AtomicBool::new(true);

/// What the settings say. Every search and every export asks for this.
#[cfg(target_os = "macos")]
pub fn prefer_whisper(on: bool) {
    WHISPER.store(on, Ordering::Release);
}

/// Whisper, if someone has it. Whoever draws a window can ask for it as well,
/// so this only looks at the disk now and then.
fn whisper() -> Option<Whisper> {
    const FRESH: Duration = Duration::from_secs(20);
    static FOUND: Mutex<Option<(Instant, Option<Whisper>)>> = Mutex::new(None);
    let mut found = FOUND.lock();
    if let Some((at, whisper)) = &*found
        && at.elapsed() < FRESH
    {
        return whisper.clone();
    }
    let whisper = Whisper::find();
    *found = Some((Instant::now(), whisper.clone()));
    whisper
}

/// Whether anything here can listen.
pub fn here() -> bool {
    cfg!(target_os = "macos") || whisper().is_some()
}

pub enum Listener {
    Whisper(Whisper),
    #[cfg(target_os = "macos")]
    System(crate::macos::speech::Search),
}

impl Listener {
    pub fn start(work: &Work) -> Result<Self> {
        work.check()?;
        let whisper = whisper().filter(|_| WHISPER.load(Ordering::Acquire));
        #[cfg(target_os = "macos")]
        return whisper.map_or_else(
            || crate::macos::speech::Search::start(work).map(Self::System),
            |whisper| Ok(Self::Whisper(whisper)),
        );
        #[cfg(not(target_os = "macos"))]
        whisper
            .map(Self::Whisper)
            .context("Install whisper.cpp and a model to turn speech into text")
    }

    /// How much sound it gets at once, in seconds. Whisper has to read its
    /// model again every time.
    pub const fn reach(&self) -> u64 {
        match self {
            Self::Whisper(_) => 120,
            #[cfg(target_os = "macos")]
            Self::System(_) => 30,
        }
    }

    /// Words the way people write them, with the space after each.
    pub fn sentences(&self, file: &Path, work: &Work) -> Result<Vec<Heard>> {
        match self {
            Self::Whisper(whisper) => whisper.listen(file, work),
            #[cfg(target_os = "macos")]
            Self::System(search) => search.sentences(file, work),
        }
    }
}

#[cfg(target_os = "macos")]
impl Listener {
    /// Bare words to compare with a search.
    pub fn words(&self, file: &Path, work: &Work) -> Result<Vec<Heard>> {
        match self {
            Self::System(search) => search.words(file, work),
            Self::Whisper(whisper) => {
                let mut words = whisper.listen(file, work)?;
                for word in &mut words {
                    let bare = word.text.trim_matches(|c: char| !c.is_alphanumeric());
                    word.text = bare.to_owned();
                }
                Ok(words)
            }
        }
    }

    /// All of it as one text.
    pub fn text(&self, file: &Path, work: &Work) -> Result<String> {
        match self {
            Self::System(search) => search.text(file, work),
            Self::Whisper(whisper) => {
                let words = whisper.listen(file, work)?;
                Ok(words.into_iter().map(|word| word.text).collect())
            }
        }
    }
}
