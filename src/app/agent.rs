//! Hand a recording to a coding agent, with what someone said and drew in it.
use super::*;
#[cfg(not(windows))]
use crate::icons::Icon;
use snipbara_engine::review::{Report, Review};
use std::path::Path;

pub(super) struct Told {
    pub report: Report,
    /// Why it has none of the words.
    pub deaf: Option<anyhow::Error>,
}

/// Someone has to ask for this, because it listens to what was recorded.
pub(super) fn tell(
    review: &Review,
    clip: &Clip,
    edit: &Edit,
    parent: &Path,
    work: &Work,
) -> Result<Told> {
    // The pictures are worth something without the words.
    let listening = work.step(0..75);
    let (said, deaf) = match crate::speech::said(clip, edit, &listening) {
        Ok(said) => (said, None),
        Err(e) => (vec![], Some(e)),
    };
    work.check()?;
    let report = review.export(clip, edit, &said, parent, &work.step(75..100))?;
    Ok(Told { report, deaf })
}

/// The same for a recording that isn't open, as it was last edited.
#[cfg(not(windows))]
pub(super) fn take(clip: &Clip, parent: &Path, work: &Work) -> Result<Told> {
    let take = clip.recovery().context("This needs a recording")?;
    let review = Review::new(take.clone()).restore(clip.frames(), work)?;
    tell(&review, clip, &clip.current_edit()?, parent, work)
}

impl App {
    /// Put it on the clipboard. It stays on the disk until Snipbara quits.
    #[cfg(not(windows))]
    pub(super) fn hand_over(&mut self, told: Told) -> Result<()> {
        let Told { report, deaf } = told;
        self.overwrite()?.set_text(report.prompt)?;
        note!("An agent can read {}", report.folder.keep().display());
        if let Some(why) = deaf {
            let why = format!("{why:#}");
            self.tell(Icon::Warning, "Copied without your words", &why, None);
        }
        Ok(())
    }
}
