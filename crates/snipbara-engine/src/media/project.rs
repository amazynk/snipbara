//! An original and its edit, to continue later. Edits of kept captures live
//! next to the original. An editable copy packs both into one file. Either
//! way the pixels under a redaction are still there.
use super::{Clip, Edit, Place, Position, Recovery, Track, Video, clip, lens, recovery};
use crate::errors::{Note, swept};
use crate::{capture::Frame, jobs::Work, pointer};
use anyhow::{Context, Result, ensure};
use std::{
    fs::{self, File},
    io::{self, BufReader, BufWriter, Read, Write},
    path::{Path, PathBuf},
    time::SystemTime,
};

const MAGIC: &[u8; 8] = b"SNIPBARA";
const VERSION: u32 = 1;
pub(super) const EDIT: &str = "edit";
const IMAGE: &str = "image.png";
const EDIT_LIMIT: u64 = 64 << 20;

/// What `unpack` created in the private folders.
pub enum Project {
    Image(Clip),
    Take(Recovery),
}

fn edit_path(clip: &Clip) -> PathBuf {
    match clip.recovery() {
        Some(take) => take.dir().join(EDIT),
        None => clip.path().with_extension(EDIT),
    }
}

fn read_edit(path: &Path) -> Result<Option<Edit>> {
    let file = match File::open(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        file => file?,
    };
    ensure!(
        file.metadata()?.len() <= EDIT_LIMIT,
        "The saved edit is too large"
    );
    serde_json::from_reader(BufReader::new(file)).context("The saved edit is unreadable")
}

/// Names a packed file may use. Anything else could escape its folder.
fn allowed(name: &str) -> bool {
    let plain = |s: &str| {
        !s.is_empty()
            && !s.starts_with('.')
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    };
    name.len() <= 120
        && match name.split_once('/') {
            Some((folder, file)) => folder == "review" && plain(file),
            None => plain(name),
        }
}

impl Clip {
    /// Remember the edit beside a kept original, or forget it once the
    /// original is unchanged again.
    pub fn store_edit(&self, edit: &Edit) -> Result<()> {
        let path = edit_path(self);
        if *edit == self.original() {
            return match fs::remove_file(path) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e.into()),
                _ => Ok(()),
            };
        }
        let folder = path.parent().context("Missing capture folder")?;
        let mut file = tempfile::NamedTempFile::new_in(folder)?;
        file.write_all(&serde_json::to_vec(edit)?)?;
        file.as_file().sync_data()?;
        file.persist(path)?;
        Ok(())
    }

    /// The edit from last time, or nothing if there is none. Fails if it
    /// can't be read or does not fit this original, so that nobody takes the
    /// original for the edited picture.
    pub fn stored_edit(&self) -> Result<Option<Edit>> {
        let Some(mut edit) = read_edit(&edit_path(self))? else {
            return Ok(None);
        };
        edit.check(self.poster().rect(), self.frames())?;
        edit.attach(self.original().trail().cloned());
        #[cfg(not(windows))]
        edit.attach_inked(&self.inked, self.poster().rect());
        Ok(Some(edit))
    }

    /// The last edit, or one that changes nothing. Fails like `stored_edit`.
    pub fn current_edit(&self) -> Result<Edit> {
        Ok(self.stored_edit()?.unwrap_or_else(|| self.original()))
    }

    /// Write the original and the edit into one file. The caller has to warn
    /// that it still contains everything a redaction covers.
    pub fn pack(&self, edit: &Edit, dest: &Path, work: &Work) -> Result<()> {
        let mut parts: Vec<(String, PathBuf)> = vec![];
        if let Some(take) = self.recovery() {
            parts.push((recovery::MOVIE.into(), take.movie()));
            for entry in fs::read_dir(take.dir())?.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                let known = [
                    recovery::MANIFEST,
                    pointer::FILE,
                    lens::MOVIE,
                    lens::NOTE,
                    #[cfg(not(windows))]
                    super::inked::FILE,
                ];
                if known.contains(&&*name) || name.ends_with(".pcm") {
                    parts.push((name, entry.path()));
                }
            }
            if let Ok(entries) = fs::read_dir(take.review_dir()) {
                for entry in entries.flatten() {
                    let name = format!("review/{}", entry.file_name().to_string_lossy());
                    parts.push((name, entry.path()));
                }
            }
        } else {
            ensure!(self.rate().is_none(), "This recording has no original");
            parts.push((IMAGE.into(), self.path().to_owned()));
        }
        parts.retain(|(name, path)| allowed(name) && path.is_file());
        let folder = dest.parent().context("Missing save folder")?;
        let mut file = tempfile::NamedTempFile::new_in(folder)?;
        {
            let mut out = BufWriter::new(file.as_file_mut());
            out.write_all(MAGIC)?;
            out.write_all(&VERSION.to_le_bytes())?;
            out.write_all(&(parts.len() as u32 + 1).to_le_bytes())?;
            let head = |out: &mut dyn Write, name: &str, size: u64| -> Result<()> {
                out.write_all(&(name.len() as u16).to_le_bytes())?;
                out.write_all(name.as_bytes())?;
                out.write_all(&size.to_le_bytes())?;
                Ok(())
            };
            let data = serde_json::to_vec(edit)?;
            head(&mut out, EDIT, data.len() as u64)?;
            out.write_all(&data)?;
            for (name, path) in &parts {
                let mut source = File::open(path)?;
                let size = source.metadata()?.len();
                head(&mut out, name, size)?;
                ensure!(
                    copy(&mut source, &mut out, size, work)? == size,
                    "{name} changed while saving"
                );
            }
            out.flush()?;
        }
        file.as_file().sync_all()?;
        file.persist(dest)?;
        Ok(())
    }
}

