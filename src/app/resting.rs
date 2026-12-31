//! The bar that waits at the bottom of a Linux screen, like on the Mac. It also
//! says how far a recording is that is put together again. The window only comes
//! for something that needs it, like the editor. Where nothing can float the
//! window has to do, and with a screen reader, which knows nothing else of
//! ours.
use super::{
    floating::{Drawn, Panel},
    past::Version,
    *,
};
use crate::{
    bar::{Around, Item, Press, choices, letter, recovering},
    capture::Ask,
    draw::rect,
    linux::{
        float::{Felt, Floats, Stroke},
        veil::Unseen,
    },
    plan::Aim,
    ui::{Strip, rests},
};
use snipbara_engine::AudioLevels;

/// Most recordings are open before anybody could read that.
const BRIEF: Duration = Duration::from_millis(300);

pub(super) struct Resting {
    pub panel: Panel,
    items: Vec<Item>,
    /// The newest capture, and where its picture was loaded.
    newest: Option<(Version, [f32; 4])>,
    /// What someone types comes here, so the letters work.
    keyed: bool,
    /// It came without asking for the keyboard.
    quiet: bool,
    /// Nothing of it shows any more.
    gone: bool,
}

impl App {
    /// Whether the bar can wait on the screen instead of the window.
    pub(super) fn may_rest(&self) -> bool {
        self.floating.floats() && !self.reader.active()
    }

    /// Between captures the bar is what someone gets who asks for Snipbara.
    pub(super) fn show_bar(&mut self) {
        self.wait_as(Rest::Asked);
    }

    pub(super) fn wait_as(&mut self, rest: Rest) {
        self.floating.resting = Some(rest);
        (self.wake)();
    }

    /// The bar goes. Without a tray nobody could get Snipbara back, so it ends
    /// like it does with its window.
    fn hide_bar(&mut self) {
        self.leave_bar();
        self.close_window();
    }

    /// Someone called all of it off, so nothing comes back.
    pub(super) fn leave_bar(&mut self) {
        if self.desktop.tray() {
            self.floating.resting = None;
        }
    }

    /// Get the bar and the news above it out of the next picture. Where the
    /// desktop keeps them out by itself they stay, until the same bar comes
    /// with the choice. Returns whether one of them was on the screen until
    /// now.
    pub(super) fn clear_bar(&mut self) -> bool {
        let floating = &mut self.floating;
        let shows = |panel: &Panel| floating.unseen(&panel.float, false).is_none();
        let bar = floating
            .rest
            .as_ref()
            .is_some_and(|rest| shows(&rest.panel));
        let news = floating
            .toast
            .as_ref()
            .is_some_and(|toast| shows(&toast.panel));
        if bar {
            floating.rest = None;
        }
        if news {
            floating.toast = None;
        }
        bar || news
    }

    /// Bring it up to date. Returns when it changes by itself.
    pub(super) fn sync_rest(&mut self) -> Option<Duration> {
        if self.floating.resting.is_some() && self.reader.active() {
            self.floating.resting = None;
            if matches!(self.now, Now::Home) {
                self.window.show(None);
            }
        }
        let shows = match &self.now {
            Now::Home => self.floating.resting.is_some() && self.reel.is_none(),
            Now::Recovering(recovering) if self.window.away() => {
                if let Some(left) = BRIEF.checked_sub(recovering.since.elapsed()) {
                    self.hold_bar();
                    return Some(left + Duration::from_millis(1));
                }
                true
            }
            // What comes next has the same bar at the same place.
            Now::Waiting(waiting) if !waiting.shot.sample() => {
                self.hold_bar();
                return None;
            }
            Now::Choosing(_) if self.overlaid() => {
                self.hold_bar();
                return None;
            }
            Now::Waiting(_)
            | Now::Choosing(_)
            | Now::Counting(_)
            | Now::Opening(_)
            | Now::Selecting(_)
            | Now::Shooting(_)
            | Now::Recovering(_)
            | Now::Scrolling(_)
            | Now::Recording(_)
            | Now::Finishing(_)
            | Now::Review(_) => {
                // It was where this came from.
                self.floating.resting = None;
                false
            }
        };
        let result = if shows {
            self.show_rest()
        } else {
            self.rest_leaves()
        };
        result.unwrap_or_else(|e| {
            note!("No bar between captures: {e:#}");
            self.floating.rest = None;
            if self.floating.resting.take().is_some() {
                self.window.show(None);
            }
            None
        })
    }

