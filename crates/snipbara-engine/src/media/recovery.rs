//! A take owns one locked, private directory until it is discarded. A kept
//! one stays after its clip closes. Rebuilding never mutates the only
//! surviving copy.
use super::{Clip, Place, Track, Video, clip::Staging, lens};
use crate::errors::swept;
use crate::{AudioMix, AudioSources, FrameRate, audio::Sound, capture::Area, jobs::Work, pointer};
use anyhow::{Context, Result, ensure};
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

pub(super) const MOVIE: &str = "Snipbara.mp4";
pub(super) const MANIFEST: &str = "take";
pub(super) const KEPT: &str = "kept";
/// Nobody has asked for this one yet, so it goes as soon as its lock is free.
const PASSING: &str = "passing";
#[cfg(target_os = "macos")]
const FRAGMENTS: &str = "fragments.mp4";

struct Lease {
    dir: PathBuf,
    _lock: File,
    recorded_at: Option<std::time::SystemTime>,
    preserve: AtomicBool,
    sources: AudioSources,
    rate: FrameRate,
    area: Area,
}

/// An interrupted or kept take, or the backup of an open clip. Clones hold the same
/// exclusive OS file lock. It is released automatically on process death.
#[derive(Clone)]
pub struct Recovery(Arc<Lease>);

