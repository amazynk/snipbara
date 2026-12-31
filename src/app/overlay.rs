//! Choosing on a surface of its own that covers the screen, wherever the
//! desktop lets something float. Our window would open in front of everyone
//! and grow, and it had to be gone before.
use super::{
    floating::{Again, Drawn, Panel},
    *,
};
use crate::{draw::rect, linux::float::Felt, ui::Choice};
use snipbara_engine::errors::Note;
use winit::{keyboard::PhysicalKey, platform::scancode::PhysicalKeyExtScancode};

/// Hiding a window takes the desktop a few milliseconds.
const PATIENCE: Duration = Duration::from_secs(2);

pub(super) struct Overlay {
    pub panel: Panel,
    held: Again,
    /// It is on the screen, so nobody sees our window close behind it.
    there: bool,
    /// Where the newest capture was loaded, for the bar.
    newest: Option<[f32; 4]>,
}

impl App {
    pub(super) const fn overlaid(&self) -> bool {
        self.floating.choice.is_some()
    }

    /// The choice has something else to say.
    pub(super) const fn freshen_choice(&mut self) {
        if let Some(over) = &mut self.floating.choice {
            over.panel.fresh = true;
        }
    }

    /// Cover the screen without our window. Returns false if that can't be
    /// done here. A screen reader only knows the window.
    pub(super) fn lay_over(&mut self, place: Option<(i32, i32)>) -> bool {
        let k = self.enlarged() as f32;
        let floating = &mut self.floating;
        let Some(Some(floats)) = floating.floats.as_ref().filter(|_| !self.reader.active()) else {
            return false;
        };
        let screen = floats.screen(place).context("No screen");
        let float = screen.and_then(|screen| floats.open_full(screen));
        let mut panel = float.map(|float| Panel::new(float, k, None));
        if let (Ok(panel), Some(_)) = (&mut panel, &floating.rest) {
            panel.ui.takes_over();
        }
        floating.choice = panel
            .or_note("The window has to do it")
            .map(|panel| Overlay {
                panel,
                held: Again::default(),
                there: false,
                newest: None,
            });
        floating.choice.is_some()
    }

    /// The pointer over whatever someone chooses on.
    pub(super) fn point_with(&self, icon: CursorIcon) {
        match &self.floating.floats {
            Some(Some(floats)) if self.overlaid() => floats.point_with(icon),
            _ => self.window.set_cursor(icon),
        }
    }