    /// Nobody can press it now.
    fn hold_bar(&mut self) {
        let floating = &mut self.floating;
        if let (Some(Some(floats)), Some(rest)) = (&mut floating.floats, &mut floating.rest) {
            rest.panel.listen(floats);
        }
    }

    fn rest_leaves(&mut self) -> Result<Option<Duration>> {
        let unwatched = self.unwatched();
        let floating = &mut self.floating;
        let (Some(Some(floats)), Some(rest)) = (&mut floating.floats, &mut floating.rest) else {
            return Ok(None);
        };
        let closed = rest.panel.listen(floats).closed();
        if rest.gone || closed || !unwatched {
            floating.rest = None;
            return Ok(None);
        }
        if let Some(early) = rest.panel.early() {
            return Ok(Some(early));
        }
        rest.draw(&mut self.canvas, floats, true)?;
        Ok(Some(Duration::from_millis(20)))
    }

    fn show_rest(&mut self) -> Result<Option<Duration>> {
        let past = self.has_recents().then_some(None);
        let more = match &self.floating.floats {
            Some(Some(floats)) => floats.screens().len() > 1,
            _ => false,
        };
        let (mut items, mut wait) = match &self.now {
            Now::Recovering(now) => (
                recovering(now.again, now.job.percent()),
                Some(Duration::from_millis(100)),
            ),
            _ => {
                let around = Around {
                    past,
                    more,
                    floats: true,
                };
                (choices(self.settings.plan, None, around), None)
            }
        };
        let newest = self.newest();
        let k = self.enlarged() as f32;
        let floating = &mut self.floating;
        let Some(Some(floats)) = &mut floating.floats else {
            return Ok(None);
        };
        let rest = match &mut floating.rest {
            Some(rest) => rest,
            None => {
                let screen = floats.screen(None).context("No screen")?;
                let quiet = floating.resting == Some(Rest::Back);
                let place = rests((screen.w / k, screen.h / k)).times(k);
                let float = floats.open(screen, place, !quiet)?;
                let mut panel = Panel::new(float, k, floating.veil.as_ref());
                if std::mem::take(&mut floating.handed) {
                    panel.ui.takes_over();
                }
                floating.rest.insert(Resting {
                    panel,
                    items: vec![],
                    newest: None,
                    keyed: false,
                    quiet,
                    gone: false,
                })
            }
        };
        rest.gone = false;
        let heard = rest.panel.listen(floats);
        anyhow::ensure!(!heard.closed(), "The desktop has closed it");
        let mut presses: Vec<_> = heard.clicked.into_iter().collect();
        let mut longer = false;
        for (felt, _) in heard.felt {
            match felt {
                Felt::Key(stroke) => match key(stroke) {
                    // A list needs a click to open.
                    Some(Action::Bar(Press::Delay)) => longer = true,
                    press => presses.extend(press),
                },
                Felt::Keyed(keyed) => rest.keyed = keyed,
                // Someone uses it, so its letters work from now on.
                Felt::Pressed(true) if floating.resting.is_some() => {
                    floating.resting = Some(Rest::Asked);
                }
                Felt::At(_)
                | Felt::Pressed(_)
                | Felt::Asked
                | Felt::Up(_)
                | Felt::Turned(_)
                | Felt::Closed
                | Felt::Left
                | Felt::Draw
                | Felt::Next
                | Felt::Held(_) => {}
            }
        }
        if rest.quiet && floating.resting != Some(Rest::Back) {
            rest.quiet = false;
            rest.panel.float.take_keys()?;
        }
        if !rest.keyed {
            // A shortcut that someone sees has to work.
            forget_keys(&mut items);
        }
        rest.panel.fresh |= rest.items != items;
        rest.items = items;
        if let Some((version, picture)) = newest
            && rest.newest.as_ref().is_none_or(|(v, _)| *v != version)
            && let Some(sheet) = rest.panel.sheet(&self.canvas, floats)?
        {
            let small = picture.shrink(3 * crate::bar::STACK.0 as u32);
            let at = self.canvas.load(sheet, &[&small]).first().copied();
            rest.newest = at.map(|at| (version, at));
            rest.panel.fresh = true;
        }
        wait = wait.into_iter().chain(rest.panel.patience()).min();
        if let Some(early) = rest.panel.early() {
            wait = Some(early);
        } else if rest.panel.fresh {
            rest.draw(&mut self.canvas, floats, false)?;
        }
        if longer {
            self.next_delay();
            (self.wake)();
        }
        for press in presses {
            self.act(press);
            (self.wake)();
        }
        Ok(wait)
    }

