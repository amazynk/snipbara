mod estimate;
mod show;

pub use show::Show;

#[cfg(not(windows))]
use super::Timeline;
#[cfg(target_os = "macos")]
use super::ahead::{Ahead, Piece as Early};
use super::{Edit, Format, Player, Recovery, Still, Track, Video, Wake, backend, gif::Gif};
use super::{
    image,
    lens::{self, Webcam},
    speed::Piece,
};
use crate::audio::{Sound, Splice, Stereo};
use crate::errors::swept;
use crate::{
    AudioMix, AudioSources, AudioTrack, FrameRate, Original,
    camera::Bubble,
    capture::{Area, Frame},
    jobs::Work,
    pointer::{self, Trail},
};
use anyhow::{Context, Result, anyhow, ensure};
use std::{
    cell::RefCell,
    fs::{self, File},
    io::{self, BufWriter, Write},
    ops::Range,
    path::{Path, PathBuf},
    sync::Arc,
    thread,
};

#[derive(Clone)]
enum Content {
    Still,
    Video {
        track: Track,
        sound: Option<Sound>,
        rate: FrameRate,
        frames: u64,
    },
}

/// Where the file of a capture is, and who looks after it.
pub enum Place {
    /// It stays until someone deletes it.
    Kept(PathBuf),
    /// It goes with the last clip that uses it.
    Scratch(PathBuf),
}

impl Place {
    pub(super) fn path(&self) -> &Path {
        match self {
            Self::Kept(path) | Self::Scratch(path) => path,
        }
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        if let Self::Scratch(path) = self {
            swept(fs::remove_file(&path));
            swept(fs::remove_file(path.with_extension(super::project::EDIT)));
        }
    }
}

/// The same content in a file of its own, for someone else. Changes to one
/// never reach the other. A Mac clones it, which takes no time and no space.
fn duplicate(from: &Path, to: &Path, work: &Work) -> Result<()> {
    if cfg!(target_os = "macos") {
        fs::copy(from, to)?;
        return Ok(());
    }
    let mut from = File::open(from)?;
    let size = from.metadata()?.len();
    let done = super::project::copy(&mut from, &mut File::create_new(to)?, size, work)?;
    ensure!(done == size, "The file changed while copying");
    Ok(())
}

/// Only finalized files can become clips. A preview from the recording
/// worker cannot be accidentally copied or passed to the decoder.
#[derive(Clone)]
pub struct Clip {
    place: Arc<Place>,
    poster: Original,
    content: Content,
    warning: Option<String>,
    recovery: Option<Recovery>,
    pointer: Option<Trail>,
    camera: Option<Arc<Webcam>>,
    /// Drawings that were encoded while it was still recorded.
    #[cfg(target_os = "macos")]
    ahead: Option<Arc<Ahead>>,
    /// What someone drew right into it.
    #[cfg(not(windows))]
    pub(super) inked: Arc<[crate::markup::Markup]>,
}

impl Clip {
    #[cfg(target_os = "macos")]
    pub(super) fn with_ahead(mut self, ahead: Option<Ahead>) -> Self {
        self.ahead = ahead.map(Arc::new);
        self
    }

    #[cfg(all(test, target_os = "macos"))]
    pub(super) fn ahead(&self) -> &Ahead {
        self.ahead.as_deref().expect("There was room")
    }

    /// The private original survives process exit until explicitly discarded.
    pub fn recovery(&self) -> Option<&Recovery> {
        self.recovery.as_ref()
    }

    pub(super) fn protect(mut self, recovery: Option<Recovery>) -> Self {
        self.pointer = recovery.as_ref().zip(self.rate()).and_then(|(take, rate)| {
            let path = take.dir().join(pointer::FILE);
            pointer::Track::load(&path, self.poster.rect(), rate.fps(), self.frames())
                .unwrap_or_else(|e| {
                    // The recording itself is complete without it.
                    crate::note!("Pointer data ignored: {e:#}");
                    None
                })
        });
        self.camera = recovery
            .as_ref()
            .zip(self.rate())
            .and_then(|(take, rate)| {
                lens::load(take.dir(), rate).unwrap_or_else(|e| {
                    crate::note!("Camera ignored: {e:#}");
                    None
                })
            })
            .map(Arc::new);
        #[cfg(not(windows))]
        if let Some(take) = &recovery {
            self.inked = super::inked::load(take.dir()).unwrap_or_else(|e| {
                crate::note!("Drawings ignored: {e:#}");
                Arc::default()
            });
        }
        self.recovery = recovery;
        self
    }

    /// What the camera saw, as a silent recording with the same clock.
    pub fn camera(&self) -> Option<&Clip> {
        self.camera.as_ref().map(|c| &c.clip)
    }

    /// Someone hid the camera at this moment. It isn't in the picture.
    pub fn camera_hidden(&self, tick: u64) -> bool {
        let camera = self.camera.as_ref();
        camera.is_some_and(|c| c.hidden(tick).is_some())
    }

    /// The first camera picture, unless it was hidden then.
    pub fn first_face(&self) -> Option<&Original> {
        self.camera.as_ref()?.first()
    }

