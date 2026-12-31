use super::*;
use crate::{capture::Frame, ui::format::Weight};
use snipbara_engine::errors::swept;

/// A picture the way the clipboard takes it. On the Mac that is a PNG,
/// because macOS refuses the raw pixels of a very long page.
#[cfg(target_os = "macos")]
pub(super) type Paste = Vec<u8>;
#[cfg(not(target_os = "macos"))]
pub(super) type Paste = arboard::ImageData<'static>;

pub(super) fn pasteable(image: &Frame, _: &Work) -> Result<Paste> {
    #[cfg(target_os = "macos")]
    return image.png();
    #[cfg(not(target_os = "macos"))]
    Ok(arboard::ImageData {
        width: image.width() as usize,
        height: image.height() as usize,
        bytes: image.rgba().into(),
    })
}

pub(super) enum Output {
    Saved(PathBuf),
    Project(PathBuf),
    Tracks(PathBuf),
    Review(super::agent::Told),
    Guide(PathBuf),
    Video(PathBuf),
    Image(Paste),
    /// A guide as one picture.
    Steps(Paste),
    #[cfg(target_os = "macos")]
    Pin(Frame),
}
/// How large the finished file will be. Finding out can take as long as saving
/// it, so a size that someone chooses again has its answer right away.
pub(super) struct Scales {
    pub known: Vec<(Edit, Weight)> = vec![],
    pub job: Option<Job<u64, Edit>> = None,
}

impl Scales {
    fn answer(&self, edit: &Edit) -> Option<Weight> {
        let known = self.known.iter().find(|(known, _)| known == edit);
        known.map(|(_, weight)| *weight)
    }

    fn learn(&mut self, edit: Edit, weight: Weight) {
        // Every change to the edit adds one. Nobody goes back that far.
        if self.known.len() == 16 {
            self.known.remove(0);
        }
        self.known.push((edit, weight));
    }
}

/// Waits for a finished file.
pub(super) struct Export {
    edit: Edit,
    copying: bool,
}

impl Export {
    /// Nobody wants to paste the version from before.
    pub fn outdated(&self, edit: &Edit) -> bool {
        self.copying && self.edit != *edit
    }
}

/// What someone wants from the open capture.
#[derive(Clone, Copy)]
pub(super) enum Want {
    File(To),
    Review {
        copy: bool,
    },
    /// The notes as steps to follow.
    Guide {
        copy: bool,
    },
    Tracks,
    #[cfg(target_os = "macos")]
    Pin,
}

/// Where the finished file goes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum To {
    Clipboard,
    /// The one for captures, without a question.
    #[cfg(target_os = "macos")]
    Folder,
    Asked,
}

impl App {
    pub(super) fn share(&mut self, want: Want) -> Result<()> {
        let Now::Review(open) = &mut self.now else {
            return Ok(());
        };
        if open.export.is_some() {
            return Ok(());
        }
        open.playing = None;
        let (clip, edit) = (open.finished()?, open.editor.edit.clone());
        match want {
            Want::File(to) => self.share_file(clip, edit, to),
            Want::Review { copy } => self.share_review(clip, edit, copy),
            Want::Guide { copy } => self.share_guide(clip, edit, copy),
            Want::Tracks => self.share_tracks(clip, edit),
            #[cfg(target_os = "macos")]
            Want::Pin => {
                ensure!(clip.rate().is_none(), "Only a screenshot can be pinned");
                self.run_export(edit.clone(), true, move |work| {
                    clip.beginning(&edit, work).map(Output::Pin)
                });
                Ok(())
            }
        }
    }

