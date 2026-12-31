//! Connects a screen reader to what is on screen.
use super::*;
use crate::{
    access::{Ask, Dial, Extra, Time},
    caret::Caret,
    editor::slider::Slider,
};

/// A step of a slider.
const TURN: f32 = 0.05;

fn part(all: u64, of: f64) -> i64 {
    (all as f64 * of) as i64
}

impl App {
    /// Do what someone asked for with a screen reader.
    pub(super) fn listen(&mut self) {
        if self.reader.waiting() && !self.occluded {
            self.window.request_redraw();
        }
        for ask in self.reader.asks() {
            // The screen may have changed since.
            let here = |a: Action| self.controls.items().iter().any(|i| i.action == a);
            match ask {
                Ask::Press(a) if here(a) => {
                    self.error = None;
                    self.act(a);
                }
                Ask::Focus(a) if here(a) => self.controls.focus = Some(a),
                Ask::Turn(Dial::Control(Slide(slider)), by) if here(Slide(slider)) => {
                    self.turn(slider, TURN * by as f32);
                }
                Ask::Put(Dial::Control(Slide(slider)), to) if here(Slide(slider)) => {
                    let now = self.now.editor().map_or(0., |ed| ed.slider(slider).0);
                    self.turn(slider, to as f32 - now);
                }
                Ask::Write(text) => self.write(&text),
                Ask::Turn(Dial::Time(time), by) => {
                    let second = self.now.editor().map_or(0, |ed| i64::from(ed.fps));
                    self.move_time(time, second * i64::from(by));
                }
                Ask::Put(Dial::Time(time), to) => {
                    let by = self.now.editor().map_or(0, |ed| {
                        let to = to.clamp(0., 1.);
                        match time {
                            Time::Start => part(ed.end_of_source(), to) - ed.edit.from as i64,
                            Time::End => part(ed.end_of_source(), to) - ed.edit.until as i64,
                            Time::Playhead => {
                                let now = ed.edit.position(ed.frame).ticks();
                                part(ed.edit.length().ticks(), to) - now as i64
                            }
                        }
                    });
                    self.move_time(time, by);
                }
                _ => {}
            }
            self.window.request_redraw();
        }
    }

    /// Move a slider's knob by a part of its way.
    pub(super) fn turn(&mut self, slider: Slider, by: f32) {
        if let Some(ed) = self.now.editor_mut() {
            let now = ed.slider(slider).0;
            ed.turn(slider, now + by);
            self.edited();
        }
    }

    /// Put text into the field that `read_out` describes.
    fn write(&mut self, text: &str) {
        #[cfg(not(windows))]
        if let Some(panel) = self.now.open_mut().and_then(|open| open.panel.as_mut()) {
            panel.replace = true;
            panel.type_text(text, false);
            return;
        }
        let draft = self.now.feedback_mut().and_then(Feedback::active_mut);
        if let Some(draft) = draft {
            draft.caret = Caret::everything(&draft.mark.note);
            draft.type_text(text);
        } else if let Some(ed) = self.now.editor_mut() {
            ed.type_with(|label, caret| {
                *caret = Caret::everything(label);
                caret.insert(label, text, true);
            });
        }
    }

    fn move_time(&mut self, time: Time, frames: i64) {
        if self.timeline().is_some()
            && let Now::Review(open) = &mut self.now
        {
            open.playing = None;
            let ed = &mut open.editor;
            if time == Time::Playhead {
                ed.step(frames);
            } else {
                ed.trim(time == Time::Start, frames);
                self.edited();
            }
            self.seek();
        }
    }

    /// Hand over what was just drawn.
    pub(super) fn read_out(&mut self) {
        if self.canvas.heard.is_none() {
            return;
        }
        let times = self.timeline().zip(self.now.editor());
        let times = times.map_or(vec![], |(bar, ed)| {
            let clock = |n: u64| crate::ui::stamp(n as f64 / f64::from(ed.fps));
            let of = |n: u64, all: u64| n as f64 / all.max(1) as f64;
            let (edit, all) = (&ed.edit, ed.end_of_source());
            let (now, kept) = (edit.position(ed.frame), edit.length());
            let grip = |x: f32| crate::draw::rect(x, bar.y, 10., bar.h);
            let end = ed.time_x(bar, edit.until);
            vec![
                (
                    Time::Start,
                    grip(ed.time_x(bar, edit.from) - 10.),
                    of(edit.from, all),
                    format!("{} of {}", clock(edit.from), clock(all)),
                ),
                (
                    Time::Playhead,
                    bar,
                    of(now.ticks(), kept.moved(-1).ticks()),
                    format!("{} of {}", clock(now.ticks()), clock(kept.ticks())),
                ),
                (
                    Time::End,
                    grip(end),
                    of(edit.until, all),
                    format!("{} of {}", clock(edit.until), clock(all)),
                ),
            ]
        });
        let mut extra = Extra {
            times,
            // Nothing follows the last picture before a pause.
            busy: match &self.now {
                Now::Review(open) => open.playing.is_some(),
                Now::Recording(live) => !live.clock.paused(),
                _ => false,
            },
            ..Default::default()
        };
        let draft = self.now.feedback().and_then(Feedback::active);
        extra.field = draft.map(|d| ("Note", d.mark.note.as_str()));
        if extra.field.is_none()
            && let Some(typing) = self.now.editor().and_then(|ed| ed.typing.as_ref())
        {
            extra.field = Some((typing.name(), typing.text()));
        }
        extra.news = Some((self.notice.text(), false));
        #[cfg(not(windows))]
        {
            if self.reading.is_some() {
                extra.news = Some(("Reading text…", false));
            }
            if let Some(panel) = self.now.open().and_then(|open| open.panel.as_ref()) {
                if panel.mode.searching() {
                    extra.field = Some(("Find text", &panel.query));
                }
                extra.news = Some((&panel.message, false));
            }
        }
        if let Some(error) = &self.error {
            extra.news = Some((error, true));
        }
        self.reader.show(&mut self.canvas, &self.controls, &extra);
    }
}
