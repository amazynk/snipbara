//! What is going on. It is exactly one of these at a time, and each of them
//! owns what only it needs. Leaving it lets go of everything, so nothing from
//! one capture can turn up in the next.
use super::*;

/// Take what is going on apart, if it is this.
macro_rules! take {
    ($app:ident, $kind:ident) => {
        match std::mem::take(&mut $app.now) {
            Now::$kind(it) => Some(it),
            other => {
                $app.now = other;
                None
            }
        }
    };
}

#[cfg(not(target_os = "macos"))]
use choosing::Choosing;
#[cfg(target_os = "linux")]
use counting::Counting;
#[cfg(target_os = "macos")]
use pick::{Counting, Picking};
#[cfg(not(windows))]
use scroll::Scrolling;
use {
    capture::{Selecting, Shot, Waiting},
    markup::{Shown, Strip},
    open::{Added, Opening},
    playback::{Playback, Waves},
    record::{Ending, Live},
    sharing::{Export, Output, Scales},
};

#[derive(Default)]
pub(super) enum Now {
    /// Nothing. The bar can wait, or an editor behind what comes next.
    #[default]
    Home,
    /// A file or an earlier capture is on its way to the editor.
    Opening(Opening),
    /// A source opens. Its first picture is on the way.
    Waiting(Box<Waiting>),
    /// Someone chooses on the screen.
    #[cfg(target_os = "macos")]
    Picking(Box<Picking>),
    /// The choice is made, and the capture starts when the time is up.
    #[cfg(not(windows))]
    Counting(Box<Counting>),
    /// Someone chooses on the frozen screen.
    #[cfg(not(target_os = "macos"))]
    Choosing(Box<Choosing>),
    /// Someone chooses an area in the window.
    Selecting(Box<Selecting>),
    /// A picture is on its way to the disk.
    /// With the pictures of its card, if it gets one.
    Shooting(Job<(Clip, Option<crate::pile::Pictures>), Box<Shot>>),
    /// Someone scrolls through a page that is longer than the screen.
    #[cfg(not(windows))]
    Scrolling(Box<Scrolling>),
    /// A recording from before becomes a movie again.
    Recovering(Recovering),
    /// macOS asks for a permission while the capture waits.
    #[cfg(target_os = "macos")]
    Asking(Job<bool, Box<record::Begin>>),
    Recording(Box<Live>),
    /// The recorder writes the end.
    Finishing(Box<Ending>),
    /// A capture is in the editor.
    Review(Box<Open>),
}

/// How much someone wants to close.
#[derive(PartialEq, Eq, Clone, Copy, Debug)]
pub enum Leave {
    /// The capture in the editor.
    Editor,
    /// The window as well. Snipbara waits in the tray.
    #[cfg(target_os = "linux")]
    Window,
    App,
}

#[cfg(target_os = "linux")]
impl Leave {
    /// What it means when someone closes the window. After an editor the bar
    /// comes back, if there is one. Otherwise Snipbara goes on in the tray,
    /// where the shortcut still works. Without a tray nobody could get it
    /// back, so it ends.
    pub(super) const fn window(editing: bool, bar: bool, tray: bool) -> Self {
        match (editing && bar, tray) {
            (true, _) => Self::Editor,
            (false, true) => Self::Window,
            (false, false) => Self::App,
        }
    }
}

/// Which one it is, for the tables of what a key or a button does.
#[derive(PartialEq, Eq, Clone, Copy, Debug)]
pub(super) enum Stage {
    Home,
    Loading,
    #[cfg(target_os = "macos")]
    Picking,
    #[cfg(not(target_os = "macos"))]
    Choosing,
    #[cfg(target_os = "linux")]
    Counting,
    SelectArea,
    Shooting,
    #[cfg(not(windows))]
    Scrolling,
    Recovering,
    Recording,
    Finishing,
    Review,
}

