//! What was captured before. Not a place to go: a strip of pictures comes up
//! and goes again. On a Mac the bar grows into it. Originals stay for a week.
use super::{
    past::{Entry, Id, Kept, Past, Recent, Version},
    shelf::Item,
    *,
};
#[cfg(target_os = "macos")]
use crate::{
    bar::Spot,
    macos::{self, look},
};
use crate::{
    bar::{Face, Name, Picture, Press, Reel, Spec, Still, Tap, Turn, View, keys},
    icons::Icon,
    parcel::{Outcome, Parcel},
    reel::{HIGH, NARROW, WIDE},
};
#[cfg(target_os = "macos")]
use objc2_core_foundation::CGSize;
use snipbara_engine::errors::Fill;

#[cfg(target_os = "linux")]
pub(super) mod film;
mod find;

/// Pictures that are ready before someone opens the strip.
const READY: usize = 6;
/// Read at a time, so the first ones show up soon.
const BATCH: usize = 4;
/// Pixels, twice the height on the screen and a little more.
const TALL: f64 = 288.;
/// "Copied" stays this long before the strip closes.
const TOLD: Duration = Duration::from_millis(620);
/// A larger recording is only rebuilt once someone really drags it.
const LIGHT: u64 = 500 << 20;
/// Pixels in a point of the screens that most people have.
const DENSE: f64 = if cfg!(target_os = "macos") { 2. } else { 1. };

/// The place a capture gets in the strip.
#[derive(Clone, Copy)]
pub(super) struct Shape {
    ratio: f64,
    tiny: bool,
}

impl Shape {
    fn of(w: u32, h: u32) -> Self {
        // As large as it was on the screen.
        let (w, h) = (f64::from(w) / DENSE, f64::from(h.max(1)) / DENSE);
        let tiny = h < HIGH && w < HIGH * WIDE;
        let ratio = if tiny { w / HIGH } else { w / h };
        Self {
            ratio: ratio.clamp(NARROW, WIDE),
            tiny,
        }
    }
}

/// A small picture of a capture as it was last edited.
pub(super) struct Thumb {
    of: Version,
    shape: Shape,
    length: String,
    picture: Option<Frame>,
    /// Half as large, for a screen with fewer pixels.
    #[cfg(target_os = "linux")]
    half: Option<Frame>,
}

/// The strip while it is open.
pub(super) struct Strip {
    chosen: Id,
    /// Opened from the bar, so one step back leads there.
    rested: bool,
    /// The chosen one was just copied.
    copied: Option<Instant>,
    find: Option<find::Find>,
}

/// The part of a picture that shows, small.
fn small(picture: &Frame) -> Result<Frame> {
    let (w, h) = (picture.width(), picture.height());
    let ratio = f64::from(w) / f64::from(h);
    let top = if ratio < NARROW {
        ((f64::from(w) / NARROW).round() as u32).clamp(1, h)
    } else {
        h
    };
    let part = picture.crop(crate::capture::Area::full(w, top))?;
    let ratio = f64::from(w) / f64::from(top);
    // A very wide one is limited by its width.
    let longest = TALL * ratio.clamp(1., WIDE);
    Ok(part.shrink(longest as u32))
}

fn read(of: Version, entry: &Entry, work: &Work) -> Result<Thumb> {
    let glance = entry.glance(work)?;
    let picture = small(&glance.picture)?;
    Ok(Thumb {
        of,
        shape: Shape::of(glance.picture.width(), glance.picture.height()),
        length: glance.length.map_or(String::new(), crate::ui::stamp),
        #[cfg(target_os = "linux")]
        half: Some(picture.shrink((picture.width().max(picture.height()) / 2).max(1))),
        picture: Some(picture),
    })
}

impl Entry {
    pub fn shape(&self) -> Shape {
        let (w, h) = match self {
            Self::Image(still) => still.shape().unwrap_or((3, 2)),
            Self::Take(take) => (take.area().w, take.area().h),
        };
        Shape::of(w, h)
    }
}

