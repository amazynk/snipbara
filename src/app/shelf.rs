//! What someone does with a finished capture, on its card in the corner or
//! in the strip of the ones from before.
use super::{
    agent::{self, Told},
    hindsight::REACH,
    news::Offer,
    past::{Entry, Id, recent_root, unused},
    sharing::{Paste, pasteable},
    *,
};
#[cfg(target_os = "macos")]
use crate::{
    bar::Press,
    macos::{
        card::{self, Card, News, Others},
        glance::Glance,
        share::Picker,
    },
};
use crate::{
    bar::Tap,
    capture::Area,
    icons::Icon,
    parcel::Parcel,
    pile::{After, Agent, FANNED, Foot, PICTURE, Pictures, Pose, Private},
};
use capture::{Shot, Spot};
#[cfg(target_os = "linux")]
use corner::card::{self, Card, News};
#[cfg(target_os = "linux")]
use glance::Sight;
use past::Kept;
use record::Ending;
use std::{collections::VecDeque, path::Path, time::SystemTime};
use tempfile::TempDir;

/// Then the cards lean into the edge of the screen, or go.
const WAIT: Duration = Duration::from_secs(9);

enum Done {
    Image(Paste),
    Saved(PathBuf),
    Told(Told),
}

/// What the clipboard has of a capture.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Taken {
    File,
    /// What a coding agent needs of a recording.
    Agent,
}

/// The one that pasting brings, and what the clipboard counted then.
struct Pasting {
    id: Id,
    count: isize,
    taken: Taken,
}

impl Pasting {
    fn now(&self) -> bool {
        self.count == super::sent::copies()
    }
}

/// A capture that is ready for whatever someone does with it.
#[derive(Clone)]
struct Ready {
    clip: Clip,
    /// How it begins now. What anyone sees or gets comes from this or from the
    /// finished file.
    picture: Frame,
}

/// The same, with the edit for that file.
struct Opened {
    ready: Ready,
    edit: Edit,
    /// For the pointer to carry.
    small: Frame,
    /// For the card of a new recording, which has the shape of the screen.
    /// Only now is there a camera to show on it.
    card: Option<Frame>,
}

impl Opened {
    /// As it was last edited.
    fn read(clip: Clip, work: &Work) -> Result<Self> {
        // The original may show what someone hid.
        let edit = clip
            .current_edit()
            .context("Open this capture in the editor first. Its last edit is lost")?;
        let picture = clip.beginning(&edit, work)?;
        Ok(Self {
            card: None,
            small: picture.shrink(PICTURE),
            ready: Ready { clip, picture },
            edit,
        })
    }
}

/// What a picture shows that others may not need to see.
#[derive(Default)]
enum Details {
    #[default]
    Unread,
    Reading {
        job: Option<Job<Vec<Area>>>,
        /// Someone asked for it, so cover them right away.
        meant: bool,
    },
    Shown(Vec<Area>),
    Covered(usize),
}

impl Details {
    fn say(&self) -> Private {
        match self {
            Self::Reading { meant: true, .. } => Private::Reading,
            Self::Shown(areas) if !areas.is_empty() => Private::Shown(areas.len()),
            Self::Covered(count) => Private::Covered(*count),
            Self::Unread | Self::Reading { .. } | Self::Shown(_) => Private::Unseen,
        }
    }
}

pub(super) struct Item {
    /// Without one, someone chose it in the strip.
    pub card: Option<Card>,
    pub id: Id,
    pub title: String,
    /// Where the original is.
    pub entry: Option<Entry>,
    opening: Option<Job<Opened>>,
    /// The recorder still writes its last frames.
    recording: Option<Recording>,
    /// It began by itself, and only the end of it is wanted.
    last: bool,
    ready: Option<Ready>,
    /// For the timeline if the recording is opened in the editor.
    thumbnails: Thumbnails,
    pub parcel: Option<Arc<Parcel>>,
    #[cfg(target_os = "macos")]
    picker: Option<Picker>,
    /// Holds a copy of a movie under a readable name. Other apps may read it
    /// long after the card is gone, so `let_go` keeps it for a while.
    folder: Option<TempDir>,
    task: Option<Job<Done>>,
    /// Marks and notes that are still being written.
    review: Option<crate::feedback::ReviewSession>,
    /// Drawn on the screen during the recording.
    strokes: Vec<live::Pen>,
    /// It has something for a coding agent: words, drawings or marks.
    tells: bool,
    /// The task that is running makes that ready.
    telling: bool,
    /// Draws the camera, shortcuts or an edit into the file for other apps.
    /// Since when it does that comes along.
    mixing: Option<Job<(), Instant>>,
    /// Where the capture came from.
    #[cfg(target_os = "macos")]
    pub at: Option<objc2_core_foundation::CGRect>,
    saved: Option<PathBuf>,
    details: Details,
    /// Asked for before the capture was ready.
    pub waiting: VecDeque<Tap>,
}

/// The cards on one display.
struct Pile {
    display: (i64, i64),
    pose: Pose,
    since: Instant,
    #[cfg(target_os = "macos")]
    others: Option<Others>,
}