    /// The camera picture at a tick. It can end a little before the screen.
    pub fn face_at(&self, tick: u64, work: &Work) -> Result<Option<Original>> {
        self.camera()
            .filter(|_| !self.camera_hidden(tick))
            .map(|c| c.frame_at(tick.min(c.frames() - 1), work))
            .transpose()
    }

    /// Whether this edit leaves the file as it is. Shortcuts and the camera
    /// still have to be drawn into a copy.
    pub(super) fn unchanged(&self, edit: &Edit) -> bool {
        *edit == self.original() && edit.plain()
    }

    /// How it begins after this edit. Only a recording that begins later has
    /// to be decoded for that.
    pub fn beginning(&self, edit: &Edit, work: &Work) -> Result<Frame> {
        self.picture(edit, edit.first(), work)
    }

    /// One moment the way it is saved.
    pub fn picture(&self, edit: &Edit, tick: u64, work: &Work) -> Result<Frame> {
        let face = edit
            .face
            .and_then(|_| self.face_at(tick, work).transpose())
            .transpose()?;
        edit.finish(&self.frame_at(tick, work)?, face.as_ref(), tick)
    }

    /// The original shows what an edit covers, so its path stays in here.
    pub(crate) fn path(&self) -> &Path {
        self.place.path()
    }

    /// The original is still there after this clip closes.
    pub fn kept(&self) -> bool {
        match &self.recovery {
            Some(take) => take.kept(),
            None => matches!(*self.place, Place::Kept(_)),
        }
    }

    /// A screenshot that can be opened again later.
    pub fn still(&self) -> Option<Still> {
        match &*self.place {
            Place::Kept(path) if self.rate().is_none() => Some(Still::at(path.clone())),
            _ => None,
        }
    }

    /// Without the ending and the folder.
    pub fn name(&self) -> String {
        name(self.path())
    }

