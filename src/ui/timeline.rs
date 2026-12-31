//! The timeline of a recording: its buttons, the filmstrip with its sound and
//! a row for whatever shows for a while.
use super::*;
use crate::editor::timeline::{BUTTONS, Bar, Part};
use snipbara_engine::{
    markup::Kind,
    media::{Position, Speed},
};
use std::ops::Range;

/// The ends of what stays, and what is written on them.
const ENDS: [u32; 2] = [0xffcc00ff, 0xffd600ff];
const ENDS_INK: u32 = 0x4a3800ff;
/// Parts at another speed.
const PACE: u32 = 0x0074e0ff;
/// The choice of a speed, and the button that takes it back.
const PACES: f32 = 190.;
const NORMAL: (Option<Icon>, &str) = (None, "Normal Speed");
const TINY: Type = regular(10.);
const LITTLE: Type = medium(11.);

impl Controls {
    pub(super) fn timeline(&mut self, c: &mut Canvas, v: &Review<'_>, bar: Rect) {
        let t = c.theme;
        let ed = v.editor;
        let ruler = Editor::ruler(bar);
        self.moment_buttons(c, v, ruler.y - BUTTONS / 2.);
        Self::times(c, ed, bar);
        let window = rect(0., ruler.y, ruler.w, ed.deck_area(bar).h);
        c.clip_overlays(window, |c| {
            Self::film(c, ed, bar);
            Self::waves(c, v, bar);
            for (i, s) in ed.edit.speeds().iter().enumerate() {
                self.stretch(c, v, bar, Part::Speed(i), &(s.from..s.until));
            }
            for (i, cut) in ed.edit.cuts().iter().enumerate() {
                self.stretch(c, v, bar, Part::Cut(i), cut);
            }
            self.ends(c, ed, bar);
        });
        self.bars(c, ed, bar);
        self.flags(c, v, bar);
        self.playhead(c, ed, bar);
        if let Some((at, text)) = ed.telling() {
            let wide = c.width(&text, LITTLE.even()) + 16.;
            let x = ed.time_x(bar, at) - wide / 2.;
            let r = rect(x.clamp(4., ruler.w - wide - 4.), ruler.y + 1., wide, 18.);
            let (ground, ink) = if t.dark {
                (0xf2f2f2ff, 0x1d1d1fff)
            } else {
                (0x1e1e1eff, WHITE)
            };
            c.fill(r, 9., ground);
            c.center(&text, r, LITTLE.even(), ink);
        }
    }

    /// Play, the time, and what can be done to a part of the recording. The
    /// buttons keep their place, and what is chosen explains itself beside
    /// them.
    fn moment_buttons(&mut self, c: &mut Canvas, v: &Review<'_>, y: f32) {
        let t = c.theme;
        let ed = v.editor;
        let w = c.size().0;
        let play = rect(18., y - 14., 36., 28.);
        let (icon, name) = if v.playing {
            (Icon::Pause, "Pause")
        } else {
            (Icon::Play, "Play")
        };
        let over = self.add_bare(play, Play, name, "Space");
        let ground = match (self.held(Play), over) {
            (true, _) => t.press,
            (_, true) => t.over,
            _ => t.control,
        };
        c.fill(play, 14., ground);
        c.icon(icon, play, 15., t.ink);
        let clock = |at: Position| clock(at.seconds(ed.fps));
        let now = clock(ed.edit.position(ed.frame));
        let all = format!(" / {}", clock(ed.edit.length()));
        let x = play.right() + 12.;
        let times = line((x, y), w);
        let now = c.text(&now, times, bold(13.).even(), t.ink);
        let all = c.text(&all, times.after(now, 0.), BODY.even(), t.sub);
        // The buttons don't move while the numbers change.
        let longest = c.width("0:00.0 / 0:00.0", bold(13.).even());
        let mut x = all.right().max(x + longest) + 8.;
        let picked = ed.picked();
        let right = w - 14.;
        let tools = right - 172.;
        let buttons = [
            (
                Cut,
                Icon::Scissors,
                "Cut",
                matches!(picked, Some(Part::Cut(_))),
            ),
            (
                Faster,
                Icon::Gauge,
                "Speed",
                matches!(picked, Some(Part::Speed(_))),
            ),
            (
                ZoomIn,
                Icon::Zoom,
                "Zoom In",
                matches!(picked, Some(Part::Zoom(_))),
            ),
        ];
        // In a narrow window only their icons show. Whether they do never
        // depends on what is chosen, or they would move under the pointer.
        let names = |b: &(Action, Icon, &str, bool)| Self::wide(c, (Some(b.1), b.2)) + 6.;
        let names: f32 = buttons.iter().map(names).sum();
        let widest = 19. + PACES + 8. + Self::wide(c, NORMAL);
        let named = x + names + widest <= tools - 12.;
        for (action, icon, name, on) in buttons {
            let label = (Some(icon), if named { name } else { "" });
            let wide = if named { Self::wide(c, label) } else { 36. };
            let r = rect(x, y - 14., wide, 28.);
            self.button(c, r, action, label, Tone::Plain, true);
            if !named {
                self.last(|i| i.name_it(name));
            }
            let (keys, about) = match action {
                Cut => (keys!("⌘X", "Ctrl+X"), "Take a part out"),
                Faster => ("", "Make a part faster or slower"),
                _ => ("Z", "Look closer for a while"),
            };
            self.last(|i| {
                i.keys = keys.into();
                i.about = about.into();
                i.on = Some(on);
            });
            x = r.right() + 6.;
        }
        self.chosen_part(c, v, (x + 6., y), tools - 12.);
        // How much of the recording is in view, and whether it repeats.
        let r = rect(tools, y - 14., 30., 28.);
        let name = ("Repeat", "");
        self.icon(c, r, Loop, Icon::Repeat, name, (true, ed.looping));
        c.icon(Icon::Minus, rect(tools + 36., y - 8., 16., 16.), 13., t.sub);
        let r = rect(tools + 52., y - 12., 104., 24.);
        self.knob(c, ed, r, (Slider::Timeline, "Timeline Zoom"));
        let plus = rect(right - 16., y - 8., 16., 16.);
        c.icon(Icon::Plus, plus, 13., t.sub);
    }

