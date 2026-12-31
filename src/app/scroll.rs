//! A page that is longer than the screen, while someone scrolls through it.
use super::*;
#[cfg(target_os = "macos")]
use crate::macos::{Target, frame::Tone, wheel::Wheel};
use crate::{
    bar::{Face, Hint, Item, Press, part},
    capture::{ScrollCapture, ScrollProgress, Way},
    icons::Icon,
};
use capture::Shot;

/// How long a page may be out of sight before someone is told.
const STRAY: Duration = Duration::from_millis(350);

pub(super) struct Scrolling {
    capture: ScrollCapture,
    pub shot: Shot,
    pub progress: ScrollProgress,
    /// Someone scrolled, and the page can’t be found since then.
    lost: Option<Instant>,
    /// Scrolls the page by itself.
    #[cfg(target_os = "macos")]
    pub wheel: Option<Wheel>,
}

impl Scrolling {
    /// The page went out of sight some time ago, and it takes someone to bring
    /// it back.
    pub fn strayed(&self) -> bool {
        self.lost.is_some_and(|t| t.elapsed() >= STRAY)
    }

    /// It scrolls by itself.
    fn rolls(&self) -> bool {
        cfg_select! {
            target_os = "macos" => self.wheel.is_some(),
            _ => false,
        }
    }

    /// Someone may have scrolled a moment ago. Only macOS says so.
    fn used() -> bool {
        cfg_select! {
            target_os = "macos" => crate::macos::wheel::used(),
            _ => true,
        }
    }

    /// A page that is out of sight for a few frames comes back by itself.
    fn patience(&mut self) -> Option<Duration> {
        if !self.progress.seeking || self.rolls() {
            self.lost = None;
            return None;
        }
        if self.lost.is_none() && Self::used() {
            self.lost = Some(Instant::now());
        }
        match self.lost {
            Some(since) => STRAY.checked_sub(since.elapsed()).filter(|t| !t.is_zero()),
            None => Some(STRAY),
        }
    }

    /// Keep what is there. Without a first picture it goes on.
    pub fn finish(&mut self) {
        #[cfg(target_os = "macos")]
        {
            self.wheel = None;
        }
        if self.capture.progress().height != 0 {
            self.capture.finish();
        }
    }

    /// What the bar offers, with the shortcut that ends it.
    pub fn items(&self, keys: Option<&str>) -> Vec<Item> {
        let height = self.progress.height;
        let ready = height > 0;
        let (say, size) = if ready {
            ("Scroll the page", format!("{height} px"))
        } else {
            ("Getting ready…", String::new())
        };
        let mut done = part(Press::Finish, Face::Main, None, "Done", "");
        done.able = ready;
        if let Some(keys) = keys {
            done = done.keys(keys);
        }
        let mut items = vec![Item::Words(say.into()), Item::Size(size), Item::Rule];
        // Only macOS lets an app do that.
        if cfg!(target_os = "macos") {
            let (icon, title) = if self.rolls() {
                (Icon::Pause, "Stop Scrolling")
            } else {
                (Icon::Scroll, "Scroll for Me")
            };
            let mut roll = part(Press::Roll, Face::Plain, Some(icon), title, "");
            roll.able = ready;
            items.push(Item::Part(roll));
        }
        let away = part(Press::Away, Face::Round, Some(Icon::Close), "", "Cancel");
        items.extend([Item::Part(done), Item::Part(away)]);
        items
    }

    pub fn hint(&self) -> Hint {
        Hint::Say(match self.progress.way {
            _ if !self.strayed() => "Take your time. Everything you scroll past is kept.",
            Some(Way::Down) => "That was too fast. Scroll back up a little until it catches up.",
            Some(Way::Up) => "That was too fast. Scroll back down a little until it catches up.",
            Some(Way::Right) => "That was too fast. Scroll back left a little until it catches up.",
            Some(Way::Left) => "That was too fast. Scroll back right a little until it catches up.",
            None => "That was too fast. Scroll back a little until it catches up.",
        })
    }
}