impl Past {
    fn known(&self, recent: &Recent) -> Option<&(Thumb, Option<Picture>)> {
        let mut known = self.thumbs.iter();
        known.find(|(t, _)| recent.is(&t.of))
    }

    fn thumb(&self, recent: &Recent) -> Option<&Thumb> {
        self.known(recent).map(|(thumb, _)| thumb)
    }
}

/// A small picture the way the system wants it.
#[cfg(target_os = "macos")]
fn shown(thumb: &Thumb) -> Option<Picture> {
    let picture = thumb.picture.as_ref()?;
    let points = |pixels: u32| f64::from(pixels) / 2.;
    let size = CGSize::new(points(picture.width()), points(picture.height()));
    look::picture(picture.clone(), size)
}

#[cfg(target_os = "linux")]
fn shown(thumb: &Thumb) -> Option<Picture> {
    Some(Picture::of([thumb.picture.clone()?, thumb.half.clone()?]))
}

impl App {
    // --------------------------------------------------------------- the list

    /// Read the missing pictures on a worker, the newest first.
    pub(super) fn read_thumbs(&mut self) {
        let past = &mut self.past;
        if past.reading.is_some() {
            return;
        }
        let most = if self.reel.is_some() {
            usize::MAX
        } else {
            READY
        };
        let list = &past.list;
        past.thumbs.retain(|(t, _)| {
            let mut wanted = list.iter().take(most);
            wanted.any(|r| r.is(&t.of))
        });
        let missing: Vec<_> = past
            .list
            .iter()
            .take(most)
            .filter(|r| past.thumb(r).is_none())
            .take(BATCH)
            .map(|r| (r.version(), r.kept.entry.clone()))
            .collect();
        if missing.is_empty() {
            return;
        }
        past.reading = Some(jobs::work(self.wake.clone(), move |work| {
            let mut done = vec![];
            for (version, entry) in missing {
                work.check()?;
                done.push(read(version.clone(), &entry, work).unwrap_or_else(|e| {
                    note!("No picture of a capture: {e:#}");
                    Thumb {
                        of: version,
                        shape: entry.shape(),
                        length: String::new(),
                        picture: None,
                        #[cfg(target_os = "linux")]
                        half: None,
                    }
                }));
            }
            Ok(done)
        }));
    }

    /// The latest captures, to lay one of them on the picture that is open.
    #[cfg(target_os = "macos")]
    pub(super) fn show_latest(&mut self) {
        use crate::draw::{PROOF, PROOFS};
        let (w, h) = (f64::from(PROOF.0), f64::from(PROOF.1));
        let open = self.now.open().and_then(Open::clip);
        let open = open.and_then(Entry::of).and_then(|entry| entry.id());
        let latest = self.past.list.iter();
        let latest = latest.filter(|r| Some(&r.kept.id) != open.as_ref());
        let latest: Vec<_> = latest.take(PROOFS.0 * PROOFS.1).collect();
        let proofs: Vec<_> = latest
            .iter()
            .map(|recent| {
                let picture = self.past.thumb(recent)?.picture.as_ref()?;
                let (pw, ph) = (f64::from(picture.width()), f64::from(picture.height()));
                let scale = (pw / w).min(ph / h);
                let part = [(pw - w * scale) / 2., 0., w * scale, h * scale];
                Some(picture.sample(part, PROOF.0, PROOF.1))
            })
            .collect();
        self.latest = latest.iter().map(|r| r.kept.clone()).collect();
        self.canvas.set_proofs(&proofs);
        self.window.request_redraw();
    }

    /// One of the captures that `show_latest` found, as it was last edited.
    #[cfg(target_os = "macos")]
    pub(super) fn lay_latest(&mut self, index: usize) -> Result<()> {
        let kept = self.latest.get(index).context("No capture")?;
        let at = self.past.at(&kept.id).context("This capture is gone")?;
        let entry = self.past.list[at].kept.entry.clone();
        self.lay(move |work| entry.picture(work))
    }