impl Recovery {
    pub(super) fn create(
        root: &Path,
        area: Area,
        rate: FrameRate,
        sources: AudioSources,
        passing: bool,
    ) -> Result<Self> {
        fs::create_dir_all(root).context("Could not create the recovery folder")?;
        let mut builder = tempfile::Builder::new();
        builder.prefix("take-");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            builder.permissions(fs::Permissions::from_mode(0o700));
        }
        let dir = builder.tempdir_in(root)?;
        let mut file = File::create_new(dir.path().join(MANIFEST))?;
        file.try_lock()?;
        writeln!(
            file,
            "Snipbara1 {} {} {} {} {}",
            area.w,
            area.h,
            rate.fps(),
            sources.microphone,
            sources.system
        )?;
        file.sync_data()?;
        if passing {
            // Before the first picture, so a crash can't leave one behind.
            File::create_new(dir.path().join(PASSING))?.sync_data()?;
        }
        Ok(Self(Arc::new(Lease {
            dir: dir.keep(),
            recorded_at: file.metadata()?.modified().ok(),
            _lock: file,
            preserve: AtomicBool::new(false),
            sources,
            rate,
            area: Area::full(area.w, area.h),
        })))
    }

    /// A finished recording for tests, with a picture for each stretch.
    #[cfg(test)]
    pub(crate) fn sample(
        root: &Path,
        pictures: &[(crate::frame::Frame, std::ops::Range<u64>)],
    ) -> Self {
        let (area, rate) = (pictures[0].0.rect(), FrameRate::Fps30);
        let take = Self::create(root, area, rate, AudioSources::default(), false).unwrap();
        let video = Video {
            area,
            fps: rate.fps(),
            audio: false,
            small: false,
        };
        let path = take.dir().join(MOVIE);
        // Linux finds its pictures again with an index that only a recording has.
        let live = cfg!(target_os = "linux");
        let mut movie = super::backend::Writer::new(&path, video, live).unwrap();
        for (picture, ticks) in pictures {
            movie.write(picture, ticks.clone()).unwrap();
        }
        movie.finish(pictures[pictures.len() - 1].1.end).unwrap();
        take
    }

    /// Timestamp for identifying the take before opening its media.
    pub fn recorded_at(&self) -> Option<std::time::SystemTime> {
        self.0.recorded_at
    }

    pub(super) fn dir(&self) -> &Path {
        &self.0.dir
    }
    /// Its size in pixels.
    pub fn area(&self) -> Area {
        self.0.area
    }
    pub(super) fn rate(&self) -> FrameRate {
        self.0.rate
    }
    pub(super) fn has_sound(&self) -> bool {
        self.0.sources.enabled()
    }
    pub(crate) fn had_microphone(&self) -> bool {
        self.0.sources.microphone
    }

    #[cfg(target_os = "macos")]
    pub(super) fn watch_pointer(
        &self,
        area: Area,
        keys: std::sync::mpsc::Receiver<pointer::Key>,
    ) -> Result<pointer::Watcher> {
        let path = self.dir().join(pointer::FILE);
        pointer::Watcher::start(path, area, self.0.rate.fps(), keys)
    }

    #[cfg(target_os = "linux")]
    pub(super) fn log_pointer(&self) -> Result<pointer::Log> {
        pointer::Log::start(self.dir().join(pointer::FILE))
    }

    // The review shares the lifetime and lock of its recording.
    pub(crate) fn review_dir(&self) -> PathBuf {
        self.dir().join("review")
    }
    pub(super) fn movie(&self) -> PathBuf {
        let path = self.dir().join(MOVIE);
        #[cfg(target_os = "macos")]
        if !path.exists() && self.dir().join(FRAGMENTS).exists() {
            return self.dir().join(FRAGMENTS);
        }
        path
    }
    #[cfg_attr(
        target_os = "macos",
        expect(
            clippy::disallowed_methods,
            reason = "Both names are ours, in the same private folder"
        )
    )]
    pub(super) fn preserve(&self) {
        self.0.preserve.store(true, Ordering::Release);
        // AVAssetWriter may unlink its own output on a failed write or
        // cancellation during unwind. Keep the same inode reachable.
        #[cfg(target_os = "macos")]
        if let Err(e) = fs::hard_link(self.movie(), self.dir().join(FRAGMENTS))
            && e.kind() != std::io::ErrorKind::AlreadyExists
        {
            crate::note!("A recording has only one way back: {e}");
        }
    }

    /// Search newest first. An active recording or a take being recovered
    /// in a different instance is never presented as abandoned.
    pub fn discover(root: &Path) -> Result<Vec<Self>> {
        if !root.try_exists()? {
            return Ok(Vec::new());
        }
        let mut found = Vec::new();
        for entry in fs::read_dir(root)? {
            let entry = entry?;
            if !entry.file_name().to_string_lossy().starts_with("take-")
                || !entry.file_type()?.is_dir()
            {
                continue;
            }
            let dir = entry.path();
            if dir.join(PASSING).exists() && !dir.join(KEPT).exists() {
                // It goes with its lock, unless another one still has that.
                if let Ok(take) = Self::lease(dir) {
                    take.discard();
                }
            } else if let Ok(take) = Self::open(dir) {
                found.push(take);
            }
        }
        found.sort_by_key(|take| std::cmp::Reverse(take.recorded_at()));
        Ok(found)
    }

    pub(super) fn open(dir: PathBuf) -> Result<Self> {
        let take = Self::lease(dir)?;
        ensure!(take.movie().symlink_metadata()?.is_file(), "Missing movie");
        Ok(take)
    }

    fn lease(dir: PathBuf) -> Result<Self> {
        let path = dir.join(MANIFEST);
        ensure!(path.symlink_metadata()?.is_file(), "Incomplete recording");
        let mut lock = File::options().read(true).write(true).open(&path)?;
        lock.try_lock()?;
        ensure!(lock.metadata()?.len() <= 128, "Invalid recording header");
        let mut header = String::new();
        lock.read_to_string(&mut header)?;
        let fields: Vec<_> = header.split_whitespace().collect();
        let ["Snipbara1", w, h, fps, mic, system] = fields[..] else {
            anyhow::bail!("Unknown recording format")
        };
        let area = Area::full(w.parse()?, h.parse()?).checked(16384, 16384)?;
        let rate = match fps {
            "30" => FrameRate::Fps30,
            "60" => FrameRate::Fps60,
            _ => anyhow::bail!("Unsupported frame rate"),
        };
        let sources = AudioSources {
            microphone: mic.parse()?,
            system: system.parse()?,
        };
        Ok(Self(Arc::new(Lease {
            dir,
            recorded_at: lock.metadata()?.modified().ok(),
            _lock: lock,
            preserve: AtomicBool::new(true),
            sources,
            rate,
            area,
        })))
    }

    /// Rebuild through the last complete video frame, preserving
    /// both independent PCM tracks and copying the compressed video verbatim.
    /// The file at `output` goes with the clip. The take stays.
    /// Reports zero while scanning, then the percentage rebuilt.
    pub fn restore(&self, output: &Path, work: &Work) -> Result<Clip> {
        work.report(0)?;
        let stage = Staging::new(output)?;
        let Lease {
            area,
            rate,
            sources,
            ..
        } = *self.0;
        let mut video = Video {
            small: false,
            area,
            fps: rate.fps(),
            audio: sources.enabled(),
        };
        let input = self.movie();
        let (track, frames) = Track::recover(&input, video, || work.wanted()).context(
            "Could not read a complete video fragment. The original is still available.",
        )?;
        let step = rate.samples_per_frame();
        let (sound, incomplete) = Sound::reopen(self.dir(), sources, frames * step)?;
        video.audio = sound.is_some();
        ensure!(
            frames > 0,
            "No complete frames yet. The original is still available."
        );
        let track = track.remix(&input, &stage.path, video, |n| {
            work.report(1 + (98 * n / frames) as u8)?;
            sound
                .as_ref()
                .map(|s| s.read(n * step, step as usize, AudioMix::default()))
                .transpose()
        })?;
        work.report(100)?;
        let poster = track.reader(&stage.path, 0)?.read()?;
        stage.publish(output)?;
        Ok(Clip::video(
            Place::Scratch(output.to_owned()),
            poster,
            track,
            sound,
            rate,
            frames,
            match (incomplete, self.kept()) {
                (true, _) => Some("Recovered video with gaps in the audio".into()),
                (_, true) => None,
                _ => Some("Recovered through the last complete frame".into()),
            },
        )
        .protect(Some(self.clone())))
    }

    /// Remove only files owned by this take once all readers release it.
    pub fn discard(&self) {
        self.0.preserve.store(false, Ordering::Release);
    }

    /// Hold on to a finished take after its clip closes. `discover` still
    /// lists it, so the caller decides when it expires.
    pub fn keep(&self) -> Result<()> {
        // Without the mark it still comes back as an interrupted recording.
        self.0.preserve.store(true, Ordering::Release);
        match File::create_new(self.dir().join(KEPT)) {
            Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => return Err(e.into()),
            _ => {}
        }
        // In this order, somebody always holds on to it.
        swept(fs::remove_file(self.dir().join(PASSING)));
        Ok(())
    }

    pub(super) fn passing(&self) -> bool {
        self.dir().join(PASSING).exists()
    }

    /// Finished and kept on purpose, unlike an interrupted recording.
    pub fn kept(&self) -> bool {
        self.dir().join(KEPT).exists()
    }

    /// Bytes on disk, including the separate audio and the review.
    pub fn size(&self) -> u64 {
        fn number(_info: &fs::Metadata) -> Option<u64> {
            #[cfg(unix)]
            return Some(std::os::unix::fs::MetadataExt::ino(_info));
            #[cfg(not(unix))]
            None
        }
        fn total(dir: &Path, seen: &mut HashSet<u64>) -> u64 {
            let Ok(entries) = fs::read_dir(dir) else {
                return 0;
            };
            let mut size = 0;
            for entry in entries.flatten() {
                let Ok(info) = entry.metadata() else { continue };
                // The movie can have two names. It takes up space once.
                if number(&info).is_some_and(|n| !seen.insert(n)) {
                    continue;
                }
                size += if info.is_dir() {
                    total(&entry.path(), seen)
                } else {
                    info.len()
                };
            }
            size
        }
        total(self.dir(), &mut HashSet::new())
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        if self.preserve.load(Ordering::Acquire) {
            return;
        }
        swept(fs::remove_dir_all(self.dir.join("review")));
        for source in self.sources.tracks() {
            swept(fs::remove_file(self.dir.join(source.filename())));
        }
        #[cfg(target_os = "macos")]
        swept(fs::remove_file(self.dir.join(FRAGMENTS)));
        #[cfg(target_os = "linux")]
        swept(fs::remove_file(
            self.dir.join(MOVIE).with_extension("index"),
        ));
        swept(fs::remove_file(self.dir.join(MOVIE)));
        swept(fs::remove_file(self.dir.join(PASSING)));
        swept(fs::remove_file(self.dir.join(KEPT)));
        swept(fs::remove_file(self.dir.join("edit")));
        swept(fs::remove_file(self.dir.join(pointer::FILE)));
        swept(fs::remove_file(self.dir.join(lens::MOVIE)));
        swept(fs::remove_file(self.dir.join(lens::NOTE)));
        #[cfg(not(windows))]
        swept(fs::remove_file(self.dir.join(super::inked::FILE)));
        swept(fs::remove_file(self.dir.join(MANIFEST)));
        swept(fs::remove_dir(&self.dir));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Codecs work in blocks of 16. On Windows nothing could be read back whose
    /// height was no multiple of that, not even a screen with 1080 rows.
    #[test]
    fn a_picture_of_any_size_comes_back_in_its_colors() {
        let (w, h) = (330, 182);
        let (red, blue) = ([0, 0, 255, 255], [255, 0, 0, 255]);
        let half = (w * h / 2) as usize;
        let picture = [red.repeat(half), blue.repeat(half)].concat();
        let picture = crate::frame::Frame::from_bgra(w, h, picture).unwrap();
        let root = tempfile::tempdir().unwrap();
        let take = Recovery::sample(root.path(), &[(picture, 0..30)]);
        let work = Work::headless();
        let clip = take.restore(&root.path().join("open.mp4"), &work).unwrap();
        let seen = clip.frame_at(0, &work).unwrap().into_uncovered();
        assert_eq!((seen.width(), seen.height()), (w, h));
        for (at, there, gone) in [((4, 4), 16, 0), ((w - 3, h - 3), 0, 16)] {
            let color = seen.color(at);
            let channel = |shift: u32| color >> shift & 255;
            assert!(channel(there) > 180 && channel(gone) < 80, "{color:06x}");
        }
    }

    /// A recording of everything that happens must not outlive the one who
    /// wanted it.
    #[test]
    fn what_nobody_asked_to_keep_is_gone_after_a_crash() {
        let root = tempfile::tempdir().unwrap();
        let begin = |passing| {
            let area = Area::full(16, 16);
            let none = AudioSources::default();
            let take = Recovery::create(root.path(), area, FrameRate::Fps30, none, passing);
            let take = take.unwrap();
            fs::write(take.dir().join(MOVIE), "movie").unwrap();
            // Nobody gets to tidy up in a crash.
            take.preserve();
            take
        };
        let (passing, cut, kept) = (begin(true), begin(false), begin(true));
        kept.keep().unwrap();
        // They are still being recorded.
        assert!(Recovery::discover(root.path()).unwrap().is_empty());
        let (gone, stays) = (passing.dir().to_owned(), cut.dir().to_owned());
        let wanted = kept.dir().to_owned();
        assert!(gone.exists());
        drop((passing, cut, kept));
        let found = Recovery::discover(root.path()).unwrap();
        let mut found: Vec<_> = found.iter().map(|take| take.dir().to_owned()).collect();
        found.sort();
        let mut all = vec![stays, wanted];
        all.sort();
        assert_eq!(found, all);
        assert!(!gone.exists());
    }
}
