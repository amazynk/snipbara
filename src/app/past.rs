//! Captures from before, in a folder of ours. Their originals stay for a week,
//! so nobody has to save anything to keep it for now.
use super::*;
use snipbara_engine::errors::Note;
use std::{path::Path, time::SystemTime};

const WEEK: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// Long recordings are large. The oldest go first, never the newest.
const ROOM: u64 = 10 << 30;
/// Which capture it is. A title can belong to two of them, for example to a
/// recording and to a picture that someone opened.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) enum Id {
    Image(media::Still),
    /// Recordings begin one after another.
    Take(SystemTime),
    /// Its original goes with its card.
    Loose(u32),
}

/// A capture as it was after an edit.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) struct Version {
    pub id: Id,
    pub edited: Option<SystemTime>,
}

/// A capture that is still there, and what it is called.
#[derive(Clone)]
pub(super) struct Kept {
    pub id: Id,
    pub title: String,
    pub entry: Entry,
}

impl Kept {
    /// Nothing if the original goes with its clip.
    pub fn of(clip: &Clip, title: String) -> Option<Self> {
        let entry = Entry::of(clip)?;
        let id = entry.id()?;
        Some(Self { id, title, entry })
    }
}

/// Where the original of a capture is.
#[derive(Clone)]
pub(super) enum Entry {
    Image(media::Still),
    Take(Recovery),
}

impl Entry {
    pub fn id(&self) -> Option<Id> {
        match self {
            Self::Image(still) => Some(Id::Image(still.clone())),
            Self::Take(take) => take.recorded_at().map(Id::Take),
        }
    }

    /// Nothing if the original goes with its clip.
    pub fn of(clip: &Clip) -> Option<Self> {
        match clip.recovery() {
            Some(take) => Some(Self::Take(take.clone())),
            None => clip.still().map(Self::Image),
        }
    }

    pub fn edited(&self) -> Option<SystemTime> {
        match self {
            Self::Image(still) => still.edited(),
            Self::Take(take) => take.edited(),
        }
    }

    pub fn size(&self) -> u64 {
        match self {
            Self::Image(still) => still.size(),
            Self::Take(take) => take.size(),
        }
    }

    /// As it was last edited, so what is hidden stays hidden.
    pub fn glance(&self, work: &Work) -> Result<media::Glance> {
        match self {
            Self::Image(still) => still.glance(work),
            Self::Take(take) => take.glance(work),
        }
    }

    pub fn picture(&self, work: &Work) -> Result<Frame> {
        Ok(self.glance(work)?.picture)
    }

    pub fn discard(&self) -> Result<()> {
        match self {
            Self::Image(still) => still.remove()?,
            // Its files go once nobody holds it any more.
            Self::Take(take) => take.discard(),
        }
        Ok(())
    }
}

pub(super) struct Recent {
    pub at: SystemTime,
    pub kept: Kept,
    pub shape: super::recent::Shape,
    pub edited: Option<SystemTime>,
}

impl Recent {
    pub fn version(&self) -> Version {
        Version {
            id: self.kept.id.clone(),
            edited: self.edited,
        }
    }

    pub fn is(&self, version: &Version) -> bool {
        self.kept.id == version.id && self.edited == version.edited
    }

    pub fn movie(&self) -> bool {
        matches!(self.kept.entry, Entry::Take(_))
    }
}

#[derive(Default)]
pub(super) struct Past {
    /// Newest first.
    pub list: Vec<Recent>,
    /// The images can't leave the main thread.
    pub thumbs: Vec<(super::recent::Thumb, Option<crate::bar::Picture>)>,
    pub reading: Option<Job<Vec<super::recent::Thumb>>>,
}

impl Past {
    /// Pictures from before this moment, the newest first.
    #[cfg(not(windows))]
    pub fn stills_before(&self, taken: Option<SystemTime>) -> Vec<(SystemTime, media::Still)> {
        let earlier = |r: &&Recent| taken.is_none_or(|taken| r.at < taken);
        let list = self.list.iter().filter(earlier);
        let still = |r: &Recent| match &r.kept.entry {
            Entry::Image(still) => Some((r.at, still.clone())),
            Entry::Take(_) => None,
        };
        list.filter_map(still).collect()
    }