    pub(super) fn poll_shots(&mut self) {
        let Some(result) = jobs::finished(&mut self.past.reading) else {
            return;
        };
        for thumb in result.unwrap_or_default() {
            let image = shown(&thumb);
            self.past.thumbs.push((thumb, image));
        }
        #[cfg(target_os = "macos")]
        {
            self.list_latest();
            let adding = |ed: &Editor| ed.tool == crate::editor::Tool::Adding;
            if self.now.editor().is_some_and(adding) {
                self.show_latest();
            }
        }
        self.read_thumbs();
    }

    /// The newest capture, in the shape of the stack on the bar.
    pub(super) fn newest(&self) -> Option<(Version, Frame)> {
        let recent = self.past.list.first()?;
        let picture = self.past.thumb(recent)?.picture.as_ref()?;
        let (w, h) = (f64::from(picture.width()), f64::from(picture.height()));
        let (wide, high) = crate::bar::STACK;
        let scale = (w / wide).min(h / high);
        let part = |n: f64, all: u32| ((n * scale).round() as u32).clamp(1, all);
        let (cw, ch) = (part(wide, picture.width()), part(high, picture.height()));
        let area = crate::capture::Area {
            x: (picture.width() - cw) / 2,
            y: 0,
            w: cw,
            h: ch,
        };
        Some((recent.version(), picture.crop(area).ok()?))
    }

    /// The last few captures, for the menu bar.
    #[cfg(target_os = "macos")]
    pub(super) fn list_latest(&mut self) {
        let list: Vec<_> = self.past.list.iter().take(macos::RECENTS).collect();
        let list = list.into_iter().map(|recent| {
            let film = recent.movie();
            let (thumb, image) = self
                .past
                .known(recent)
                .map_or((None, None), |(t, image)| (Some(t), image.clone()));
            macos::Latest {
                name: macos::capture_day(!film, recent.at),
                length: thumb.map_or(String::new(), |t| t.length.clone()),
                picture: image,
            }
        });
        let list: Vec<_> = list.collect();
        self.menus.latest(&list);
    }

    #[cfg(target_os = "macos")]
    pub(super) fn open_latest(&mut self, index: usize) {
        if let Some(recent) = self.past.list.get(index) {
            self.edit_recent(recent.kept.clone());
        }
    }

    pub(super) fn has_recents(&self) -> bool {
        !self.past.list.is_empty()
    }

    /// How many captures are kept, and their size on disk.
    pub(super) fn kept_so_far(&self) -> (usize, u64) {
        let sizes = self.past.list.iter().map(|r| r.kept.entry.size());
        (self.past.list.len(), sizes.sum())
    }

    #[cfg(target_os = "macos")]
    pub(super) fn newest_version(&self) -> Option<Version> {
        self.past.list.first().map(Recent::version)
    }

    /// Everything goes. The editor stays.
    #[cfg(target_os = "macos")]
    pub(super) fn delete_all(&mut self) -> Result<()> {
        if !macos::confirm(
            "Delete all captures from the last 7 days?",
            "This can’t be undone. Files you saved elsewhere stay.",
            "Delete All",
        ) {
            // The question had the keyboard.
            self.reel_listens();
            return Ok(());
        }
        self.empty_past()
    }

    /// Someone has confirmed it.
    pub(super) fn empty_past(&mut self) -> Result<()> {
        let shown: Vec<_> = std::mem::take(&mut self.shelf.items);
        let (busy, rest): (Vec<_>, Vec<_>) = shown.into_iter().partition(Item::on_card);
        // A card keeps what it shows.
        drop(rest);
        let mut failed = None;
        for recent in &self.past.list {
            if !busy.iter().any(|i| i.id == recent.kept.id) {
                failed = recent.kept.entry.discard().err().or(failed);
            }
        }
        if let Some(e) = failed {
            self.fail(e.context("Not everything was deleted"));
        }
        self.shelf.items = busy;
        #[cfg(target_os = "macos")]
        self.reel_listens();
        self.past.list.clear();
        #[cfg(target_os = "macos")]
        self.list_latest();
        self.load_takes()
    }

