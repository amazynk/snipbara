//! Continue an earlier edit, or mark up a picture from somewhere else.
use super::*;
use snipbara_engine::errors::Note;
use snipbara_engine::markup::Inset;
use std::path::Path;

/// A file or an earlier capture on its way to the editor.
pub(super) struct Opening {
    job: Job<Opened>,
    /// More files from the same drop.
    dropped: Vec<PathBuf>,
}

pub(super) enum Opened {
    Image(Clip, String),
    /// It is in a file of its own, so closing it unchanged loses nothing.
    File(Clip, String),
    Take(Recovery),
}

/// Another picture for the one in the editor.
pub(super) enum Added {
    /// On top of it.
    Laid(Inset),
    /// Next to it, which makes a new capture. The second edit is the one that
    /// this started from.
    Beside {
        made: Box<(Clip, Edit, Edit)>,
        says: &'static str,
    },
}

#[cfg(target_os = "macos")]
const PICTURES: &[&str] = &[
    "snipbara", "png", "jpg", "jpeg", "heic", "tiff", "tif", "gif", "webp", "bmp", "pdf",
];
#[cfg(not(target_os = "macos"))]
const PICTURES: &[&str] = &["snipbara", "png"];

fn title(path: &Path) -> String {
    path.file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

/// File types of pictures, without our own.
pub(super) fn pictures() -> &'static [&'static str] {
    &PICTURES[1..]
}

pub(super) fn read(path: &Path, work: &Work) -> Result<Frame> {
    #[cfg(target_os = "macos")]
    return crate::macos::image::read(path, work);
    #[cfg(not(target_os = "macos"))]
    media::read_png(path, work)
}

fn pasted(copied: arboard::ImageData<'_>) -> Result<Frame> {
    let (w, h) = (copied.width as u32, copied.height as u32);
    let mut pixels = copied.bytes.into_owned();
    for px in pixels.as_chunks_mut::<4>().0 {
        let [r, g, b, a] = *px;
        let [r, g, b] = [r, g, b].map(|c| (u32::from(c) * u32::from(a) + 127) / 255);
        *px = [b as u8, g as u8, r as u8, a];
    }
    Ok(Frame::from_bgra(w, h, pixels)?.with_alpha())
}

impl App {
    pub(super) fn choose_file(&mut self) -> Result<()> {
        // They would lie over the dialog. The bar comes back by itself.
        #[cfg(target_os = "linux")]
        {
            self.clear_news();
            self.floating.rest = None;
        }
        let dialog = rfd::FileDialog::new();
        // There is no window to attach it to on the Mac.
        #[cfg(target_os = "macos")]
        crate::macos::step_forward();
        #[cfg(not(target_os = "macos"))]
        let dialog = self.over(dialog);
        let chosen = dialog
            .add_filter("Pictures and Snipbara files", PICTURES)
            .pick_file();
        match chosen {
            Some(path) => self.open_alone(path),
            None => Ok(()),
        }
    }

    /// Make room in the editor for something else. What is in it now is kept,
    /// so this only fails while something would be lost.
    pub(super) fn clear_editor(&mut self) -> bool {
        #[cfg(target_os = "macos")]
        self.bring_back();
        if self.now.open().is_some() {
            #[cfg(not(windows))]
            self.end_tools();
            self.close(Leave::Editor);
            #[cfg(target_os = "macos")]
            if self.now.open().is_some() {
                self.reveal_window(true);
            }
        }
        // A pinned picture can be edited at any time.
        #[cfg(target_os = "macos")]
        if !matches!(self.now, Now::Home | Now::Review(_)) {
            let text = "Finish this capture first";
            self.tell(crate::icons::Icon::Pencil, text, "", None);
        }
        matches!(self.now, Now::Home)
    }

    /// Open a file by itself, not on top of what is in the editor.
    pub(super) fn open_alone(&mut self, path: PathBuf) -> Result<()> {
        if self.clear_editor() {
            self.open_file(path)?;
        }
        Ok(())
    }

    /// Imported originals join the captures from before, so their edits are
    /// kept too.
    fn import_place(&mut self, _title: &str) -> media::Place {
        #[cfg(not(windows))]
        if let Ok(root) = past::recent_root() {
            return media::Place::Kept(past::unused(&root, _title, "png"));
        }
        media::Place::Scratch(self.temp_file("png"))
    }