/// What happens to a capture on the shelf.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Next {
    Stay,
    /// Out to the side.
    Aside,
    Gone,
    Trash,
}

#[derive(Default)]
pub(super) struct Shelf {
    /// The newest one is last.
    pub items: Vec<Item>,
    piles: Vec<Pile>,
    /// Kept after the fact, and still without a card.
    coming: Vec<Coming>,
    /// Deleted, for as long as the news offers Undo, and where each one was.
    pub gone: Vec<(usize, Item)>,
    #[cfg(not(windows))]
    pub pins: super::pins::Pins,
    /// Which one it is, and the window that shows it.
    #[cfg(target_os = "macos")]
    pub glance: Option<(Id, Glance)>,
    quit: bool,
    /// Only one card at a time can say that it is copied.
    pasting: Option<Pasting>,
}

struct Coming {
    recording: Recording,
    spot: Spot,
}

impl Item {
    pub fn new(id: Id, title: String) -> Self {
        Self {
            card: None,
            id,
            title,
            entry: None,
            opening: None,
            recording: None,
            last: false,
            ready: None,
            thumbnails: vec![],
            parcel: None,
            #[cfg(target_os = "macos")]
            picker: None,
            folder: None,
            task: None,
            review: None,
            strokes: vec![],
            tells: false,
            telling: false,
            mixing: None,
            #[cfg(target_os = "macos")]
            at: None,
            saved: None,
            details: Details::Unread,
            waiting: VecDeque::new(),
        }
    }

    pub fn on_card(&self) -> bool {
        self.card.is_some()
    }

    /// How much of it was read, while that takes a moment.
    pub fn percent(&self) -> Option<u8> {
        self.opening.as_ref().map(Job::percent)
    }

    /// Work that would be lost if this went away now.
    fn busy(&self) -> bool {
        self.recording.is_some()
            || self.review.is_some()
            || self.task.is_some()
            || !self.waiting.is_empty()
            || matches!(self.details, Details::Reading { meant: true, .. })
            || self.card.as_ref().is_some_and(Card::dragging)
    }

    /// Whether pasting it may already wait for its file. Another app stands
    /// still for that long, so there can't be much left to do.
    #[cfg(target_os = "macos")]
    fn nearly(&self) -> bool {
        const PATIENCE: Duration = Duration::from_millis(1500);
        let Some(mixing) = &self.mixing else {
            return true;
        };
        left(mixing.percent(), mixing.with.elapsed()).is_some_and(|left| left < PATIENCE)
    }

    fn foot(&self, copied: Option<Taken>) -> Foot {
        let busy = self.ready.is_none() || !self.waiting.is_empty();
        let mixing = self.mixing.as_ref().filter(|_| busy);
        Foot {
            busy,
            percent: mixing.map_or(0, Job::percent),
            copied: copied == Some(Taken::File),
            saved: self.saved.is_some(),
            private: self.details.say(),
            agent: match &self.task {
                _ if !self.tells && !self.telling => Agent::Nothing,
                Some(task) if self.telling => Agent::Working(task.percent()),
                Some(_) | None if copied == Some(Taken::Agent) => Agent::Copied,
                Some(_) | None => Agent::Offered,
            },
        }
    }

    #[cfg(target_os = "macos")]
    fn moves(&self) -> bool {
        let ready = self.ready.as_ref();
        ready.is_some_and(|ready| ready.clip.rate().is_some())
    }

    fn file(&self) -> Result<PathBuf> {
        let file = self.parcel.as_ref().and_then(|p| p.file());
        file.context("The capture is not ready")?
    }
}

/// How long something will still take, if it goes on like this.
#[cfg(target_os = "macos")]
fn left(percent: u8, spent: Duration) -> Option<Duration> {
    let done = u32::from(percent.min(100));
    (done > 0).then(|| spent * (100 - done) / done)
}

impl Shelf {
    /// Leaving now would lose the end of a recording or a file being saved.
    pub fn busy(&self) -> bool {
        self.items.iter().any(Item::busy) || !self.gone.is_empty() || !self.coming.is_empty()
    }

    /// Something is saved or drawn into a movie, picture after picture.
    #[cfg(target_os = "macos")]
    pub fn working(&self) -> bool {
        self.busy() || self.items.iter().any(|i| i.mixing.is_some())
    }

    pub fn quit_when_ready(&mut self) {
        self.quit = true;
    }

    /// Something else takes the place of what was copied.
    pub fn overwritten(&mut self) {
        self.pasting = None;
    }

    /// The share menu is open.
    #[cfg(target_os = "macos")]
    pub fn sharing(&self) -> bool {
        self.items.iter().any(|i| i.picker.is_some())
    }
}

impl App {
    /// A quick screenshot goes straight to Recent Captures. Fall back to a
    /// temporary file so a full disk or bad permission cannot lose it.
    pub(super) fn image_place(&mut self, shot: &Shot) -> media::Place {
        let title = capture::name_for(true, SystemTime::now());
        match recent_root().ok().filter(|_| self.shelves(shot)) {
            Some(root) => media::Place::Kept(unused(&root, &title, "png")),
            None => media::Place::Scratch(self.temp_file("png")),
        }
    }

    // ----------------------------------------------------------- arriving