    /// Whether both are the same capture.
    pub fn is(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.place, &other.place)
    }

    pub fn poster(&self) -> &Original {
        &self.poster
    }
    pub fn warning(&self) -> Option<&str> {
        self.warning.as_deref()
    }
    pub fn frames(&self) -> u64 {
        match self.content {
            Content::Still => 1,
            Content::Video { frames, .. } => frames,
        }
    }
    /// Number of clock ticks covered by a previous picture under load.
    /// The capture duration and the number of editable ticks are unchanged.
    pub fn skipped_frames(&self) -> u64 {
        match &self.content {
            Content::Still => 0,
            Content::Video { track, .. } => track.skipped(),
        }
    }

    pub fn rate(&self) -> Option<FrameRate> {
        match self.content {
            Content::Still => None,
            Content::Video { rate, .. } => Some(rate),
        }
    }
    pub fn has_audio(&self) -> bool {
        matches!(&self.content, Content::Video { sound: Some(_), .. })
    }

    pub fn audio_sources(&self) -> AudioSources {
        match &self.content {
            Content::Video {
                sound: Some(sound), ..
            } => sound.sources(),
            _ => AudioSources::default(),
        }
    }

    /// How loud each track is along the recording, in `count` steps from
    /// silent to 255.
    pub fn waves(&self, count: usize, work: &Work) -> Result<Vec<(AudioTrack, Vec<u8>)>> {
        let Content::Video {
            sound: Some(sound),
            rate,
            frames,
            ..
        } = &self.content
        else {
            return Ok(vec![]);
        };
        sound.waves(frames * rate.samples_per_frame(), count, work)
    }

    /// The recorded sound, and its samples for one tick.
    pub(super) fn sound(&self) -> Option<(&Sound, u64)> {
        match &self.content {
            Content::Video {
                sound: Some(sound),
                rate,
                ..
            } => Some((sound, rate.samples_per_frame())),
            _ => None,
        }
    }

    /// Play the source tracks at their original levels.
    pub fn play_audio(&self, from: u64, until: u64, wake: Wake) -> Result<Option<Player>> {
        self.play_audio_with_mix(from, until, AudioMix::default(), wake)
    }

    /// Start with the selected levels already applied to the first sample.
    pub fn play_audio_with_mix(
        &self,
        from: u64,
        until: u64,
        mix: AudioMix,
        wake: Wake,
    ) -> Result<Option<Player>> {
        let mut edit = self.original();
        edit.from = from;
        edit.until = until;
        edit.audio = mix;
        self.play_edit(&edit, from, wake)
    }

    /// Start at a source tick, skipping any removed regions in both lanes.
    pub fn play_edit(&self, edit: &Edit, start: u64, wake: Wake) -> Result<Option<Player>> {
        let Content::Video {
            sound: Some(sound),
            rate,
            frames,
            ..
        } = &self.content
        else {
            return Ok(None);
        };
        let mut remaining = edit.clone();
        remaining.from = start.max(edit.from);
        remaining.validate(*frames)?;
        sound
            .play(
                remaining.samples(rate.samples_per_frame()),
                edit.audio,
                wake,
            )
            .map(Some)
    }

    pub fn original(&self) -> Edit {
        let mut edit = Edit::new(self.poster.rect(), self.frames());
        edit.attach(self.pointer.clone());
        #[cfg(not(windows))]
        edit.attach_inked(&self.inked, self.poster.rect());
        // Whoever asked for them while recording wants to see them.
        edit.keys = self.pointer.as_ref().is_some_and(|t| t.has_keys());
        edit.face = self.camera.as_ref().map(|c| c.face);
        edit
    }

    #[cfg(not(windows))]
    pub fn scrolling_png(
        shot: crate::capture::ScrollShot,
        place: Place,
        work: &Work,
    ) -> Result<Self> {
        let mut clip = Self::png(shot.image, place, work)?;
        clip.warning = shot.warning;
        Ok(clip)
    }

    pub fn png(picture: impl Into<Original>, place: Place, work: &Work) -> Result<Self> {
        let poster = picture.into();
        image::write_png(poster.uncovered(), place.path(), work)?;
        Ok(Self::still_at(place, poster))
    }

    /// Reopen a PNG that an earlier capture wrote.
    pub(super) fn open_png(place: Place, work: &Work) -> Result<Self> {
        let poster = image::read_png(place.path(), work)?.into();
        Ok(Self::still_at(place, poster))
    }

    fn still_at(place: Place, poster: Original) -> Self {
        Self {
            place: Arc::new(place),
            poster,
            content: Content::Still,
            warning: None,
            recovery: None,
            pointer: None,
            camera: None,
            #[cfg(target_os = "macos")]
            ahead: None,
            #[cfg(not(windows))]
            inked: Arc::default(),
        }
    }

    pub(super) fn video(
        place: Place,
        poster: Original,
        track: Track,
        sound: Option<Sound>,
        rate: FrameRate,
        frames: u64,
        warning: Option<String>,
    ) -> Self {
        Self {
            place: Arc::new(place),
            poster,
            content: Content::Video {
                track,
                sound,
                rate,
                frames,
            },
            warning,
            recovery: None,
            pointer: None,
            camera: None,
            #[cfg(target_os = "macos")]
            ahead: None,
            #[cfg(not(windows))]
            inked: Arc::default(),
        }
    }

    /// Where decoding has to start to reach this tick, if that is known.
    pub(super) fn keyframe(&self, at: u64) -> u64 {
        #[cfg(target_os = "macos")]
        if let Content::Video { ref track, .. } = self.content {
            return track
                .keyframe(self.path(), at)
                .map_or(at, |key| key.min(at));
        }
        at
    }

    /// Decode for the preview. On Mac the pictures arrive at most this wide
    /// and the reader does not run ahead of the range.
    pub(super) fn small_reader(&self, part: Range<u64>, _width: u32) -> Result<super::Reader> {
        #[cfg(target_os = "macos")]
        if let Content::Video { ref track, .. } = self.content {
            return track.small_reader(self.path(), part, _width);
        }
        self.reader(part.start)
    }

    pub(super) fn reader(&self, at: u64) -> Result<super::Reader> {
        let Content::Video {
            ref track, frames, ..
        } = self.content
        else {
            anyhow::bail!("This is a still image")
        };
        ensure!(at < frames, "Frame outside the recording");
        track.reader(self.path(), at)
    }

    /// Read a full resolution source frame without disturbing the playback decoder.
    /// May seek and decode from a keyframe.
    pub fn frame_at(&self, tick: u64, _: &Work) -> Result<Original> {
        if tick == 0 {
            return Ok(self.poster.clone());
        }
        self.reader(tick)?.read()
    }

    /// Small pictures for the timeline of a reopened recording.
    pub fn thumbnails(&self, work: &Work) -> Result<Vec<(u64, Original)>> {
        let frames = self.frames();
        let step = frames.div_ceil(12);
        let mut thumbnails = Vec::new();
        for at in (0..frames).step_by(step as usize) {
            work.check()?;
            let frame = self.frame_at(at, work)?.into_uncovered();
            let small = crate::capture::SourceFrame::Packed(frame).thumbnail()?;
            thumbnails.push((at, small.into()));
        }
        Ok(thumbnails)
    }

    /// Export a WAV per audible source into a new folder under `parent`.
    /// Trims and levels apply before the sources are mixed for video.
    pub fn export_audio_tracks(&self, edit: Edit, parent: &Path, _: &Work) -> Result<PathBuf> {
        let Content::Video {
            sound: Some(sound),
            rate,
            frames,
            ..
        } = &self.content
        else {
            anyhow::bail!("This capture has no audio tracks")
        };
        edit.validate(*frames)?;
        sound.export_tracks(edit.audio, &edit.samples(rate.samples_per_frame()), parent)
    }

    /// Write what others get. It is always a file of its own, so nobody can
    /// change the original with it. No partial result replaces an existing
    /// file. Cancelling ends it at the next frame.
    pub fn export(&self, edit: Edit, output: &Path, work: &Work) -> Result<()> {
        work.check()?;
        edit.crop
            .checked(self.poster.width(), self.poster.height())?;
        edit.validate(self.frames())?;
        let stage = Staging::new(output)?;
        if self.unchanged(&edit) {
            duplicate(self.path(), &stage.path, work)?;
        } else if self.rate().is_none() {
            image::save(
                &edit.finish(&self.poster, None, 0)?,
                edit.format,
                File::create_new(&stage.path)?,
            )?;
        } else {
            let parts = edit.pieces();
            if edit.format.gif {
                let out = BufWriter::new(File::create_new(&stage.path)?);
                self.animate(&edit, &parts, out, false, work)?;
            } else if self.copy(&edit, &stage.path, work)?.is_none() {
                self.movie(&edit, &parts, &stage.path, work)?;
            }
        }
        work.check()?;
        stage.publish(output)
    }

    /// File extension for this edit.
    pub fn extension(&self, edit: &Edit) -> &'static str {
        match (self.rate(), edit.format.gif) {
            (None, _) if edit.format.jpg => "jpg",
            (None, _) => "png",
            (Some(_), true) => "gif",
            (Some(_), false) => "mp4",
        }
    }

    /// What an export takes from the recording as it is, and the pictures in
    /// between that have to be encoded again. Nothing if that isn't worth it,
    /// or if something changes every picture. An encoder has a fixed speed that
    /// no setting gets around, so nothing goes there without a reason.
    fn stretches(&self, edit: &Edit) -> Result<Option<Vec<Stretch>>> {
        if self.rate().is_none() {
            return Ok(None);
        }
        let pieces = edit.pieces();
        if edit.format != Format::default()
            || edit.crop != self.poster.rect()
            || pieces.iter().any(Piece::retimed)
        {
            return Ok(None);
        }
        let Some(drawn) = edit.drawn_on(self.frames()) else {
            return Ok(None);
        };
        let all = 0..self.frames();
        if drawn.is_empty() && matches!(&pieces[..], [only] if only.source == all) {
            return Ok(Some(vec![Stretch::Copy(all)]));
        }
        cfg_select! {
            // Media Foundation reads from its own idea of a place.
            windows => Ok(None),
            _ => {{
                let plan = self.plan(
                    edit,
                    #[cfg(target_os = "macos")]
                    &self.ahead.as_ref().map(|a| a.pieces()).unwrap_or_default(),
                )?;
                let left = |list: &Vec<Stretch>| list.iter().map(Stretch::effort).sum::<u64>();
                Ok(plan.filter(|list| left(list) * 2 < edit.length().ticks()))
            }}
        }
    }

    /// The same without asking whether it is worth it.
    #[cfg(not(windows))]
    pub(super) fn plan(
        &self,
        edit: &Edit,
        #[cfg(target_os = "macos")] early: &[Arc<Early>],
    ) -> Result<Option<Vec<Stretch>>> {
        let Content::Video { ref track, .. } = self.content else {
            return Ok(None);
        };
        let Some(drawn) = edit.drawn_on(self.frames()) else {
            return Ok(None);
        };
        #[cfg(target_os = "macos")]
        let early: Vec<_> = early.iter().filter(|piece| piece.fits(edit)).collect();
        let mut list = vec![];
        for Range { start, end } in edit.pieces().into_iter().map(|piece| piece.source) {
            let mut at = start;
            while at < end {
                #[cfg(target_os = "macos")]
                if let Some(piece) = early
                    .iter()
                    .find(|piece| piece.ticks.start == at && piece.ticks.end <= end)
                {
                    at = piece.ticks.end;
                    list.push(Stretch::Made((*piece).clone()));
                    let more = drawn.iter().any(|part| part.contains(&at));
                    if more || !piece.closed {
                        continue;
                    }
                }
                let whole = self.next_plain(track, &drawn, at..end)?;
                #[cfg(target_os = "macos")]
                for piece in &early {
                    if at < whole && piece.ticks.start >= at && piece.ticks.end <= whole {
                        if at < piece.ticks.start {
                            list.push(Stretch::Encode(at..piece.ticks.start));
                        }
                        at = piece.ticks.end;
                        list.push(Stretch::Made((*piece).clone()));
                    }
                }
                if at < whole {
                    list.push(Stretch::Encode(at..whole));
                }
                let next = drawn
                    .iter()
                    .map(|part| part.start)
                    .find(|&from| from >= whole);
                at = next.map_or(end, |next| next.min(end));
                if whole < at {
                    list.push(Stretch::Copy(whole..at));
                }
            }
        }
        Ok(Some(list))
    }

    /// The first picture in there that needs no other and has nothing on it.
    #[cfg(not(windows))]
    fn next_plain(&self, track: &Track, drawn: &[Range<u64>], part: Range<u64>) -> Result<u64> {
        let mut at = part.start;
        while at < part.end {
            if let Some(over) = drawn.iter().find(|over| over.contains(&at)) {
                at = over.end;
                continue;
            }
            match track.next_whole(self.path(), at)? {
                Some(whole) if whole == at => return Ok(at),
                Some(whole) => at = whole,
                None => break,
            }
        }
        Ok(part.end)
    }

    /// Copy what stays as it was. Only drawings and the pictures from a cut to
    /// the next whole one are encoded again. Copying those as well would mean
    /// handing out what was cut off, because they only say what has changed
    /// since.
    pub(super) fn copy(&self, edit: &Edit, path: &Path, work: &Work) -> Result<Option<Track>> {
        #[cfg(not(windows))]
        let Content::Video { ref track, .. } = self.content else {
            return Ok(None);
        };
        let Some(stretches) = self.stretches(edit)? else {
            return Ok(None);
        };
        #[cfg(windows)]
        let made = self.assemble(edit, &stretches, path, work)?;
        #[cfg(not(windows))]
        let made = {
            let mut made = None;
            for way in Way::all(track.video().small) {
                made = self.assemble(edit, &stretches, path, way, work)?;
                if made.is_some() {
                    break;
                }
            }
            made
        };
        if made.is_none() {
            crate::note!("The encoder has changed, so all of it is encoded again");
        }
        Ok(made)
    }

    /// Nothing if what the encoder makes doesn't fit to the recording.
    fn assemble(
        &self,
        edit: &Edit,
        stretches: &[Stretch],
        path: &Path,
        #[cfg(not(windows))] way: Way,
        work: &Work,
    ) -> Result<Option<Track>> {
        let Content::Video { ref track, .. } = self.content else {
            return Ok(None);
        };
        let lanes = self.lanes(edit, &edit.pieces())?;
        #[cfg(not(windows))]
        let mut toll = Toll::new(stretches.iter().map(Stretch::effort).sum());
        #[cfg(not(windows))]
        let heads = tempfile::tempdir()?;
        let (mut parts, mut out) = (vec![], 0);
        for stretch in stretches {
            let ticks = match stretch {
                Stretch::Copy(ticks) => {
                    parts.push(track.part(self.path(), ticks.clone(), out)?);
                    ticks
                }
                #[cfg(not(windows))]
                Stretch::Encode(ticks) => {
                    let head = heads.path().join(format!("{out}.mp4"));
                    let made = self.head(edit, ticks.clone(), &head, way, &mut toll, work)?;
                    if !Track::fit(track, self.path(), &made, &head)? {
                        return Ok(None);
                    }
                    parts.push(made.part(&head, 0..ticks.end - ticks.start, out)?);
                    ticks
                }
                #[cfg(target_os = "macos")]
                Stretch::Made(piece) => {
                    if piece.way != way {
                        return Ok(None);
                    }
                    let Range { start, end } = piece.ticks;
                    parts.push(piece.track.part(&piece.path, 0..end - start, out)?);
                    &piece.ticks
                }
            };
            out += ticks.end - ticks.start;
        }
        Track::join(&parts, path, lanes.video, |at| {
            work.check()?;
            lanes.sound(at)
        })
    }

    /// The same for a recording that still goes on. It fits to it.
    #[cfg(target_os = "macos")]
    pub(super) fn piece(
        &self,
        edit: &Edit,
        ticks: Range<u64>,
        path: &Path,
        way: Way,
        work: &Work,
    ) -> Result<Track> {
        let Content::Video { ref track, .. } = self.content else {
            anyhow::bail!("This capture is not a recording")
        };
        let mut toll = Toll::new(ticks.end - ticks.start);
        let made = self.head(edit, ticks, path, way, &mut toll, work)?;
        ensure!(
            Track::fit(track, self.path(), &made, path)?,
            "The encoder is set up differently"
        );
        Ok(made)
    }

    /// These pictures in a movie of their own, with what is drawn on them.
    #[cfg(not(windows))]
    fn head(
        &self,
        edit: &Edit,
        ticks: Range<u64>,
        path: &Path,
        way: Way,
        toll: &mut Toll,
        work: &Work,
    ) -> Result<Track> {
        let video = Video {
            area: edit.crop,
            fps: self
                .rate()
                .context("This capture is not a recording")?
                .fps(),
            audio: false,
            small: way.small,
        };
        let mut writer = backend::Writer::new(path, video, way.live)?;
        let mut timing = Timeline::default();
        let parts = [Piece::new(ticks, 100)];
        self.pictures(
            edit,
            &parts,
            work,
            edit.plain(),
            |_| true,
            |frame, span| {
                timing.push(span.end)?;
                toll.pay(span.end - span.start, work)?;
                writer.write(frame, span)
            },
        )?;
        Ok(Track::new(writer.finish(timing.frames())?, timing))
    }

    fn lanes(&self, edit: &Edit, parts: &[Piece]) -> Result<Lanes> {
        let Content::Video { rate, sound, .. } = &self.content else {
            anyhow::bail!("This capture is not a recording")
        };
        // A silent export must contain no recoverable audio stream.
        let sound = sound.as_ref().filter(|s| edit.audio.audible(s.sources()));
        let (w, h) = edit.output();
        let untouched = edit.plain() && (w, h) == (edit.crop.w, edit.crop.h);
        let step = rate.samples_per_frame();
        Ok(Lanes {
            video: Video {
                area: if untouched {
                    edit.crop
                } else {
                    Area::full(w, h)
                },
                fps: rate.fps(),
                audio: sound.is_some(),
                small: edit.format.small,
            },
            untouched,
            sound: sound.map(|sound| {
                let parts = parts.iter().map(|p| p.stretch(step));
                (
                    RefCell::new(Splice::new(sound.clone(), parts)),
                    sound.clone(),
                )
            }),
            mix: edit.audio,
            step,
        })
    }

    fn movie(&self, edit: &Edit, parts: &[Piece], path: &Path, work: &Work) -> Result<()> {
        let lanes = self.lanes(edit, parts)?;
        let mut toll = Toll::new(parts.iter().map(Piece::len).sum());
        // With sound beside it AVFoundation only gets along if the pictures
        // come as if from a screen, and then the encoder takes nearly twice as
        // long. So they come first, and the sound joins them.
        #[cfg(target_os = "macos")]
        if lanes.video.audio {
            let folder = tempfile::tempdir()?;
            let silent = folder.path().join("silent.mp4");
            let video = Video {
                audio: false,
                ..lanes.video
            };
            let mut writer = backend::Writer::new(&silent, video, false)?;
            let mut timing = Timeline::default();
            self.pictures(
                edit,
                parts,
                work,
                lanes.untouched,
                |_| true,
                |frame, span| {
                    timing.push(span.end)?;
                    toll.pay(span.end - span.start, work)?;
                    writer.write(frame, span)
                },
            )?;
            let made = Track::new(writer.finish(timing.frames())?, timing);
            made.remix(&silent, path, lanes.video, |at| {
                work.check()?;
                lanes.sound(at)
            })?;
            return Ok(());
        }
        let mut writer = backend::Writer::new(path, lanes.video, false)?;
        let frames = self.pictures(
            edit,
            parts,
            work,
            lanes.untouched,
            |_| true,
            |frame, out| {
                toll.pay(out.end - out.start, work)?;
                writer.write(frame, out.clone())?;
                for at in out {
                    if let Some(block) = lanes.sound(at)? {
                        writer.write_audio(at * lanes.step, &block)?;
                    }
                }
                Ok(())
            },
        )?;
        writer.finish(frames)?;
        Ok(())
    }

    /// Returns the start and size of every picture along with the output.
    fn animate<W: Write>(
        &self,
        edit: &Edit,
        parts: &[Piece],
        out: W,
        resumed: bool,
        work: &Work,
    ) -> Result<(W, Vec<(u64, u64)>)> {
        let fps = u64::from(
            self.rate()
                .context("This capture is not a recording")?
                .fps(),
        );
        let (w, h) = edit.output();
        let mut gif = Gif::new(out, w, h, edit.format.small, resumed)?;
        // The next regular tick in this part of the output, if any.
        let step = edit.format.step(fps);
        let moment = |out: &Range<u64>| {
            let tick = out.start.next_multiple_of(step);
            (tick < out.end).then_some(tick * 100 / fps)
        };
        let frames = self.pictures(
            edit,
            parts,
            work,
            false,
            |out| moment(out).is_some(),
            |frame, out| match moment(&out) {
                Some(at) => gif.push(frame, at),
                None => Ok(()),
            },
        )?;
        gif.finish(frames * 100 / fps)
    }

    /// Hand over every finished picture that differs from the one before, with
    /// its place in the output. Returns the length.
    /// Raw pictures are complete source frames for a writer that crops them.
    fn pictures(
        &self,
        edit: &Edit,
        parts: &[Piece],
        work: &Work,
        raw: bool,
        wanted: impl Fn(&Range<u64>) -> bool,
        mut put: impl FnMut(&Frame, Range<u64>) -> Result<()>,
    ) -> Result<u64> {
        let backdrop = edit.stage(&self.poster)?;
        let mut lens = edit.face.and(self.camera.as_deref()).map(Lens::new);
        let mut out = 0;
        for part in parts {
            work.check()?;
            let mut at = part.shown.start;
            let mut reader = self.reader(part.tick(at))?;
            while at < part.shown.end {
                work.check()?;
                // A fast part has no room for some of the pictures.
                reader.skip_to(part.tick(at))?;
                let (mut frame, range) = reader.read_until(part.source.end)?;
                let next = part.after(range.end).min(part.shown.end);
                while at < next {
                    let tick = part.tick(at);
                    // A mark can appear while the picture holds still.
                    let mut until = edit.change_after(tick).min(range.end);
                    if let Some(lens) = &mut lens {
                        until = until.min(lens.look(edit, tick)?);
                    }
                    let end = part.after(until);
                    let end = end.clamp(at + 1, next);
                    let place = out..out + end - at;
                    if raw {
                        put(frame.uncovered(), place.clone())?;
                    } else if wanted(&place) {
                        let source = if end == next {
                            std::mem::replace(&mut frame, Frame::empty().into())
                        } else {
                            frame.clone()
                        };
                        let picture = edit.render_owned(source, tick)?;
                        put(
                            &edit.present(
                                picture,
                                backdrop.as_ref(),
                                lens.as_ref().and_then(|l| l.bubble.as_ref()),
                                tick,
                            ),
                            place.clone(),
                        )?;
                    }
                    out = place.end;
                    at = end;
                }
            }
        }
        let expected: u64 = parts.iter().map(Piece::len).sum();
        ensure!(out == expected, "Incomplete export");
        Ok(out)
    }
}

