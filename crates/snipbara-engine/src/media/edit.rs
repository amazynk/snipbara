//! All edit coordinates are in the original image and recording clock.
//! Undo snapshots share their small lists. Media buffers never enter history.
use super::{
    Caption, Format, Speed,
    closeup::{self, Closeup, View},
    speed::Piece,
};
use crate::{
    AudioMix, Original, TrackLevel, Turn,
    audio::Stretch,
    backdrop::{Backdrop, Fill, Stage, Wall},
    camera::{Bubble, Face},
    capture::{Area, Frame},
    markup::{self, Kind, Markup, Scene},
    pointer::{Cursor, Look, Trail},
};
use anyhow::{Result, ensure};
use std::{borrow::Cow, ops::Range, sync::Arc};

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Edit {
    pub crop: Area,
    /// Everything else here is about the picture after this.
    #[serde(default, skip_serializing_if = "Turn::none")]
    turn: Turn,
    pub from: u64,
    /// Exclusive source tick.
    pub until: u64,
    pub audio: AudioMix,
    /// Added around the crop on export.
    #[serde(default)]
    pub backdrop: Option<Backdrop>,
    /// Somebody's own picture for the background.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wall: Option<Wall>,
    #[serde(default)]
    pub format: Format,
    /// Draw the pointer differently from how it was recorded.
    #[serde(default)]
    pub pointer: Option<Look>,
    /// Show the shortcuts that were pressed, if the recording has any.
    #[serde(default)]
    pub keys: bool,
    /// Show the captions, if there are any.
    #[serde(default)]
    pub captioned: bool,
    /// Show the camera, if there was one.
    #[serde(default)]
    pub face: Option<Face>,
    /// Belongs to the recording and is attached again after loading.
    #[serde(skip)]
    trail: Option<Trail>,
    /// What someone drew into the pictures while recording. It belongs to the
    /// recording as well.
    #[serde(skip)]
    inked: Arc<[Markup]>,
    #[serde(default)]
    closeups: Arc<[Closeup]>,
    cuts: Arc<[Range<u64>]>,
    /// In order and without overlaps.
    #[serde(default)]
    speeds: Arc<[Speed]>,
    /// Sorted by their start. Two tracks can speak at once.
    #[serde(default)]
    captions: Arc<[Caption]>,
    marks: Arc<[Markup]>,
}

/// A moment in the finished video, counted in ticks from its beginning. What
/// was cut out or sped up lies between it and the moment in the recording.
/// That one is a plain number, so nothing can take one for the other.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Position(u64);

impl Position {
    pub const START: Self = Self(0);

    pub fn new(ticks: u64) -> Self {
        Self(ticks)
    }

    pub fn ticks(self) -> u64 {
        self.0
    }

    pub fn seconds(self, fps: u32) -> f64 {
        self.0 as f64 / f64::from(fps)
    }

    /// Later or earlier, but never before the beginning.
    pub fn moved(self, by: i64) -> Self {
        Self(self.0.saturating_add_signed(by))
    }
}

impl Edit {
    pub fn new(crop: Area, frames: u64) -> Self {
        Self {
            crop,
            turn: Turn::default(),
            from: 0,
            until: frames,
            audio: AudioMix::default(),
            backdrop: None,
            wall: None,
            format: Format::default(),
            pointer: None,
            keys: false,
            captioned: false,
            face: None,
            trail: None,
            inked: Arc::default(),
            closeups: Arc::default(),
            cuts: Arc::default(),
            speeds: Arc::default(),
            captions: Arc::default(),
            marks: Arc::default(),
        }
    }

    pub fn cuts(&self) -> &[Range<u64>] {
        &self.cuts
    }

    /// Replace them all. They are in order, with something left in between.
    pub fn set_cuts(&mut self, cuts: Vec<Range<u64>>) {
        self.cuts = cuts.into();
    }

    /// Merge overlapping and adjacent cuts. Never discard the entire clip.
    pub fn remove(&mut self, range: Range<u64>) -> Result<()> {
        ensure!(
            range.start >= self.from && range.end <= self.until && !range.is_empty(),
            "Select a range inside the trim"
        );
        let mut cuts = self.cuts.to_vec();
        let first = cuts.partition_point(|c| c.end < range.start);
        let last = cuts.partition_point(|c| c.start <= range.end);
        let merged = cuts[first..last]
            .iter()
            .fold(range, |r, c| r.start.min(c.start)..r.end.max(c.end));
        ensure!(
            merged.start > self.from || merged.end < self.until,
            "Keep at least one frame"
        );
        cuts.splice(first..last, [merged]);
        self.cuts = cuts.into();
        Ok(())
    }