    fn card(
        &mut self,
        pictures: Pictures,
        id: Id,
        title: String,
        length: Option<&str>,
        spot: Spot,
    ) -> Result<Item> {
        let news = News {
            pictures,
            #[cfg(target_os = "macos")]
            title: &title,
            length,
            #[cfg(target_os = "macos")]
            from: Some(spot.at),
            #[cfg(target_os = "linux")]
            spot,
        };
        let card = Card::show(
            news,
            #[cfg(target_os = "macos")]
            self.settings.side,
            self.enlarged(),
            self.wake.clone(),
        )?;
        #[cfg(target_os = "linux")]
        self.floating.deal(&card);
        Ok(Item {
            card: Some(card),
            #[cfg(target_os = "macos")]
            at: Some(spot.at),
            ..Item::new(id, title)
        })
    }

    fn loose(&mut self) -> Id {
        self.counter += 1;
        Id::Loose(self.counter)
    }

    fn place(&mut self, item: Item) {
        self.pile_up(item);
        self.home();
    }

    /// The same, but whatever is open stays open.
    fn pile_up(&mut self, item: Item) {
        let shelf = &mut self.shelf;
        let display = item.card.as_ref().map(Card::display);
        shelf.piles.retain(|p| Some(p.display) != display);
        shelf.items.push(item);
        while self.shelf.items.iter().filter(|i| i.on_card()).count() > FANNED
            && let Some(old) = self
                .shelf
                .items
                .iter()
                .position(|i| i.on_card() && !i.busy())
        {
            let old = self.shelf.items.remove(old);
            self.let_go(old, false);
        }
    }

    /// A recording that was chosen on the screen goes to a card. Returns it if
    /// only the editor can take it, which a mark that could not be saved needs.
    pub(super) fn shelve_recording(
        &mut self,
        ending: Ending,
        preview: &media::Preview,
    ) -> Option<Ending> {
        let spot = ending.shot.spot;
        let shelved = self.shelves(&ending.shot) && !ending.feedback.session.failed();
        let Some(spot) = spot.filter(|_| shelved) else {
            return Some(ending);
        };
        let length = crate::ui::stamp(preview.frames as f64 / f64::from(preview.rate.fps()));
        let at = ending.recording.recovery().and_then(Recovery::recorded_at);
        let title = capture::name_for(false, at.unwrap_or_else(SystemTime::now));
        // One that can't be found again is only known by its card.
        let id = at.map_or_else(|| self.loose(), Id::Take);
        let item = Pictures::of(&preview.poster, spot.size())
            .and_then(|pictures| self.card(pictures, id, title, Some(&length), spot));
        let mut item = match item {
            Ok(item) => item,
            Err(e) => {
                note!("No card for a recording: {e:#}");
                return Some(ending);
            }
        };
        item.recording = Some(ending.recording);
        item.thumbnails.clone_from(&preview.thumbnails);
        item.strokes = ending.strokes;
        item.review = Some(ending.feedback.session);
        self.place(item);
        #[cfg(target_os = "macos")]
        self.recorded(length, spot.at);
        #[cfg(target_os = "linux")]
        self.put_away();
        None
    }

    /// Someone wants the end of a recording that began by itself. It gets a
    /// card as soon as the recorder shows what is in it.
    pub(super) fn await_last(&mut self, recording: Recording, spot: Spot) {
        self.shelf.coming.push(Coming { recording, spot });
    }

    fn poll_coming(&mut self) {
        for mut coming in std::mem::take(&mut self.shelf.coming) {
            let shelved = match coming.recording.poll() {
                Some(RecordingEvent::Preview(preview)) => self.shelve_last(coming, preview),
                Some(RecordingEvent::Finished(Err(e))) => Err(e),
                // No picture, no card. It is with the others from before.
                Some(RecordingEvent::Finished(Ok(_))) => self.load_takes(),
                Some(RecordingEvent::Cancelled) => Ok(()),
                Some(RecordingEvent::Started(_) | RecordingEvent::AudioOffline(_)) | None => {
                    self.shelf.coming.push(coming);
                    Ok(())
                }
            };
            if let Err(e) = shelved {
                self.fail(e);
            }
        }
    }

    fn shelve_last(&mut self, coming: Coming, preview: media::Preview) -> Result<()> {
        let Coming { recording, spot } = coming;
        let fps = u64::from(preview.rate.fps());
        let from = preview.frames.saturating_sub(REACH.as_secs() * fps);
        // What it begins with, or something close to it. A better one comes
        // with the finished recording.
        let near = preview.thumbnails.iter();
        let near = near.min_by_key(|(at, _)| at.abs_diff(from));
        let small = near.map(|(_, picture)| Edit::new(picture.rect(), 1).render(picture, 0));
        let picture = small.transpose()?.unwrap_or(preview.poster);
        let at = recording.recovery().and_then(Recovery::recorded_at);
        let title = capture::name_for(false, at.unwrap_or_else(SystemTime::now));
        let id = at.map_or_else(|| self.loose(), Id::Take);
        let length = crate::ui::stamp((preview.frames - from) as f64 / fps as f64);
        let pictures = Pictures::of(&picture, spot.size())?;
        let mut item = self.card(pictures, id, title, Some(&length), spot)?;
        item.recording = Some(recording);
        item.thumbnails = preview.thumbnails;
        item.last = true;
        self.pile_up(item);
        Ok(())
    }