/// How much of the slow part is done.
struct Toll {
    all: u64,
    paid: u64,
}

impl Toll {
    fn new(all: u64) -> Self {
        Self { all, paid: 0 }
    }

    /// The last hundredth is for whatever comes after the pictures.
    fn pay(&mut self, ticks: u64, work: &Work) -> Result<()> {
        self.paid += ticks;
        work.report((self.paid * 99 / self.all.max(1)).min(99) as u8)
    }
}

/// How to set up the encoder, so that its pictures fit to a recording.
#[cfg(not(windows))]
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Way {
    /// As if they had to keep up with a screen. On the Mac that takes nearly
    /// twice as long.
    live: bool,
    /// A restored recording doesn't say how small it was meant to be.
    small: bool,
}

#[cfg(not(windows))]
impl Way {
    #[cfg(target_os = "macos")]
    pub fn first(small: bool) -> Self {
        Self::all(small)[0]
    }

    /// The fastest one first.
    fn all(small: bool) -> Vec<Self> {
        let live = cfg!(target_os = "macos");
        let mut ways = vec![(live, small), (live, !small)];
        if live {
            ways.insert(0, (false, small));
        }
        let ways = ways.into_iter();
        ways.map(|(live, small)| Self { live, small }).collect()
    }
}

/// Ticks of a recording on their way into an export.
pub(super) enum Stretch {
    /// From a whole picture on, as they are.
    Copy(Range<u64>),
    #[cfg(not(windows))]
    Encode(Range<u64>),
    /// This was done while the recording ran.
    #[cfg(target_os = "macos")]
    Made(Arc<Early>),
}

