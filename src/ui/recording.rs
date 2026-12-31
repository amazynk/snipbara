//! The small bars that stay on top during a capture.
use super::*;

impl Controls {
    pub fn status(&mut self, c: &mut Canvas, message: &str, cancel: bool) {
        let t = c.theme;
        let (w, h) = c.size();
        c.logo(rect(14., (h - 32.) / 2., 32., 32.));
        let mut room = line((58., h / 2.), w - 72.);
        if cancel {
            let r = rect(w - 86., (h - 32.) / 2., 74., 32.);
            self.button(c, r, Back, (None, "Cancel"), Tone::Plain, true);
            room = room.before(r, 12.);
        }
        c.cut(message, room, TITLE, t.ink);
    }

    pub fn recording(&mut self, c: &mut Canvas, bar: RecordingBar<'_>) {
        let RecordingBar {
            elapsed,
            paused,
            over,
            shortcut,
            mark_shortcut,
            audio,
            offline,
            levels,
            sample,
            mark_count,
            can_mark,
            retry_mark,
        } = bar;
        let t = c.theme;
        let (w, h) = c.size();
        let mid = h / 2.;
        c.fill(
            rect(18., mid - 5., 10., 10.),
            5.,
            if paused { 0xe0a030ff } else { t.red },
        );
        let time = elapsed.map(stamp);
        let label = match (&time, paused) {
            (None, _) => "Starting…",
            (Some(time), _) => time,
        };
        // What went wrong matters more than how to stop.
        let trouble = if over {
            Some("Start over?")
        } else if retry_mark {
            Some("Mark not saved")
        } else if offline.enabled() && !paused {
            Some(match (offline.microphone, offline.system) {
                (true, true) => "Reconnecting audio…",
                (true, false) => "Reconnecting mic…",
                _ => "Reconnecting sound…",
            })
        } else {
            None
        };
        let keys;
        let words = if let Some(trouble) = trouble {
            Some(trouble)
        } else if paused {
            Some("Paused")
        } else if let Some(stop) = shortcut {
            keys = format!("{stop} stops");
            Some(keys.as_str())
        } else if sample && audio.enabled() {
            Some("Sample tones")
        } else {
            None
        };
        let y = mid - if words.is_some() { 8. } else { 0. };
        // The buttons on the right keep their place.
        let room = w - 200. - 40.;
        c.text(label, line((40., y), room), bold(16.).even(), t.ink);
        let mut meters = 145f32;
        if let Some(words) = words {
            let ink = if trouble.is_some() { t.alarm } else { t.sub };
            let words = c.text(words, line((40., mid + 10.), room), regular(11.5), ink);
            meters = meters.max(words.right() + 8.);
        }
        if elapsed.is_some() && trouble.is_none() {
            let inputs = [
                (Icon::Mic, audio.microphone, levels.microphone),
                (Icon::Sound, audio.system, levels.system),
            ];
            let count = inputs.iter().filter(|(_, on, _)| *on).count();
            let mut y = mid - if count == 2 { 8. } else { 0. };
            for (icon, on, peak) in inputs {
                if !on {
                    continue;
                }
                c.icon(icon, rect(meters, y - 7., 14., 14.), 13., t.sub);
                let rail = rect(meters + 20., y - 2., 54., 4.);
                c.fill(rail, 2., t.hover);
                if peak > 0.001 && !paused {
                    let part = (1. + peak.log10() / 3.).clamp(0., 1.);
                    let color = if peak > 0.97 { t.red } else { t.glow };
                    c.fill(rect(rail.x, rail.y, rail.w * part, 4.), 2., color);
                }
                y += 16.;
            }
        }
        let live = elapsed.is_some();
        let stop = rect(w - 90., mid - 16., 76., 32.);
        self.button(
            c,
            stop,
            Stop,
            (Some(Icon::Stop), "Stop"),
            Tone::Danger,
            true,
        );
        let cell = |i: f32| rect(stop.x - 8. - 34. * i, mid - 16., 32., 32.);
        let (icon, name) = if paused {
            (Icon::Play, "Resume")
        } else {
            (Icon::Pause, "Pause")
        };
        self.icon(c, cell(1.), Pause, icon, (name, "Space"), (live, false));
        if cfg!(target_os = "linux") && !sample {
            return;
        }
        let again = if over {
            "Press again to start over"
        } else {
            "Start over"
        };
        self.icon(
            c,
            cell(3.),
            StartOver,
            Icon::Reset,
            (again, "R"),
            (live, over),
        );
        let r = cell(2.);
        if retry_mark {
            self.icon(
                c,
                r,
                RetryMarks,
                Icon::Reset,
                ("Save the mark again", ""),
                (true, true),
            );
            return;
        }
        let shortcut = mark_shortcut.unwrap_or("M");
        self.icon(
            c,
            r,
            Mark,
            Icon::Flag,
            ("Mark this frame", shortcut),
            (live && can_mark, false),
        );
        if mark_count > 0 {
            let label = mark_count.to_string();
            let wide = (c.width(&label, bold(9.5)) + 8.).max(15.);
            let badge = rect(r.right() - wide / 2. - 6., r.y - 1., wide, 15.);
            c.fill(badge, 7.5, t.accent);
            c.center(&label, badge, bold(9.5), WHITE);
        }
    }

    pub fn annotate(
        &mut self,
        c: &mut Canvas,
        draft: &crate::feedback::Draft,
        number: usize,
        time: &str,
    ) {
        let t = c.theme;
        let (w, h) = c.size();
        let x = self.lead.max(18.);
        let head = line((x, TOP / 2.), w - 138. - x);
        let title = c.text(&format!("Mark {number}"), head, TITLE, t.ink);
        let time = c.text(time, head.after(title, 10.), BODY.even(), t.sub);
        let y = TOP / 2. - 15.;
        self.button(
            c,
            rect(w - 86., y, 74., 30.),
            CancelMark,
            (None, "Cancel"),
            Tone::Plain,
            true,
        );
        self.icon(
            c,
            rect(w - 126., y, 32., 30.),
            Undo,
            Icon::Undo,
            ("Undo", keys!("⌘Z", "Ctrl+Z")),
            (draft.has_ink(), false),
        );
        let hint = "Click to pin, drag to draw";
        c.right(hint, head.after(time, 16.), SMALL, t.sub);
        c.fill(rect(0., TOP, w, h - TOP - 64.), 0., t.canvas);
        Self::rule(c, TOP);
        draft.preview(c, draft.image(c.size()));
        self.note_field(c, draft);
        self.button(
            c,
            rect(w - 146., h - 50., 130., 36.),
            AddMark,
            (None, "Add to review"),
            Tone::Main,
            draft.has_content(),
        );
    }
}
