//! When a tip may come: a moment after the long way, once nothing else is
//! going on.
use super::*;
use crate::{
    capture::Area,
    icons::Icon,
    tips::{Place, Print, Tip, same},
};
use news::Offer;
use snipbara_engine::errors::Note;

/// What someone did stays a moment by itself.
const PAUSE: Duration = Duration::from_millis(1500);

#[derive(Default)]
pub(super) struct Teacher {
    due: Option<Tip>,
    /// Nothing has been going on since then.
    quiet: Option<Instant>,
    /// The last picture of an area.
    print: Option<Print>,
    reading: Option<Job<Print>>,
}

enum Moment {
    Now,
    /// It comes later.
    Wait,
    /// Something else began, so nobody thinks of it any more.
    Over,
}

impl App {
    /// Someone chose this area of a display.
    pub(super) fn chose(&mut self, id: u32, area: Area) {
        let last = self.settings.area.replace((id, area));
        // The last area itself is already the short way.
        let again = last.is_some_and(|last| last != (id, area) && same(last, (id, area)));
        self.teacher.due = None;
        if again {
            self.suggest(Tip::Again);
        }
        self.remember(|s| s.area = Some((id, area)));
    }

    /// Someone took a picture of an area. If it shows the same page as the one
    /// before, they are collecting its parts. If it shows the same thing with a
    /// difference, they may want to know which.
    pub(super) fn compare(&mut self, frame: &Frame, area: Area) {
        let place: Option<Place> = self.settings.area.filter(|(_, last)| *last == area);
        let tips = &self.settings.tips;
        let open = tips.open(Tip::Page) || tips.open(Tip::Changes);
        let Some(place) = place.filter(|_| open) else {
            self.teacher.print = None;
            return;
        };
        let frame = frame.clone();
        let job = jobs::work(self.wake.clone(), move |_| Ok(Print::of(&frame, place)));
        self.teacher.reading = Some(job);
    }

    pub(super) fn suggest(&mut self, tip: Tip) {
        if self.settings.tips.open(tip) {
            self.teacher.due = Some(tip);
            self.teacher.quiet = None;
        }
    }

    /// Whoever uses it needs no tip about it.
    pub(super) fn knows(&mut self, tip: Tip) {
        self.teacher.due.take_if(|due| *due == tip);
        self.remember(|s| s.tips.knows(tip));
    }

    /// Someone finished a drag on the picture. Covering three things by hand
    /// is the long way.
    #[cfg(not(windows))]
    pub(super) fn covered(&mut self) {
        let Some(ed) = self.now.editor() else { return };
        let marks = ed.edit.marks();
        let this = ed.selected.and_then(|i| marks.get(i));
        let hidden = marks.iter().filter(|mark| mark.kind().hides()).count();
        if this.is_some_and(|mark| mark.kind().hides()) && hidden >= 3 {
            self.suggest(Tip::Private);
        }
    }

    fn moment(&self, tip: Tip) -> Moment {
        let calm = |calm: bool| if calm { Moment::Now } else { Moment::Wait };
        #[cfg(not(windows))]
        if tip == Tip::Private {
            return match &self.now {
                Now::Review(open) => calm(
                    self.silent()
                        && open.panel.is_none()
                        && !open.busy()
                        && open.editor.typing.is_none()
                        && !open.editor.dragging(),
                ),
                _ => Moment::Over,
            };
        }
        match (&self.now, tip) {
            (Now::Home, _) => calm(self.silent()),
            (
                Now::Shooting(_)
                | Now::Recording(_)
                | Now::Finishing(_)
                | Now::Counting(_)
                | Now::Waiting(_)
                | Now::Opening(_),
                _,
            ) => Moment::Wait,
            #[cfg(target_os = "macos")]
            (Now::Asking(_), _) => Moment::Wait,
            #[cfg(target_os = "macos")]
            (Now::Picking(_), _) => Moment::Over,
            #[cfg(target_os = "linux")]
            (Now::Choosing(_), _) => Moment::Over,
            (Now::Selecting(_) | Now::Scrolling(_) | Now::Recovering(_) | Now::Review(_), _) => {
                Moment::Over
            }
        }
    }

    pub(super) fn poll_tips(&mut self) -> Option<Duration> {
        if let Some(print) = jobs::finished(&mut self.teacher.reading) {
            let print = print.or_note("The picture can’t be compared")?;
            let before = self.teacher.print.replace(print);
            let both = before.zip(self.teacher.print.as_ref());
            let page = both.as_ref().is_some_and(|(old, new)| new.scrolled(old));
            let other = both.is_some_and(|(old, new)| new.changed(&old));
            if page {
                self.suggest(Tip::Page);
            } else if other {
                self.suggest(Tip::Changes);
            }
        }
        let tip = self.teacher.due?;
        match self.moment(tip) {
            Moment::Now => {}
            Moment::Wait => {
                self.teacher.quiet = None;
                return None;
            }
            Moment::Over => {
                self.teacher.due = None;
                return None;
            }
        }
        let since = *self.teacher.quiet.get_or_insert_with(Instant::now);
        let left = PAUSE.saturating_sub(since.elapsed());
        if !left.is_zero() {
            return Some(left);
        }
        self.teacher.due = None;
        let now = std::time::UNIX_EPOCH.elapsed().map_or(0, |t| t.as_secs());
        if self.settings.tips.due(tip, now) {
            let offer = match tip {
                Tip::Again => None,
                Tip::Page => Some(Offer::Page),
                #[cfg(not(windows))]
                Tip::Private => Some(Offer::Private),
                #[cfg(not(windows))]
                Tip::Changes => Some(Offer::Changes),
            };
            self.remember(|s| s.tips.shown(tip, now));
            self.tell(Icon::Bulb, &tip.says(&self.takes_again()), "", offer);
            // It leaves by itself, which the next round looks after.
            return Some(Duration::ZERO);
        }
        None
    }

    /// The keys that take the last area.
    fn takes_again(&self) -> String {
        #[cfg(target_os = "macos")]
        if let Some(key) = self.settings.key(crate::settings::Global::Again) {
            return crate::settings::label(key);
        }
        #[cfg(target_os = "linux")]
        if let Some(keys) = self.desktop.keys(crate::linux::Watch::Again) {
            return keys;
        }
        crate::bar::RETURN.into()
    }

    /// Nothing else floats on the screen that someone could be busy with.
    #[cfg(target_os = "macos")]
    fn silent(&self) -> bool {
        self.desk.silent() && self.reel.is_none() && self.welcome.is_none()
    }

    /// Nothing else floats on the screen that someone could be busy with.
    /// Where nothing can float, a tip has no place.
    #[cfg(target_os = "linux")]
    fn silent(&self) -> bool {
        let floating = &self.floating;
        floating.floats() && floating.toast.is_none() && floating.strip.is_none()
    }
}