impl App {
    /// `on` is the pixel that someone clicked, because the page there is meant.
    pub(super) fn scroll_area(
        &mut self,
        begin: record::Begin,
        on: Option<(u32, u32)>,
    ) -> Result<()> {
        self.knows(crate::tips::Tip::Page);
        #[cfg_attr(not(target_os = "macos"), expect(unused_mut))]
        let record::Begin {
            mut shot,
            session,
            area,
        } = begin;
        #[cfg(target_os = "macos")]
        if let Some(t) = &mut shot.target {
            t.crop = area;
        }
        let capture = ScrollCapture::start(session, area, on, self.wake.clone())?;
        #[cfg(target_os = "macos")]
        shot.bracket(Tone::Waiting);
        self.canvas.clear_picture();
        self.go(Now::Scrolling(Box::new(Scrolling {
            capture,
            shot,
            progress: Default::default(),
            lost: None,
            #[cfg(target_os = "macos")]
            wheel: None,
        })));
        Ok(())
    }

    /// The buttons of the bar beside the page.
    #[cfg(target_os = "linux")]
    pub(super) fn press_page(&mut self, press: Press) {
        match press {
            Press::Finish | Press::Stop => self.stop(),
            Press::Step | Press::Away => self.home(),
            // The bar shows none of them now.
            Press::Shots
            | Press::Film(_)
            | Press::Swap
            | Press::Aim(_)
            | Press::Flip(_)
            | Press::Delay
            | Press::Wait(_)
            | Press::Closed
            | Press::Go
            | Press::Size
            | Press::Hide
            | Press::Color(_)
            | Press::Elsewhere
            | Press::Now
            | Press::Pause
            | Press::Mark
            | Press::Draw
            | Press::Again
            | Press::Discard
            | Press::Keep
            | Press::Roll
            | Press::News
            | Press::Card(_)
            | Press::On(..)
            | Press::Empty
            | Press::Page(_)
            | Press::Choose(_)
            | Press::Grab(_)
            | Press::Lift(_)
            | Press::Turn(_)
            | Press::Find
            | Press::Typed
            | Press::Left => {}
        }
    }

    #[cfg(target_os = "macos")]
    pub(super) fn auto_scroll(&mut self) -> Result<()> {
        use crate::macos::{Refusal, grant::Need, refused, wheel};
        let Now::Scrolling(scroll) = &mut self.now else {
            return Ok(());
        };
        if scroll.wheel.take().is_some() || scroll.progress.height == 0 {
            return Ok(());
        }
        if !wheel::allowed() {
            let answer = refused(
                "Let Snipbara scroll the page?",
                "macOS needs your permission first. You can also keep scrolling yourself.",
                Need::Scroll.pane(),
                None,
            );
            if answer == Refusal::Settings {
                self.show_guide(Need::Scroll);
            }
            return Ok(());
        }
        let area = scroll.shot.target.and_then(Target::on_screen);
        let area = area.context("Can’t find the page on the screen")?;
        let page = scroll.capture.handle();
        scroll.wheel = Some(Wheel::start(area, page, self.wake.clone())?);
        Ok(())
    }

    pub(super) fn poll_scroll(&mut self) -> Option<Duration> {
        let Now::Scrolling(scroll) = &mut self.now else {
            return None;
        };
        #[cfg(target_os = "macos")]
        if scroll.wheel.take_if(|w| w.stopped()).is_some() {
            self.window.request_redraw();
        }
        let progress = scroll.capture.progress();
        if scroll.progress != progress {
            scroll.progress = progress;
            self.window.request_redraw();
        }
        let Some(result) = scroll.capture.poll() else {
            return scroll.patience();
        };
        let shot = take!(self, Scrolling)?.shot;
        match result {
            Ok(page) => {
                let place = self.image_place(&shot);
                self.shoot(shot, move |work| Clip::scrolling_png(page, place, work));
            }
            Err(e) => self.call_off(e),
        }
        None
    }
}
