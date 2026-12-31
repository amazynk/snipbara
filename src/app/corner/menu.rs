//! A menu with everything to do with a capture, beside what it was asked from.
use super::super::{
    floating::{Drawn, Panel},
    *,
};
use crate::{
    bar::{Entry, Press},
    draw::rect,
    linux::{
        float::{Beside, Felt, Floats, Key},
        veil::{Unseen, Veil},
    },
    ui,
};

pub struct Menu {
    pub panel: Panel,
    entries: Vec<Entry>,
    /// The line the keyboard is on.
    lit: Option<usize>,
}

/// What came of it so far.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Said {
    Nothing,
    Chose(Press),
    /// It closes without a choice.
    Never,
}

impl Menu {
    /// Open it from here on a panel.
    pub fn new(
        floats: &Floats,
        veil: Option<&Veil>,
        canvas: &Canvas,
        over: &Panel,
        entries: Vec<Entry>,
        beside: Beside,
    ) -> Result<Self> {
        let k = over.k;
        let (w, h) = Controls::menu_size(canvas, &entries);
        let beside = match beside {
            Beside::Part(r) => Beside::Part(rect(r.x * k, r.y * k, r.w * k, r.h * k)),
            Beside::Pointer((x, y)) => Beside::Pointer((x * k, y * k)),
        };
        let size = ((w * k).ceil(), (h * k).ceil());
        let float = floats.menu(&over.float, beside, ui::MENU_SHADE * k, size)?;
        Ok(Self {
            panel: Panel::new(float, k, veil),
            entries,
            lit: None,
        })
    }

    pub fn show(
        &mut self,
        canvas: &mut Canvas,
        floats: &mut Floats,
        proof: Option<&Unseen>,
    ) -> Result<Said> {
        let heard = self.panel.listen(floats);
        let entries = &self.entries;
        for (felt, _) in &heard.felt {
            match felt {
                Felt::Closed => return Ok(Said::Never),
                Felt::Key(stroke) => match stroke.menu() {
                    Some(Key::Away) => return Ok(Said::Never),
                    Some(Key::Down) => self.lit = step(entries, self.lit, true),
                    Some(Key::Up) => self.lit = step(entries, self.lit, false),
                    Some(Key::Go) => {
                        if let Some(press) = self.lit.and_then(|i| press(&entries[i])) {
                            return Ok(Said::Chose(press));
                        }
                    }
                    None => {}
                },
                // The pointer decides again.
                Felt::At(_) => self.lit = None,
                Felt::Draw
                | Felt::Next
                | Felt::Left
                | Felt::Pressed(_)
                | Felt::Asked
                | Felt::Turned(_)
                | Felt::Keyed(_)
                | Felt::Up(_)
                | Felt::Held(_) => {}
            }
        }
        if let Some(Action::Bar(press)) = heard.clicked {
            return Ok(Said::Chose(press));
        }
        if self.panel.fresh {
            let lit = self.lit;
            self.panel.draw(canvas, floats, |c, ui| {
                let menu = proof.map(|proof| ui.menu(c, entries, lit, proof));
                Drawn {
                    body: menu.into_iter().collect(),
                    moves: false,
                }
            })?;
        }
        Ok(Said::Nothing)
    }
}

const fn press(entry: &Entry) -> Option<Press> {
    match entry {
        Entry::Do(_, press, _) | Entry::One(_, press, _) => Some(*press),
        Entry::Line | Entry::Head(_) => None,
    }
}

/// The next line that does something, round and round.
fn step(entries: &[Entry], from: Option<usize>, down: bool) -> Option<usize> {
    let n = entries.len();
    let first = from.unwrap_or(if down { n - 1 } else { 0 });
    let after = |i: usize| (first + if down { i } else { n - i }) % n;
    (1..=n).map(after).find(|i| press(&entries[*i]).is_some())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bar::Tap;

    #[test]
    fn the_keyboard_skips_lines_and_goes_round() {
        let entry = |tap| Entry::Do("", Press::Card(tap), "");
        let list = [entry(Tap::Edit), Entry::Line, entry(Tap::Save)];
        assert_eq!(step(&list, None, true), Some(0));
        assert_eq!(step(&list, Some(0), true), Some(2));
        assert_eq!(step(&list, Some(2), true), Some(0));
        assert_eq!(step(&list, None, false), Some(2));
    }
}