    /// What is chosen on the timeline and what to do with it. Whatever can be
    /// left out needs room before `end`.
    fn chosen_part(&mut self, c: &mut Canvas, v: &Review<'_>, (x, y): Point, end: f32) {
        let t = c.theme;
        let ed = v.editor;
        let part = ed.picked();
        let span = part.and_then(|p| ed.part_span(p));
        Self::divide(c, x, y);
        let x = x + 13.;
        let say = |c: &mut Canvas, x: f32, text: &str, font: Type, ink: u32| {
            let room = line((x, y), f32::INFINITY);
            c.text(text, room, font, ink).right() + 8.
        };
        // `more` is what comes after it.
        let maybe = |c: &mut Canvas, x: f32, text: &str, font: Type, ink: u32, more: f32| {
            if x + c.width(text, font) + 8. + more <= end {
                say(c, x, text, font, ink)
            } else {
                x
            }
        };
        let press = |ui: &mut Self, c: &mut Canvas, x: f32, action, label| {
            let r = rect(x, y - 14., Self::wide(c, label), 28.);
            ui.button(c, r, action, label, Tone::Plain, true);
            r.right()
        };
        let strong = bold(13.).even();
        match (part, span) {
            (Some(Part::Cut(_)), Some(span)) => {
                let back = (None, "Bring Back");
                let x = say(
                    c,
                    x,
                    &format!("{} cut out", ed.length(&span)),
                    strong,
                    t.ink,
                );
                let more = Self::wide(c, back);
                let x = maybe(c, x, "Drag its ends to fit", BODY, t.sub, more);
                press(self, c, x, TakeBack, back);
                self.last(|i| i.keys = keys!("⌫", "Del").into());
            }
            (Some(Part::Speed(i)), Some(span)) => {
                let more = PACES + 8. + Self::wide(c, NORMAL);
                let x = maybe(c, x, &ed.length(&span), strong, t.ink, more);
                let now = ed.edit.speeds()[i].percent;
                let names = Speed::CHOICES.map(pace);
                let mut parts = vec![];
                for (percent, name) in Speed::CHOICES.into_iter().zip(&names) {
                    parts.push((Pace(percent), name.as_str(), None, now == percent));
                }
                let r = rect(x, y - 12., PACES, 24.);
                self.segments(c, r, 6., &parts);
                let x = press(self, c, r.right() + 8., TakeBack, NORMAL);
                if now > 200 && ed.edit.audio.audible(ed.tracks) {
                    maybe(c, x + 10., "Plays without sound", BODY, t.sub, 0.);
                }
            }
            (Some(Part::Zoom(_)), Some(_)) => {
                let (erase, done) = ((None, "Delete"), (None, "Done"));
                let more = Self::wide(c, erase) + 6. + Self::wide(c, done);
                let x = if let Some(on) = ed.zoom_follows() {
                    let name = "Follow pointer";
                    let r = rect(x, y - 14., c.width(name, BODY) + 48., 28.);
                    self.switch(c, r, ZoomFollows, (name, "Shows where the pointer is"), on);
                    r.right() + 10.
                } else {
                    x
                };
                let tip = match ed.zoom_follows() {
                    Some(true) => "Move the frame to keep it in one place",
                    _ => "Move the frame over what to show",
                };
                let x = maybe(c, x, tip, BODY, t.sub, more);
                let x = press(self, c, x, TakeBack, erase);
                press(self, c, x + 6., Done, done);
            }
            _ => {
                // What it can do by itself.
                let looking = v.pausing.map(|percent| format!("Looking… {percent}%"));
                let label = match &looking {
                    Some(looking) => (None, looking.as_str()),
                    None => (Some(Icon::Sparkle), "Cut Pauses"),
                };
                let x = press(self, c, x, CutPauses, label);
                self.last(|i| {
                    i.about = if looking.is_some() {
                        "Click to stop".into()
                    } else {
                        "Takes out where nothing moves and nobody speaks".into()
                    };
                });
                let label = (Some(Icon::Sparkle), "Zoom In on Clicks");
                let clicks = ed.edit.closeups().is_empty() && ed.can_suggest();
                if clicks && x + 6. + Self::wide(c, label) <= end {
                    press(self, c, x + 6., ZoomClicks, label);
                    self.last(|i| i.about = "Adds a zoom around every click".into());
                }
            }
        }
    }

