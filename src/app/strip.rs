//! The bar while a recording runs on Linux. Our window is away then, so it
//! floats on its own, wherever the desktop lets something float.
use super::{
    floating::{Drawn, Panel},
    *,
};
use crate::{
    bar::{Hint, Item},
    linux::veil::{Unseen, Veil},
    ui::{Strip, berth},
};
use capture::Spot;
use snipbara_engine::{AudioLevels, errors::Note};

pub(super) struct Shown {
    panel: Panel,
    /// What it showed the last time.
    view: Option<View>,
    /// It is empty until this is here.
    unseen: Option<Unseen>,
    /// Nothing of it shows any more.
    gone: bool,
}

#[derive(PartialEq)]
struct View {
    items: Vec<Item>,
    hint: Vec<Hint>,
    levels: AudioLevels,
    lit: bool,
    /// What it says can't wait.
    warn: bool,
}

impl App {
    /// Bring it up to date. Returns when it changes by itself.
    pub(super) fn sync_strip(&mut self) -> Option<Duration> {
        let live = match &self.now {
            Now::Recording(live) if live.shot.hides_window() => live,
            Now::Counting(counting) if counting.runs() => {
                let view = View {
                    items: counting::waiting(),
                    hint: vec![],
                    levels: AudioLevels::default(),
                    lit: false,
                    warn: false,
                };
                let spot = counting.shot.spot;
                let moves = self.show_strip(view, spot, false).unwrap_or_else(|e| {
                    note!("No bar for this countdown: {e:#}");
                    self.floating.strip = None;
                    None
                });
                let tip = self.floating.strip.as_ref();
                let tip = tip.and_then(|shown| shown.panel.patience());
                return [tip, moves].into_iter().flatten().min();
            }
            Now::Scrolling(scroll) => {
                let keys = self.stop_keys();
                let view = View {
                    items: scroll.items(keys.as_deref()),
                    hint: vec![scroll.hint()],
                    levels: AudioLevels::default(),
                    lit: false,
                    warn: scroll.strayed(),
                };
                let spot = scroll.shot.spot;
                let never = self.floating.veil.as_ref().is_none_or(Veil::never);
                let moves = self.show_strip(view, spot, never).unwrap_or_else(|e| {
                    note!("No bar for this page: {e:#}");
                    self.floating.strip = None;
                    None
                });
                let tip = self.floating.strip.as_ref();
                let tip = tip.and_then(|shown| shown.panel.patience());
                return [tip, moves].into_iter().flatten().min();
            }
            // It stays for the recording that comes.
            Now::Counting(_) => return None,
            _ => return self.strip_leaves(),
        };
        let never = self.floating.veil.as_ref().is_none_or(Veil::never);
        let asking = live.asking.is_some();
        let now = Instant::now();
        let hint = steer::hint(live, self.floating.hiding.len());
        let items = if asking {
            steer::question(live)
        } else {
            self.running(live)
        };
        let lit = live.clock.elapsed().is_some_and(|t| t.as_secs() % 2 == 0);
        let view = View {
            items,
            hint,
            levels: live.heard(),
            lit,
            warn: false,
        };
        let spot = live.shot.spot;
        let told = live.told.checked_duration_since(now);
        let moves = self.show_strip(view, spot, never).unwrap_or_else(|e| {
            note!("No bar for this recording: {e:#}");
            self.floating.strip = None;
            None
        });
        let tip = self.floating.strip.as_ref();
        let tip = tip.and_then(|shown| shown.panel.patience());
        [told, tip, moves].into_iter().flatten().min()
    }

    /// Nobody records any more, so it goes. Something new needs its place.
    fn strip_leaves(&mut self) -> Option<Duration> {
        let unwatched = self.unwatched();
        let floating = &mut self.floating;
        let (Some(Some(floats)), Some(shown)) = (&mut floating.floats, &mut floating.strip) else {
            return None;
        };
        let heard = shown.panel.listen(floats);
        let view = shown.view.as_ref().filter(|_| unwatched && !heard.closed());
        let (Some(view), false) = (view, shown.gone) else {
            floating.strip = None;
            return None;
        };
        if let Some(early) = shown.panel.early() {
            return Some(early);
        }
        let step = shown.panel.step(floats);
        let gone = &mut shown.gone;
        let drawn = shown.panel.draw(&mut self.canvas, floats, |c, ui| {
            let strip = view.strip(true, step);
            let (_, moves) = ui.strip(c, &strip, &Unseen::unwatched());
            *gone = !moves;
            Drawn {
                body: vec![],
                moves: true,
            }
        });
        drawn.or_note("The bar goes at once");
        Some(Duration::from_millis(20))
    }

    /// Returns when the next picture of a motion is due.
    fn show_strip(
        &mut self,
        view: View,
        spot: Option<Spot>,
        never: bool,
    ) -> Result<Option<Duration>> {
        // Nothing looks at the screen while the time runs.
        let unwatched = self.unwatched();
        let k = self.enlarged() as f32;
        let floating = &mut self.floating;
        let Some(Some(floats)) = &mut floating.floats else {
            return Ok(None);
        };
        let shown = match &mut floating.strip {
            Some(shown) => shown,
            None => {
                let (screen, zone) = (spot.and_then(|s| s.screen), spot.and_then(|s| s.at));
                let screen = floats.screen(screen).context("No screen")?;
                let room = (screen.w / k, screen.h / k);
                let (place, clear) = berth(room, zone.map(|zone| zone.times(1. / k)));
                let middle = place == berth(room, None).0;
                let place = place.times(k);
                if never && !clear {
                    return Ok(None);
                }
                let float = floats.open(screen, place, false)?;
                let mut panel = Panel::new(float, k, floating.veil.as_ref());
                // Where someone just chose.
                if spot.is_some() && middle {
                    panel.ui.takes_over();
                }
                floating.strip.insert(Shown {
                    panel,
                    view: None,
                    // The area counts from the corner of its screen.
                    unseen: Unseen::beside(place, zone),
                    gone: false,
                })
            }
        };
        let heard = shown.panel.listen(floats);
        anyhow::ensure!(!heard.closed(), "The desktop has closed it");
        shown.panel.fresh |= shown.view.as_ref() != Some(&view);
        // The desktop only hides what is on the screen, so an empty one comes
        // first.
        if shown.unseen.is_none() {
            let veil = floating.veil.as_ref();
            shown.unseen = veil.and_then(|veil| veil.covers(floats.size(&shown.panel.float)));
            shown.panel.fresh |= shown.unseen.is_some();
        }
        let nobody = unwatched.then(Unseen::unwatched);
        let early = shown.panel.early();
        if shown.panel.fresh && early.is_none() {
            let step = shown.panel.step(floats);
            let strip = view.strip(false, step);
            let unseen = nobody.as_ref().or(shown.unseen.as_ref());
            shown.panel.draw(&mut self.canvas, floats, |c, ui| {
                let Some(unseen) = unseen else {
                    return Drawn {
                        body: vec![],
                        moves: false,
                    };
                };
                let (body, moves) = ui.strip(c, &strip, unseen);
                ui.finish(c);
                Drawn {
                    body: vec![body],
                    moves,
                }
            })?;
            shown.view = Some(view);
        }
        if let Some(action) = heard.clicked {
            self.act(action);
            (self.wake)();
        }
        Ok(early)
    }
}

impl View {
    fn strip(&self, over: bool, step: f64) -> Strip<'_> {
        Strip {
            items: &self.items,
            hint: if over { &[] } else { &self.hint },
            levels: self.levels,
            lit: self.lit,
            warn: self.warn,
            over,
            newest: None,
            step,
        }
    }
}