    pub(super) fn shelve_still(
        &mut self,
        clip: Clip,
        pictures: Pictures,
        spot: Spot,
    ) -> Result<()> {
        let id = clip.still().map_or_else(|| self.loose(), Id::Image);
        let mut item = self.card(pictures, id, clip.name(), None, spot)?;
        self.finish(&mut item, clip)?;
        self.place(item);
        self.put_away();
        Ok(())
    }

    /// A new capture is complete.
    fn finish(&mut self, item: &mut Item, clip: Clip) -> Result<()> {
        if let Some(take) = clip.recovery() {
            take.keep()?;
        }
        if let Some(warning) = clip.warning() {
            self.tell(Icon::Warning, warning, "", None);
        }
        let styled = clip
            .rate()
            .and_then(|_| self.settings.styled(clip.original()));
        let heard = clip.audio_sources().microphone && crate::speech::here();
        item.tells = heard || !item.strokes.is_empty() || !clip.original().inked().is_empty();
        let drawn = {
            let strokes = std::mem::take(&mut item.strokes);
            let base = styled.clone().unwrap_or_else(|| clip.original());
            live::with_strokes(base, clip.frames(), strokes).or(styled)
        };
        let last = item.last;
        let drawn = match clip.rate().filter(|_| last) {
            Some(rate) => {
                let mut edit = drawn.unwrap_or_else(|| clip.original());
                let frames = REACH.as_secs() * u64::from(rate.fps());
                edit.from = clip.frames().saturating_sub(frames);
                Some(edit)
            }
            None => drawn,
        };
        if let Some(edit) = &drawn {
            clip.store_edit(edit)?;
        }
        let faced = clip.camera().is_some() && item.on_card();
        item.opening = Some(jobs::work(self.wake.clone(), move |work| {
            let bare = faced.then(|| clip.beginning(&clip.original(), work));
            let card = bare.transpose()?.map(|picture| picture.shrink(PICTURE));
            let opened = Opened::read(clip, work)?;
            // It came with a picture from the timeline.
            let begins = last.then(|| opened.small.clone());
            Ok(Opened {
                card: card.or(begins),
                ..opened
            })
        }));
        // Ready to paste the moment someone takes it.
        if self.settings.copy && item.waiting.is_empty() {
            item.waiting.push_back(Tap::Copy);
        }
        Ok(())
    }

    /// Prepare the file that other apps get.
    fn wrap(&mut self, item: &mut Item, opened: Opened) -> Result<()> {
        let Opened {
            ready,
            edit,
            small,
            card: new,
        } = opened;
        let clip = ready.clip.clone();
        if item.entry.is_none() {
            item.entry = Entry::of(&clip);
        }
        match item.details {
            #[cfg(not(windows))]
            Details::Unread if item.on_card() && self.checks(&clip) => {
                self.read_details(item, clip.clone(), edit.clone(), false);
            }
            // The strip still shows the picture from before.
            #[cfg(not(windows))]
            Details::Covered(_) => {
                self.load_takes()?;
                let words = item.details.say().words().filter(|_| !item.on_card());
                if let Some(words) = words {
                    self.tell(Icon::Shield, &words, "", None);
                }
            }
            Details::Unread | Details::Reading { .. } | Details::Shown(_) => {}
        }
        let name = format!("{}.{}", item.title, clip.extension(&edit));
        let parcel = item
            .parcel
            .get_or_insert_with(|| Parcel::new(name.clone()))
            .clone();
        if let Some(card) = &item.card {
            card.offer(Some(parcel.clone()));
            if let Some(picture) = new {
                card.update(&picture)?;
            }
        }
        let folder = tempfile::tempdir_in(self.data.path())?;
        let path = folder.path().join(name);
        item.folder = Some(folder);
        let mixing = jobs::work(self.wake.clone(), move |work| {
            let mix = || {
                clip.export(edit, &path, work)?;
                Ok(path)
            };
            parcel.fill(work, || Ok(small), mix);
            Ok(())
        });
        item.mixing = Some(mixing.with(Instant::now()));
        item.ready = Some(ready);
        Ok(())
    }

    /// Whether to look for private details in every new picture.
    #[cfg(not(windows))]
    fn checks(&self, clip: &Clip) -> bool {
        self.settings.private && clip.rate().is_none()
    }

    #[cfg(not(windows))]
    fn read_details(&self, item: &mut Item, clip: Clip, edit: Edit, meant: bool) {
        let job = Some(crate::analysis::private(clip, edit, self.wake.clone()));
        item.details = Details::Reading { job, meant };
    }