    /// Returns when something changes by itself.
    pub(super) fn sync_overlay(&mut self) -> Result<Option<Duration>> {
        if !matches!(self.now, Now::Choosing(_)) {
            self.floating.choice = None;
            return Ok(None);
        }
        let floating = &mut self.floating;
        let (Some(Some(floats)), Some(over)) = (&mut floating.floats, &mut floating.choice) else {
            return Ok(None);
        };
        let mut felt = over.panel.felt(floats);
        felt.extend(over.held.due().map(Felt::Key));
        // What the window shows has controls of its own.
        let k = over.panel.k;
        let mut ui = std::mem::take(&mut over.panel.ui);
        std::mem::swap(&mut self.controls, &mut ui);
        for felt in felt {
            self.feel(felt, k);
            if !matches!(self.now, Now::Choosing(_)) {
                break;
            }
        }
        std::mem::swap(&mut self.controls, &mut ui);
        if let Now::Choosing(choosing) = &self.now
            && let Some(since) = choosing.going
        {
            // It said that it wants to start before the desktop was ready.
            if self.floating.concealed() {
                self.chosen()?;
            } else if since.elapsed() > PATIENCE {
                anyhow::bail!("The desktop didn’t hide the window, so nothing was recorded");
            }
        }
        let Now::Choosing(choosing) = &mut self.now else {
            self.floating.choice = None;
            self.controls.renew();
            (self.wake)();
            return Ok(None);
        };
        let floating = &mut self.floating;
        let (Some(Some(floats)), Some(over)) = (&floating.floats, &mut floating.choice) else {
            return Ok(None);
        };
        over.panel.ui = ui;
        let Some((w, h)) = over.panel.size(floats) else {
            return Ok(None);
        };
        choosing.chooser.fit((w.into(), h.into()));
        let mut wait = over.held.next();
        if choosing.going.is_some() {
            wait = Some(Instant::now() + Duration::from_millis(50));
        }
        if let Some(early) = over.panel.early() {
            wait = wait.into_iter().chain([Instant::now() + early]).min();
        } else if std::mem::take(&mut over.panel.fresh) {
            let Now::Choosing(choosing) = &self.now else {
                return Ok(None);
            };
            let (items, hint) = self.choice(choosing);
            let area = choosing.area();
            let newest = self.newest().map(|(_, picture)| picture);
            let hides = self.floating.may_hide();
            let floating = &mut self.floating;
            let (Some(Some(floats)), Some(over)) = (&floating.floats, &mut floating.choice) else {
                return Ok(None);
            };
            if over.newest.is_none()
                && let Some(picture) = newest
                && let Some(sheet) = over.panel.sheet(&self.canvas, floats)?
            {
                let small = picture.shrink(3 * crate::bar::STACK.0 as u32);
                over.newest = self.canvas.load(sheet, &[&small]).first().copied();
            }
            let choice = Choice {
                chooser: &choosing.chooser,
                aim: self.settings.plan.aim,
                film: self.settings.plan.film,
                hides,
                size: area.map(|a| (a.w, a.h)),
                frame: &choosing.frame,
                items: &items,
                hint: &hint,
                newest: over.newest,
                step: over.panel.step(floats),
            };
            over.panel.draw(&mut self.canvas, floats, |c, ui| {
                ui.begin(c);
                let moves = ui.desk(c, &choice);
                ui.finish(c);
                Drawn {
                    body: vec![rect(0., 0., w, h)],
                    moves,
                }
            })?;
            if !std::mem::replace(&mut over.there, true) {
                // It lies over the bar that waited, and has one itself.
                floating.rest = None;
                if self.window.in_sight() {
                    self.window.uncover();
                }
            }
        }
        if let Some(over) = &self.floating.choice {
            wait = wait.into_iter().chain(over.panel.ui.tip_due()).min();
        }
        Ok(wait.map(|due| due.saturating_duration_since(Instant::now())))
    }

    /// The same as what comes from the window while someone chooses there.
    fn feel(&mut self, felt: Felt, k: f32) {
        match felt {
            Felt::At((x, y)) => self.choose_moved((x / k, y / k)),
            Felt::Pressed(pressed) => self.choose_click(pressed),
            Felt::Held(held) => self.modifiers = held.state(),
            Felt::Key(stroke) => {
                self.modifiers = stroke.held.state();
                let PhysicalKey::Code(key) = PhysicalKey::from_scancode(stroke.key) else {
                    return;
                };
                let arrow = matches!(
                    key,
                    KeyCode::ArrowLeft
                        | KeyCode::ArrowRight
                        | KeyCode::ArrowUp
                        | KeyCode::ArrowDown
                );
                if let Some(over) = &mut self.floating.choice {
                    over.held.press(stroke, arrow);
                }
                let mut text = [0; 4];
                let text = stroke.letter.map(|letter| &*letter.encode_utf8(&mut text));
                self.choose_key(key, text);
            }
            Felt::Up(key) => {
                if let Some(over) = &mut self.floating.choice {
                    over.held.up(key);
                }
                if let PhysicalKey::Code(key) = PhysicalKey::from_scancode(key) {
                    self.choose_key_up(key);
                }
            }
            Felt::Closed => self.home(),
            Felt::Asked => drop(self.hide_window()),
            Felt::Draw | Felt::Next | Felt::Left | Felt::Turned(_) | Felt::Keyed(_) => {}
        }
    }
}