    // -------------------------------------------------------------- the strip

    /// The strip opens with the newest one already chosen. So Return and Copy
    /// work right away.
    pub(super) fn open_reel(&mut self) {
        if self.reel.is_some() {
            return self.close_reel(true);
        }
        let Some(newest) = self.past.list.first() else {
            self.tell(Icon::Camera, "Nothing captured yet", "", None);
            return;
        };
        self.reel = Some(Strip {
            chosen: newest.kept.id.clone(),
            rested: std::mem::take(cfg_select! {
                target_os = "macos" => &mut self.desk.resting,
                _ => &mut self.floating.resting,
            })
            .is_some(),
            copied: None,
            find: None,
        });
        self.read_thumbs();
        (self.wake)();
    }

    /// Back to the bar, if that is where someone came from.
    pub(super) fn close_reel(&mut self, back: bool) {
        let Some(strip) = self.reel.take() else {
            return;
        };
        cfg_select! {
            target_os = "macos" => {
                if back && strip.rested {
                    self.rest();
                } else {
                    self.put_away();
                }
            }
            _ => {
                let rests = strip.rested && back || !self.desktop.tray();
                self.floating.resting = rests.then_some(Rest::Asked);
                (self.wake)();
            }
        }
    }

    pub(super) fn keep_choice(&mut self, before: &[Recent]) {
        let Some(strip) = &mut self.reel else { return };
        if self.past.at(&strip.chosen).is_some() {
            return;
        }
        // The one that takes its place.
        let was = before.iter().position(|r| r.kept.id == strip.chosen);
        let last = self.past.list.len().saturating_sub(1);
        match self.past.list.get(was.unwrap_or(0).min(last)) {
            Some(next) => strip.chosen.clone_from(&next.kept.id),
            None => self.close_reel(true),
        }
        self.pick_found();
    }

    /// The ones on the strip, as places in the list.
    fn found(&self) -> Vec<usize> {
        let find = self.reel.as_ref().and_then(|s| s.find.as_ref());
        let find = find.filter(|f| !f.query.is_empty());
        let fits = |r: &Recent| find.is_none_or(|f| f.fits(r));
        let list = self.past.list.iter().enumerate();
        list.filter(|(_, r)| fits(r)).map(|(i, _)| i).collect()
    }

    /// Where one is on the strip.
    fn spot(&self, id: &Id) -> Option<usize> {
        let at = self.past.at(id)?;
        self.found().iter().position(|i| *i == at)
    }

    fn pick_shot(&mut self, index: usize) {
        if let Some(&at) = self.found().get(index)
            && let Some(strip) = &mut self.reel
        {
            strip.chosen.clone_from(&self.past.list[at].kept.id);
            strip.copied = None;
        }
    }

    /// The first one that was found, unless the chosen one is among them.
    fn pick_found(&mut self) {
        let hidden = |s: &Strip| self.spot(&s.chosen).is_none();
        if self.reel.as_ref().is_some_and(hidden) {
            self.pick_shot(0);
        }
    }

    pub(super) fn holds(&self, id: &Id) -> bool {
        self.reel.as_ref().is_some_and(|s| s.chosen == *id)
    }

    pub(super) fn reel_copied(&mut self, id: &Id) {
        let looking = self.looks();
        match &mut self.reel {
            Some(strip) if strip.chosen == *id && !looking => {
                strip.copied = Some(Instant::now() + TOLD)
            }
            _ => self.tell(Icon::Check, "Copied", "Paste it anywhere.", None),
        }
    }

    /// Where its picture is on the screen.
    #[cfg(target_os = "macos")]
    pub(super) fn reel_place(&self, id: &Id) -> Option<Spot> {
        self.reel.as_ref()?;
        self.film()?.picture(self.spot(id)?)
    }

    #[cfg(target_os = "linux")]
    pub(super) fn reel_place(&self, id: &Id) -> Option<crate::draw::Rect> {
        self.reel.as_ref()?;
        self.film()?.picture(self.spot(id)?)
    }