    /// Someone wants them gone, wherever the capture went.
    #[cfg(not(windows))]
    fn hide_details(&mut self, item: &mut Item, clip: Clip) -> Result<()> {
        self.knows(crate::tips::Tip::Private);
        match &mut item.details {
            Details::Shown(areas) if !areas.is_empty() => {
                let areas = std::mem::take(areas);
                self.cover_details(item, clip, areas);
            }
            Details::Reading { meant, .. } => *meant = true,
            Details::Unread | Details::Shown(_) | Details::Covered(_) => {
                let open = self.now.open().and_then(Open::clip).and_then(Entry::of);
                let open = open.and_then(|entry| entry.id());
                // It would write its own edit over this one.
                ensure!(
                    open.as_ref() != Some(&item.id),
                    "It is open in the editor. Private Details is there as well"
                );
                let edit = clip.current_edit()?;
                self.read_details(item, clip, edit, true);
            }
        }
        Ok(())
    }

    #[cfg(not(windows))]
    fn cover_details(&mut self, item: &mut Item, clip: Clip, areas: Vec<Area>) {
        let pasting = self.shelf.pasting.as_ref();
        if pasting.is_some_and(|p| p.id == item.id && p.now()) {
            item.waiting.push_back(Tap::Copy);
        }
        // Nobody gets the picture that shows them from here any more.
        if let Some(card) = &item.card {
            card.offer(None);
        }
        (item.ready, item.mixing, item.parcel) = (None, None, None);
        self.sent.park(item.folder.take());
        if let Some(path) = item.saved.take() {
            let text = "The file you saved still shows them";
            self.tell(Icon::Warning, text, "", Some(Offer::Show(path)));
        }
        item.details = Details::Covered(areas.len());
        item.opening = Some(jobs::work(self.wake.clone(), move |work| {
            let mut edit = clip.current_edit()?;
            edit.redact_many(areas)?;
            clip.store_edit(&edit)?;
            let opened = Opened::read(clip, work)?;
            let card = Some(opened.small.clone());
            Ok(Opened { card, ..opened })
        }));
    }

    /// Someone may have asked for it by now.
    #[cfg(not(windows))]
    fn poll_details(&mut self, item: &mut Item) {
        let Details::Reading { job, meant } = &mut item.details else {
            return;
        };
        let meant = *meant;
        let Some(result) = jobs::finished(job) else {
            return;
        };
        item.details = match result {
            Ok(areas) => {
                if meant && areas.is_empty() {
                    self.tell(Icon::Shield, "No private details found", "", None);
                } else if meant {
                    item.waiting.push_back(Tap::Hide);
                }
                Details::Shown(areas)
            }
            Err(e) => {
                if meant {
                    self.fail(e);
                } else {
                    note!("Private details: {e:#}");
                }
                Details::Unread
            }
        };
    }

    /// Read a capture from before. Its item is on the shelf until nobody
    /// needs it any more.
    pub(super) fn reopen(&mut self, kept: Kept) -> &mut Item {
        let Kept { id, title, entry } = kept;
        let known = self.shelf.items.iter().position(|i| i.id == id);
        let at = known.unwrap_or_else(|| {
            let mut item = Item::new(id, title);
            item.entry = Some(entry.clone());
            // Behind the cards, which count from the end.
            self.shelf.items.insert(0, item);
            0
        });
        let started = {
            let item = &self.shelf.items[at];
            item.opening.is_some() || item.ready.is_some() || item.recording.is_some()
        };
        if !started {
            let path = self.temp_file("mp4");
            let job = jobs::work(self.wake.clone(), move |work| {
                let clip = match entry {
                    Entry::Image(still) => still.open(work)?,
                    Entry::Take(take) => take.restore(&path, work)?,
                };
                Opened::read(clip, work)
            });
            self.shelf.items[at].opening = Some(job);
        }
        &mut self.shelf.items[at]
    }

    // ------------------------------------------------------------- leaving

    /// To the side, like someone pushed it there, or where it is.
    pub(super) fn let_go(&mut self, item: Item, aside: bool) {
        if let Some(card) = &item.card {
            card.leave(aside);
        }
        // It says that it is copied, so it has to be finished without its card.
        #[cfg(target_os = "macos")]
        if let Some(pasting) = &self.shelf.pasting
            && pasting.id == item.id
            && pasting.taken == Taken::File
            && pasting.now()
        {
            self.sent.finish(item.mixing);
        }
        self.sent.park(item.folder);
    }

    /// Out of sight at once. It really goes when the news about it does.
    pub(super) fn throw_away(&mut self, index: usize, item: Item) {
        if let Some(card) = &item.card {
            card.leave(false);
        }
        self.shelf.gone.push((index, item));
        let text = match self.shelf.gone.len() {
            1 => "Deleted".to_owned(),
            n => format!("Deleted {n} captures"),
        };
        self.tell(Icon::Trash, &text, "", Some(Offer::Undo));
    }

    pub(super) fn undo_delete(&mut self) -> Result<()> {
        let shelf = &mut self.shelf;
        for (index, item) in shelf.gone.drain(..).rev() {
            if let Some(card) = &item.card {
                card.back();
                shelf.items.insert(index.min(shelf.items.len()), item);
            }
        }
        shelf.piles.clear();
        self.load_takes()
    }