pub(super) struct Recovering {
    pub job: Job<(Clip, Thumbnails)>,
    /// The take was finished before, so nothing needs recovering.
    pub again: bool,
    #[cfg(target_os = "linux")]
    pub since: std::time::Instant,
}

impl Now {
    pub fn stage(&self) -> Stage {
        match self {
            Self::Home => Stage::Home,
            Self::Opening(_) | Self::Waiting(_) => Stage::Loading,
            #[cfg(target_os = "macos")]
            Self::Picking(_) | Self::Counting(_) => Stage::Picking,
            #[cfg(not(target_os = "macos"))]
            Self::Choosing(_) => Stage::Choosing,
            #[cfg(target_os = "linux")]
            Self::Counting(_) => Stage::Counting,
            Self::Selecting(_) => Stage::SelectArea,
            Self::Shooting(_) => Stage::Shooting,
            #[cfg(not(windows))]
            Self::Scrolling(_) => Stage::Scrolling,
            Self::Recovering(_) => Stage::Recovering,
            #[cfg(target_os = "macos")]
            Self::Asking(_) => Stage::Recording,
            Self::Recording(_) => Stage::Recording,
            Self::Finishing(_) => Stage::Finishing,
            Self::Review(_) => Stage::Review,
        }
    }

    pub fn open(&self) -> Option<&Open> {
        match self {
            Self::Review(open) => Some(open),
            _ => None,
        }
    }

    pub fn open_mut(&mut self) -> Option<&mut Open> {
        match self {
            Self::Review(open) => Some(open),
            _ => None,
        }
    }

    /// What someone works on in the window: the area to capture, or the
    /// capture itself.
    pub fn editor(&self) -> Option<&Editor> {
        match self {
            Self::Selecting(s) => Some(&s.editor),
            Self::Review(open) => Some(&open.editor),
            _ => None,
        }
    }

    pub fn editor_mut(&mut self) -> Option<&mut Editor> {
        match self {
            Self::Selecting(s) => Some(&mut s.editor),
            Self::Review(open) => Some(&mut open.editor),
            _ => None,
        }
    }

    pub fn live(&self) -> Option<&Live> {
        match self {
            Self::Recording(live) => Some(live),
            _ => None,
        }
    }

    pub fn live_mut(&mut self) -> Option<&mut Live> {
        match self {
            Self::Recording(live) => Some(live),
            _ => None,
        }
    }

    /// Marks and notes go on from the recording to the editor.
    pub fn feedback(&self) -> Option<&Feedback> {
        match self {
            Self::Recording(live) => Some(&live.feedback),
            Self::Finishing(ending) => Some(&ending.feedback),
            Self::Review(open) => Some(&open.feedback),
            _ => None,
        }
    }

    pub fn feedback_mut(&mut self) -> Option<&mut Feedback> {
        match self {
            Self::Recording(live) => Some(&mut live.feedback),
            Self::Finishing(ending) => Some(&mut ending.feedback),
            Self::Review(open) => Some(&mut open.feedback),
            _ => None,
        }
    }

    /// It still writes for a moment after the editor has opened.
    pub fn recorder(&mut self) -> Option<&mut Recording> {
        match self {
            Self::Recording(live) => Some(&mut live.recording),
            Self::Finishing(ending) => Some(&mut ending.recording),
            Self::Review(open) => match &mut open.media {
                Media::Writing { recording, .. } => Some(recording),
                Media::Ready { .. } => None,
            },
            _ => None,
        }
    }

    /// The recording and its notes, until the editor opens with them.
    pub fn noted(&mut self) -> Option<(&Recording, &mut Feedback)> {
        match self {
            Self::Recording(live) => Some((&live.recording, &mut live.feedback)),
            Self::Finishing(ending) => Some((&ending.recording, &mut ending.feedback)),
            _ => None,
        }
    }

