//! What a marked moment is about, on Linux. The Mac has a panel of its own
//! for this. The moment is already kept when it appears, so nobody has to
//! answer.
use super::{
    floating::{Again, Drawn, Panel},
    typing::{Typed, Typing},
    *,
};
use crate::{
    caret::Caret,
    draw::Rect,
    linux::{
        float::{Felt, Stroke},
        veil::{Unseen, Veil},
    },
    spring::{Feel, Spring},
    ui::{Written, berth, note_place, stamp},
};
use snipbara_engine::errors::Note as _;

/// It goes away after this if nobody types.
const PATIENCE: Duration = Duration::from_secs(5);
/// It comes from a little lower.
const BELOW: f64 = 16.;

/// What someone has typed so far.
pub(super) struct Note {
    time: String,
    typing: Typing,
    since: Instant,
    begun: bool,
    /// Whether to keep the text.
    done: Option<bool>,
}

impl Note {
    pub fn new(seconds: f64) -> Self {
        Self {
            time: format!("Marked {}", stamp(seconds)),
            typing: Typing::default(),
            since: Instant::now(),
            begun: false,
            done: None,
        }
    }

    pub fn text(&self) -> String {
        self.typing.text.trim().to_owned()
    }

    /// The final text, once someone is done. Empty after Esc or if nobody
    /// typed anything.
    pub fn poll(&self) -> Option<String> {
        match self.done {
            Some(true) => Some(self.text()),
            Some(false) => Some(String::new()),
            None if self.left() == Some(Duration::ZERO) => Some(String::new()),
            None => None,
        }
    }

    /// How much longer it waits, unless someone types.
    pub fn left(&self) -> Option<Duration> {
        (!self.begun).then(|| PATIENCE.saturating_sub(self.since.elapsed()))
    }

    fn written(&self) -> Written<'_> {
        self.typing.written("What should people see here?")
    }

    fn insert(&mut self, typed: &str) {
        self.typing.insert(typed);
        self.begun = true;
    }

    fn press(&mut self, stroke: Stroke) -> Typed {
        let typed = self.typing.press(stroke);
        match typed {
            Typed::Changed => self.begun = true,
            Typed::Done(keep) => self.done = Some(keep),
            // Cutting changes it as well, and something was there before that.
            Typed::Nothing | Typed::Copy(_) | Typed::Paste => {}
        }
        typed
    }
}

/// The field on the screen.
pub(super) struct Noting {
    /// Which mark it asks about.
    index: usize,
    panel: Panel,
    held: Again,
    spring: Spring,
    unseen: Option<Unseen>,
    /// The button is down, and the pointer selects.
    selects: bool,
}

impl App {
    pub(super) fn ask_note(&mut self, index: usize, seconds: f64) {
        if let Now::Recording(live) = &mut self.now {
            live.note = Some((index, Note::new(seconds)));
            (self.wake)();
        }
    }