    /// Nobody took it back. Keep a way back even so: the readable copy goes
    /// to the Trash. Returns whether anything went.
    fn empty_trash(&mut self) -> bool {
        if self.shelf.gone.is_empty() {
            return false;
        }
        let undo = self.may_undo() && !self.shelf.quit;
        let mut any = false;
        for (index, mut item) in std::mem::take(&mut self.shelf.gone) {
            let alive = self.progress(&mut item);
            let ready = item.ready.is_some() && item.mixing.is_none() && item.task.is_none();
            if alive && (undo || !ready) {
                self.shelf.gone.push((index, item));
                continue;
            }
            any = true;
            // Without a clip nobody can read it any more.
            if item.ready.is_some()
                && let Err(e) = item.file().and_then(|file| trash(&file))
            {
                // It stays among the captures from before. The original in the
                // Trash would show everyone what someone covered.
                self.fail(anyhow::anyhow!("Not deleted. {e}"));
                continue;
            }
            if let Some(Err(e)) = item.entry.as_ref().map(Entry::discard) {
                self.fail(e.context("Not deleted"));
            }
        }
        any
    }

    // -------------------------------------------------------------- moving

    /// Returns when to look again if nothing else happens.
    pub(super) fn poll_shelf(&mut self) -> Option<Duration> {
        #[cfg(target_os = "macos")]
        let looks = [self.poll_pins(), self.poll_glance()];
        #[cfg(target_os = "linux")]
        let looks = [self.poll_pins(), None];
        self.poll_coming();
        let mut index = 0;
        // The library shows a capture as soon as it is complete.
        let mut changed = false;
        while index < self.shelf.items.len() {
            let mut item = self.shelf.items.remove(index);
            let known = item.entry.is_some();
            let next = if self.progress(&mut item) {
                self.answer(&mut item)
            } else {
                Next::Gone
            };
            changed |= next != Next::Stay || item.entry.is_some() != known;
            match next {
                Next::Stay => {
                    self.shelf.items.insert(index, item);
                    index += 1;
                }
                Next::Aside => self.let_go(item, true),
                Next::Gone => self.let_go(item, false),
                Next::Trash => self.throw_away(index, item),
            }
        }
        if (self.empty_trash() || changed)
            && let Err(e) = self.load_takes()
        {
            self.fail(e);
        }
        if self.shelf.quit && !self.shelf.busy() {
            self.shelf.quit = false;
            // An editor can still have something to say.
            self.close(Leave::App);
            (self.wake)();
        }
        let cards = self.settle_piles();
        looks.into_iter().chain([cards]).flatten().min()
    }

    /// Bring the cards apart under the pointer, back together after it left,
    /// and out of the way once nobody needed them for a while.
    fn settle_piles(&mut self) -> Option<Duration> {
        let hidden = self.cards_aside();
        let after = self.settings.after;
        // On Linux the corner knows its side.
        #[cfg(target_os = "macos")]
        let (k, side) = (self.enlarged(), self.settings.side);
        #[cfg(target_os = "macos")]
        let mut all = false;
        let Shelf {
            items,
            piles,
            pasting,
            ..
        } = &mut self.shelf;
        // Another app may have copied something since.
        let pasted = pasting.as_ref().filter(|p| p.now());
        let with = |i: &'_ Item| i.card.as_ref().map(Card::display);
        let mut displays: Vec<_> = items.iter().filter_map(with).collect();
        displays.sort_unstable();
        displays.dedup();
        piles.retain(|p| displays.contains(&p.display));
        let mut next = None;
        let mut soon = |wait: Duration| next = Some(next.map_or(wait, |n: Duration| n.min(wait)));
        for display in displays {
            let on: Vec<_> = items
                .iter()
                .rev()
                .filter(|i| with(i) == Some(display))
                .collect();
            let cards: Vec<_> = on.iter().filter_map(|i| i.card.as_ref()).collect();
            let at = piles.iter().position(|p| p.display == display);
            let at = at.unwrap_or_else(|| {
                piles.push(Pile {
                    display,
                    pose: Pose::Pile,
                    since: Instant::now(),
                    #[cfg(target_os = "macos")]
                    others: None,
                });
                piles.len() - 1
            });
            let pile = &mut piles[at];
            let held = on.iter().any(|i| i.busy() || i.ready.is_none());
            let near = || {
                card::near(
                    &cards,
                    #[cfg(target_os = "macos")]
                    side,
                )
            };
            if !hidden && cards.iter().any(|c| c.hovered()) {
                pile.pose = Pose::Fan;
            } else if pile.pose == Pose::Fan && (hidden || !held && !near()) {
                (pile.pose, pile.since) = (Pose::Pile, Instant::now());
            }
            match pile.pose {
                Pose::Fan => soon(Duration::from_millis(100)),
                Pose::Pile if held || hidden => pile.since = Instant::now(),
                Pose::Pile => match WAIT.checked_sub(pile.since.elapsed()) {
                    Some(left) => soon(left + Duration::from_millis(1)),
                    None => match after {
                        After::Stay => {}
                        After::Lean => pile.pose = Pose::Lean,
                        After::Close => {
                            pile.since = Instant::now();
                            cards.iter().for_each(|card| card.send(Tap::Close));
                        }
                    },
                },
                Pose::Lean => {}
            }
            for (item, card) in on.iter().zip(&cards) {
                let pasted = pasted.filter(|p| p.id == item.id);
                card.foot(item.foot(pasted.map(|p| p.taken)));
                if let Some(wait) = card.tick() {
                    soon(wait);
                }
            }
            card::arrange(
                &cards,
                #[cfg(target_os = "macos")]
                side,
                pile.pose,
                hidden,
            );
            #[cfg(target_os = "macos")]
            {
                let apart = pile.pose == Pose::Fan;
                if apart && pile.others.is_none() {
                    pile.others = Others::new(k, self.wake.clone());
                }
                if let Some(others) = &pile.others {
                    others.show(&cards, apart);
                    all |= others.pressed();
                }
            }
        }
        #[cfg(target_os = "macos")]
        if all && matches!(self.now, Now::Home | Now::Review(_)) {
            self.open_reel();
        }
        next
    }

