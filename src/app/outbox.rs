//! Prepare a file when the user presses the drag handle and keep it until the
//! receiving app has had time to read it.
use super::*;
use crate::{
    macos::{
        drag::{self, Drag},
        share::Picker,
    },
    parcel::{Outcome, Parcel},
};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use tempfile::TempDir;

const SLOP: f32 = 4.;

struct Outgoing {
    edit: Edit,
    parcel: Arc<Parcel>,
    /// Until the parcel is complete.
    job: Option<Job<()>>,
    /// It has the file, and goes with it.
    folder: TempDir,
    dropped: bool,
}

impl Outgoing {
    fn delivering(&self) -> bool {
        self.dropped && (self.job.is_some() || self.parcel.writing())
    }
}

#[derive(Default)]
pub(super) struct Outbox {
    files: Vec<Outgoing>,
    drag: Option<Drag>,
    /// The share menu opens once the file is ready.
    offering: bool,
    picker: Option<Picker>,
    pressed: Point,
}

impl Outbox {
    /// The pointer carries a file right now.
    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// A dropped file still depends on the open clip.
    pub fn delivering(&self) -> bool {
        self.drag.is_some() || self.files.iter().any(Outgoing::delivering)
    }

    /// Forget the files of other edits. What a drop still waits for stays.
    /// Returns the folders that a receiver may still read from.
    fn retain(&mut self, edit: &Edit) -> Vec<TempDir> {
        if self.drag.is_some() {
            return vec![];
        }
        let old = |file: &mut Outgoing| !file.delivering() && file.edit != *edit;
        let old = self.files.extract_if(.., old).filter(|file| file.dropped);
        old.map(|file| file.folder).collect()
    }

    /// The capture closes.
    pub fn sent(self) -> impl Iterator<Item = TempDir> {
        let dropped = self.files.into_iter().filter(|file| file.dropped);
        dropped.map(|file| file.folder)
    }
}

impl App {
    /// Start on the press. A still or an unchanged clip is ready before the
    /// pointer has moved far enough to begin a drag.
    pub(super) fn prepare_drag(&mut self) -> Result<()> {
        let Now::Review(open) = &mut self.now else {
            return Ok(());
        };
        let Some(clip) = open.media.clip().cloned() else {
            return Ok(());
        };
        let (edit, outbox) = (open.editor.edit.clone(), &mut open.outbox);
        outbox.pressed = self.controls.mouse;
        self.sent.park(outbox.retain(&edit));
        let ready = |f: &Outgoing| !matches!(f.parcel.file(), Some(Err(_)));
        if outbox.files.iter().any(|f| f.edit == edit && ready(f)) {
            return Ok(());
        }
        outbox.files.retain(|f| f.edit != edit);
        let ext = clip.extension(&edit);
        let name = format!("{}.{ext}", open.title);
        let folder = tempfile::tempdir_in(self.data.path())?;
        let path = folder.path().join(&name);
        let parcel = Parcel::new(name);
        let (snapshot, shared) = (edit.clone(), parcel.clone());
        let job = jobs::work(self.wake.clone(), move |work| {
            shared.fill(
                work,
                || picture(&clip, &snapshot, work),
                || {
                    clip.export(snapshot.clone(), &path, work)?;
                    Ok(path.clone())
                },
            );
            Ok(())
        });
        outbox.files.push(Outgoing {
            edit,
            parcel,
            job: Some(job),
            folder,
            dropped: false,
        });
        Ok(())
    }

    /// Open the share menu for the edit as it is now.
    pub(super) fn offer(&mut self) -> Result<()> {
        self.prepare_drag()?;
        if let Now::Review(open) = &mut self.now {
            open.outbox.offering = true;
        }
        self.notice = Notice::Work("Preparing to share…");
        self.window.request_redraw();
        self.poll_outbox();
        Ok(())
    }

    fn show_offer(&mut self) -> Result<()> {
        self.notice = Notice::Nothing;
        self.window.request_redraw();
        let k = self.enlarged();
        let Now::Review(open) = &mut self.now else {
            return Ok(());
        };
        let Some(file) = open.outbox.files.last_mut() else {
            return Ok(());
        };
        if open.editor.edit != file.edit {
            self.notice = Notice::news("Sharing cancelled because the edit changed");
            return Ok(());
        }
        let path = file.parcel.file().context("The file is not ready")??;
        // Whatever receives it can take its time.
        file.dropped = true;
        let view = drag::view(&self.window)?;
        let button = self.controls.items().iter().find(|i| i.action == Share);
        let at = button.map(|i| i.rect).context("The window is too small")?;
        let points = |n: f32| f64::from(n) * k;
        let at = CGRect::new(
            CGPoint::new(points(at.x), points(at.y)),
            CGSize::new(points(at.w), points(at.h)),
        );
        open.outbox.picker = Some(Picker::show(&path, &view, at, self.wake.clone())?);
        Ok(())
    }

    /// Returns true once the pointer belongs to a system drag.
    pub(super) fn drag_out(&mut self, p: Point) -> bool {
        let Now::Review(open) = &mut self.now else {
            return false;
        };
        let outbox = &mut open.outbox;
        let from = outbox.pressed;
        if outbox.drag.is_some() || (p.0 - from.0).hypot(p.1 - from.1) < SLOP {
            return false;
        }
        let Some(parcel) = outbox.files.last().map(|f| f.parcel.clone()) else {
            return false;
        };
        // AppKit takes over the mouse, so this window never sees the release.
        self.controls.pressed = None;
        self.window.set_cursor(CursorIcon::Default);
        match drag::view(&self.window).and_then(|v| Drag::begin(&v, &parcel, self.wake.clone())) {
            Ok(drag) => {
                outbox.drag = Some(drag);
                self.notice = Notice::Nothing;
            }
            Err(e) => self.fail(e),
        }
        self.window.request_redraw();
        true
    }

    pub(super) fn poll_outbox(&mut self) {
        let Now::Review(open) = &mut self.now else {
            return;
        };
        let outbox = &mut open.outbox;
        let before = outbox.delivering();
        if let Some(outcome) = outbox.drag.as_ref().and_then(Drag::outcome) {
            outbox.drag = None;
            if let Some(file) = outbox.files.last_mut() {
                file.dropped |= outcome == Outcome::Dropped;
            }
            self.notice = match outcome {
                Outcome::Dropped => Notice::news("Dropped"),
                Outcome::Returned => Notice::Nothing,
            };
            self.window.request_redraw();
        }
        let mut failure = None;
        for file in &mut outbox.files {
            if jobs::finished(&mut file.job).is_some()
                && let Some(Err(e)) = file.parcel.file()
            {
                failure = Some(e);
            }
        }
        let after = outbox.delivering();
        if after && outbox.drag.is_none() {
            self.notice = Notice::Dropping;
        } else if before && !after && self.notice == Notice::Dropping {
            self.notice = Notice::news("Dropped");
            self.window.request_redraw();
        }
        let ready = outbox.files.last().is_none_or(|f| f.job.is_none());
        if let Some(e) = failure {
            outbox.offering = false;
            self.fail(e);
        } else if outbox.offering && ready {
            outbox.offering = false;
            if let Err(e) = self.show_offer() {
                self.fail(e);
            }
        }
    }
}

/// What the pointer carries. Apply the edit so a covered detail stays covered.
fn picture(clip: &Clip, edit: &Edit, work: &Work) -> Result<Frame> {
    let mut edit = edit.clone();
    // A long page would shrink to an unreadable strip.
    edit.crop.h = edit.crop.h.min(edit.crop.w);
    Ok(clip.beginning(&edit, work)?.shrink(480))
}