    /// Another picture can go next to a still.
    pub(super) fn may_add(&self) -> bool {
        self.now.open().is_some_and(|open| {
            open.adding.is_none() && open.export.is_none() && open.feedback.panel().is_none()
        })
    }

    pub(super) fn choose_picture(&mut self) -> Result<()> {
        let chosen = self
            .over(rfd::FileDialog::new())
            .add_filter("Pictures", pictures())
            .pick_file();
        match chosen {
            Some(path) => self.open_file(path),
            None => Ok(()),
        }
    }

    /// Show or hide the latest captures. Without them there are only files.
    pub(super) fn add_picture(&mut self) -> Result<()> {
        #[cfg(target_os = "macos")]
        {
            let Now::Review(open) = &mut self.now else {
                return Ok(());
            };
            open.editor.finish_typing();
            let shown = open.editor.tool == Tool::Adding;
            open.editor.clear_tools();
            if !shown {
                open.editor.tool = Tool::Adding;
                open.playing = None;
                self.show_latest();
            }
            self.window.request_redraw();
            Ok(())
        }
        #[cfg(not(target_os = "macos"))]
        self.choose_picture()
    }

    /// Lay a picture on the one in the editor.
    pub(super) fn lay(
        &mut self,
        picture: impl FnOnce(&Work) -> Result<Frame> + Send + 'static,
    ) -> Result<()> {
        self.finish_typing();
        let Now::Review(open) = &mut self.now else {
            return Ok(());
        };
        open.finished()?;
        open.editor.clear_tools();
        open.playing = None;
        open.adding = Some(jobs::work(self.wake.clone(), move |work| {
            let inset = Inset::new(&picture(work)?);
            // Saving the edit needs it later, and this takes a moment.
            inset.write()?;
            Ok(Added::Laid(inset))
        }));
        self.notice = Notice::Work("Adding picture…");
        self.window.request_redraw();
        Ok(())
    }

    /// Make the capture larger, so the selected picture fits next to it.
    pub(super) fn place_beside(&mut self) -> Result<()> {
        self.finish_typing();
        let Now::Review(open) = &self.now else {
            return Ok(());
        };
        let index = open.editor.selected.context("No picture is selected")?;
        self.combine(
            ("Placing it beside the capture…", "Added"),
            move |clip, edit| edit.beside(clip.poster(), index),
        )
    }

    /// Make a new capture from the one that is open.
    fn combine(
        &mut self,
        (doing, done): (&'static str, &'static str),
        make: impl FnOnce(&Clip, &Edit) -> Result<(Original, Edit)> + Send + 'static,
    ) -> Result<()> {
        let Now::Review(open) = &self.now else {
            return Ok(());
        };
        // The capture as it is now stays in Recent Captures.
        open.store_edit()?;
        let clip = open.finished()?;
        let (edit, name) = (open.editor.edit.clone(), open.title.clone());
        let place = self.import_place(&name);
        let job = jobs::work(self.wake.clone(), move |work| {
            let (picture, moved) = make(&clip, &edit)?;
            let clip = Clip::png(picture, place, work)?;
            // Without its edit it shows what someone covered.
            if clip.kept() {
                clip.store_edit(&moved)?;
            }
            let made = Box::new((clip, moved, edit));
            Ok(Added::Beside { made, says: done })
        });
        if let Now::Review(open) = &mut self.now {
            open.adding = Some(job);
        }
        self.notice = Notice::Work(doing);
        self.window.request_redraw();
        Ok(())
    }

    /// Put an earlier picture of the same place beside the capture.
    #[cfg(not(windows))]
    pub(super) fn place_before(&mut self, before: Arc<media::Before>) -> Result<()> {
        let Now::Review(open) = &self.now else {
            return Ok(());
        };
        let look = open.editor.outlines();
        let says = ("Placing both in one picture…", "Both in one picture");
        self.combine(says, move |clip, edit| {
            edit.with_before(clip.poster(), &before, look)
        })
    }

