//! Writes the edit of an open capture while someone works on it. After a crash
//! nothing they drew is missing, and what they covered stays covered.
use super::*;
use std::{cell::Cell, sync::nonpoison::Mutex};

/// Nobody changes anything for this long before it writes.
const QUIET: Duration = Duration::from_millis(700);

/// What is in the file.
#[derive(Default)]
struct Paper {
    count: u64,
    edit: Option<Edit>,
}

/// Every edit of an open capture gets to its file through this.
#[derive(Default)]
pub(super) struct Keeper {
    paper: Arc<Mutex<Paper>>,
    /// They are numbered, so a late one never takes the place of a newer one.
    count: Cell<u64>,
    /// Not written yet, and since when it looks like this.
    fresh: Option<(Edit, Instant)>,
    writing: Option<Job<()>>,
}

impl Keeper {
    /// The file has something in it that can't be read. It stays as it is,
    /// unless someone changes this.
    pub fn unread(edit: Edit) -> Self {
        let paper = Paper {
            count: 0,
            edit: Some(edit),
        };
        Self {
            paper: Arc::new(Mutex::new(paper)),
            ..Self::default()
        }
    }

    fn number(&self) -> u64 {
        self.count.update(|n| n + 1);
        self.count.get()
    }

    /// Write it now, for example because the capture closes.
    pub fn write(&self, clip: &Clip, edit: &Edit) -> Result<()> {
        write(&self.paper, clip, edit, self.number())
    }

    /// Write it soon. Returns when to ask again if nothing else happens.
    pub fn look(&mut self, clip: &Clip, edit: &Edit, wake: &media::Wake) -> Option<Duration> {
        if let Some(Err(e)) = jobs::finished(&mut self.writing) {
            // Closing tries again and then says so.
            note!("The edit isn’t saved yet: {e:#}");
        }
        if self.fresh.as_ref().is_none_or(|(last, _)| last != edit) {
            self.fresh = Some((edit.clone(), Instant::now()));
        }
        let (_, since) = self.fresh.as_ref()?;
        let left = QUIET.saturating_sub(since.elapsed());
        if !left.is_zero() {
            return Some(left);
        }
        // The file is busy only while another one gets written.
        let known = self.paper.try_lock().ok()?;
        if self.writing.is_some() || known.edit.as_ref() == Some(edit) {
            return None;
        }
        drop(known);
        let (paper, count) = (self.paper.clone(), self.number());
        let (clip, edit) = (clip.clone(), edit.clone());
        self.writing = Some(jobs::work(wake.clone(), move |work| {
            work.check()?;
            write(&paper, &clip, &edit, count)
        }));
        None
    }
}

fn write(paper: &Mutex<Paper>, clip: &Clip, edit: &Edit, count: u64) -> Result<()> {
    let mut paper = paper.lock();
    if paper.count > count {
        return Ok(());
    }
    paper.count = count;
    if paper.edit.as_ref() != Some(edit) {
        clip.store_edit(edit)?;
        paper.edit = Some(edit.clone());
    }
    Ok(())
}

impl App {
    /// Save what changed in the editor once it is quiet.
    pub(super) fn keep_edit(&mut self) -> Option<Duration> {
        let Now::Review(open) = &mut self.now else {
            return None;
        };
        // Half a word or half a drag is no edit.
        if open.editor.dragging() || open.editor.typing.is_some() {
            return None;
        }
        let clip = open.media.clip().filter(|clip| clip.kept())?;
        open.keeper.look(clip, &open.editor.edit, &self.wake)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use snipbara_engine::jobs::Work;

    fn area(x: u32) -> crate::capture::Area {
        crate::capture::Area {
            x,
            y: 0,
            w: 4,
            h: 4,
        }
    }

    fn clip(folder: &std::path::Path) -> Clip {
        let frame = Frame::from_bgra(16, 16, vec![200; 16 * 16 * 4]).unwrap();
        let place = media::Place::Kept(folder.join("a.png"));
        Clip::png(frame, place, &Work::headless()).unwrap()
    }

    /// The disk can be slower than someone who closes the editor.
    #[test]
    fn an_older_edit_never_takes_the_place_of_a_newer_one() {
        let folder = tempfile::tempdir().unwrap();
        let clip = clip(folder.path());
        let keeper = Keeper::default();
        let mut one = clip.original();
        one.redact(area(1)).unwrap();
        let mut two = one.clone();
        two.redact(area(8)).unwrap();
        keeper.write(&clip, &two).unwrap();
        let late = keeper.number();
        // Someone took it back, so the file is right already.
        keeper.write(&clip, &two).unwrap();
        write(&keeper.paper, &clip, &one, late).unwrap();
        assert_eq!(clip.stored_edit().unwrap(), Some(two));
    }

    /// Looking at a capture once deleted what a newer version had covered.
    #[test]
    fn an_edit_that_nobody_can_read_stays() {
        let folder = tempfile::tempdir().unwrap();
        let clip = clip(folder.path());
        let mut edit = clip.original();
        edit.redact(area(1)).unwrap();
        clip.store_edit(&edit).unwrap();
        let files = || {
            let files = std::fs::read_dir(folder.path()).unwrap();
            files.map(|f| f.unwrap().path()).collect::<Vec<_>>()
        };
        let file = files().into_iter().find(|f| !f.ends_with("a.png")).unwrap();
        std::fs::write(&file, "{\"from\":\"later\"}").unwrap();
        assert!(clip.stored_edit().is_err());
        let keeper = Keeper::unread(clip.original());
        keeper.write(&clip, &clip.original()).unwrap();
        assert!(clip.stored_edit().is_err());
        keeper.write(&clip, &edit).unwrap();
        assert_eq!(clip.stored_edit().unwrap(), Some(edit));
    }
}