    /// What is being captured, from the choice until it is on the disk.
    #[cfg(target_os = "macos")]
    pub fn shot(&self) -> Option<&Shot> {
        match self {
            Self::Waiting(w) => Some(&w.shot),
            Self::Counting(c) => Some(&c.shot),
            Self::Selecting(s) => Some(&s.shot),
            Self::Shooting(job) => Some(&*job.with),
            Self::Scrolling(s) => Some(&s.shot),
            Self::Asking(job) => Some(&job.with.shot),
            Self::Recording(live) => Some(&live.shot),
            Self::Finishing(ending) => Some(&ending.shot),
            Self::Home
            | Self::Opening(_)
            | Self::Picking(_)
            | Self::Recovering(_)
            | Self::Review(_) => None,
        }
    }
}

/// The first of the notes that are being added, and the ones from before.
pub(super) struct Fresh {
    pub index: usize,
    pub before: Vec<crate::feedback::Mark>,
}

/// A capture in the editor and all that belongs to it. Dropping this closes
/// the capture and stops whatever still works on it.
/// Counting pixels takes a moment, so an answer holds until something changes.
pub(super) struct Even {
    pub of: Edit,
    pub found: Option<crate::capture::Area>,
}

pub(super) struct Open {
    pub editor: Editor,
    pub media: Media,
    /// Names shared files after the moment of capture.
    pub title: String,
    pub shown: Option<Shown> = None,
    pub strip: Strip,
    pub feedback: Feedback,
    /// A new note to open as soon as it is kept.
    pub noting: Option<Fresh> = None,
    pub playing: Option<Playback> = None,
    /// The picture that the decoder looks for.
    pub waiting: Option<u64> = None,
    /// How loud the recording is, for the timeline.
    pub waves: Waves = vec![],
    pub measuring: Option<Job<Waves>> = None,
    /// Listening for captions.
    pub captions: Option<Job<Vec<media::Caption>>> = None,
    /// Looking for parts where nothing happens.
    pub lulls: Option<Job<Vec<std::ops::Range<u64>>>> = None,
    pub following: Option<Job<media::Followed, follow::Following>> = None,
    /// A picture on its way to the background.
    pub hanging: Option<Job<snipbara_engine::backdrop::Wall>> = None,
    /// Another picture on its way to this one.
    pub adding: Option<Job<Added>> = None,
    /// More files from the same drop.
    pub dropped: Vec<PathBuf> = vec![],
    /// The crop with even margins, for this crop and these marks.
    pub even: Option<Even> = None,
    pub export: Option<Job<Output, Export>> = None,
    pub keeper: keep::Keeper,
    /// The capture the way it is turned now. Turning a large one takes a
    /// moment, so it stays.
    pub faced: Option<Original> = None,
    pub scales: Scales = Scales { .. },
    /// Finding text, copying it or covering private details.
    #[cfg(not(windows))]
    pub panel: Option<crate::analysis::Panel> = None,
    #[cfg(target_os = "macos")]
    pub outbox: outbox::Outbox,
    /// The version that is in a file somewhere.
    pub saved: Option<Edit> = None,
    #[cfg(target_os = "macos")]
    pub saved_file: Option<PathBuf> = None,
}

#[allow(
    clippy::large_enum_variant,
    reason = "There is one for each editor, and that is in a box"
)]
pub(super) enum Media {
    /// The recorder writes the end of it. What someone asked for in the
    /// meantime has to wait for that.
    Writing {
        recording: Recording,
        queued: Option<Action>,
    },
    Ready {
        clip: Clip,
        decoder: Option<Decoder>,
        lens: Option<lens::Lens>,
    },
}

impl Media {
    /// A finished capture.
    pub fn read(clip: Clip, wake: &media::Wake) -> Self {
        let film = clip.rate().is_some();
        Self::Ready {
            decoder: film.then(|| Decoder::open(clip.clone(), wake.clone())),
            lens: lens::Lens::open(&clip, wake.clone()),
            clip,
        }
    }