    /// Take in what the workers finished. False if there is nothing to keep.
    fn progress(&mut self, item: &mut Item) -> bool {
        while let Some(event) = item.recording.as_mut().and_then(Recording::poll) {
            let result = match event {
                RecordingEvent::Finished(Ok(clip)) => {
                    item.recording = None;
                    self.finish(item, clip)
                }
                RecordingEvent::Finished(Err(e)) => Err(e),
                RecordingEvent::Cancelled => return false,
                _ => continue,
            };
            if let Err(e) = result {
                // The original is among the captures from before.
                self.fail(e);
                return false;
            }
        }
        if let Some(result) = jobs::finished(&mut item.opening)
            && let Err(e) = result.and_then(|opened| self.wrap(item, opened))
        {
            self.fail(e);
            return false;
        }
        #[cfg(not(windows))]
        self.poll_details(item);
        if let Some(review) = &mut item.review {
            if let Some(Err(e)) = review.poll(&self.wake) {
                item.review = None;
                self.fail(e);
            } else if !review.busy() {
                item.tells |= !review.marks().is_empty();
                item.review = None;
            }
        }
        #[cfg(target_os = "macos")]
        if item.picker.as_ref().is_some_and(Picker::closed) {
            item.picker = None;
            self.reel_listens();
        }
        // The parcel says how it went.
        drop(jobs::finished_with(&mut item.mixing));
        if let Some(result) = jobs::finished(&mut item.task) {
            item.telling = false;
            let result = result.and_then(|done| match done {
                Done::Image(image) => {
                    self.copy_picture(image)?;
                    self.copied(item, Taken::File);
                    Ok(())
                }
                Done::Told(told) => {
                    self.hand_over(told)?;
                    self.copied(item, Taken::Agent);
                    Ok(())
                }
                Done::Saved(path) => {
                    let folder = path.parent().and_then(Path::file_name);
                    let text = format!("Saved to {}", folder.unwrap_or_default().display());
                    item.saved = Some(path.clone());
                    self.tell(Icon::Check, &text, "", Some(Offer::Show(path)));
                    Ok(())
                }
            });
            if let Err(e) = result {
                self.fail(e);
            }
        }
        true
    }

    fn copied(&mut self, item: &Item, taken: Taken) {
        self.shelf.pasting = Some(Pasting {
            id: item.id.clone(),
            count: super::sent::copies(),
            taken,
        });
        if !item.on_card() {
            self.reel_copied(&item.id);
        }
    }

    /// Everything asked for so far, once each.
    fn answer(&mut self, item: &mut Item) -> Next {
        let mut taps = std::mem::take(&mut item.waiting);
        if let Some(card) = &item.card {
            taps.extend(std::iter::from_fn(|| card.next()));
        }
        for tap in taps {
            let next = self.tapped(item, tap).unwrap_or_else(|e| {
                self.fail(e);
                Next::Stay
            });
            if next != Next::Stay {
                return next;
            }
        }
        // Nobody needs a capture from the strip any more.
        let idle = !item.on_card() && !item.busy() && !self.holds(&item.id);
        #[cfg(target_os = "macos")]
        let idle = idle && item.picker.is_none();
        if idle {
            return Next::Gone;
        }
        Next::Stay
    }