    pub fn at(&self, id: &Id) -> Option<usize> {
        self.list.iter().position(|r| r.kept.id == *id)
    }
}

pub(super) fn recent_root() -> Result<PathBuf> {
    let root = recovery_root()?.with_file_name(if cfg!(target_os = "macos") {
        "Recent"
    } else {
        "recent"
    });
    if !root.exists() {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&root)?;
    }
    Ok(root)
}

/// Two captures can share a second.
pub(super) fn unused(folder: &Path, title: &str, ext: &str) -> PathBuf {
    (1..)
        .map(|n| match n {
            1 => folder.join(format!("{title}.{ext}")),
            n => folder.join(format!("{title} {n}.{ext}")),
        })
        .find(|p| !p.exists())
        .unwrap()
}

impl App {
    /// Collect what is still there, and let the old ones go.
    pub(super) fn load_recent(&mut self, kept: Vec<Recovery>) {
        // What is in an editor changes, so it waits until that closes.
        let open = || {
            let open = self.now.open().into_iter();
            #[cfg(target_os = "macos")]
            let open = open.chain(self.aside.iter().map(|aside| &*aside.open));
            open.flat_map(Open::clip)
        };
        let editing = |at| open().any(|c| c.recovery().and_then(Recovery::recorded_at) == at);
        let gone = |id: &Id| self.shelf.gone.iter().any(|(_, i)| i.id == *id);
        // Nobody can discover a recording twice. Whoever has it holds its
        // lock, and that includes this list.
        let before = std::mem::take(&mut self.past.list);
        let held = before.iter().map(|r| Some(&r.kept.entry));
        let held = held.chain(self.shelf.items.iter().map(|i| i.entry.as_ref()));
        let held = held.filter_map(|entry| match entry {
            Some(Entry::Take(take)) => Some(take.clone()),
            _ => None,
        });
        let mut list: Vec<(SystemTime, Entry)> = vec![];
        for take in held.chain(kept) {
            if let Some(at) = take.recorded_at()
                && !editing(Some(at))
                && take.kept()
                && !list.iter().any(|(t, _)| *t == at)
            {
                list.push((at, Entry::Take(take)));
            }
        }
        match recent_root().and_then(|root| media::Still::all(&root)) {
            Ok(stills) => {
                let stills = stills.into_iter();
                let shown = |still: &_| open().any(|c| c.still().as_ref() == Some(still));
                let closed = stills.filter(|(_, still)| !shown(still));
                list.extend(closed.map(|(at, still)| (at, Entry::Image(still))));
            }
            Err(e) => note!("No screenshots from before: {e:#}"),
        }
        list.sort_by_key(|(at, ..)| std::cmp::Reverse(*at));
        let mut total = 0;
        let list = list
            .into_iter()
            .enumerate()
            .filter_map(|(index, (at, entry))| {
                let id = entry.id()?;
                if gone(&id) {
                    return None;
                }
                total += entry.size();
                let old = at.elapsed().is_ok_and(|age| age > WEEK);
                let shown = self.shelf.items.iter().any(|i| i.id == id);
                if !shown && (old || (index > 0 && total > ROOM)) {
                    entry.discard().or_note("An old capture stays");
                    return None;
                }
                let title = match &entry {
                    Entry::Image(still) => still.name(),
                    Entry::Take(_) => capture::name_for(false, at),
                };
                Some(Recent {
                    at,
                    shape: entry.shape(),
                    edited: entry.edited(),
                    kept: Kept { id, title, entry },
                })
            })
            .collect();
        self.past.list = list;
        self.keep_choice(&before);
        self.read_thumbs();
        self.refresh_pins();
        #[cfg(target_os = "macos")]
        self.list_latest();
    }
}