#[cfg(not(windows))]
impl Stretch {
    /// Ticks that the encoder has to see.
    pub fn effort(&self) -> u64 {
        match self {
            Self::Copy(_) => 0,
            #[cfg(target_os = "macos")]
            Self::Made(_) => 0,
            Self::Encode(ticks) => ticks.end - ticks.start,
        }
    }
}

/// Follows the camera through an export.
struct Lens<'a> {
    camera: &'a Webcam,
    reader: Option<super::Reader>,
    /// Until when the current picture stays.
    shown: Range<u64>,
    bubble: Option<Bubble>,
}

impl<'a> Lens<'a> {
    fn new(camera: &'a Webcam) -> Self {
        Self {
            camera,
            reader: None,
            shown: 0..0,
            bubble: None,
        }
    }

    /// Get the picture at a tick. Returns when the next one comes.
    fn look(&mut self, edit: &Edit, tick: u64) -> Result<u64> {
        if let Some(end) = self.camera.hidden(tick) {
            self.bubble = None;
            self.shown = 0..0;
            return Ok(end);
        }
        let clip = &self.camera.clip;
        let frames = clip.frames();
        // The last picture stays if the camera stopped early.
        let at = tick.min(frames - 1);
        if !self.shown.contains(&at) {
            let mut reader = match self.reader.take() {
                Some(reader) if (self.shown.end..self.shown.end + 60).contains(&at) => reader,
                _ => clip.reader(at)?,
            };
            reader.skip_to(at)?;
            let (frame, shown) = reader.read_until(frames)?;
            self.bubble = edit.bubble(Some(&frame));
            self.shown = shown;
            self.reader = (self.shown.end < frames).then_some(reader);
        }
        let next = if self.shown.end < frames {
            self.shown.end
        } else {
            u64::MAX
        };
        Ok(next.min(self.camera.hides(tick)))
    }
}