    /// Bring it up to date. Returns when it changes by itself.
    pub(super) fn sync_note(&mut self) -> Result<Option<Duration>> {
        let left = self.poll_note();
        let k = self.enlarged() as f32;
        let Now::Recording(live) = &mut self.now else {
            self.floating.note = None;
            return Ok(None);
        };
        let Some((index, note)) = &mut live.note else {
            self.floating.note = None;
            return Ok(None);
        };
        let floating = &mut self.floating;
        let Some(Some(floats)) = &mut floating.floats else {
            // The mark is kept. Its note can follow in the editor.
            live.note = None;
            return Ok(None);
        };
        floating.note.take_if(|noting| noting.index != *index);
        let noting = match &mut floating.note {
            Some(noting) => noting,
            None => {
                let spot = live.shot.spot;
                let zone = spot.and_then(|s| s.at);
                let screen = floats.screen(spot.and_then(|s| s.screen));
                let screen = screen.context("No screen")?;
                let size = (screen.w / k, screen.h / k);
                let bar = berth(size, zone.map(|zone| zone.times(1. / k))).0;
                let place = note_place(size, bar).times(k);
                let unseen = Unseen::beside(place, zone);
                if unseen.is_none() && floating.veil.as_ref().is_none_or(Veil::never) {
                    // It would be in the recording.
                    live.note = None;
                    return Ok(None);
                }
                let float = floats.open(screen, place, true)?;
                floating.note.insert(Noting {
                    index: *index,
                    panel: Panel::new(float, k, floating.veil.as_ref()),
                    held: Again::default(),
                    spring: Spring::still([0., BELOW, 0., 0., 0.]),
                    unseen,
                    selects: false,
                })
            }
        };
        let heard = noting.panel.listen(floats);
        anyhow::ensure!(!heard.closed(), "The desktop has closed it");
        let field = noting.panel.ui.field;
        let mouse = noting.panel.ui.mouse;
        let over = field.is_some_and(|field| field.contains(mouse));
        let spot = |canvas: &Canvas, note: &Note| {
            let field = field.unwrap_or_default();
            note.written().at(canvas, field, mouse.0)
        };
        let mut strokes = vec![];
        for (felt, _) in heard.felt {
            match felt {
                Felt::Key(stroke) => {
                    noting.held.press(stroke, true);
                    strokes.push(stroke);
                }
                Felt::Up(key) => noting.held.up(key),
                Felt::Keyed(false) => {
                    noting.held.stop();
                    // Someone went back to another app.
                    if note.begun {
                        note.done = Some(true);
                    }
                }
                Felt::Pressed(true) if over => {
                    note.typing.caret = Caret::at(spot(&self.canvas, note));
                    noting.selects = true;
                    // Whoever clicks there wants to write.
                    note.since = Instant::now();
                }
                Felt::Pressed(_) => noting.selects = false,
                Felt::At(_) if noting.selects => {
                    note.typing.caret.reach(spot(&self.canvas, note));
                }
                Felt::At(_) if over => floats.point_with(CursorIcon::Text),
                Felt::At(_)
                | Felt::Keyed(true)
                | Felt::Asked
                | Felt::Turned(_)
                | Felt::Closed
                | Felt::Left
                | Felt::Draw
                | Felt::Next
                | Felt::Held(_) => {}
            }
        }
        strokes.extend(noting.held.due());
        noting.panel.fresh |= !strokes.is_empty();
        let mut wants = vec![];
        for stroke in strokes {
            match note.press(stroke) {
                Typed::Nothing | Typed::Changed | Typed::Done(_) => {}
                want @ (Typed::Copy(_) | Typed::Paste) => wants.push(want),
            }
        }
        if noting.unseen.is_none() {
            let veil = floating.veil.as_ref();
            noting.unseen = veil.and_then(|veil| veil.covers(floats.size(&noting.panel.float)));
            noting.panel.fresh |= noting.unseen.is_some();
        }
        if noting.unseen.is_some() && noting.panel.size(floats).is_some() {
            noting.spring.aim([0., 0., 0., 0., 1.], Feel::SETTLE);
        }
        let mut wait = left;
        if let Some(early) = noting.panel.early() {
            wait = Some(early);
        } else if noting.panel.fresh {
            let moves = noting.spring.advance(noting.panel.step(floats));
            let (at, unseen) = (noting.spring.now(), noting.unseen.as_ref());
            noting.panel.draw(&mut self.canvas, floats, |c, ui| {
                let body = unseen.map_or(Rect::default(), |unseen| {
                    ui.note_about(c, &note.time, &note.written(), at, unseen)
                });
                Drawn {
                    body: vec![body],
                    moves,
                }
            })?;
        }
        let again = noting.held.next();
        let again = again.map(|due| due.saturating_duration_since(Instant::now()));
        wait = wait.into_iter().chain(again).min();
        let over = note.done.is_some();
        for want in wants {
            self.carry(want)?;
        }
        if over {
            // The next look takes it down and keeps what is in it.
            wait = Some(Duration::ZERO);
        }
        Ok(wait)
    }

    /// Bring text to another app, or take some from there.
    fn carry(&mut self, want: Typed) -> Result<()> {
        match want {
            Typed::Nothing | Typed::Changed | Typed::Done(_) => {}
            Typed::Copy(part) => self.overwrite()?.set_text(part)?,
            Typed::Paste => {
                // There can be a picture or nothing at all.
                let paste = self.clipboard()?.get_text().or_note("Nothing to paste");
                if let (Some(paste), Now::Recording(live)) = (paste, &mut self.now)
                    && let Some((_, note)) = &mut live.note
                {
                    note.insert(&paste);
                }
                if let Some(noting) = &mut self.floating.note {
                    noting.panel.fresh = true;
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::linux::float::Held;
    use winit::{keyboard::PhysicalKey, platform::scancode::PhysicalKeyExtScancode};

    fn stroke(key: KeyCode, letter: Option<char>, held: Held) -> Stroke {
        Stroke {
            key: PhysicalKey::Code(key).to_scancode().unwrap(),
            letter,
            held,
        }
    }

    /// On Linux the flag of the bar did nothing at all.
    #[test]
    fn a_note_takes_what_is_typed_and_waits_only_for_nobody() {
        let mut note = Note::new(12.);
        assert_eq!(note.time, "Marked 0:12");
        assert!(note.left().is_some() && note.poll().is_none());
        for letter in "Wrong prıce".chars() {
            note.press(stroke(KeyCode::KeyK, Some(letter), Held::default()));
        }
        // Someone types, so it stays for as long as they need.
        assert!(note.left().is_none());
        let control = Held::with(false, true);
        note.press(stroke(KeyCode::Backspace, None, control));
        note.insert("total\n");
        // A is where Q is on another keyboard.
        note.press(stroke(KeyCode::KeyQ, Some('a'), control));
        let copy = note.press(stroke(KeyCode::KeyC, Some('c'), control));
        assert_eq!(copy, Typed::Copy("Wrong total ".into()));
        note.press(stroke(KeyCode::Enter, None, Held::default()));
        assert_eq!(note.poll().as_deref(), Some("Wrong total"));

        let mut other = Note::new(1.);
        other.insert("never mind");
        other.press(stroke(KeyCode::Escape, None, Held::default()));
        assert_eq!(other.poll().as_deref(), Some(""));
    }
}
