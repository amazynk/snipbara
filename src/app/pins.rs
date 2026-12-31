//! Pictures that someone pinned above every other window, and the bigger look
//! at a capture.
use super::{
    news::Offer,
    past::Kept,
    sharing::{Paste, pasteable},
    shelf::Shelf,
    *,
};
#[cfg(target_os = "macos")]
use crate::{bar::Press, macos::pin::Pin};
use crate::{bar::Tap, icons::Icon};
#[cfg(target_os = "linux")]
use pinned::Pin;
use std::time::SystemTime;

/// Where a picture comes from when it gets pinned, on the screen.
#[cfg(target_os = "macos")]
pub(super) type From = Option<objc2_core_foundation::CGRect>;
/// The same, and the screen for one that comes from nowhere.
#[cfg(target_os = "linux")]
pub(super) type From = (Option<crate::draw::Rect>, Option<(i32, i32)>);

#[derive(Default)]
pub(super) struct Pins {
    all: Vec<Pinned>,
    /// A pinned picture on its way to the clipboard.
    copying: Option<Job<Paste>>,
}

/// A picture above the other windows.
struct Pinned {
    pin: Pin,
    picture: Frame,
    /// To edit it, and to notice when someone did.
    kept: Option<Kept>,
    edited: Option<SystemTime>,
    reading: Option<Job<Frame>>,
}

impl Shelf {
    pub fn unlock_pins(&self) {
        self.pins.all.iter().for_each(|p| p.pin.unlock());
    }

    pub fn remove_pins(&mut self) {
        self.pins.all.drain(..).for_each(|p| p.pin.leave());
    }

    /// Whether there are any, and whether clicks go through one of them.
    pub fn pinned(&self) -> (bool, bool) {
        let pins = &self.pins.all;
        (!pins.is_empty(), pins.iter().any(|p| p.pin.locked()))
    }
}

impl App {
    // ------------------------------------------------------------- pinned

    pub(super) fn pin(
        &mut self,
        clip: Clip,
        picture: Frame,
        title: &str,
        from: From,
    ) -> Result<()> {
        let (nth, k) = (self.shelf.pins.all.len(), self.enlarged());
        // One from the last days can be edited again later.
        let kept = Kept::of(&clip, title.to_owned());
        let editable = kept.is_some();
        let wake = self.wake.clone();
        #[cfg(target_os = "macos")]
        let pin = Pin::show(&picture, title, editable, from, nth, k, wake)?;
        #[cfg(target_os = "linux")]
        let pin = Pin::show(&picture, editable, from, nth, k, wake);
        #[cfg(target_os = "linux")]
        self.floating.pinned.add(&pin);
        self.shelf.pins.all.push(Pinned {
            pin,
            picture,
            edited: kept.as_ref().and_then(|kept| kept.entry.edited()),
            kept,
            reading: None,
        });
        Ok(())
    }

    /// Someone may have edited what is pinned.
    pub(super) fn refresh_pins(&mut self) {
        for pinned in &mut self.shelf.pins.all {
            let Some(Kept { entry, .. }) = &pinned.kept else {
                continue;
            };
            let edited = entry.edited();
            if edited != pinned.edited {
                pinned.edited = edited;
                let entry = entry.clone();
                pinned.reading = Some(jobs::work(self.wake.clone(), move |work| {
                    entry.picture(work)
                }));
            }
        }
    }

    pub(super) fn poll_pins(&mut self) -> Option<Duration> {
        let mut next = None;
        for mut pinned in std::mem::take(&mut self.shelf.pins.all) {
            if let Some(result) = jobs::finished(&mut pinned.reading) {
                let shown = result.and_then(|picture| {
                    pinned.pin.update(&picture)?;
                    pinned.picture = picture;
                    Ok(())
                });
                if let Err(e) = shown {
                    // Deleted, so there is nothing left to edit.
                    note!("A pinned picture stays as it was: {e:#}");
                }
            }
            let taps: Vec<_> = std::iter::from_fn(|| pinned.pin.next()).collect();
            if taps.into_iter().all(|tap| self.pin_tapped(&pinned, tap)) {
                next = [next, pinned.pin.tick()].into_iter().flatten().min();
                self.shelf.pins.all.push(pinned);
            } else {
                pinned.pin.leave();
            }
        }
        if let Some(result) = jobs::finished(&mut self.shelf.pins.copying) {
            let copied = result.and_then(|image| self.copy_picture(image));
            match copied {
                Ok(()) => self.tell(Icon::Check, "Copied", "Paste it anywhere.", None),
                Err(e) => self.fail(e),
            }
        }
        #[cfg(target_os = "macos")]
        {
            let (any, locked) = self.shelf.pinned();
            self.menus.pins(any, locked);
        }
        next
    }

    /// False if it leaves.
    fn pin_tapped(&mut self, pinned: &Pinned, tap: Tap) -> bool {
        match tap {
            Tap::Close => return false,
            Tap::Copy => {
                let image = pinned.picture.clone();
                self.shelf.pins.copying = Some(jobs::work(self.wake.clone(), move |work| {
                    pasteable(&image, work)
                }));
            }
            Tap::Lock => {
                pinned.pin.lock();
                let text = cfg_select! {
                    target_os = "macos" => "Clicks go through. Unlock it from the menu bar.",
                    _ => "Clicks go through. Unlock it from the tray icon.",
                };
                self.tell(Icon::Lock, "Locked", text, Some(Offer::Unlock));
            }
            Tap::Edit => {
                if let Some(kept) = pinned.kept.clone() {
                    self.edit_recent(kept);
                }
            }
            // A pin has no buttons for these.
            Tap::Agent
            | Tap::Save
            | Tap::Look
            | Tap::More
            | Tap::Share
            | Tap::Text
            | Tap::Hide
            | Tap::Changes
            | Tap::Pin
            | Tap::Trash
            | Tap::Reveal
            | Tap::Dropped
            | Tap::Past => {}
        }
        true
    }

    // ------------------------------------------------------------- looking

    /// Someone looks at one capture.
    #[cfg(target_os = "macos")]
    pub(super) fn looks(&self) -> bool {
        self.shelf.glance.is_some()
    }

    #[cfg(target_os = "macos")]
    /// The bigger look answers to the keys of the capture it shows.
    pub(super) fn poll_glance(&mut self) -> Option<Duration> {
        let (id, glance) = self.shelf.glance.as_ref()?;
        let id = id.clone();
        let (press, wait) = (glance.next(), glance.tick());
        let tap = match press {
            None => return wait,
            Some(press @ Press::Turn(_)) => {
                self.look_beside(&id, press);
                return wait;
            }
            Some(Press::Card(tap)) => tap,
            // It has no buttons.
            Some(_) => return wait,
        };
        if matches!(tap, Tap::Close | Tap::Edit) {
            let (_, glance) = self.shelf.glance.take()?;
            let on = self.shelf.items.iter().find(|i| i.id == id);
            let to = match on.and_then(|i| i.card.as_ref()) {
                Some(card) => Some(card.place()),
                None => self.reel_place(&id),
            };
            glance.close(to.filter(|_| tap == Tap::Close));
            self.reel_listens();
        }
        if tap != Tap::Close {
            self.do_with(&id, tap);
        }
        (self.wake)();
        wait
    }
}
