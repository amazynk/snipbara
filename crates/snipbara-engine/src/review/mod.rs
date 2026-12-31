//! Source-pixel annotations and the private images behind them. A review
//! snapshot can be shared cheaply with a reader or a single background writer.
mod export;
mod guide;
mod ink;
mod store;
mod voice;

use crate::{
    FrameRate, Original,
    capture::{Area, Frame, Snapshot},
    jobs::Work,
    markup::{Kind, Markup},
    media::{Clip, Edit, Recovery},
    pointer::{Deed, Look, Way},
};
use anyhow::{Context, Result, ensure};
pub use export::Report;
pub use guide::Guide;
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, ops::Range, sync::Arc, time::Duration};
pub use voice::{Transcript, VoicePlan};

type Point = (f32, f32);

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
enum NoteSource {
    // Early take indexes only stored the text. Resolve these on restore,
    // while the original microphone setting and movie length are known.
    #[default]
    Legacy,
    Typed,
    Microphone(Range<u64>),
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Mark {
    id: u64,
    pub tick: u64,
    pub note: String,
    #[serde(default)]
    source: NoteSource,
    strokes: Arc<Vec<Vec<Point>>>,
    #[serde(skip)]
    bounds: Option<Area>,
}

impl Mark {
    pub fn at(elapsed: Duration, rate: FrameRate) -> Self {
        Self {
            id: 0,
            tick: (elapsed.as_nanos() * u128::from(rate.fps()) / 1_000_000_000) as u64,
            note: String::new(),
            source: NoteSource::Typed,
            strokes: Arc::default(),
            bounds: None,
        }
    }

    pub fn has_content(&self) -> bool {
        self.has_ink() || !self.note.trim().is_empty()
    }

    pub fn clear_note(&mut self) {
        self.note.clear();
        self.source = NoteSource::Typed;
    }

    pub fn finish_edit(&mut self) {
        self.note = self.note.trim().to_owned();
        if self.note.is_empty() {
            self.source = NoteSource::Typed;
        }
    }

    /// Keep the original text for undo, but share a transcript only when
    /// all of the microphone interval it came from is still audible.
    pub fn shared_note(&self, edit: &Edit) -> &str {
        if let NoteSource::Microphone(span) = &self.source
            && (edit.audio.microphone.gain() == 0
                || !edit
                    .heard()
                    .iter()
                    .any(|r| r.start <= span.start && span.end <= r.end))
        {
            return "";
        }
        &self.note
    }

    pub fn visible(&self, edit: &Edit) -> bool {
        edit.kept().any(|s| s.contains(&self.tick))
            && if self.has_ink() {
                self.target(edit.crop).is_some()
            } else {
                // Without a note the moment itself is the point. A note that
                // was left out with its sound takes the mark along.
                self.note.trim().is_empty() || !self.shared_note(edit).trim().is_empty()
            }
    }
}

/// Only a successful atomic index replacement produces a new saved review.
/// Callers retain their previous version and the proposed change for retry.
#[derive(Clone)]
pub struct Review {
    take: Recovery,
    marks: Arc<Vec<Mark>>,
}

impl Review {
    pub fn new(take: Recovery) -> Self {
        Self {
            take,
            marks: Arc::default(),
        }
    }

    pub fn marks(&self) -> &[Mark] {
        &self.marks
    }

    pub fn restore(&self, frames: u64, _: &Work) -> Result<Self> {
        let marks = store::restore(&self.take, frames)?;
        Ok(Self {
            take: self.take.clone(),
            marks: Arc::new(marks),
        })
    }

    /// The moment as it was recorded, without the ink.
    pub fn frame(&self, mark: &Mark, _: &Work) -> Result<Original> {
        store::read(&self.take, mark.id, self.take.area())
    }

    pub fn append(&self, mut mark: Mark, image: &Snapshot, work: &Work) -> Result<Self> {
        ensure!(
            image.size() == self.take.area(),
            "Review image has the wrong dimensions"
        );
        mark.finish_edit();
        mark.id = self.unused()?;
        store::prepare(&self.take)?;
        let mut pictures = store::Pictures::new(&self.take);
        pictures.add(mark.id, &image.pixels(work)?, work)?;
        let mut marks = self.marks.as_ref().clone();
        marks.push(mark);
        self.publish(pictures, marks, &[])
    }

    fn unused(&self) -> Result<u64> {
        match self.marks.iter().map(|m| m.id).max() {
            Some(id) => id.checked_add(1).context("Too many marks"),
            None => Ok(0),
        }
    }

    /// What someone did in the part that is kept, as far as no note shows it.
    pub fn unnoted(marks: &[Mark], edit: &Edit) -> Vec<Deed> {
        let Some(trail) = edit.trail() else {
            return vec![];
        };
        let crop = edit.crop;
        let inside = |(x, y): Point| {
            x >= crop.x as f32
                && y >= crop.y as f32
                && x < (crop.x + crop.w) as f32
                && y < (crop.y + crop.h) as f32
        };
        let mut deeds = trail.deeds();
        deeds.retain(|deed| {
            inside(deed.at)
                && edit.kept().any(|part| part.contains(&deed.tick))
                && !marks.iter().any(|m| m.tick == deed.tick)
                && !drew(edit.marks(), deed, trail.fps())
                && !drew(edit.inked(), deed, trail.fps())
        });
        deeds
    }