/// Returns how much there was, up to `size`.
pub(super) fn copy(
    from: &mut impl Read,
    to: &mut impl Write,
    size: u64,
    work: &Work,
) -> Result<u64> {
    let mut done = 0;
    while done < size {
        work.check()?;
        let part = io::copy(&mut from.by_ref().take((size - done).min(8 << 20)), to)?;
        if part == 0 {
            break;
        }
        done += part;
    }
    Ok(done)
}

/// Import an editable copy into the private folders. `image` is where a still
/// goes and `takes` the folder that holds recordings.
pub fn unpack(source: &Path, image: Place, takes: &Path, work: &Work) -> Result<Project> {
    let file = File::open(source)?;
    let mut room = file.metadata()?.len();
    let mut input = BufReader::new(file);
    let mut magic = [0; 8];
    input
        .read_exact(&mut magic)
        .context("This is not a Snipbara file")?;
    ensure!(magic == *MAGIC, "This is not a Snipbara file");
    ensure!(
        number(&mut input)? == VERSION,
        "This file needs a newer version of Snipbara"
    );
    let count = number(&mut input)?;
    ensure!((2..=10_000).contains(&count), "This file is damaged");
    fs::create_dir_all(takes)?;
    let mut builder = tempfile::Builder::new();
    builder.prefix("import-");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    let dir = builder.tempdir_in(takes)?;
    for _ in 0..count {
        let mut length = [0; 2];
        input.read_exact(&mut length)?;
        let mut name = vec![0; usize::from(u16::from_le_bytes(length))];
        input.read_exact(&mut name)?;
        let name = String::from_utf8(name).context("This file is damaged")?;
        let mut size = [0; 8];
        input.read_exact(&mut size)?;
        let size = u64::from_le_bytes(size);
        ensure!(allowed(&name) && size <= room, "This file is damaged");
        room -= size;
        let path = dir.path().join(&name);
        if name.starts_with("review/") {
            fs::create_dir_all(dir.path().join("review"))?;
        }
        let mut out = File::create_new(path)?;
        ensure!(
            copy(&mut input, &mut out, size, work)? == size,
            "This file is incomplete"
        );
    }
    if dir.path().join(IMAGE).is_file() {
        // Only the two known files leave the folder. The rest goes with it.
        fs::rename(dir.path().join(EDIT), image.path().with_extension(EDIT))?;
        fs::rename(dir.path().join(IMAGE), image.path())?;
        return Clip::open_png(image, work).map(Project::Image);
    }
    ensure!(
        dir.path().join(recovery::MANIFEST).is_file() && dir.path().join(recovery::MOVIE).is_file(),
        "This file is damaged"
    );
    File::create_new(dir.path().join(recovery::KEPT))?;
    let name = dir
        .path()
        .file_name()
        .context("Missing folder")?
        .to_string_lossy()
        .replace("import-", "take-");
    let take = takes.join(name);
    fs::rename(dir.path(), &take)?;
    // The folder has moved, so there is nothing left to clean up.
    drop(dir.keep());
    Recovery::open(take).map(Project::Take)
}