    fn tapped(&mut self, item: &mut Item, tap: Tap) -> Result<Next> {
        // Even going away can wait, so the original always reaches the disk.
        let file = matches!(tap, Tap::Copy | Tap::Save | Tap::Share | Tap::Look);
        #[cfg(target_os = "macos")]
        let file = file && !(tap == Tap::Copy && item.moves() && item.nearly());
        let Some(Ready { clip, picture }) = item
            .ready
            .clone()
            .filter(|_| item.review.is_none() && !(file && item.mixing.is_some()))
        else {
            item.waiting.push_back(tap);
            return Ok(Next::Stay);
        };
        let still = clip.rate().is_none();
        // What it is copying or saving has to be done first.
        if item.task.is_some() && matches!(tap, Tap::Copy | Tap::Agent | Tap::Save | Tap::Hide) {
            item.waiting.push_back(tap);
            return Ok(Next::Stay);
        }
        match tap {
            Tap::Close => return Ok(Next::Aside),
            Tap::Dropped => return Ok(Next::Gone),
            Tap::Trash => return Ok(Next::Trash),
            #[cfg(target_os = "macos")]
            Tap::Past => {
                if let Some(bar) = &self.desk.bar {
                    bar.inbox.send(Press::Shots);
                }
            }
            #[cfg(target_os = "linux")]
            Tap::Past => self.show_past(),
            #[cfg(target_os = "macos")]
            Tap::Look => {
                let from = match &item.card {
                    Some(card) => Some(card.place()),
                    None => self.reel_place(&item.id),
                };
                let movie = (!still).then(|| item.file()).transpose()?;
                let k = self.enlarged();
                let wake = self.wake.clone();
                if let Some((id, glance)) = &mut self.shelf.glance {
                    glance.turn(&item.title, &picture, movie)?;
                    id.clone_from(&item.id);
                    return Ok(Next::Stay);
                }
                let glance = Glance::show(&item.title, &picture, movie, from, k, wake)?;
                self.shelf.glance = Some((item.id.clone(), glance));
            }
            Tap::Edit | Tap::Changes => {
                if !self.clear_editor() {
                    return Ok(Next::Stay);
                }
                let thumbnails = std::mem::take(&mut item.thumbnails);
                self.review(clip, item.title.clone(), thumbnails);
                #[cfg(not(windows))]
                if tap == Tap::Changes {
                    self.show_changes();
                }
                return Ok(Next::Gone);
            }
            #[cfg(target_os = "macos")]
            Tap::Pin => {
                let from = item.card.as_ref().map(Card::place).or(item.at);
                self.pin(clip, picture, &item.title, from)?;
                return Ok(Next::Gone);
            }
            Tap::Lock | Tap::More => {}
            // It isn't in the menu, see `Tap::here`.
            #[cfg(target_os = "linux")]
            Tap::Share => {}
            #[cfg(target_os = "linux")]
            Tap::Look => {
                let from = match &item.card {
                    Some(card) => self.floating.whereabouts(card),
                    None => self.reel_place(&item.id),
                };
                let id = item.id.clone();
                self.look_at(Sight { id, clip, picture }, from)?;
            }
            #[cfg(target_os = "linux")]
            Tap::Pin => {
                let from = item.card.as_ref();
                let screen = from.and_then(|card| card.body().spot.screen);
                let from = from.and_then(|card| self.floating.whereabouts(card));
                self.pin(clip, picture, &item.title, (from, screen))?;
                return Ok(Next::Gone);
            }
            #[cfg(not(windows))]
            Tap::Text => {
                let all = picture.rect();
                let wake = self.wake.clone();
                self.read_text(crate::analysis::copy_region(picture, all, wake));
            }
            #[cfg(not(windows))]
            Tap::Hide => {
                if still {
                    self.hide_details(item, clip)?;
                }
            }
            Tap::Reveal => {
                if let Some(path) = &item.saved {
                    reveal(path.clone());
                }
            }
            Tap::Copy if still => {
                item.task = Some(jobs::work(self.wake.clone(), move |work| {
                    Ok(Done::Image(pasteable(&picture, work)?))
                }));
            }
            #[cfg(target_os = "macos")]
            Tap::Copy if item.mixing.is_some() => {
                let parcel = item.parcel.as_ref().context("The capture is not ready")?;
                let folder = item.folder.as_ref().context("The capture is not ready")?;
                let board = objc2_app_kit::NSPasteboard::generalPasteboard();
                crate::macos::drag::copy_soon(&board, parcel)?;
                self.sent.copied(folder.path().join(&parcel.name));
                self.copied(item, Taken::File);
            }
            Tap::Copy => {
                let file = item.file()?;
                self.overwrite()?
                    .set()
                    .file_list(std::slice::from_ref(&file))?;
                self.sent.copied(file);
                self.copied(item, Taken::File);
            }
            Tap::Agent => {
                if !item.on_card() {
                    self.tell(Icon::Sparkle, "Getting it ready for your agent…", "", None);
                }
                let folder = self.data.path().to_owned();
                item.telling = true;
                item.task = Some(jobs::work(self.wake.clone(), move |work| {
                    agent::take(&clip, &folder, work).map(Done::Told)
                }));
            }
            Tap::Save => {
                let file = item.file()?;
                let folder = self.save_folder(still).context("No folder to save in")?;
                item.task = Some(jobs::work(self.wake.clone(), move |work| {
                    std::fs::create_dir_all(&folder)?;
                    let name = file.file_stem().unwrap_or_default().to_string_lossy();
                    let ext = file.extension().unwrap_or_default().to_string_lossy();
                    let path = unused(&folder, &name, &ext);
                    media::save(&file, &path, work)?;
                    Ok(Done::Saved(path))
                }));
            }
            #[cfg(target_os = "macos")]
            Tap::Share => {
                let file = item.file()?;
                item.picker = match &item.card {
                    Some(card) => Some(card.share(&file, self.wake.clone())?),
                    None => {
                        let button = self.bar_button(Press::Card(Tap::More));
                        let button = button.context("The strip is closed")?;
                        Some(Picker::show(
                            &file,
                            &button,
                            button.bounds(),
                            self.wake.clone(),
                        )?)
                    }
                };
            }
        }
        Ok(Next::Stay)
    }
}