    /// The keyboard belongs to the strip again. On Linux the desktop sees to
    /// that.
    pub(super) fn reel_listens(&self) {
        #[cfg(target_os = "macos")]
        if self.reel.is_some()
            && let Some(bar) = self.film()
        {
            bar.listen();
        }
    }

    /// The keyboard went to something of ours, or it is back already.
    fn reel_waits(&self) -> bool {
        let film = self.film();
        let ours = film.is_some_and(|film| film.dragging() || film.has_keys());
        cfg_select! {
            target_os = "macos" => ours || self.looks() || self.shelf.sharing(),
            _ => ours || self.looks(),
        }
    }

    /// Returns when "Copied" was there for long enough.
    pub(super) fn poll_reel(&mut self) -> Option<Duration> {
        self.read_words();
        let strip = self.reel.as_ref()?;
        if let Some(until) = strip.copied {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                self.close_reel(false);
                return None;
            }
            return Some(left);
        }
        match self.film().and_then(|film| film.dropped()) {
            Some(Outcome::Dropped) => self.close_reel(false),
            Some(Outcome::Returned) => self.reel_listens(),
            None => {}
        }
        let strip = self.reel.as_ref()?;
        if let Some(find) = &strip.find
            && let Some(left) = find.patience().filter(|left| !left.is_zero())
        {
            return Some(left);
        }
        // The percentage while a long recording is read.
        let reading = self.shelf.items.iter().find(|i| i.id == strip.chosen)?;
        reading.percent().map(|_| Duration::from_millis(200))
    }

    pub(super) fn reel_press(&mut self, press: Press) -> Result<()> {
        let Some(strip) = &self.reel else {
            return Ok(());
        };
        let now = self.spot(&strip.chosen).unwrap_or(0);
        let last = self.found().len().saturating_sub(1);
        match press {
            Press::Choose(index) => self.pick_shot(index),
            Press::Turn(turn) => self.pick_shot(match turn {
                Turn::Back => now.saturating_sub(1),
                Turn::On => (now + 1).min(last),
                Turn::First => 0,
                Turn::Last => last,
            }),
            Press::Grab(index) => {
                self.pick_shot(index);
                self.hold(index, false);
            }
            Press::Lift(index) => self.hold(index, true),
            Press::Find => self.find(),
            Press::Typed => {
                let query = self.film().and_then(|bar| bar.query());
                self.look_for(&query.unwrap_or_default());
            }
            Press::Step => {
                // Back from the search first.
                if !self.stop_finding() {
                    self.close_reel(true);
                }
            }
            Press::Left if self.reel_waits() => {}
            Press::Left => self.close_reel(false),
            Press::Card(tap) => self.do_with_chosen(tap),
            Press::On(index, tap) => {
                self.pick_shot(index);
                self.do_with_chosen(tap);
            }
            Press::Page(on) => {
                if let Some(film) = self.film() {
                    film.page(on);
                }
            }
            #[cfg(target_os = "macos")]
            Press::Empty => self.delete_all()?,
            // Settings ask before all of them go.
            #[cfg(target_os = "linux")]
            Press::Empty => {}
            // They belong to the bar without the strip.
            Press::Shots
            | Press::Film(_)
            | Press::Swap
            | Press::Aim(_)
            | Press::Flip(_)
            | Press::Delay
            | Press::Wait(_)
            | Press::Closed
            | Press::Go
            | Press::Hide
            | Press::Color(_)
            | Press::Elsewhere
            | Press::Away
            | Press::Now
            | Press::Pause
            | Press::Mark
            | Press::Draw
            | Press::Again
            | Press::Discard
            | Press::Keep
            | Press::Stop
            | Press::Roll
            | Press::Finish
            | Press::News => {}
            #[cfg(not(target_os = "macos"))]
            Press::Size => {}
        }
        Ok(())
    }

    /// Get the file ready for a drag. Most apps want one, not a promise.
    fn hold(&mut self, index: usize, sure: bool) {
        let Some(recent) = self.found().get(index).map(|i| &self.past.list[*i]) else {
            return;
        };
        let kept = recent.kept.clone();
        let thumb = self.past.thumb(recent);
        let small = thumb.and_then(|t| t.picture.clone());
        if !sure && matches!(&kept.entry, Entry::Take(take) if take.size() > LIGHT) {
            return;
        }
        let ext = match &kept.entry {
            Entry::Image(_) => "png",
            Entry::Take(_) => "mp4",
        };
        let name = format!("{}.{ext}", kept.title);
        let item = self.reopen(kept);
        let parcel = item.parcel.get_or_insert_with(|| Parcel::new(name)).clone();
        if let Some(small) = small {
            parcel.picture.fill(small);
        }
        if let Some(film) = self.film() {
            film.offer(index, &parcel);
        }
    }

    /// Someone looks at this one in the strip, and wants to see the next.
    pub(super) fn look_beside(&mut self, id: &Id, turn: Press) {
        if !self.holds(id) {
            return;
        }
        if let Err(e) = self.reel_press(turn) {
            return self.fail(e);
        }
        if !self.holds(id) {
            self.do_with_chosen(Tap::Look);
        }
        (self.wake)();
    }

    /// Someone looks at this one, from its card or from the strip.
    pub(super) fn do_with(&mut self, id: &Id, tap: Tap) {
        match self.shelf.items.iter_mut().find(|i| i.id == *id) {
            Some(item) if item.on_card() => item.waiting.push_back(tap),
            _ => self.do_with_chosen(tap),
        }
    }

    /// The buttons and keys of the strip.
    pub(super) fn do_with_chosen(&mut self, tap: Tap) {
        let Some(strip) = &self.reel else { return };
        // Not one that the search hides.
        let shown = self.past.at(&strip.chosen);
        let shown = shown.filter(|_| self.spot(&strip.chosen).is_some());
        let Some(recent) = shown.map(|i| &self.past.list[i]) else {
            return;
        };
        let kept = recent.kept.clone();
        let id = kept.id.clone();
        match tap {
            Tap::Edit => {
                self.close_reel(false);
                self.edit_recent(kept);
            }
            Tap::Trash => {
                let item = self.reopen(kept);
                item.waiting.clear();
                let at = self.shelf.items.iter().position(|i| i.id == id);
                if let Some(at) = at {
                    let item = self.shelf.items.remove(at);
                    self.throw_away(at, item);
                }
                if let Err(e) = self.load_takes() {
                    self.fail(e);
                }
            }
            tap => {
                #[cfg(target_os = "macos")]
                let place = self.reel_place(&id);
                let item = self.reopen(kept);
                item.waiting.push_back(tap);
                #[cfg(target_os = "macos")]
                if !item.on_card() {
                    item.at = place;
                }
                if matches!(tap, Tap::Pin | Tap::Text | Tap::Changes) {
                    self.close_reel(false);
                }
            }
        }
        (self.wake)();
    }

    pub(super) fn edit_recent(&mut self, kept: Kept) {
        let Kept { id, title, entry } = kept;
        let on = self.shelf.items.iter().position(|i| i.id == id);
        if let Some(at) = on
            && self.shelf.items[at].on_card()
        {
            self.shelf.items[at].waiting.push_back(Tap::Edit);
            return;
        }
        if !self.clear_editor() {
            return;
        }
        let on = self.shelf.items.iter().position(|i| i.id == id);
        if let Some(at) = on {
            let item = self.shelf.items.remove(at);
            self.let_go(item, false);
        }
        match entry {
            Entry::Image(still) => {
                self.load(move |work| Ok(open::Opened::Image(still.open(work)?, title)));
            }
            Entry::Take(take) => self.restore(take),
        }
    }

    pub(super) fn reel_view(&self) -> Option<View> {
        use crate::bar::Item as Piece;
        let strip = self.reel.as_ref()?;
        let found = self.found();
        let at = self.past.at(&strip.chosen)?;
        let chosen = found.iter().position(|i| *i == at);
        let recent = &self.past.list[at];
        let stills = found.iter().map(|i| {
            let r = &self.past.list[*i];
            let known = self.past.known(r);
            let Shape { ratio, tiny } = known.map_or(r.shape, |(t, _)| t.shape);
            Still {
                name: r.kept.title.clone(),
                ratio,
                tiny,
                movie: r.movie(),
                length: known.map_or(String::new(), |(t, _)| t.length.clone()),
                picture: known.and_then(|(_, image)| image.clone()),
            }
        });
        let find = strip.find.as_ref();
        let none = find.map_or(String::new(), |find| find.news(self.past.list.len()));
        let reel = Reel {
            stills: stills.collect(),
            chosen: chosen.unwrap_or(usize::MAX),
            none,
        };
        let item = self.shelf.items.iter().find(|i| i.id == recent.kept.id);
        let when = match item
            .filter(|i| !i.waiting.is_empty())
            .and_then(Item::percent)
        {
            Some(percent) if percent > 0 => format!("Getting it ready, {percent}%"),
            _ => crate::ui::age(recent.at),
        };
        let part = |tap, face, icon, label: &str, about: &str, keys: &str| {
            let spec = Spec::new(Press::Card(tap), face, icon, label, about);
            Piece::Part(spec.keys(keys))
        };
        let copy = if strip.copied.is_some() {
            part(Tap::Copy, Face::Done, Some(Icon::Check), "Copied", "", "")
        } else {
            part(
                Tap::Copy,
                Face::Main,
                Some(Icon::Copy),
                "Copy",
                "",
                keys!("⌘C", "Ctrl+C"),
            )
        };
        let movie = recent.movie();
        let more = Spec::new(
            Press::Card(Tap::More),
            Face::Round,
            Some(Icon::More),
            "",
            "More",
        );
        let more = more.menu(crate::bar::deeds(movie, true, Press::Card));
        let mut items = vec![Piece::Name(recent.kept.title.clone(), when), Piece::Spring];
        if find.is_some() {
            items[0] = Piece::Find;
        } else {
            let look = Spec::new(Press::Find, Face::Round, Some(Icon::Search), "", "Search");
            items.push(Piece::Part(look.keys(keys!("⌘F", "Ctrl+F"))));
        }
        if chosen.is_some() {
            items.push(Piece::Part(more));
            if Tap::Look.here() {
                items.push(part(
                    Tap::Look,
                    Face::Plain,
                    None,
                    "Quick Look",
                    "",
                    "Space",
                ));
            }
            let keys = keys!("⏎", "Enter");
            items.extend([part(Tap::Edit, Face::Plain, None, "Edit", "", keys), copy]);
        }
        let away = self.film().is_some_and(|film| film.dragging());
        Some(View {
            reel: Some(reel),
            keyed: true,
            // So someone can reach what is behind it.
            aside: away,
            ..View::new(Name::Reel, items)
        })
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use std::time::SystemTime;

    pub fn recent(title: &str, id: impl FnOnce(media::Still) -> Id) -> Recent {
        let still = media::Still::at(title.into());
        Recent {
            at: SystemTime::UNIX_EPOCH,
            kept: Kept {
                id: id(still.clone()),
                title: title.into(),
                entry: Entry::Image(still),
            },
            shape: Shape::of(100, 100),
            edited: None,
        }
    }

    /// Captures were told apart by their names. A picture that someone opened
    /// can have the name of a recording, and then the wrong one was deleted.
    #[test]
    fn captures_with_the_same_name_stay_apart() {
        let past = Past {
            list: vec![
                recent("Recording", |_| Id::Take(SystemTime::UNIX_EPOCH)),
                recent("Recording", Id::Image),
            ],
            ..Past::default()
        };
        let picture = past.list[1].kept.id.clone();
        assert_eq!(past.at(&picture), Some(1));
    }
}