fn number(input: &mut impl Read) -> Result<u32> {
    let mut bytes = [0; 4];
    input
        .read_exact(&mut bytes)
        .context("This file is incomplete")?;
    Ok(u32::from_le_bytes(bytes))
}

/// A screenshot on the disk, with its edit beside it. The file still shows
/// everything that the edit covers, so nobody outside gets its path.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Still(PathBuf);

impl Still {
    pub fn at(path: PathBuf) -> Self {
        Self(path)
    }

    /// The ones in a folder, and when each was taken.
    pub fn all(folder: &Path) -> Result<Vec<(SystemTime, Self)>> {
        let files = fs::read_dir(folder)?.flatten().filter_map(|file| {
            let path = file.path();
            let at = file.metadata().ok()?.modified().ok()?;
            (path.extension()? == "png").then_some((at, Self(path)))
        });
        Ok(files.collect())
    }

    pub fn open(&self, work: &Work) -> Result<Clip> {
        Clip::open_png(Place::Kept(self.0.clone()), work)
    }

    /// Without the ending and the folder.
    pub fn name(&self) -> String {
        clip::name(&self.0)
    }

    /// Fails if the last edit can't be read, because the original may show what
    /// someone hid.
    pub fn glance(&self, work: &Work) -> Result<Glance> {
        let clip = self.open(work)?;
        Ok(Glance {
            picture: clip.picture(&clip.current_edit()?, 0, work)?,
            length: None,
        })
    }

    pub fn taken(&self) -> Option<SystemTime> {
        self.0.metadata().ok()?.modified().ok()
    }

    /// Width and height, from the start of the file.
    pub fn shape(&self) -> Option<(u32, u32)> {
        let mut head = [0; 24];
        File::open(&self.0).ok()?.read_exact(&mut head).ok()?;
        let number = |at: usize| u32::from_be_bytes(head[at..at + 4].try_into().unwrap());
        (&head[12..16] == b"IHDR").then(|| (number(16), number(20)))
    }

    /// When it was last edited.
    pub fn edited(&self) -> Option<SystemTime> {
        let file = self.0.with_extension(EDIT);
        file.metadata().ok()?.modified().ok()
    }

    /// Bytes on the disk, with the edit.
    pub fn size(&self) -> u64 {
        [&self.0, &self.0.with_extension(EDIT)]
            .into_iter()
            .filter_map(|p| Some(p.metadata().ok()?.len()))
            .sum()
    }

    /// Delete it along with its edit. The picture goes first: without its edit
    /// it would show what someone covered.
    pub fn remove(&self) -> io::Result<()> {
        match fs::remove_file(&self.0) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => swept(fs::remove_file(self.0.with_extension(EDIT))),
        }
        Ok(())
    }
}

/// How a kept capture looks since its last edit, without opening it.
pub struct Glance {
    pub picture: Frame,
    /// In seconds. Nothing for a still.
    pub length: Option<f64>,
}

/// A recording that isn't open.
struct Movie {
    path: PathBuf,
    track: Track,
    edit: Edit,
    camera: Option<lens::Webcam>,
}

impl Movie {
    /// The finished picture at a source tick.
    fn at(&self, tick: u64, work: &Work) -> Result<Frame> {
        let picture = self.track.reader(&self.path, tick)?.read()?;
        let face = match &self.camera {
            Some(c) if c.hidden(tick).is_some() => None,
            Some(c) if tick > 0 => {
                let last = c.clip.frames() - 1;
                c.clip.frame_at(tick.min(last), work).ok()
            }
            Some(c) => c.first().cloned(),
            None => None,
        };
        self.edit.finish(&picture, face.as_ref(), tick)
    }
}