/// The shape of an exported movie and where its sound comes from.
struct Lanes {
    video: Video,
    /// The writer can take source frames as they are.
    untouched: bool,
    sound: Option<(RefCell<Splice>, Sound)>,
    mix: AudioMix,
    step: u64,
}
impl Lanes {
    /// The sound of one tick of the output.
    fn sound(&self, at: u64) -> Result<Option<Vec<Stereo>>> {
        let Some((splice, sound)) = &self.sound else {
            return Ok(None);
        };
        let fetch = |at, count| sound.read(at, count, self.mix);
        let mut splice = splice.borrow_mut();
        splice
            .read(at * self.step, self.step as usize, &fetch)
            .map(Some)
    }
}

/// Measures a file without keeping it.
struct Count(u64);
impl Write for Count {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0 += bytes.len() as u64;
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Stage next to the requested file. The codec gets a fresh path with the
/// correct extension. On cancellation, error or unwind the directory drops
/// only after all codec handles have been released.
pub(super) struct Staging {
    pub path: PathBuf,
    _dir: tempfile::TempDir,
}
impl Staging {
    pub fn new(dest: &Path) -> Result<Self> {
        let parent = dest.parent().context("Missing capture folder")?;
        ensure!(!dest.try_exists()?, "Capture destination already exists");
        let mut builder = tempfile::Builder::new();
        builder.prefix(".snipbara-");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            builder.permissions(fs::Permissions::from_mode(0o700));
        }
        let dir = builder.tempdir_in(parent)?;
        let path = dir
            .path()
            .join(dest.file_name().context("Missing file name")?);
        Ok(Self { path, _dir: dir })
    }
    pub fn publish(self, dest: &Path) -> Result<()> {
        ensure!(
            fs::metadata(&self.path)?.len() > 0,
            "The encoder produced an empty file"
        );
        // A link fails atomically if a different writer got there first.
        #[expect(
            clippy::disallowed_methods,
            reason = "The staged name goes away, so only one is left"
        )]
        fs::hard_link(&self.path, dest).context("Could not publish the completed recording")?;
        Ok(())
    }
}

