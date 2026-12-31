//! What changed since an earlier picture of the same place.
use super::union;
use crate::{
    capture::Area,
    jobs::{self, Job, Work},
    media::{Before, Clip, Edit, Still, Wake},
    note,
};
use anyhow::Result;
use snipbara_engine::Original;
use std::{sync::Arc, time::SystemTime};

/// Opening more of them would keep someone waiting for nothing.
const MOST: usize = 24;

/// The earlier picture that shows the same place.
pub struct Found {
    pub before: Arc<Before>,
    /// The same as large as the capture, so it can take its place.
    laid: Original,
    pub at: SystemTime,
}

pub struct Since {
    looking: Option<Job<Option<Found>>>,
    pub found: Option<Found>,
    /// The earlier picture is the one that shows.
    pub back: bool,
}

impl Since {
    /// Look through these pictures, which begin with the newest.
    pub fn look(clip: Clip, edit: Edit, older: Vec<(SystemTime, Still)>, wake: Wake) -> Self {
        let job = jobs::work(wake, move |work| find(&clip, &edit, older, work));
        Self {
            looking: Some(job),
            found: None,
            back: false,
        }
    }

    pub fn looking(&self) -> bool {
        self.looking.is_some()
    }

    /// Takes in what was found. Nothing if there is no news.
    pub fn poll(&mut self) -> Option<Result<()>> {
        let result = jobs::finished(&mut self.looking)?;
        Some(result.map(|found| self.found = found))
    }

    /// The earlier picture, while it shows.
    pub fn shown(&self) -> Option<&Original> {
        self.found.as_ref().filter(|_| self.back).map(|f| &f.laid)
    }

    pub fn count(&self) -> usize {
        let found = self.found.as_ref();
        found.map_or(0, |found| found.before.changes.count())
    }

    /// What is different, in pixels of the capture. A place where something is
    /// missing has no height.
    pub fn areas(&self) -> Vec<Area> {
        let Some(found) = &self.found else {
            return vec![];
        };
        let changes = &found.before.changes;
        if !self.back {
            return changes.now.iter().chain(&changes.gone).copied().collect();
        }
        let (x, y) = changes.at;
        let there = |a: &Area| {
            Some(Area {
                x: a.x.checked_add_signed(x)?,
                y: a.y.checked_add_signed(y)?,
                ..*a
            })
        };
        changes.then.iter().filter_map(there).collect()
    }

    /// All of it, to have it in sight.
    pub fn around(&self) -> Option<Area> {
        self.areas().into_iter().reduce(union)
    }
}

/// Nobody drags over the same area twice, but it is about as large.
fn like(a: (u32, u32), b: (u32, u32)) -> bool {
    let near = |a: u32, b: u32| a.abs_diff(b) * 3 <= a.max(b);
    near(a.0, b.0) && near(a.1, b.1)
}

fn find(
    clip: &Clip,
    edit: &Edit,
    older: Vec<(SystemTime, Still)>,
    work: &Work,
) -> Result<Option<Found>> {
    let picture = edit.face(clip.poster());
    let full = picture.rect();
    let mut left = MOST;
    for (at, still) in older {
        work.check()?;
        if !still.shape().is_some_and(|s| like(s, (full.w, full.h))) {
            continue;
        }
        if left == 0 {
            break;
        }
        left -= 1;
        let one = still.open(work);
        let before = one.and_then(|older| edit.since(&picture, &older, work));
        work.check()?;
        match before {
            Ok(Some(before)) => {
                return Ok(Some(Found {
                    laid: before.laid(full),
                    before: Arc::new(before),
                    at,
                }));
            }
            Ok(None) => {}
            Err(e) => note!("An earlier picture can’t be compared: {e:#}"),
        }
    }
    Ok(None)
}