    /// The new capture takes the place of the one it was made from.
    fn show_beside(&mut self, clip: Clip, moved: Edit, before: &Edit, says: &str) {
        let Some(open) = self.now.open() else {
            return;
        };
        let ed = &open.editor;
        if ed.edit != *before || ed.dragging() || ed.typing.is_some() {
            if let Some(still) = clip.still() {
                still.remove().or_note("A picture that nobody needs stays");
            }
            self.notice = Notice::news("The capture changed. Please try again");
            return;
        }
        let kept = open.clip().is_some_and(Clip::kept);
        let mut editor = self.new_editor(&clip);
        editor.resume(moved);
        self.show_open(
            clip,
            editor,
            open.title.clone(),
            Feedback::default(),
            vec![],
        );
        self.notice = Notice::news(if kept {
            format!("{says}. The first capture is still in Recent Captures")
        } else {
            says.to_owned()
        });
    }

    fn new_editor(&self, clip: &Clip) -> Editor {
        let rate = clip.rate();
        let sound = clip.audio_sources();
        let mut editor = Editor::new(clip.original(), rate.map_or(0, FrameRate::fps), sound)
            .marking(self.style, self.settings.inspector);
        editor.lie();
        editor
    }

    /// Show a finished capture in the editor.
    fn show_open(
        &mut self,
        clip: Clip,
        editor: Editor,
        title: String,
        feedback: Feedback,
        thumbnails: Thumbnails,
    ) {
        let poster = clip.poster().clone();
        let media = Media::read(clip, &self.wake);
        let mut open = Open::new(editor, media, title, feedback);
        open.strip = markup::Strip::new(thumbnails);
        open.learn(&self.wake);
        if open.editor.document {
            self.canvas.clear_picture();
            open.show_page(poster);
        } else {
            open.show(&mut self.canvas, poster, 0);
        }
        if open.editor.frame != 0 {
            open.seek(&mut self.canvas);
        }
        let warning = open.warning();
        self.go(Now::Review(Box::new(open)));
        self.notice = warning;
    }

    /// Show a capture in the editor as it was last edited.
    pub(super) fn review(&mut self, clip: Clip, title: String, thumbnails: Thumbnails) {
        let mut editor = self.new_editor(&clip);
        let unread = match clip.stored_edit() {
            Ok(None) => None,
            Ok(Some(edit)) => {
                editor.resume(edit);
                None
            }
            // Never let someone share it as if it were redacted.
            Err(e) => Some(e),
        };
        let mut feedback = Feedback::default();
        if let Some(take) = clip.recovery().cloned() {
            let session = &mut feedback.session;
            session.restore(take, clip.frames(), self.wake.clone());
        }
        self.unminimize();
        self.show_open(clip, editor, title, feedback, thumbnails);
        if let Some(e) = unread {
            if let Some(open) = self.now.open_mut() {
                open.keeper = keep::Keeper::unread(open.editor.edit.clone());
            }
            self.fail(e.context("Your earlier edits can’t be read. This is the original"));
        }
    }

    pub fn open_file(&mut self, path: PathBuf) -> Result<()> {
        // Several files dropped at once arrive one by one.
        let queue = match &mut self.now {
            Now::Opening(opening) => Some(&mut opening.dropped),
            Now::Review(open) if open.adding.is_some() => Some(&mut open.dropped),
            _ => None,
        };
        if let Some(queue) = queue {
            queue.push(path);
            return Ok(());
        }
        let copy = path.extension().is_some_and(|e| e == "snipbara");
        if self.may_add() && !copy {
            return self.lay(move |work| read(&path, work));
        }
        if !matches!(self.now, Now::Home) {
            self.notice = Notice::news("Close this capture before opening another");
            self.window.request_redraw();
            return Ok(());
        }
        let name = title(&path);
        let place = self.import_place(&name);
        let takes = recovery_root()?;
        self.load(move |work| {
            if !copy {
                let picture = read(&path, work)?;
                return Ok(Opened::File(Clip::png(picture, place, work)?, name));
            }
            Ok(match media::unpack(&path, place, &takes, work)? {
                media::Project::Image(clip) => Opened::File(clip, name),
                media::Project::Take(take) => Opened::Take(take),
            })
        });
        Ok(())
    }

    /// Bring something to the editor, which has to be empty.
    pub(super) fn load(&mut self, task: impl FnOnce(&Work) -> Result<Opened> + Send + 'static) {
        self.go(Now::Opening(Opening {
            job: jobs::work(self.wake.clone(), task),
            dropped: vec![],
        }));
    }

    /// From Finder. Unlike a drop on the editor, this never adds it.
    #[cfg(target_os = "macos")]
    pub(super) fn open_from_outside(&mut self, path: PathBuf) {
        if matches!(self.now, Now::Home | Now::Opening(_)) {
            return self.drop_file(path);
        }
        // Never step into a selection or a recording.
        if self.now.open().is_some()
            && let Err(e) = self.open_alone(path)
        {
            self.fail(e);
        }
    }