/// Places in a recording, two seconds apart or further unless it is shorter
/// than that. Every one of them takes about as long to read as a screenshot,
/// so there are twelve at most.
fn moments(length: Position, fps: u32) -> impl Iterator<Item = Position> {
    let ticks = length.ticks();
    let gaps = (ticks / u64::from(2 * fps)).clamp(1, 11);
    (0..=gaps).map(move |i| Position::new(i * ticks.saturating_sub(1) / gaps))
}

impl Recovery {
    fn open_movie(&self) -> Result<Movie> {
        let (rate, area) = (self.rate(), self.area());
        let video = Video {
            small: false,
            area,
            fps: rate.fps(),
            audio: self.has_sound(),
        };
        let path = self.movie();
        let (track, frames) = Track::recover(&path, video, || true)?;
        let camera = lens::load(self.dir(), rate).or_note("No camera in a recording");
        let camera = camera.flatten();
        let edit = match read_edit(&self.dir().join(EDIT))? {
            Some(edit) => {
                edit.check(area, frames)?;
                edit
            }
            None => {
                let mut edit = Edit::new(area, frames);
                edit.face = camera.as_ref().map(|c| c.face);
                edit
            }
        };
        Ok(Movie {
            path,
            track,
            edit,
            camera,
        })
    }

    /// The first picture and the length. Fails like the look at a still.
    pub fn glance(&self, work: &Work) -> Result<Glance> {
        let movie = self.open_movie()?;
        let first = movie.edit.first();
        Ok(Glance {
            picture: movie.at(first, work)?,
            length: Some(movie.edit.length().seconds(self.rate().fps())),
        })
    }

    /// Show a few pictures from the beginning to the end, without what was cut
    /// out and with everything covered. Fails like `glance`.
    pub fn look_through(
        &self,
        work: &Work,
        mut show: impl FnMut(Frame) -> Result<()>,
    ) -> Result<()> {
        let movie = self.open_movie()?;
        let edit = &movie.edit;
        let mut last = None;
        for at in moments(edit.length(), self.rate().fps()) {
            let Some(tick) = edit.source_frame(at) else {
                break;
            };
            // While nothing moves, the recording holds one picture.
            let held = movie.track.spans().find(|s| s.contains(&tick));
            if last != held {
                work.check()?;
                show(movie.at(tick, work)?)?;
            }
            last = held;
        }
        Ok(())
    }

    /// When the recording was last edited.
    pub fn edited(&self) -> Option<SystemTime> {
        let file = self.dir().join(EDIT);
        file.metadata().ok()?.modified().ok()
    }
}

#[test]
fn a_still_with_an_unreadable_edit_never_shows_what_was_hidden() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("shot.png");
    let frame = Frame::from_bgra(4, 4, vec![200; 64]).unwrap();
    let work = &Work::headless();
    let clip = Clip::png(frame, Place::Kept(path), work).unwrap();
    let still = clip.still().unwrap();
    assert!(still.glance(work).is_ok());
    fs::write(edit_path(&clip), "{").unwrap();
    assert!(still.glance(work).is_err());
}