    /// The times above the strip, in the recording as it was.
    fn times(c: &mut Canvas, ed: &Editor, bar: Rect) {
        let fps = f64::from(ed.fps);
        let (first, last) = ed.window();
        let second = f64::from(bar.w) * fps / (last - first);
        const STEPS: [f64; 13] = [
            0.1, 0.2, 0.5, 1., 2., 5., 10., 20., 30., 60., 120., 300., 600.,
        ];
        let step = STEPS.into_iter().find(|s| s * second > 92.);
        let step = step.unwrap_or(1800.);
        let head = ed.time_x(bar, ed.frame);
        let mut n = (first / fps / step).ceil();
        while n * step * fps <= last {
            let at = n * step;
            let x = bar.x + ((at * fps - first) * second / fps) as f32;
            let label = if step < 1. { clock(at) } else { stamp(at) };
            // They fade where the head of the playhead would cover them.
            let clear = (x - head).abs() - c.width(&label, TINY.even()) / 2. - 8.;
            let ink = c.theme.sub;
            let ink = ink & !0xff | ((ink & 0xff) as f32 * (clear / 8.).clamp(0., 1.)) as u32;
            let room = line((x - 46., bar.y - 12.), 92.);
            c.center(&label, room, TINY.even(), ink);
            n += 1.;
        }
    }

    fn film(c: &mut Canvas, ed: &Editor, bar: Rect) {
        c.fill(bar, 8., c.theme.canvas);
        let (first, last) = ed.window();
        let (w, h) = ed.edit.output();
        let wide = (bar.h * w as f32 / h as f32).clamp(34., 130.);
        let count = (bar.w / wide).round().max(1.) as u64;
        let cell = bar.w / count as f32;
        for i in 0..count {
            let middle = (2 * i + 1) as f64 / (2 * count) as f64;
            let frame = (first + middle * (last - first)) as u64;
            let cell = rect(bar.x + i as f32 * cell, bar.y, cell, bar.h);
            c.thumbnail(cell, frame, true, 0.);
        }
    }