    pub fn drop_file(&mut self, path: PathBuf) {
        if let Err(e) = self.open_file(path) {
            self.fail(e);
        }
    }

    /// Mark up a picture copied in another app.
    pub(super) fn open_clipboard(&mut self) -> Result<()> {
        let copied = self
            .clipboard()?
            .get_image()
            .context("There is no picture on the clipboard")?;
        if self.may_add() {
            return self.lay(move |_| pasted(copied));
        }
        #[cfg(target_os = "macos")]
        let name = crate::macos::capture_title(true, std::time::SystemTime::now()).replacen(
            "Screenshot",
            "Pasted",
            1,
        );
        #[cfg(not(target_os = "macos"))]
        let name = "Pasted".to_owned();
        let place = self.import_place(&name);
        self.load(move |work| {
            let clip = Clip::png(pasted(copied)?, place, work)?;
            Ok(Opened::Image(clip, name))
        });
        Ok(())
    }

    pub(super) fn poll_opening(&mut self) {
        let Some(Opening { job, dropped }) = take!(self, Opening) else {
            return;
        };
        let result = match job.finish() {
            Ok((result, ())) => result,
            Err(job) => {
                self.now = Now::Opening(Opening { job, dropped });
                return;
            }
        };
        match result {
            Ok(Opened::Image(clip, title)) => self.review(clip, title, vec![]),
            Ok(Opened::File(clip, title)) => {
                self.review(clip, title, vec![]);
                if let Now::Review(open) = &mut self.now {
                    open.saved = Some(open.editor.edit.clone());
                }
            }
            Ok(Opened::Take(take)) => self.restore(take),
            Err(e) => return self.call_off(e),
        }
        for path in dropped {
            self.drop_file(path);
        }
    }

    pub(super) fn poll_adding(&mut self) {
        let Some(open) = self.now.open_mut() else {
            return;
        };
        let Some(result) = jobs::finished(&mut open.adding) else {
            return;
        };
        let dropped = std::mem::take(&mut open.dropped);
        self.notice = Notice::Nothing;
        self.window.request_redraw();
        match result {
            Ok(Added::Laid(inset)) => {
                open.editor.lay(inset);
                self.edited();
            }
            Ok(Added::Beside { made: added, says }) => {
                let (clip, moved, before) = *added;
                self.show_beside(clip, moved, &before, says);
            }
            Err(e) => return self.fail(e),
        }
        for path in dropped {
            self.drop_file(path);
        }
    }

    pub(super) fn may_pack(&self) -> bool {
        self.now.open().is_some_and(|open| {
            let whole = |c: &Clip| c.rate().is_none() || c.recovery().is_some();
            open.export.is_none() && open.clip().is_some_and(whole)
        })
    }

    pub(super) fn save_project(&mut self) -> Result<()> {
        let Some(open) = self.now.open().filter(|_| self.may_pack()) else {
            return Ok(());
        };
        let (clip, edit) = (open.finished()?, open.editor.edit.clone());
        let name = format!("{}.snipbara", open.title);
        if edit != clip.original() {
            let dialog = rfd::MessageDialog::new();
            let answer = match self.pane() {
                Some(window) => dialog.set_parent(window),
                None => dialog,
            }
                .set_level(rfd::MessageLevel::Warning)
                .set_title("Save an editable copy?")
                .set_description(
                    "It contains the whole original, including anything you redacted, blurred or cropped out. To share a finished capture, use Save As instead.",
                )
                .set_buttons(rfd::MessageButtons::OkCancel)
                .show();
            if answer != rfd::MessageDialogResult::Ok {
                return Ok(());
            }
        }
        let Some(mut path) = self
            .over(rfd::FileDialog::new())
            .set_file_name(name)
            .add_filter("Snipbara file", &["snipbara"])
            .save_file()
        else {
            return Ok(());
        };
        if path.extension().is_none_or(|e| e != "snipbara") {
            path.as_mut_os_string().push(".snipbara");
        }
        self.notice = Notice::Work("Saving editable copy…");
        self.run_export(edit.clone(), false, move |work| {
            clip.pack(&edit, &path, work)?;
            Ok(sharing::Output::Project(path))
        });
        Ok(())
    }
}