/// On Linux and Windows both were the same file under two names. An app that
/// saved over what it got changed the original as well.
#[test]
fn what_another_app_gets_never_leads_back_to_the_original() {
    let dir = tempfile::tempdir().unwrap();
    let [path, theirs] = ["shot.png", "theirs.png"].map(|name| dir.path().join(name));
    let frame = Frame::from_bgra(4, 4, vec![200; 64]).unwrap();
    let work = &Work::headless();
    let clip = Clip::png(frame, Place::Kept(path.clone()), work).unwrap();
    let before = fs::read(&path).unwrap();
    clip.export(clip.original(), &theirs, work).unwrap();
    assert_eq!(fs::read(&theirs).unwrap(), before);
    fs::write(&theirs, "changed").unwrap();
    assert_eq!(fs::read(&path).unwrap(), before);
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use crate::capture::Area;

    /// The edit went first. When the picture then stayed, it showed what was
    /// covered as if nobody had edited it.
    #[test]
    fn a_picture_that_cannot_be_deleted_keeps_its_edit() {
        let root = tempfile::tempdir().unwrap();
        // Nobody can delete a folder like a file.
        let (picture, edit) = (root.path().join("a.png"), root.path().join("a.edit"));
        fs::create_dir(&picture).unwrap();
        fs::write(&edit, "").unwrap();
        assert!(Still::at(picture.clone()).remove().is_err());
        assert!(edit.exists());
        fs::remove_dir(&picture).unwrap();
        fs::write(&picture, "").unwrap();
        Still::at(picture.clone()).remove().unwrap();
        assert!(!picture.exists() && !edit.exists());
    }

    /// The search only knew the first picture of a recording. The others must
    /// not give away what someone cut out or covered.
    #[test]
    fn a_look_through_a_recording_sees_what_comes_later() {
        let area = Area::full(160, 96);
        let work = Work::headless();
        let plain = |gray| Frame::from_bgra(160, 96, [gray, gray, gray, 255].repeat(160 * 96));
        let root = tempfile::tempdir().unwrap();
        let pictures = [
            (plain(200).unwrap(), 0..200),
            (plain(90).unwrap(), 200..300),
        ];
        let take = Recovery::sample(root.path(), &pictures);
        let grays = || {
            let mut seen = vec![];
            let look = take.look_through(&work, |picture| {
                // Colors aren't exact in a movie.
                seen.push((f32::from(picture.bgra()[1]) / 10.).round() as u8 * 10);
                Ok(())
            });
            look.map(|()| seen)
        };
        assert_eq!(grays().unwrap(), [200, 90]);
        let mut edit = Edit::new(area, 300);
        let store = |edit: &Edit| {
            let json = serde_json::to_vec(edit).unwrap();
            fs::write(take.dir().join(EDIT), json).unwrap();
        };
        edit.remove(150..300).unwrap();
        store(&edit);
        assert_eq!(grays().unwrap(), [200]);
        // Whoever opens it again sees the same.
        let begins = |name: &str| {
            let clip = take.restore(&root.path().join(name), &work).unwrap();
            let edit = clip.current_edit().unwrap();
            let picture = clip.beginning(&edit, &work).unwrap();
            (f32::from(picture.bgra()[1]) / 10.).round() as u8 * 10
        };
        assert_eq!(begins("open.mp4"), 200);
        edit.redact(area).unwrap();
        store(&edit);
        assert_eq!(grays().unwrap(), [0]);
        assert_eq!(begins("covered.mp4"), 0);
        // A look without the editor plays what would be saved, and leaves out
        // what comes too late.
        let look = |late: u64| {
            let clip = take.restore(&root.path().join("look.mp4"), &work);
            let clip = clip.unwrap();
            let edit = clip.current_edit().unwrap();
            let (tx, woken) = std::sync::mpsc::channel();
            let wake = move || crate::errors::told(tx.send(()));
            let mut show =
                crate::media::Show::new(&clip, &edit, 100, std::sync::Arc::new(wake)).unwrap();
            let early = std::time::Duration::from_secs(late);
            show.begin(std::time::Instant::now().checked_sub(early).unwrap());
            let mut seen = vec![];
            while let Ok(()) = woken.recv_timeout(std::time::Duration::from_secs(5)) {
                while let Some((at, picture)) = show.take().unwrap() {
                    seen.push((at, picture.bgra()[1]));
                }
            }
            seen
        };
        assert_eq!(look(0), [(0..150, 0)]);
        assert_eq!(look(6), []);
        // The copy that was needed for that went with its clip.
        assert!(!root.path().join("open.mp4").exists());
        fs::write(take.dir().join(EDIT), "?").unwrap();
        assert!(grays().is_err());
        // Never more than twelve, however long it is.
        let moments = |ticks| moments(Position::new(ticks), 60);
        assert_eq!(moments(1).last(), Some(Position::START));
        assert_eq!(moments(36_000).count(), 12);
        assert_eq!(moments(36_000).last(), Some(Position::new(35_999)));
    }
}
