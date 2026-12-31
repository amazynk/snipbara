//! Changes while a recording runs: drawing on the screen and notes for marked
//! moments.
use super::*;
use crate::ink::{STAYS, Stroke};
#[cfg(target_os = "macos")]
use crate::{
    macos::{Target, bar::Note, ink::Ink},
    ui::stamp,
};
#[cfg(target_os = "linux")]
use ink::Ink;
use record::Live;
use snipbara_engine::{
    capture::Area,
    markup::{Markup, unit},
};
use std::ops::Range;

/// The first color of the editor's pen.
const COLOR: u32 = crate::editor::markup::PEN;

/// A stroke and when it shows, in ticks of the recording.
pub(super) struct Pen {
    points: Vec<(f64, f64)>,
    span: Range<u64>,
}

impl Pen {
    /// `area` is the size of the recording.
    fn mark(&self, area: Area) -> Markup {
        let at = |part: f64, all: u32| (part * f64::from(all)).clamp(0., f64::from(all) - 1.);
        let points = self.points.iter();
        let points: Vec<_> = points
            .map(|(x, y)| (at(*x, area.w) as f32, at(*y, area.h) as f32))
            .collect();
        let mut mark = Markup::ink(&points, COLOR, unit(area));
        mark.set_span(Some(self.span.clone()));
        mark
    }
}

/// The edit of a recording that someone drew on.
pub(super) fn with_strokes(mut edit: Edit, frames: u64, strokes: Vec<Pen>) -> Option<Edit> {
    let area = edit.crop;
    let mut marks = edit.marks().to_vec();
    let before = marks.len();
    for pen in strokes {
        let span = pen.span.start..pen.span.end.min(frames);
        if span.is_empty() {
            continue;
        }
        marks.push(Pen { span, ..pen }.mark(area));
    }
    (marks.len() > before).then(|| {
        edit.set_marks(marks);
        edit
    })
}

impl Live {
    pub fn put_pen_down(&mut self) {
        self.drawing = false;
        if let Some(ink) = &mut self.ink {
            ink.listen(false);
        }
        self.keep_strokes();
    }

    fn take_pen(&mut self, wake: media::Wake) -> Result<()> {
        if !self.clock.ready() {
            return Ok(());
        }
        // A window can be somewhere else by now.
        #[cfg(target_os = "macos")]
        let area = self.shot.target.and_then(Target::bounds).or(self.shot.at());
        #[cfg(target_os = "linux")]
        let area = self.shot.spot.and_then(|spot| spot.at);
        let area = area.context("Can’t find the recorded area on the screen")?;
        let wide = cfg_select! {
            target_os = "macos" => area.size.width,
            _ => f64::from(area.w),
        };
        if self.ink.as_ref().is_none_or(|ink| ink.area != area) {
            self.keep_strokes();
            // The engine draws a pen a little wider than its size.
            let width = f64::from(unit(self.area) * 1.2) * wide / f64::from(self.area.w);
            self.ink = Ink::show(area, width, COLOR, wake, !self.loose);
        }
        if let Some(ink) = &mut self.ink {
            ink.listen(true);
            self.drawing = true;
        }
        Ok(())
    }

    /// Give finished strokes their place in the recording. The clock moves
    /// with every pause, so this can't wait.
    pub fn keep_strokes(&mut self) {
        let Some(ink) = &mut self.ink else { return };
        if !ink.changed() {
            return;
        }
        let fps = u128::from(self.shot.rate.fps());
        let ticks = |time: Duration| (time.as_nanos() * fps / 1_000_000_000) as u64;
        for stroke in ink.take() {
            let Stroke {
                points,
                from,
                until,
            } = stroke;
            if let (Some(from), Some(until)) = (self.clock.at(from), self.clock.at(until)) {
                let span = ticks(from)..ticks(until) + ticks(STAYS);
                self.strokes.push(Pen { points, span });
            }
        }
        // What is on its way comes with the time it began.
        let now = ink
            .drawing()
            .and_then(|(from, points)| Some((ticks(self.clock.at(from)?), points)));
        let area = Area::full(self.area.w, self.area.h);
        let mut marks: Vec<_> = self.strokes.iter().map(|pen| pen.mark(area)).collect();
        if self.loose {
            #[cfg(target_os = "macos")]
            self.recording.draw(snipbara_engine::media::Drawing {
                marks,
                since: now.map(|(from, _)| from),
            });
        } else {
            marks.extend(now.map(|(from, points)| {
                let span = from..u64::MAX;
                Pen { points, span }.mark(area)
            }));
            self.recording.ink(marks);
        }
    }
}

impl App {
    pub(super) fn draw_on_screen(&mut self, on: bool) -> Result<()> {
        match &mut self.now {
            Now::Recording(live) if on => live.take_pen(self.wake.clone()),
            Now::Recording(live) => {
                live.put_pen_down();
                Ok(())
            }
            _ => Ok(()),
        }
    }

    #[cfg(target_os = "macos")]
    pub(super) fn ask_note(&mut self, index: usize, seconds: f64) {
        let (size, bar) = (self.enlarged(), self.bar_frame());
        let note = bar.and_then(|bar| Note::ask(&stamp(seconds), size, bar, self.wake.clone()));
        if let Now::Recording(live) = &mut self.now {
            live.note = note.map(|note| (index, note));
        }
    }

    /// Returns when the note closes by itself.
    #[cfg(target_os = "macos")]
    pub(super) fn poll_live(&mut self) -> Option<Duration> {
        self.now.live_mut()?.keep_strokes();
        self.poll_note()
    }
}