    pub fn clip(&self) -> Option<&Clip> {
        match self {
            Self::Writing { .. } => None,
            Self::Ready { clip, .. } => Some(clip),
        }
    }
}

impl Open {
    pub fn new(editor: Editor, media: Media, title: String, feedback: Feedback) -> Self {
        Self {
            editor,
            media,
            title,
            feedback,
            strip: Strip::default(),
            keeper: Default::default(),
            #[cfg(target_os = "macos")]
            outbox: Default::default(),
            ..
        }
    }

    /// What the editor and the timeline show of a finished capture.
    pub fn learn(&mut self, wake: &media::Wake) {
        if let Media::Ready { lens, .. } = &self.media {
            let size = lens.as_ref().map(lens::Lens::size);
            self.editor.set_lens(size);
        }
        self.measure(wake);
    }

    /// The recorder has written it. Returns what someone asked for before.
    pub fn complete(&mut self, clip: Clip, wake: &media::Wake) -> Option<Action> {
        self.editor.complete(&clip.original());
        let before = std::mem::replace(&mut self.media, Media::read(clip, wake));
        self.learn(wake);
        match before {
            Media::Writing { queued, .. } => queued,
            Media::Ready { .. } => None,
        }
    }

    pub fn clip(&self) -> Option<&Clip> {
        self.media.clip()
    }

    /// What went wrong while it was captured.
    pub fn warning(&self) -> Notice {
        let warning = self.clip().and_then(Clip::warning);
        warning.map_or(Notice::Nothing, |w| Notice::news(w.to_owned()))
    }

    /// For whatever needs the finished capture.
    pub fn finished(&self) -> Result<Clip> {
        self.clip().cloned().context("No capture")
    }

    /// The original stays in Recent Captures after the editor closes.
    pub fn kept(&self) -> bool {
        self.clip().is_some_and(Clip::kept)
    }

    /// Kept originals and their marks survive, so only edits can be lost.
    pub fn unsaved(&self) -> bool {
        let session = &self.feedback.session;
        if self.kept() {
            return session.busy() || session.failed();
        }
        self.saved.as_ref() != Some(&self.editor.edit) || session.unsaved(&self.editor.edit)
    }

    /// The capture the way the edit sees it. Only a picture can be turned.
    pub fn face(&mut self) -> Option<Original> {
        let turn = self.editor.edit.turn();
        let poster = self.media.clip()?.poster();
        if turn.none() {
            self.faced = None;
            return Some(poster.clone());
        }
        let known = self.faced.take().filter(|faced| faced.turn() == turn);
        let faced = known.unwrap_or_else(|| self.editor.edit.face(poster));
        self.faced = Some(faced.clone());
        Some(faced)
    }

    /// Edits of kept originals are stored with them, so closing loses nothing.
    pub fn store_edit(&self) -> Result<()> {
        match self.clip() {
            Some(clip) if clip.kept() => self.keeper.write(clip, &self.editor.edit),
            _ => Ok(()),
        }
    }

    /// Someone only had a look, and nothing works on it.
    pub fn untouched(&self) -> bool {
        let works = self.export.is_some()
            || self.captions.is_some()
            || self.following.is_some()
            || self.hanging.is_some()
            || self.adding.is_some();
        !works && self.editor.untouched() && !self.feedback.session.touched()
    }

    /// It works on a file that someone waits for.
    pub fn busy(&self) -> bool {
        self.export.is_some() || self.feedback.session.busy()
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::Leave;

    #[test]
    fn closing_an_editor_leads_back_to_the_bar() {
        for tray in [true, false] {
            assert_eq!(Leave::window(true, true, tray), Leave::Editor);
        }
        // The bar itself, or a window where nothing can float.
        assert_eq!(Leave::window(false, true, true), Leave::Window);
        assert_eq!(Leave::window(false, true, false), Leave::App);
        assert_eq!(Leave::window(true, false, true), Leave::Window);
        assert_eq!(Leave::window(true, false, false), Leave::App);
    }
}