    fn share_review(&mut self, clip: Clip, edit: Edit, copy: bool) -> Result<()> {
        let Some(open) = self.now.open() else {
            return Ok(());
        };
        let session = &open.feedback.session;
        if session.busy() || session.failed() {
            return Ok(());
        }
        let review = session.review()?;
        let parent = if copy {
            self.data.path().to_owned()
        } else {
            let chosen = self
                .over(rfd::FileDialog::new())
                .set_title("Choose where to save the pictures and what you said")
                .pick_folder();
            let Some(folder) = chosen else {
                return Ok(());
            };
            folder
        };
        self.notice = Notice::Work("Getting it ready for your agent…");
        // Both review actions copy a path. Cancel a stale report if the edit changes.
        self.run_export(edit.clone(), true, move |work| {
            let told = super::agent::tell(&review, &clip, &edit, &parent, work)?;
            Ok(Output::Review(told))
        });
        Ok(())
    }

    fn share_guide(&mut self, clip: Clip, edit: Edit, copy: bool) -> Result<()> {
        let Some(open) = self.now.open() else {
            return Ok(());
        };
        let session = &open.feedback.session;
        if session.marks().is_empty() || session.busy() || session.failed() {
            return Ok(());
        }
        let review = session.review()?;
        if copy {
            self.notice = Notice::Work("Copying the guide…");
            self.run_export(edit.clone(), true, move |work| {
                let picture = review.guide(&clip, &edit, work)?.picture(work)?;
                Ok(Output::Steps(pasteable(&picture, work)?))
            });
            return Ok(());
        }
        let Some(path) = self.ask_where("html")? else {
            return Ok(());
        };
        self.notice = Notice::Work("Saving the guide…");
        self.run_export(edit.clone(), false, move |work| {
            // Its name is the heading.
            let title = path.file_stem().unwrap_or_default().to_string_lossy();
            let page = review.guide(&clip, &edit, work)?.page(&title, work)?;
            work.check()?;
            std::fs::write(&path, page)?;
            Ok(Output::Guide(path))
        });
        Ok(())
    }

    fn share_tracks(&mut self, clip: Clip, edit: Edit) -> Result<()> {
        if !clip.has_audio() {
            return Ok(());
        }
        ensure!(
            edit.audio.audible(clip.audio_sources()),
            "Unmute a track and set its volume above zero to export audio"
        );
        let chosen = self
            .over(rfd::FileDialog::new())
            .set_title("Choose where to save the audio tracks")
            .pick_folder();
        let Some(parent) = chosen else {
            return Ok(());
        };
        self.notice = Notice::Work("Exporting audio tracks…");
        self.run_export(edit.clone(), false, move |work| {
            let folder = clip.export_audio_tracks(edit, &parent, work)?;
            Ok(Output::Tracks(folder))
        });
        Ok(())
    }

    fn share_file(&mut self, clip: Clip, edit: Edit, to: To) -> Result<()> {
        let still = clip.rate().is_none();
        let ext = clip.extension(&edit);
        let out = self.temp_file(ext);
        let copying = to == To::Clipboard;
        let dest = match to {
            To::Clipboard => None,
            #[cfg(target_os = "macos")]
            To::Folder => {
                let folder = self.save_folder(still).context("No folder to save in")?;
                std::fs::create_dir_all(&folder)?;
                let title = self.now.open().map_or("", |open| &open.title);
                Some(super::past::unused(&folder, title, ext))
            }
            To::Asked => {
                let Some(path) = self.ask_where(ext)? else {
                    return Ok(());
                };
                Some(path)
            }
        };
        self.notice = Notice::Nothing;
        self.run_export(edit.clone(), copying, move |work| {
            if copying && still {
                let picture = clip.beginning(&edit, work)?;
                return Ok(Output::Image(pasteable(&picture, work)?));
            }
            clip.export(edit, &out, work)?;
            let Some(target) = dest else {
                return Ok(Output::Video(out));
            };
            let saved = media::save(&out, &target, work);
            swept(std::fs::remove_file(out));
            saved?;
            Ok(Output::Saved(target))
        });
        Ok(())
    }