    /// The sound that will be in the finished recording.
    fn waves(c: &mut Canvas, v: &Review<'_>, bar: Rect) {
        let ed = v.editor;
        let Some(lane) = ed.wave(bar) else { return };
        let (first, last) = ed.window();
        let all = ed.end_of_source() as f64;
        let ink = if c.theme.dark { 0xffffff66 } else { 0x00000059 };
        let count = (lane.w / 3.) as usize;
        let at = |i: usize| (first + (last - first) * i as f64 / count as f64) / all;
        for i in 0..count {
            let mut loud = 0f32;
            for (track, peaks) in v.waves {
                let of = |part: f64| (part * peaks.len() as f64) as usize;
                let from = of(at(i)).min(peaks.len() - 1);
                let until = of(at(i + 1)).clamp(from + 1, peaks.len());
                let peak = peaks[from..until].iter().max().copied().unwrap_or(0);
                let gain = f32::from(ed.edit.audio.level(*track).gain()) / 100.;
                loud = loud.max(f32::from(peak) / 255. * gain);
            }
            // Quiet speech should still look like speech.
            let tall = (loud.min(1.).powf(0.6) * (lane.h - 4.)).max(1.5);
            let x = lane.x + i as f32 * 3.;
            c.fill(rect(x, lane.mid().1 - tall / 2., 1.8, tall), 0.9, ink);
        }
    }

    /// A part of the strip that is cut out or plays at another speed.
    fn stretch(
        &mut self,
        c: &mut Canvas,
        v: &Review<'_>,
        bar: Rect,
        part: Part,
        span: &Range<u64>,
    ) {
        let t = c.theme;
        let ed = v.editor;
        let r = ed.part_rect(bar, span);
        let kept = ed.edit.from < span.end && ed.edit.until > span.start;
        if r.right() < 0. || r.x > c.size().0 || !kept {
            return;
        }
        let on = ed.picked() == Some(part);
        let cut = matches!(part, Part::Cut(_));
        let long = ed.length(span);
        let label = match part {
            Part::Speed(i) => pace(ed.edit.speeds()[i].percent),
            _ => String::new(),
        };
        let what = if cut {
            "Cut Out".to_owned()
        } else {
            format!("{label} Speed")
        };
        let reach = (24. - r.w).max(0.) / 2.;
        let reach = rect(r.x - reach, r.y, r.w + 2. * reach, r.h);
        let over = self.add_bare(reach, Pick(part), &what, "");
        self.last(|i| {
            i.on = Some(on);
            i.about = long.clone();
        });
        let ends = if cut { ENDS[usize::from(t.dark)] } else { PACE };
        let view = rect(r.x.max(bar.x), r.y, 0., r.h);
        let view = rect(view.x, r.y, r.right().min(bar.right()) - view.x, r.h);
        if cut {
            c.fill(view, 5., t.bar);
            let stripe = if t.dark { 0x48484aff } else { 0xdcdcdeff };
            c.clip_overlays(view, |c| {
                let mut x = view.x - ((view.x / 11.3).fract() + 5.) * 11.3;
                while x < view.right() {
                    c.line((x, r.bottom() + 3.), (x + r.h + 6., r.y - 3.), 4., stripe);
                    x += 11.3;
                }
            });
            if let Some(lane) = ed.wave(bar) {
                let below = rect(view.x, lane.y, view.w, lane.h);
                c.fill(below, 0., (t.bar & !0xff) | 0xbd);
            }
            if !on {
                c.border(view, 5., 1., if over { t.faint } else { t.line });
            }
        } else {
            c.fill(view, 5., if over { 0x0088ff5c } else { 0x0088ff42 });
            if !on {
                c.border(view, 5., 1.5, 0x0088ffd9);
            }
        }
        if on {
            for y in [r.y, r.bottom() - 3.] {
                c.fill(rect(view.x, y, view.w, 3.), 0., ends);
            }
            let ink = if cut { ENDS_INK } else { WHITE };
            for (i, grip) in Editor::grips(r).into_iter().enumerate() {
                let side = if i == 0 { "Start" } else { "End" };
                let name = format!("{} {side}", if cut { "Cut" } else { "Speed" });
                self.grip(c, grip, (Edge(i == 0), &name), (i == 0, ends, ink));
            }
        }
        // What it is and how long, as far as there is room between the
        // handles and beside the cuts that cover it.
        let [start, end] = Editor::grips(r);
        let left = start.right().max(view.x);
        let mut free = rect(left, r.y, end.x.min(view.right()) - left, r.h);
        if !cut {
            let cuts = ed.edit.cuts().iter().map(|c| ed.part_rect(bar, c));
            free = widest_gap(free, cuts);
        }
        let (x, y) = free.mid();
        let small = bold(11.).even();
        let length = c.width(&long, small) + 14.;
        let first = if cut {
            22.
        } else {
            c.width(&label, small) + 14.
        };
        let roomy = free.w >= first + 5. + length;
        if free.w < first {
            return;
        }
        let mut x = x - if roomy { first + 5. + length } else { first } / 2.;
        let badge = rect(x, y - 9., first, 18.);
        if cut {
            c.fill(rect(badge.mid().0 - 11., y - 11., 22., 22.), 11., t.bar);
            c.icon(Icon::Scissors, badge, 14., t.ink);
        } else {
            c.fill(badge, 8., PACE);
            c.center(&label, badge, small, WHITE);
        }
        x += first + 5.;
        if roomy {
            let badge = rect(x, y - 9., length, 18.);
            c.fill(badge, 8., t.bar);
            c.center(&long, badge, small, t.ink);
        }
    }

