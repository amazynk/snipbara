//! Somebody's own picture behind a capture. A copy stays with the settings, so
//! the next capture can use it too.
use super::{state::Even, *};
use crate::{
    editor::backdrop::Look as Choice,
    looks::{MOST, Saved},
    settings,
};
use snipbara_engine::backdrop::{Fill, Wall};

fn load() -> Result<Wall> {
    Wall::read(&std::fs::read(settings::beside("background.png")?)?)
}

impl Open {
    /// Find the crop with even margins, for the buttons that offer it.
    pub(super) fn even_out(&mut self) {
        let ed = &self.editor;
        // During a drag the old answer is good enough.
        if ed.dragging() {
            return;
        }
        let asks = ed.edit.backdrop.is_some() || ed.tool == Tool::Shape;
        if ed.fps > 0 || !asks {
            self.even = None;
            return;
        }
        let same = |old: &Even| {
            let (was, now) = (&old.of, &ed.edit);
            was.crop == now.crop && std::ptr::eq(was.marks(), now.marks())
        };
        if !self.even.as_ref().is_some_and(same) {
            let of = ed.edit.clone();
            let found = self.face().and_then(|picture| of.even(&picture));
            self.even = Some(Even { of, found });
        }
    }
}

impl App {
    /// Keep, forget or put on a look. Returns false if it was none of that.
    fn try_on(&mut self, look: Choice) -> Result<bool> {
        let Now::Review(open) = &mut self.now else {
            return Ok(false);
        };
        let ed = &mut open.editor;
        match look {
            Choice::Saved(index) => {
                if let Some(look) = self.settings.looks.get(index) {
                    ed.wear(look.backdrop, look.wall()?);
                    self.style = ed.style;
                    self.edited();
                }
            }
            Choice::Save => {
                if let Some(look) = Saved::of(&ed.edit)? {
                    self.remember(|s| {
                        if s.looks.len() < MOST && !s.looks.contains(&look) {
                            s.looks.push(look);
                        }
                    });
                }
            }
            Choice::Forget(index) => {
                if index < self.settings.looks.len() {
                    let mut old = None;
                    self.remember(|s| old = Some(s.looks.remove(index)));
                    let (looks, new) = (&self.settings.looks, &self.settings.dress);
                    if let Some(old) = old {
                        old.forget(looks.iter().chain([new]));
                    }
                }
            }
            Choice::Always(on) => {
                let look = if on { Saved::of(&ed.edit)? } else { None };
                self.remember(|s| {
                    s.dressed = on;
                    if let Some(look) = look {
                        s.dress = look;
                    }
                });
            }
            Choice::None
            | Choice::Colors(_)
            | Choice::Capture
            | Choice::Picture
            | Choice::Ratio(_) => return Ok(false),
        }
        self.window.request_redraw();
        Ok(true)
    }

    /// Returns true if there is nothing left to do, or if a picture has to be
    /// chosen first.
    pub(super) fn hang(&mut self, look: Choice) -> bool {
        match self.try_on(look) {
            Ok(false) => {}
            Ok(true) => return true,
            Err(e) => {
                self.fail(e);
                return true;
            }
        }
        let Now::Review(open) = &mut self.now else {
            return false;
        };
        if self.wall.is_none() {
            self.wall = load().ok();
        }
        let ed = &mut open.editor;
        ed.wall = ed.edit.wall.clone().or_else(|| self.wall.clone());
        let hung = ed.edit.backdrop.is_some_and(|b| b.fill == Fill::Picture);
        if look != Choice::Picture || ed.wall.is_some() && !hung {
            return false;
        }
        let chosen = self
            .over(rfd::FileDialog::new())
            .set_title("Choose a background")
            .add_filter("Pictures", open::pictures())
            .pick_file();
        if let Some(path) = chosen
            && let Now::Review(open) = &mut self.now
        {
            self.notice = Notice::Work("Reading the picture…");
            open.hanging = Some(jobs::work(self.wake.clone(), move |work| {
                let wall = Wall::new(&open::read(&path, work)?);
                // Only a convenience for the next capture.
                if let Ok(file) = settings::beside("background.png")
                    && let Err(e) = wall.write().and_then(|b| Ok(std::fs::write(file, b)?))
                {
                    note!("{e:#}");
                }
                Ok(wall)
            }));
        }
        self.window.request_redraw();
        true
    }

    pub(super) fn poll_hanging(&mut self) {
        let Some(open) = self.now.open_mut() else {
            return;
        };
        let Some(result) = jobs::finished(&mut open.hanging) else {
            return;
        };
        self.notice = Notice::Nothing;
        self.window.request_redraw();
        match result {
            Ok(wall) => {
                self.wall = Some(wall.clone());
                let ed = &mut open.editor;
                ed.wall = Some(wall);
                ed.look(Choice::Picture);
                self.style = ed.style;
                self.edited();
            }
            Err(e) => self.fail(e),
        }
    }
}
