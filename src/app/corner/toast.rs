//! Short news at the bottom of a Linux screen, where the Mac has them too.
use super::super::{
    floating::{Drawn, Floating, Panel},
    news::Offer,
    *,
};
use crate::{
    bar::{Item, Press},
    icons::Icon,
    linux::float::Floats,
    spring::{Feel, Spring},
    ui::NEWS_ROOM,
};

/// It comes from a little lower.
const BELOW: f64 = 22.;
/// Longer words are better off in the list of the desktop.
const LONG: usize = 90;

pub struct Toast {
    pub(in crate::app) panel: Panel,
    items: Vec<Item>,
    offer: Option<Offer>,
    /// Someone has pressed its button.
    taken: bool,
    until: Instant,
    /// How much lower it is than its place, and how much of it shows.
    spring: Spring,
    clear: bool,
}

/// How long it stays now. Someone who is on it is still reading, but not after
/// a press on its button.
fn until(until: Instant, now: Instant, taken: bool, reads: bool) -> Instant {
    if taken {
        until.min(now)
    } else if reads {
        until.max(now + Duration::from_millis(900))
    } else {
        until
    }
}

impl Floating {
    /// How far news are above the edge of the screen. The bar and the strip of
    /// earlier captures stay visible below them.
    fn rise(&self, k: f32) -> f32 {
        const BAR: f32 = 96.;
        if self.film.is_some() {
            (BAR + crate::reel::TALL as f32) * k
        } else if self.strip.is_some() || self.resting.is_some() {
            BAR * k
        } else {
            0.
        }
    }
}

impl App {
    /// Short news. The words in quotes are someone else's.
    pub(in crate::app) fn tell(
        &mut self,
        icon: Icon,
        text: &str,
        quote: &str,
        offer: Option<Offer>,
    ) {
        self.prepare_floating();
        self.floating.toast = None;
        if self.floating.floats() && text.chars().count() <= LONG {
            let (items, time) = news::line(icon, text, quote, offer.as_ref());
            match self.toast(items, time, offer) {
                Ok(toast) => {
                    self.floating.toast = Some(toast);
                    (self.wake)();
                    return;
                }
                Err(e) => note!("No news: {e:#}"),
            }
        }
        let between = if quote.is_empty() { "" } else { " " };
        crate::linux::say("Snipbara", &format!("{text}{between}{quote}"));
    }

    fn toast(&self, items: Vec<Item>, time: Duration, offer: Option<Offer>) -> Result<Toast> {
        let floating = &self.floating;
        let Some(Some(floats)) = &floating.floats else {
            anyhow::bail!("Nothing can float");
        };
        let screen = floats.screen(None).context("No screen")?;
        let k = self.enlarged() as f32;
        let size = ((NEWS_ROOM.0 * k).round(), (NEWS_ROOM.1 * k).round());
        let float = floats.open_low(screen, size, floating.rise(k), false)?;
        Ok(Toast {
            panel: Panel::new(float, k, floating.veil.as_ref()),
            items,
            offer,
            taken: false,
            until: Instant::now() + time,
            spring: Spring::still([0., BELOW, 0., 0., 0.]),
            clear: false,
        })
    }

    /// The news still offers to bring something back.
    pub(in crate::app) fn may_undo(&self) -> bool {
        let toast = self.floating.toast.as_ref();
        toast.is_some_and(|toast| toast.offer == Some(Offer::Undo) && Instant::now() < toast.until)
    }

    /// Something new begins.
    pub(in crate::app) fn clear_news(&mut self) {
        self.floating.toast = None;
    }

    pub(in crate::app) fn sync_toast(&mut self) -> Result<Option<Duration>> {
        let unwatched = self.unwatched();
        let Some(toast) = &self.floating.toast else {
            return Ok(None);
        };
        let proof = self.floating.unseen(&toast.panel.float, unwatched);
        let (stage, k) = (self.now.stage(), self.enlarged() as f32);
        let floating = &mut self.floating;
        let rise = floating.rise(k);
        let (Some(Some(floats)), Some(toast)) = (&mut floating.floats, &mut floating.toast) else {
            return Ok(None);
        };
        if toast.panel.float.rise != rise {
            Floats::lift(&mut toast.panel.float, rise);
        }
        let heard = toast.panel.listen(floats);
        anyhow::ensure!(!heard.closed(), "The desktop has closed it");
        let pressed = heard.clicked == Some(Action::Bar(Press::News));
        let now = Instant::now();
        // Or something else goes on by now, and the button would do nothing.
        toast.taken |= pressed || toast.offer.as_ref().is_some_and(|o| !o.holds(stage));
        let reads = toast.panel.ui.mouse.0 >= 0.;
        toast.until = until(toast.until, now, toast.taken, reads);
        let stays = now < toast.until;
        toast.panel.fresh |= toast.clear != proof.is_some();
        toast.clear = proof.is_some();
        let mut wait = toast.until.checked_duration_since(now);
        if toast.panel.size(floats).is_some() {
            // It comes up, and later it goes where it is.
            let (to, feel) = if stays {
                ([0., 0., 0., 0., 1.], Feel::SETTLE)
            } else {
                let [x, y, w, h, _] = toast.spring.now();
                ([x, y, w, h, 0.], Feel::QUICK)
            };
            if toast.spring.end()[4] != to[4] {
                toast.spring.aim(to, feel);
                toast.panel.fresh = true;
            }
            if let Some(early) = toast.panel.early() {
                wait = Some(early);
            } else if toast.panel.fresh {
                let moves = toast.spring.advance(toast.panel.step(floats));
                let (items, at) = (&toast.items, toast.spring.now());
                toast.panel.draw(&mut self.canvas, floats, |c, ui| {
                    let Some(proof) = &proof else {
                        return Drawn {
                            body: vec![],
                            moves,
                        };
                    };
                    let body = ui.brief(c, items, at, proof);
                    ui.finish(c);
                    Drawn {
                        body: if stays { vec![body] } else { vec![] },
                        moves,
                    }
                })?;
            }
        }
        let over = !stays && !toast.spring.moving();
        let offer = pressed.then(|| toast.offer.take()).flatten();
        if over {
            self.floating.toast = None;
            // Nobody can bring it back any more.
            (self.wake)();
        }
        if let Some(offer) = offer {
            self.take_up(offer)?;
        }
        Ok(wait)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The pointer is still on the button right after a press, so the news
    /// stayed and offered to recover what was open already.
    #[test]
    fn news_go_once_their_button_is_pressed() {
        let now = Instant::now();
        let end = now + Duration::from_millis(400);
        assert!(until(end, now, false, true) > end);
        assert_eq!(until(end, now, false, false), end);
        let pressed = until(end, now, true, true);
        let later = now + Duration::from_millis(16);
        assert!(pressed <= now && until(pressed, later, true, true) <= now);
    }
}