    /// Returns nothing if someone thought better of it.
    fn ask_where(&self, ext: &str) -> Result<Option<PathBuf>> {
        let title = self.now.open().map_or("", |open| &open.title);
        let mut title = title.to_owned();
        if ext == "html" {
            title = title.replacen("Recording", "Guide", 1);
        }
        let kind = match ext {
            "png" => "PNG image",
            "jpg" => "JPEG image",
            "gif" => "Animated GIF",
            "html" => "Web page",
            _ => "MP4 video",
        };
        let chosen = self
            .over(rfd::FileDialog::new())
            .set_file_name(format!("{title}.{ext}"))
            .add_filter(kind, &[ext])
            .save_file();
        let Some(mut path) = chosen else {
            return Ok(None);
        };
        if path.extension().is_none() {
            path.set_extension(ext);
        }
        let named = path.extension();
        ensure!(
            named.is_some_and(|e| e.eq_ignore_ascii_case(ext)),
            "Choose a .{ext} file"
        );
        Ok(Some(path))
    }

    pub(super) fn run_export(
        &mut self,
        edit: Edit,
        copying: bool,
        task: impl FnOnce(&Work) -> Result<Output> + Send + 'static,
    ) {
        if let Now::Review(open) = &mut self.now {
            let job = jobs::work(self.wake.clone(), task);
            open.export = Some(job.with(Export { edit, copying }));
        }
    }

    pub(super) fn clipboard(&mut self) -> Result<&mut arboard::Clipboard> {
        if self.clipboard.is_none() {
            self.clipboard = Some(arboard::Clipboard::new()?);
        }
        Ok(self.clipboard.as_mut().unwrap())
    }

    /// The same for putting something there.
    pub(super) fn overwrite(&mut self) -> Result<&mut arboard::Clipboard> {
        #[cfg(not(windows))]
        self.shelf.overwritten();
        self.clipboard()
    }

    pub(super) fn copy_picture(&mut self, image: Paste) -> Result<()> {
        #[cfg(target_os = "macos")]
        self.shelf.overwritten();
        #[cfg(target_os = "macos")]
        return crate::macos::copy_png(&image);
        #[cfg(not(target_os = "macos"))]
        Ok(self.overwrite()?.set_image(image)?)
    }

    fn publish(&mut self, edit: Edit, share: Output) -> Result<()> {
        let Now::Review(open) = &mut self.now else {
            return Ok(());
        };
        let old = match share {
            Output::Review(super::agent::Told { report, deaf }) => {
                let path = report.folder.keep();
                let temporary = path.starts_with(self.data.path());
                if !temporary && report.complete {
                    open.feedback.session.exported(edit);
                }
                let prompt = report.prompt;
                self.overwrite()
                    .and_then(|c| c.set_text(prompt).map_err(Into::into))
                    .with_context(|| {
                        format!("Saved at {} but clipboard unavailable", path.display())
                    })?;
                let done = if temporary { "Copied" } else { "Saved" };
                self.notice = match deaf {
                    Some(why) => {
                        Notice::News(format!("{done} without your words · {why:#}").into())
                    }
                    None if !report.complete => {
                        Notice::News(format!("{done} · Some marks or notes excluded").into())
                    }
                    None if temporary => Notice::news("Copied · Paste it into your agent"),
                    None => Notice::news("Saved and copied · Paste it into your agent"),
                };
                return Ok(());
            }
            #[cfg(target_os = "macos")]
            Output::Pin(picture) => {
                let (clip, title) = (open.finished()?, open.title.clone());
                self.notice = Notice::news("Pinned");
                return self.pin(clip, picture, &title, None);
            }
            Output::Tracks(folder) => {
                let name = folder.file_name().unwrap_or_default().to_string_lossy();
                self.notice = Notice::Saved(format!("Audio saved in {name}"));
                #[cfg(target_os = "macos")]
                {
                    open.saved_file = Some(folder);
                }
                return Ok(());
            }
            Output::Guide(path) => {
                let place = path.parent().and_then(|p| p.file_name());
                let place = place.unwrap_or_default().to_string_lossy();
                self.notice = Notice::Saved(format!("Guide saved to {place}"));
                #[cfg(target_os = "macos")]
                {
                    open.saved_file = Some(path);
                }
                return Ok(());
            }
            Output::Project(_path) => {
                #[cfg(target_os = "macos")]
                {
                    open.saved_file = Some(_path);
                }
                open.saved = Some(edit);
                self.notice = Notice::Saved("Saved an editable copy".into());
                return Ok(());
            }
            Output::Saved(path) => {
                let place = path.parent().and_then(|p| p.file_name());
                let place = place.unwrap_or_default().to_string_lossy();
                self.notice = Notice::Saved(if open.editor.edit == edit {
                    format!("Saved to {place}")
                } else {
                    format!("Saved the previous edit to {place}")
                });
                open.saved = Some(edit);
                #[cfg(target_os = "macos")]
                {
                    open.saved_file = Some(path);
                }
                return Ok(());
            }
            Output::Video(file) => {
                let files = std::slice::from_ref(&file);
                self.overwrite()?.set().file_list(files)?;
                self.notice = Notice::news("Clip copied   ·   Paste before quitting");
                self.pasted.replace(file)
            }
            Output::Steps(image) => {
                self.copy_picture(image)?;
                self.notice = Notice::news("Guide copied");
                self.pasted.take()
            }
            Output::Image(image) => {
                self.copy_picture(image)?;
                self.notice = Notice::Copied;
                self.pasted.take()
            }
        };
        // Nobody can paste this one any more.
        if let Some(path) = old {
            swept(std::fs::remove_file(path));
        }
        Ok(())
    }