    /// One end of something on the strip, with an arrow that says where it
    /// goes.
    fn grip(
        &mut self,
        c: &mut Canvas,
        r: Rect,
        (action, name): (Action, &str),
        (left, ground, ink): (bool, u32, u32),
    ) {
        let keys = match action {
            Trim(true) => "[",
            Trim(false) => "]",
            _ => "",
        };
        let over = self.add_bare(r, action, name, keys);
        // Round outside, flat where it meets the picture.
        c.fill(r, 7., ground);
        let flat = if left { r.x + 7. } else { r.x };
        c.fill(rect(flat, r.y, 7., r.h), 0., ground);
        if over {
            c.border(r.inset(1.), 6., 1.5, (ink & !0xff) | 0x99);
        }
        let (x, y) = r.mid();
        let (tip, back) = if left {
            (x - 2.5, x + 2.)
        } else {
            (x + 2.5, x - 2.)
        };
        c.line((back, y - 5.), (tip, y), 2.5, ink);
        c.line((tip, y), (back, y + 5.), 2.5, ink);
    }

    /// What was trimmed away, and the handles for that.
    fn ends(&mut self, c: &mut Canvas, ed: &Editor, bar: Rect) {
        let t = c.theme;
        let inside = |n: u64| ed.time_x(bar, n).clamp(bar.x, bar.right());
        let (from, until) = (inside(ed.edit.from), inside(ed.edit.until));
        let veil = (t.bar & !0xff) | 0xbd;
        for (x, end) in [(bar.x, from), (until, bar.right())] {
            c.fill(rect(x, bar.y, end - x, bar.h), 0., veil);
            if let Some(lane) = ed.wave(bar) {
                c.fill(rect(x, lane.y, end - x, lane.h), 0., veil);
            }
        }
        let ground = ENDS[usize::from(t.dark)];
        for y in [bar.y, bar.bottom() - 3.] {
            c.fill(rect(from, y, until - from, 3.), 0., ground);
        }
        for (i, r) in ed.trims(bar).into_iter().enumerate() {
            let name = if i == 0 { "Trim Start" } else { "Trim End" };
            if r.right() >= bar.x - 1. && r.x <= bar.right() + 1. {
                let looks = (i == 0, ground, ENDS_INK);
                self.grip(c, r, (Trim(i == 0), name), looks);
            }
        }
    }

    /// When zooms, marks and captions show.
    fn bars(&mut self, c: &mut Canvas, ed: &Editor, strip: Rect) {
        let t = c.theme;
        let view = ed.rows(strip);
        let known = self.items().len();
        let picked = ed.picked();
        c.clip_overlays(view, |c| {
            for bar in ed.bars() {
                let r = ed.bar_rect(strip, &bar);
                if r.right() < 0. || r.x > view.right() || r.bottom() < view.y {
                    continue;
                }
                if r.y > view.bottom() {
                    continue;
                }
                let (icon, name, stripe) = label(ed, &bar);
                let on = picked == Some(bar.part);
                let over = self.add_bare(r, Pick(bar.part), &name, "");
                self.last(|i| i.on = Some(on));
                let zoom = matches!(bar.part, Part::Zoom(_));
                let ground = match (zoom, over) {
                    (true, false) => t.tint,
                    (true, true) => (t.glow & !0xff) | 0x42,
                    (_, true) => t.press,
                    _ => t.control,
                };
                c.fill(r, 6., ground);
                if let Some(color) = stripe {
                    c.fill(rect(r.x, r.y, 6., r.h), 3., color);
                    c.fill(rect(r.x + 3., r.y, 3., r.h), 0., t.bar);
                    c.fill(rect(r.x + 3., r.y, 3., r.h), 0., ground);
                }
                if on {
                    c.border(r.inset(1.), 5., 2., t.glow);
                }
                let ink = if zoom { t.glow } else { t.ink };
                // Its name stays in view as long as part of it does.
                let mut x = r.x.max(6.) + 9.;
                let end = r.right().min(view.right() - 6.) - 9.;
                if let Some(icon) = icon
                    && end - x >= 6.
                {
                    let at = if r.w < 44. { r.mid().0 - 6. } else { x };
                    c.icon(icon, rect(at, r.y, 12., r.h), 12., ink);
                    x += 17.;
                }
                if end - x > 12. {
                    let font = if icon.is_some() { LITTLE } else { regular(11.) };
                    c.cut(&name, rect(x, r.y, end - x, r.h), font, ink);
                }
                if (on || over) && r.w >= 44. {
                    for x in [r.x + 4., r.right() - 6.] {
                        c.fill(rect(x, r.y + 7., 2., 10.), 1., (ink & !0xff) | 0xaa);
                    }
                }
            }
        });
        // Scrolled away means out of reach as well.
        self.confine(known, view);
    }