    /// Someone pressed a button of the bar that waits, or its key.
    pub(super) fn press_rest(&mut self, press: Press) -> Result<()> {
        let film = self.settings.plan.film;
        match press {
            Press::Film(film) => self.choose_film(film),
            Press::Swap => self.choose_film(!film),
            Press::Aim(aim) if !aim.here() || film && aim.still() => {}
            Press::Aim(Aim::Window) if film || !self.floating.may_hide() => {
                // A recording has to follow it, and only the desktop can.
                return self.open_source(false, Ask::Window, None);
            }
            Press::Aim(aim) => {
                self.plan(|p| p.aim(aim));
                return self.select(false);
            }
            Press::Elsewhere => return self.open_source(false, Ask::Screen, None),
            Press::Flip(extra) if extra.here() && film => self.plan(|p| p.flip(extra)),
            Press::Delay => return self.choose_delay(),
            Press::Shots => self.show_past(),
            Press::Away | Press::Step => self.hide_bar(),
            // The bar that waits has none of these.
            Press::Flip(_)
            | Press::Wait(_)
            | Press::Size
            | Press::Hide
            | Press::Color(_)
            | Press::Closed
            | Press::Go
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
        Ok(())
    }
}

impl Resting {
    fn draw(&mut self, canvas: &mut Canvas, floats: &Floats, over: bool) -> Result<()> {
        let strip = Strip {
            items: &self.items,
            hint: &[],
            levels: AudioLevels::default(),
            lit: false,
            warn: false,
            over,
            newest: self.newest.as_ref().map(|(_, at)| *at),
            step: self.panel.step(floats),
        };
        let gone = &mut self.gone;
        self.panel.draw(canvas, floats, |c, ui| {
            // Nothing looks at the screen between captures.
            let (body, moves) = ui.strip(c, &strip, &Unseen::unwatched());
            if !over {
                ui.finish(c);
            }
            *gone = over && !moves;
            Drawn {
                body: if over {
                    vec![rect(0., 0., 0., 0.)]
                } else {
                    vec![body]
                },
                moves: moves || over,
            }
        })
    }
}

fn key(stroke: Stroke) -> Option<Action> {
    let letters = stroke
        .letter
        .map(|letter| letter.to_lowercase().to_string());
    if stroke.held.command() {
        return match letters?.as_str() {
            "o" => Some(Open),
            "," => Some(Settings),
            "v" => Some(Paste),
            _ => None,
        };
    }
    if !stroke.held.none() {
        return None;
    }
    match stroke.key {
        1 => Some(Action::Bar(Press::Away)),
        15 => Some(Action::Bar(Press::Swap)),
        _ => letter(&letters?).map(Action::Bar),
    }
}

fn forget_keys(items: &mut [Item]) {
    for item in items {
        if let Item::Part(spec) = item {
            spec.keys.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{linux::float::Held, plan::Plan};

    /// Every key that the waiting bar shows does what its button does.
    #[test]
    fn a_shown_key_presses_its_button() {
        let stroke = |key: u32, letter: Option<char>| Stroke {
            key,
            letter,
            held: Held::default(),
        };
        for film in [false, true] {
            let plan = Plan {
                film,
                ..Plan::default()
            };
            let mut items = choices(
                plan,
                None,
                Around {
                    past: Some(None),
                    more: true,
                    floats: true,
                },
            );
            for item in &items {
                let Item::Part(spec) = item else { continue };
                let pressed = match spec.keys.as_str() {
                    "" => continue,
                    "Esc" => key(stroke(1, None)),
                    "Tab" => {
                        assert_eq!(key(stroke(15, None)), Some(Action::Bar(Press::Swap)));
                        continue;
                    }
                    letter => key(stroke(0, letter.chars().next())),
                };
                assert_eq!(pressed, Some(Action::Bar(spec.press)), "{}", spec.keys);
            }
            forget_keys(&mut items);
            let shows = |item: &Item| matches!(item, Item::Part(spec) if !spec.keys.is_empty());
            assert!(!items.iter().any(shows));
        }
    }
}