    /// The parts of the recording that remain, whatever their speed.
    pub fn kept(&self) -> impl Iterator<Item = Range<u64>> + '_ {
        let mut at = self.from;
        self.cuts
            .iter()
            .map(|cut| (cut.start, cut.end))
            .chain(std::iter::once((self.until, self.until)))
            .filter_map(move |(left, right)| {
                let part = at..left.min(self.until);
                at = at.max(right);
                (!part.is_empty()).then_some(part)
            })
    }

    pub fn speeds(&self) -> &[Speed] {
        &self.speeds
    }

    /// Replace them all. They are in order and don't overlap.
    pub fn set_speeds(&mut self, speeds: Vec<Speed>) {
        self.speeds = speeds.into();
    }

    /// Authoritative mapping for video, preview audio and WAV export.
    pub(crate) fn pieces(&self) -> Vec<Piece> {
        let mut pieces = vec![];
        for part in self.kept() {
            let mut at = part.start;
            for s in &*self.speeds {
                let (from, until) = (s.from.max(at), s.until.min(part.end));
                if from < until {
                    pieces.extend((at < from).then(|| Piece::new(at..from, 100)));
                    pieces.push(Piece::new(from..until, s.percent));
                    at = until;
                }
            }
            pieces.extend((at < part.end).then(|| Piece::new(at..part.end, 100)));
        }
        pieces
    }

    /// The parts of the recording that keep their sound. Everything that
    /// listens to a recording works on these at the recorded speed.
    pub fn heard(&self) -> Vec<Range<u64>> {
        let mut parts: Vec<Range<u64>> = vec![];
        for piece in self.pieces().into_iter().filter(|p| !p.silent()) {
            match parts.last_mut() {
                Some(last) if last.end == piece.source.start => last.end = piece.source.end,
                _ => parts.push(piece.source),
            }
        }
        parts
    }

    /// Only this part, as it was recorded.
    pub fn unhurried(&self, part: Range<u64>) -> Self {
        Self {
            from: part.start,
            until: part.end,
            speeds: Arc::default(),
            ..self.clone()
        }
    }

    /// Where the finished video ends.
    pub fn length(&self) -> Position {
        Position(self.pieces().iter().map(Piece::len).sum())
    }

    /// The source tick that the finished video begins with.
    pub fn first(&self) -> u64 {
        self.source_frame(Position::START).unwrap_or(self.from)
    }

    /// Source tick at a given position in the edited clip.
    pub fn source_frame(&self, at: Position) -> Option<u64> {
        let mut edited = at.0;
        for piece in self.pieces() {
            if edited < piece.len() {
                return Some(piece.tick(edited));
            }
            edited -= piece.len();
        }
        None
    }
    /// Where the edited clip shows a source tick. Ticks in a cut map to the
    /// join, so the playhead can skip it in one step. A fast part skips some
    /// positions as well.
    pub fn position(&self, source: u64) -> Position {
        let pieces = self.pieces();
        let before = pieces.iter().take_while(|p| p.source.start < source);
        Position(before.map(|p| p.after(source)).sum())
    }
    pub(crate) fn samples(&self, step: u64) -> Vec<Stretch> {
        self.pieces().iter().map(|p| p.stretch(step)).collect()
    }
    pub(crate) fn validate(&self, frames: u64) -> Result<()> {
        ensure!(
            self.until <= frames && self.length() > Position::START,
            "No frames in this selection"
        );
        Ok(())
    }

    /// Reject an edit from a file that does not fit its original.
    pub(crate) fn check(&self, full: Area, frames: u64) -> Result<()> {
        // Only pictures can be turned.
        ensure!(
            self.turn.valid() && (self.turn.none() || frames == 1),
            "The saved edit does not fit this capture"
        );
        let full = self.full(full);
        self.crop.checked(full.w, full.h)?;
        ensure!(
            self.from < self.until
                && self.cuts.iter().all(|c| c.start < c.end && c.end <= frames)
                && self.cuts.is_sorted_by(|a, b| a.end < b.start)
                && self.speeds.iter().all(|s| s.valid(frames))
                && self.speeds.is_sorted_by(|a, b| a.until <= b.from)
                && self.audio.microphone.volume() <= TrackLevel::LOUDEST
                && self.audio.system.volume() <= TrackLevel::LOUDEST
                && self
                    .backdrop
                    .is_none_or(|b| b.valid() && (b.fill != Fill::Picture || self.wall.is_some()))
                && self.format.valid()
                && self.pointer.is_none_or(|p| p.valid())
                && self.face.is_none_or(|f| f.valid())
                && self.captions.iter().all(|c| c.valid(frames))
                && self.captions.is_sorted_by_key(|c| c.from)
                && self.closeups.iter().all(|c| c.valid(frames))
                && self.closeups.is_sorted_by(|a, b| a.until <= b.from)
                && self.marks.iter().all(|m| m.valid(frames)),
            "The saved edit does not fit this capture"
        );
        self.validate(frames)
    }

    /// Cover pixels for the whole recording, whatever the crop.
    pub fn redact(&mut self, area: Area) -> Result<()> {
        self.redact_many([area])
    }

    /// Commit a reviewed set of suggestions in one step.
    pub fn redact_many(&mut self, areas: impl IntoIterator<Item = Area>) -> Result<()> {
        self.cover_many(areas, Kind::Redact, 4.)
    }

    /// The same with a blur or a pattern. Neither hides text for good.
    pub fn cover_many(
        &mut self,
        areas: impl IntoIterator<Item = Area>,
        kind: Kind,
        size: f32,
    ) -> Result<()> {
        let mut marks = self.marks.to_vec();
        for area in areas {
            ensure!(
                area.w > 0
                    && area.h > 0
                    && area.x.checked_add(area.w).is_some()
                    && area.y.checked_add(area.h).is_some(),
                "Invalid redaction"
            );
            let mark = Markup::covering(kind, area, size);
            if !marks.contains(&mark) {
                marks.push(mark);
            }
        }
        self.marks = marks.into();
        Ok(())
    }

    pub fn marks(&self) -> &[Markup] {
        &self.marks
    }

    /// The whole picture after it was turned. `captured` is the original.
    pub fn full(&self, captured: Area) -> Area {
        let (w, h) = self.turn.size((captured.w, captured.h));
        Area::full(w, h)
    }

    /// The original the way this edit sees it. Whatever looks at an original
    /// for an edit gets it from here, because its crop and its marks lie
    /// somewhere else on the capture. This is free once it is turned.
    pub fn face(&self, source: &Original) -> Original {
        source.facing(self.turn)
    }

    pub fn turn(&self) -> Turn {
        self.turn
    }

    /// Turn the picture and everything on it. `captured` is the original.
    pub fn turn_by(&mut self, by: Turn, captured: Area) {
        let full = self.full(captured);
        let size = (full.w, full.h);
        self.crop = by.area(self.crop, size);
        self.marks = self.marks.iter().map(|m| m.turned(by, size)).collect();
        self.inked = self.inked.iter().map(|m| m.turned(by, size)).collect();
        self.turn = self.turn.then(by);
    }

    /// The pixels in this one are turned for good.
    pub(crate) fn settle_turn(&mut self) {
        self.turn = Turn::default();
    }

    /// A crop with the same plain space on every side, if this one has some
    /// that isn't even. It cuts off no mark.
    pub fn even(&self, picture: &Original) -> Option<Area> {
        let picture = self.face(picture);
        let picture = picture.uncovered();
        // A window has its own shape and no space around it.
        if picture.translucent {
            return None;
        }
        let marks: Vec<_> = self
            .marks
            .iter()
            .filter_map(|m| m.within(self.crop))
            .collect();
        crate::margins::even(picture, self.crop, &marks)
    }

    /// Later marks draw on top.
    pub fn set_marks(&mut self, marks: Vec<Markup>) {
        self.marks = marks.into();
    }

    pub(crate) fn plain(&self) -> bool {
        self.marks.is_empty()
            && self.turn.none()
            && self.backdrop.is_none()
            && self.closeups.is_empty()
            && self.drawn().is_none()
            && self.typed().is_none()
            && self.face.is_none()
            && !(self.captioned && !self.captions.is_empty())
    }

    /// The marks at that time, if nothing else changes the pictures then. When
    /// they came before it or stay after it makes no difference to them.
    #[cfg(target_os = "macos")]
    pub(crate) fn only_marks(&self, part: &Range<u64>) -> Option<Vec<Markup>> {
        let mut at = part.start;
        while at < part.end {
            if self.view(at).is_some() || !self.labels(at).is_empty() {
                return None;
            }
            at = self.change_after(at);
        }
        let shown = self.marks.iter().filter_map(|mark| {
            let (from, until) = mark
                .span()
                .map_or((part.start, part.end), |span| (span.start, span.end));
            let shown = from.max(part.start)..until.min(part.end);
            (!shown.is_empty()).then(|| {
                let mut mark = mark.clone();
                mark.set_span(Some(shown));
                mark
            })
        });
        Some(shown.collect())
    }

    /// The ticks with something drawn on them, in order. All the others look
    /// like the recording. Nothing if this edit changes every picture.
    pub(crate) fn drawn_on(&self, frames: u64) -> Option<Vec<Range<u64>>> {
        let throughout = !self.turn.none()
            || self.backdrop.is_some()
            || self.face.is_some()
            || self.drawn().is_some();
        if throughout {
            return None;
        }
        let mut parts: Vec<Range<u64>> = vec![];
        let mut at = 0;
        while at < frames {
            let next = self.change_after(at).min(frames);
            let drawn = self.marks.iter().any(|m| m.active(at))
                || self.view(at).is_some()
                || !self.labels(at).is_empty();
            if drawn {
                match parts.last_mut() {
                    Some(last) if last.end == at => last.end = next,
                    _ => parts.push(at..next),
                }
            }
            at = next;
        }
        Some(parts)
    }

    pub fn closeups(&self) -> &[Closeup] {
        &self.closeups
    }

    /// In order and without overlaps.
    pub fn set_closeups(&mut self, closeups: Vec<Closeup>) {
        self.closeups = closeups.into();
    }

    /// The part of the crop on show, unless that is all of it.
    pub fn view(&self, tick: u64) -> Option<View> {
        closeup::view(&self.closeups, self.crop, self.trail.as_deref(), tick)
    }

    /// Where one of the close-ups is at a tick. It moves if it follows.
    pub fn shot(&self, index: usize, tick: u64) -> Option<Closeup> {
        let closeup = self.closeups.get(index)?;
        Some(closeup.shot(self.crop, self.trail.as_deref(), tick))
    }

    /// What is drawn into the recording, where this edit sees it.
    pub fn inked(&self) -> &[Markup] {
        &self.inked
    }

    /// The finished recording knows more than its preview did.
    pub fn belong_to(&mut self, original: &Self) {
        self.attach(original.trail.clone());
        #[cfg(not(windows))]
        self.attach_inked(&original.inked, original.crop);
    }

    /// `captured` is the original.
    #[cfg(not(windows))]
    pub(crate) fn attach_inked(&mut self, marks: &Arc<[Markup]>, captured: Area) {
        let size = (captured.w, captured.h);
        self.inked = if self.turn.none() {
            marks.clone()
        } else {
            marks.iter().map(|m| m.turned(self.turn, size)).collect()
        };
    }

    /// What this recording knows about its pointer.
    pub fn trail(&self) -> Option<&Trail> {
        self.trail.as_ref()
    }

    pub fn attach(&mut self, trail: Option<Trail>) {
        self.trail = trail;
    }

    fn drawn(&self) -> Option<(Look, &Trail)> {
        Some((self.pointer?, self.trail.as_ref()?))
    }

    fn typed(&self) -> Option<&Trail> {
        self.trail.as_ref().filter(|t| self.keys && t.has_keys())
    }

    pub fn captions(&self) -> &[Caption] {
        &self.captions
    }

    pub fn set_captions(&mut self, mut captions: Vec<Caption>) {
        captions.sort_by_key(|c| c.from);
        self.captions = captions.into();
    }

    /// What a caption says without the words that were cut out.
    pub fn caption_text(&self, index: usize) -> Cow<'_, str> {
        self.captions[index].text(&self.heard())
    }

    /// Every caption at a moment and where it is, from the bottom up.
    pub fn captions_at(&self, tick: u64) -> Vec<(usize, Markup)> {
        if !self.captioned {
            return vec![];
        }
        let mut active = self
            .captions
            .iter()
            .enumerate()
            .take_while(|(_, c)| c.from <= tick)
            .filter(|(_, c)| tick < c.until)
            .peekable();
        if active.peek().is_none() {
            return vec![];
        }
        let heard = self.heard();
        let mut view = self.visible(tick);
        active
            .filter_map(|(i, c)| {
                let text = c.text(&heard);
                (!text.is_empty()).then(|| (i, Self::stack(&text, &mut view)))
            })
            .collect()
    }

    /// Put a label at the bottom and leave the space above it.
    fn stack(text: &str, view: &mut View) -> Markup {
        let label = Markup::caption(text, *view);
        let top = f64::from(label.outline()[1]);
        view[3] = (top - view[1]).max(1.);
        label
    }

    fn visible(&self, tick: u64) -> View {
        let Area { x, y, w, h } = self.crop;
        self.view(tick).unwrap_or([x, y, w, h].map(f64::from))
    }

    /// Captions and shortcuts, which always draw on top.
    fn labels(&self, tick: u64) -> Vec<Markup> {
        let mut labels: Vec<_> = self.captions_at(tick).into_iter().map(|c| c.1).collect();
        if let Some(keys) = self.typed().and_then(|t| t.caption(tick)) {
            let mut view = self.visible(tick);
            if let Some(below) = labels.last() {
                view[3] = (f64::from(below.outline()[1]) - view[1]).max(1.);
            }
            labels.push(Self::stack(keys, &mut view));
        }
        labels
    }

    fn cursor(&self, tick: u64) -> Option<Cursor> {
        let (look, trail) = self.drawn()?;
        trail.cursor(look, tick)
    }

    /// The first tick after `tick` where a mark or the pointer changes.
    pub(crate) fn change_after(&self, tick: u64) -> u64 {
        let pointer = self
            .drawn()
            .map(|(look, trail)| trail.change_after(look, tick));
        let typed = self.typed().map(|t| t.caption_after(tick));
        let captions = self.captions.iter().filter(|_| self.captioned);
        self.marks
            .iter()
            .flat_map(Markup::changes)
            .chain(pointer)
            .chain(typed)
            .chain(captions.flat_map(|c| [c.from, c.until]))
            .chain([closeup::change_after(
                &self.closeups,
                self.crop,
                self.trail.as_deref(),
                tick,
            )])
            .filter(|&at| at > tick)
            .min()
            .unwrap_or(u64::MAX)
    }

    fn scene(&self, full: Area, tick: u64) -> Scene {
        let mut marks = Cow::Borrowed(&*self.marks);
        let labels = self.labels(tick);
        if !labels.is_empty() {
            marks.to_mut().extend(labels);
        }
        Scene::new(&marks, self.cursor(tick), tick, self.crop, full)
    }

    /// The marks alone, over pixels that are already there. A pen looks at
    /// nothing below it.
    #[cfg(not(windows))]
    pub(super) fn ink(&self, full: Area, tick: u64, area: Area, pixels: &mut [u8]) {
        self.scene(full, tick).paint(None, area, pixels);
    }

    /// Finished pixels for any part of the picture, inside the crop or not.
    /// The preview uses this for the parts that changed.
    pub fn patch(&self, source: &Original, tick: u64, area: Area) -> Result<Frame> {
        let source = self.face(source);
        let source = source.uncovered();
        let mut frame = source.crop(area)?;
        let scene = self.scene(source.rect(), tick);
        if !scene.is_empty() {
            scene.paint(
                Some(source),
                area,
                Arc::make_mut(&mut frame.pixels).as_mut_slice(),
            );
        }
        Ok(frame)
    }

    /// Paint a thumbnail of the source, so it never shows what a redaction
    /// covers. `full` is the size of the source.
    pub fn miniature(&self, thumbnail: &Original, tick: u64, full: Area) -> Result<Frame> {
        let thumbnail = self.face(thumbnail);
        let thumbnail = thumbnail.uncovered();
        // Both sides were rounded, so they don't shrink by quite the same.
        let by = |small: u32, full: u32| small as f32 / full as f32;
        let by = (by(thumbnail.w, full.w), by(thumbnail.h, full.h));
        let marks: Vec<_> = self
            .marks
            .iter()
            .filter(|m| m.active(tick))
            .cloned()
            .chain(self.labels(tick))
            .map(|m| m.at(tick).scaled(by))
            .collect();
        let cursor = self.cursor(tick).map(|c| c.scaled(by));
        let mut frame = thumbnail.clone();
        let area = thumbnail.rect();
        let scene = Scene::new(&marks, cursor, 0, area, area);
        if !scene.is_empty() {
            let pixels = Arc::make_mut(&mut frame.pixels).as_mut_slice();
            scene.paint(Some(thumbnail), area, pixels);
        }
        Ok(frame)
    }

    /// Where `patch` differs from an earlier edit of the same picture.
    pub fn damage(&self, tick: u64, old: &Self, old_tick: u64, full: Area) -> Vec<Area> {
        markup::damage(&old.scene(full, old_tick), &self.scene(full, tick))
    }

    /// Produce the pixels we may share. Redactions are burned in before
    /// anything else is drawn. Neither overlays nor undo history are exported.
    pub fn render(&self, source: &Original, tick: u64) -> Result<Frame> {
        self.render_owned(source.clone(), tick)
    }

    /// The picture as it is saved, with its background and size.
    /// `camera` is what the webcam saw at that moment.
    pub(crate) fn finish(
        &self,
        source: &Original,
        camera: Option<&Original>,
        tick: u64,
    ) -> Result<Frame> {
        let picture = self.render(source, tick)?;
        let bubble = self.bubble(camera);
        let stage = self.stage(source)?;
        Ok(self.present(picture, stage.as_ref(), bubble.as_ref(), tick))
    }

    /// The camera picture the way `present` needs it.
    pub(crate) fn bubble(&self, camera: Option<&Original>) -> Option<Bubble> {
        let size = match self.backdrop {
            Some(_) => (self.crop.w, self.crop.h),
            None => self.output(),
        };
        Some(self.face?.bubble(camera?, size))
    }

    /// Turn a rendered crop into the saved picture.
    pub(crate) fn present(
        &self,
        mut picture: Frame,
        stage: Option<&Stage>,
        bubble: Option<&Bubble>,
        tick: u64,
    ) -> Frame {
        let view = self.view(tick).map(|[x, y, w, h]| {
            let (left, top) = (f64::from(self.crop.x), f64::from(self.crop.y));
            [x - left, y - top, w, h]
        });
        if let Some(stage) = stage {
            if let Some(view) = view {
                picture = picture.sample(view, picture.w, picture.h);
            }
            // A zoom moves the screen and never the face.
            if let Some(bubble) = bubble {
                bubble.blend(&mut picture);
            }
            picture = stage.compose(&picture);
        }
        let (w, h) = self.format.fit(picture.w, picture.h);
        let mut picture = match view.filter(|_| stage.is_none()) {
            // One step keeps the detail that a smaller file still has room for.
            Some(view) => picture.sample(view, w, h),
            None if (w, h) == (picture.w, picture.h) => picture,
            None => picture.resize(w, h),
        };
        if let Some(bubble) = bubble.filter(|_| stage.is_none()) {
            bubble.blend(&mut picture);
        }
        picture
    }

    pub(crate) fn stage(&self, source: &Original) -> Result<Option<Stage>> {
        self.backdrop
            .map(|b| {
                let source = &self.face(source);
                let covered = self.covered(source.rect());
                Stage::new(&b, self.crop, source, &covered, self.wall.as_ref())
            })
            .transpose()
    }

    /// What a soft copy of the first picture must not show.
    pub fn covered(&self, full: Area) -> Vec<Area> {
        let soft = self.backdrop.is_some_and(|b| b.fill == Fill::Capture);
        self.marks
            .iter()
            .filter(|m| soft && m.kind() == Kind::Redact)
            .filter_map(|m| m.cover(0, full))
            .collect()
    }

    /// Size of the saved picture.
    pub fn output(&self) -> (u32, u32) {
        let (w, h) = self.natural();
        self.format.fit(w, h)
    }

    /// Size before the format reduces it.
    pub fn natural(&self) -> (u32, u32) {
        self.backdrop.map_or((self.crop.w, self.crop.h), |b| {
            let place = b.place(self.crop);
            (place.w, place.h)
        })
    }

    // The decoder usually transfers unique storage for a full-frame export.
    // Reuse that allocation when painting over a large Mac recording.
    pub(crate) fn render_owned(&self, source: Original, tick: u64) -> Result<Frame> {
        let source = if source.turn() == self.turn {
            source
        } else {
            self.face(&source)
        };
        let source = source.into_uncovered();
        let full = source.rect();
        let mut frame = if self.crop == full {
            source
        } else {
            source.crop(self.crop)?
        };
        let scene = self.scene(full, tick);
        if !scene.is_empty() {
            scene.paint(
                None,
                self.crop,
                Arc::make_mut(&mut frame.pixels).as_mut_slice(),
            );
        }
        Ok(frame)
    }
}