    /// Notes from the recording, on the upper edge of the strip.
    fn flags(&mut self, c: &mut Canvas, v: &Review<'_>, bar: Rect) {
        let t = c.theme;
        let ed = v.editor;
        for (index, mark) in v.notes.iter().enumerate() {
            let x = ed.time_x(bar, mark.tick);
            if !mark.visible(&ed.edit) || x < bar.x - 1. || x > bar.right() + 1. {
                continue;
            }
            let r = rect(x - 9., bar.y - 7., 18., 18.);
            let name = if mark.note.is_empty() {
                format!("Note {}", index + 1)
            } else {
                c.shorten(&mark.note, 260., medium(12.)).into_owned()
            };
            let over = !v.busy && self.add_bare(r, EditMarks(index), &name, "");
            c.fill(r.inset(-2.), 11., t.bar);
            c.fill(r, 9., if over { t.accent_hover } else { t.accent });
            c.icon(Icon::Flag, r, 10., WHITE);
        }
    }

    fn playhead(&self, c: &mut Canvas, ed: &Editor, bar: Rect) {
        let t = c.theme;
        let x = ed.time_x(bar, ed.frame);
        if x < bar.x - 1. || x > bar.right() + 1. {
            return;
        }
        let top = Editor::ruler(bar).y;
        let line = rect(x - 1., top, 2., ed.rows(bar).bottom() + 6. - top);
        c.fill(line.inset(-0.5), 1.5, t.bar);
        c.fill(line, 1., t.ink | 0xff);
        let knob = rect(x - 6., top + 5., 12., 12.);
        c.shadow(knob, 6., 4., 1., 0x00000059);
        c.fill(knob, 6., WHITE);
        c.border(knob, 6., 0.5, 0x0000004d);
    }
}

/// The widest piece of a box that none of these covers. They are in order.
fn widest_gap(all: Rect, covers: impl Iterator<Item = Rect>) -> Rect {
    let end = rect(all.right(), all.y, 0., all.h);
    let mut left = all.x;
    let mut best = rect(left, all.y, 0., all.h);
    for cover in covers.chain([end]) {
        let gap = cover.x.min(end.x) - left;
        if gap > best.w {
            best = rect(left, all.y, gap, all.h);
        }
        left = left.max(cover.right());
    }
    best
}

/// What a row says about something: an icon, its name and its color.
fn label(ed: &Editor, bar: &Bar) -> (Option<Icon>, String, Option<u32>) {
    match bar.part {
        Part::Caption(i) => (None, ed.edit.caption_text(i).into_owned(), None),
        Part::Mark(i) => {
            let mark = &ed.edit.marks()[i];
            let (icon, name) = markup::called(mark.kind());
            let name = match mark.kind() {
                Kind::Text => mark.text().replace('\n', " "),
                Kind::Step => format!("Number {}", mark.text()),
                _ => name.to_owned(),
            };
            let color = mark.kind().colored().then(|| mark.color() | 0xff);
            (Some(icon), name, Some(color.unwrap_or(0x8e8e93ff)))
        }
        _ => (Some(Icon::Zoom), "Zoom".into(), None),
    }
}

/// How people write a speed.
fn pace(percent: u16) -> String {
    match percent {
        50 => "½×".into(),
        150 => "1½×".into(),
        p => format!("{}×", p / 100),
    }
}