/// Without the ending and the folder.
pub(super) fn name(path: &Path) -> String {
    let name = path.file_stem().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

/// Copy a finished file. No partial result replaces an existing one.
pub fn save(src: &Path, dst: &Path, work: &Work) -> Result<()> {
    let mut file = tempfile::NamedTempFile::new_in(dst.parent().context("Missing save folder")?)?;
    let mut from = File::open(src)?;
    let size = from.metadata()?.len();
    ensure!(
        super::project::copy(&mut from, file.as_file_mut(), size, work)? == size,
        "The file changed while saving"
    );
    file.as_file().sync_all()?;
    file.persist(dst)?;
    Ok(())
}

#[cfg(all(test, not(windows)))]
mod tests {
    use super::*;

    /// Every picture has a gray of its own, and now and then nothing moves for
    /// three ticks.
    fn recording(root: &Path) -> (Clip, Vec<u8>) {
        let (area, rate) = (Area::full(160, 96), FrameRate::Fps30);
        let path = root.join("all.mp4");
        let video = Video {
            area,
            fps: 30,
            audio: false,
            small: false,
        };
        let gray = |tick: u64| 20 + tick as u8 * 2;
        let picture = |tick| {
            let pixels = [gray(tick), gray(tick), gray(tick), 255].repeat(160 * 96);
            Frame::from_bgra(160, 96, pixels).unwrap()
        };
        let mut movie = backend::Writer::new(&path, video, cfg!(target_os = "macos")).unwrap();
        let mut timing = Timeline::default();
        let mut shown = vec![];
        while shown.len() < 110 {
            let tick = shown.len() as u64;
            let next = tick + if tick % 20 == 10 { 3 } else { 1 };
            movie.write(&picture(tick), tick..next).unwrap();
            timing.push(next).unwrap();
            shown.resize(next as usize, gray(tick));
        }
        let frames = shown.len() as u64;
        let track = Track::new(movie.finish(frames).unwrap(), timing);
        let poster = picture(0).into();
        let clip = Clip::video(Place::Kept(path), poster, track, None, rate, frames, None);
        (clip, shown)
    }

    /// Cutting off the start made a new movie out of all the rest. That took
    /// 22 seconds for a minute on Linux, and nobody wants to wait for that with
    /// a chat open.
    #[test]
    fn a_trimmed_recording_is_copied_but_for_the_cuts() {
        let root = tempfile::tempdir().unwrap();
        let (clip, shown) = recording(root.path());
        let (area, frames, work) = (clip.poster().rect(), clip.frames(), Work::headless());
        for kept in [
            vec![(0, 101)],
            vec![(7, frames)],
            vec![(11, 52), (72, frames)],
            vec![(0, 31), (41, 45), (50, frames)],
        ] {
            let mut edit = Edit::new(area, frames);
            edit.from = kept[0].0;
            edit.until = kept[kept.len() - 1].1;
            for [before, after] in kept.array_windows() {
                edit.remove(before.1..after.0).unwrap();
            }
            let file = root.path().join("cut.mp4");
            let made = clip.copy(&edit, &file, &work).unwrap().expect("a copy");
            let mut reader = made.reader(&file, 0).unwrap();
            for at in kept.iter().flat_map(|&(from, until)| from..until) {
                let seen = reader.read().unwrap().uncovered().bgra()[1];
                let off = seen.abs_diff(shown[at as usize]);
                assert!(off < 6, "{kept:?} at {at}: {seen}, {off} off");
            }
            assert!(reader.read().is_err(), "{kept:?} is too long");
            fs::remove_file(file).unwrap();
        }
    }

    /// Someone circled two things in a recording of 51 seconds. All of it went
    /// through the encoder again, and that took 17 of them.
    #[test]
    fn only_the_seconds_with_a_drawing_are_encoded_again() {
        let root = tempfile::tempdir().unwrap();
        let (clip, shown) = recording(root.path());
        let (area, frames, work) = (clip.poster().rect(), clip.frames(), Work::headless());
        let ink = |span: Range<u64>| {
            let mut mark = crate::markup::Markup::ink(&[(20., 48.), (140., 48.)], 0xFF00_00FF, 12.);
            mark.set_span(Some(span));
            mark
        };
        // One begins and ends while nothing moves, and one lasts to the end.
        let drawn = [11..32, 101..frames];
        let mut edit = Edit::new(area, frames);
        edit.set_marks(drawn.iter().cloned().map(ink).collect());
        let stretches = clip.stretches(&edit).unwrap().expect("a copy");
        let encoded: u64 = stretches.iter().map(Stretch::effort).sum();
        let least: u64 = drawn.iter().map(|part| part.end - part.start).sum();
        assert!(
            (least..least + 20).contains(&encoded),
            "{encoded} of {frames}"
        );
        let file = root.path().join("drawn.mp4");
        let made = clip.copy(&edit, &file, &work).unwrap().expect("a copy");
        let mut reader = made.reader(&file, 0).unwrap();
        for (at, gray) in (0..).zip(shown) {
            let picture = reader.read().unwrap();
            let pixel = |x: usize, y: usize| picture.uncovered().bgra()[(y * 160 + x) * 4 + 1];
            assert!(
                pixel(80, 10).abs_diff(gray) < 8,
                "Tick {at} beside the line"
            );
            let line = drawn.iter().any(|part| part.contains(&at));
            let (on, off) = (pixel(80, 48), gray);
            let seen = on.abs_diff(off) >= 8;
            assert!(
                seen == line || off < 40,
                "Tick {at}: {on} on a gray of {off}"
            );
        }
        assert!(reader.read().is_err(), "It is too long");
    }
}