    /// One note for each of these moments, between the ones that are there.
    /// `name` says what is at a pixel of a picture. It gets the surroundings
    /// of the click as they will be saved, without the pointer over them.
    pub fn note_deeds(
        &self,
        clip: &Clip,
        edit: &Edit,
        name: impl Fn(&Frame, (u32, u32), &Work) -> Result<Option<String>>,
        work: &Work,
    ) -> Result<Self> {
        let deeds = Self::unnoted(&self.marks, edit);
        let bare = without_pointer(edit);
        store::prepare(&self.take)?;
        let mut pictures = store::Pictures::new(&self.take);
        let mut marks = self.marks.as_ref().clone();
        let first = self.unused()?;
        for (done, deed) in deeds.iter().enumerate() {
            work.report((done * 100 / deeds.len()) as u8)?;
            let id = first + done as u64;
            let picture = clip.frame_at(deed.tick, work)?;
            let (x, y) = (deed.at.0 as u32, deed.at.1 as u32);
            let around = around((x, y), edit.crop);
            let part = bare.patch(&picture, deed.tick, around)?;
            let what = name(&part, (x - around.x, y - around.y), work)?;
            pictures.add(id, &picture, work)?;
            let mut mark = Mark {
                id,
                tick: deed.tick,
                note: said(deed.way, what.as_deref()),
                source: NoteSource::Typed,
                strokes: Arc::default(),
                bounds: None,
            };
            mark.begin_stroke(deed.at);
            if let Way::Drag(to) = deed.way {
                let edge = |n: f32, long: u32| n.clamp(0., long as f32 - 1.);
                let all = picture.rect();
                mark.extend_stroke((edge(to.0, all.w), edge(to.1, all.h)));
            }
            let later = marks.iter().position(|m| m.tick > deed.tick);
            marks.insert(later.unwrap_or(marks.len()), mark);
        }
        self.publish(pictures, marks, &[])
    }

    /// Panel edits only reorder, update or remove existing images.
    pub fn update(&self, mut marks: Vec<Mark>, _: &Work) -> Result<Self> {
        let mut removed: HashSet<_> = self.marks.iter().map(|m| m.id).collect();
        for mark in &mut marks {
            ensure!(removed.remove(&mark.id), "Invalid mark in review");
            mark.finish_edit();
        }
        let removed: Vec<_> = removed.into_iter().collect();
        self.publish(store::Pictures::new(&self.take), marks, &removed)
    }

    fn publish(
        &self,
        pictures: store::Pictures<'_>,
        marks: Vec<Mark>,
        removed: &[u64],
    ) -> Result<Self> {
        pictures.publish(&marks, removed)?;
        Ok(Self {
            take: self.take.clone(),
            marks: Arc::new(marks),
        })
    }
}

/// The pen draws on a sheet over the whole recording. For the system that is a
/// click like any other.
fn drew(marks: &[Markup], deed: &Deed, fps: u64) -> bool {
    marks.iter().any(|mark| {
        let (Some(span), Some(&(x, y))) = (mark.span(), mark.points().first()) else {
            return false;
        };
        mark.kind() == Kind::Pen
            && span.start.abs_diff(deed.tick) <= fps / 3
            && (x - deed.at.0).hypot(y - deed.at.1) < 24.
    })
}

/// The pointer covers the very thing that it points at.
fn without_pointer(edit: &Edit) -> Edit {
    let mut edit = edit.clone();
    edit.pointer = Some(Look {
        size: 0,
        smooth: false,
        clicks: false,
    });
    edit
}

/// Enough around a pixel for the name of a button or a field, and for whole
/// lines above and below. A reader makes strange things of half a line.
fn around((x, y): (u32, u32), all: Area) -> Area {
    let span = |at: u32, start: u32, long: u32, most: u32| {
        let size = most.min(long);
        let from = at.saturating_sub(size / 2).max(start);
        (from.min(start + long - size), size)
    };
    let (x, w) = span(x, all.x, all.w, 1000);
    let (y, h) = span(y, all.y, all.h, 480);
    Area { x, y, w, h }
}

fn said(way: Way, what: Option<&str>) -> String {
    let how = match way {
        Way::Click => "Click",
        Way::Twice => "Double-click",
        Way::Other => "Right-click",
        Way::Drag(_) => "Drag",
    };
    match what {
        Some(name) => format!("{how} “{name}”"),
        None if matches!(way, Way::Drag(_)) => format!("{how} as shown"),
        None => format!("{how} here"),
    }
}

/// Every circle someone drew while they recorded came back as a drag, for a
/// coding agent and as a step of a guide.
#[test]
fn a_stroke_of_the_pen_is_not_a_click() {
    let mut pen = Markup::ink(&[(40., 520.), (190., 500.)], 0xff3b30, 4.);
    pen.set_span(Some(151..313));
    let clicked = |tick, at| Deed {
        tick,
        at,
        way: Way::Drag((190., 500.)),
    };
    let drew = |deed| drew(std::slice::from_ref(&pen), &deed, 30);
    assert!(drew(clicked(149, (41., 521.))));
    assert!(!drew(clicked(149, (300., 521.))));
    // Later, on what is still circled.
    assert!(!drew(clicked(200, (41., 521.))));
}