    /// Estimate the file size while its options are open. Changing the edit
    /// starts over, and closing the options stops the work.
    pub(super) fn weigh(&mut self) -> Weight {
        let Now::Review(open) = &mut self.now else {
            return Weight::Unknown;
        };
        let Some(clip) = open.media.clip() else {
            return Weight::Unknown;
        };
        let ed = &open.editor;
        if ed.tool != Tool::Format {
            open.scales.job = None;
            return Weight::Unknown;
        }
        if ed.dragging() {
            return Weight::Measuring;
        }
        if let Some(weight) = open.scales.answer(&ed.edit) {
            return weight;
        }
        if open
            .scales
            .job
            .as_ref()
            .is_none_or(|job| job.with != ed.edit)
        {
            let (clip, edit) = (clip.clone(), ed.edit.clone());
            self.counter += 1;
            let scratch = self.data.path().join(format!("size-{}.mp4", self.counter));
            let job = jobs::work(self.wake.clone(), move |work| {
                clip.estimate(&edit, &scratch, work)
            });
            open.scales.job = Some(job.with(ed.edit.clone()));
        }
        Weight::Measuring
    }

    pub(super) fn poll_export(&mut self) {
        let Now::Review(open) = &mut self.now else {
            return;
        };
        if let Some((result, edit)) = jobs::finished_with(&mut open.scales.job) {
            let weight = match result {
                Ok(bytes) => Weight::About(bytes),
                Err(e) => {
                    note!("{e:#}");
                    Weight::Unknown
                }
            };
            open.scales.learn(edit, weight);
            self.window.request_redraw();
        }
        if let Some((result, export)) = jobs::finished_with(&mut open.export) {
            if let Err(e) = result.and_then(|s| self.publish(export.edit, s)) {
                self.fail(e);
            }
            self.window.request_redraw();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture::Area;

    #[test]
    fn a_size_chosen_again_has_its_answer() {
        let mut scales = Scales { .. };
        let [full, small] = [1600, 800].map(|w| Edit::new(Area::full(w, 900), 90));
        assert!(scales.answer(&full).is_none());
        scales.learn(full.clone(), Weight::About(9));
        scales.learn(small.clone(), Weight::About(3));
        assert!(matches!(scales.answer(&full), Some(Weight::About(9))));
        assert!(matches!(scales.answer(&small), Some(Weight::About(3))));
        for frames in 1..100 {
            scales.learn(Edit::new(Area::full(80, 80), frames), Weight::Unknown);
        }
        assert_eq!(scales.known.len(), 16);
    }
}
