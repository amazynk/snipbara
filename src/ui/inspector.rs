//! The panel beside the picture and what opens under Save.
use super::*;
use crate::editor::{
    SIDE,
    backdrop::{COLORS, Look as L, RATIOS},
    format::Pick as P,
};
use crate::looks::MOST;
use snipbara_engine::{backdrop::Fill, media::Size};

/// What the backdrops look like, in their order.
const NAMES: [&str; COLORS.len()] = [
    "Lagoon", "Dusk", "Moss", "Plum", "Sky", "Sand", "Ink", "Paper",
];
const HEAD: Type = bold(13.);

/// The parts of the panel.
#[derive(PartialEq, Eq, Clone, Copy, Debug, Default)]
pub enum Tab {
    #[default]
    Look,
    Sound,
    Review,
}

impl Controls {
    /// A switch with its name on the left. Returns where the next row goes.
    pub(super) fn switch(
        &mut self,
        c: &mut Canvas,
        r: Rect,
        action: Action,
        (label, about): (&str, &str),
        on: bool,
    ) -> f32 {
        let knob = self.toggle(c, r, action, (label, about), on);
        c.text(label, r.before(knob, 8.), BODY, c.theme.ink);
        r.bottom() + 4.
    }

    /// Only the switch, at the right side. Returns where it is.
    pub(super) fn toggle(
        &mut self,
        c: &mut Canvas,
        r: Rect,
        action: Action,
        (label, about): (&str, &str),
        on: bool,
    ) -> Rect {
        let t = c.theme;
        let y = r.mid().1;
        let knob = rect(r.right() - 38., y - 11., 38., 22.);
        let over = self.add(knob, action, label, "");
        self.last(|i| {
            i.on = Some(on);
            i.about = about.to_owned();
        });
        let ground = match (on, over) {
            (true, true) => t.accent_hover,
            (true, _) => t.accent,
            (_, true) => t.over,
            _ => t.press,
        };
        c.fill(knob, 11., ground);
        let x = if on { knob.right() - 20. } else { knob.x + 2. };
        let dot = rect(x, y - 9., 18., 18.);
        c.shadow(dot, 9., 2., 1., 0x00000040);
        c.fill(dot, 9., WHITE);
        knob
    }

    /// A name, a value and a knob to drag. Returns where the next row goes.
    pub(super) fn slider(
        &mut self,
        c: &mut Canvas,
        ed: &Editor,
        (x, y): Point,
        wide: f32,
        (slider, name): (Slider, &str),
    ) -> f32 {
        let t = c.theme;
        let (_, label) = ed.slider(slider);
        let head = line((x, y + 8.), wide);
        let value = c.right(&label, head, BODY.even(), t.sub);
        c.text(name, head.before(value, 8.), BODY, t.ink);
        let r = rect(x, y + 18., wide, 24.);
        self.knob(c, ed, r, (slider, name));
        r.bottom() + 8.
    }

    /// The rail of a slider and the knob on it.
    pub(super) fn knob(
        &mut self,
        c: &mut Canvas,
        ed: &Editor,
        r: Rect,
        (slider, name): (Slider, &str),
    ) {
        let t = c.theme;
        let (part, label) = ed.slider(slider);
        let over = self.add(r, Slide(slider), name, "");
        self.last(|i| i.level = Some(((part * 100.).round() as u8, label)));
        let held = self.pressed == Some(Slide(slider));
        let (mid, rail) = (r.mid().1, r.inset(10.));
        let at = rail.x + rail.w * part;
        let track = rect(r.x, mid - 3., r.w, 6.);
        c.fill(track, 3., if over || held { t.over } else { t.press });
        c.fill(rect(r.x, mid - 3., at - r.x, 6.), 3., t.accent);
        let (w, h) = if held { (24., 19.) } else { (20., 16.) };
        let knob = rect(at - w / 2., mid - h / 2., w, h);
        c.shadow(knob, h / 2., 4., 1., 0x00000040);
        c.fill(knob, h / 2., WHITE);
        let edge = if over || held { 0x0000004d } else { 0x0000001f };
        c.border(knob, h / 2., 0.5, edge);
    }

    /// A button as wide as the panel. Returns where the next row goes.
    pub(super) fn row_button(
        &mut self,
        c: &mut Canvas,
        r: Rect,
        action: Action,
        label: (Option<Icon>, &str),
        tone: Tone,
        enabled: bool,
    ) -> f32 {
        self.button(c, r, action, label, tone, enabled);
        r.bottom() + 8.
    }

    pub(super) fn heading(c: &mut Canvas, (x, y): Point, label: &str) -> f32 {
        c.text(label, line((x, y + 8.), SIDE - 32.), HEAD, c.theme.ink);
        y + 26.
    }

    pub(super) fn inspector(&mut self, c: &mut Canvas, v: &Review<'_>, bottom: f32) {
        let t = c.theme;
        let left = c.size().0 - SIDE;
        let panel = rect(left, TOP, SIDE, bottom - TOP);
        self.cover(panel);
        c.fill(panel, 0., t.bar);
        c.fill(rect(left, TOP, 0.5, panel.h), 0., t.line);
        let (x, wide) = (left + 16., SIDE - 32.);
        let video = v.editor.fps > 0;
        // A picture has no sound.
        let open = match v.tab {
            Tab::Sound if !video => Tab::Look,
            tab => tab,
        };
        let mut tabs = vec![(Tab::Look, "Look"), (Tab::Review, "Review")];
        if video {
            tabs.insert(1, (Tab::Sound, "Sound"));
        }
        // The part in front looks like a page, so it isn't one more value.
        let bar = rect(left + 14., TOP + 12., SIDE - 28., 28.);
        c.fill(bar, 14., t.control);
        let wide_tab = bar.w / tabs.len() as f32;
        for (i, (tab, name)) in tabs.into_iter().enumerate() {
            let (action, on) = (Inspector(Some(tab)), tab == open);
            let tab = rect(bar.x + wide_tab * i as f32, bar.y, wide_tab, bar.h);
            let over = self.add(tab, action, name, "");
            self.last(|item| item.on = Some(on));
            if on {
                let page = rect(tab.x + 1.5, tab.y + 1.5, tab.w - 3., tab.h - 3.);
                c.fill(page, 12.5, if t.dark { t.press } else { t.raised });
                c.border(page, 12.5, 0.5, t.line);
            } else if over {
                c.fill(tab, 14., t.hover);
            }
            c.center(name, tab, if on { HEAD } else { BODY }, t.ink);
        }
        let top = bar.bottom() + 8.;
        let view = rect(left + 1., top, SIDE - 1., (bottom - top).max(1.));
        self.scrolled(c, view, |ui, c, y| {
            let at = (x, y + 8.);
            16. + match open {
                Tab::Look if video => {
                    let mut y = ui.backdrops(c, v, at, wide);
                    y = Self::part(c, y);
                    if v.editor.has_camera() {
                        y = ui.camera(c, v, (x, y), wide);
                        y = Self::part(c, y);
                    }
                    ui.pointer(c, v, (x, y), wide)
                }
                Tab::Look => ui.backdrops(c, v, at, wide),
                Tab::Sound => {
                    let y = ui.sounds(c, v, at, wide);
                    let y = Self::part(c, y);
                    ui.captions(c, v, (x, y), wide)
                }
                Tab::Review => ui.reviewing(c, v, at, wide),
            }
        });
    }

    /// Small text in as many lines as it takes. Returns where it ends.
    pub(super) fn note(c: &mut Canvas, (x, y): Point, wide: f32, text: &str, ink: u32) -> f32 {
        const STEP: f32 = 14.5;
        let font = regular(11.);
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let rows = sound::wrap(c, &text, wide, font);
        let end = y + STEP * rows.len() as f32;
        for (i, part) in rows.into_iter().enumerate() {
            let at = (x, y + 7. + STEP * i as f32);
            c.cut(text[part].trim_end(), line(at, wide), font, ink);
        }
        end
    }

    /// Between two parts of the panel. Returns where the next one starts.
    fn part(c: &mut Canvas, y: f32) -> f32 {
        let left = c.size().0 - SIDE;
        c.fill(rect(left, y + 6., SIDE, 0.5), 0., c.theme.line);
        y + 20.
    }

    fn backdrops(&mut self, c: &mut Canvas, v: &Review<'_>, (x, y): Point, wide: f32) -> f32 {
        let t = c.theme;
        let look = v.editor.edit.backdrop;
        let mut y = Self::heading(c, (x, y), "Backdrop");
        let gap = 7.;
        let across = (wide - 4. * gap) / 5.;
        let top = y;
        let cell = |i: usize| {
            let (column, row) = ((i % 5) as f32, (i / 5) as f32);
            rect(x + column * (across + gap), top + row * 39., across, 32.)
        };
        let choices = [
            (L::None, "None", look.is_none()),
            (
                L::Capture,
                "From the Picture",
                look.is_some_and(|b| b.fill == Fill::Capture),
            ),
        ]
        .into_iter()
        .chain(COLORS.into_iter().enumerate().map(|(i, colors)| {
            let on = look.is_some_and(|b| b.fill == Fill::Colors && b.colors == colors);
            (L::Colors(i), NAMES[i], on)
        }));
        for (i, (pick, name, on)) in choices.enumerate() {
            let r = cell(i);
            let over = self.add_bare(r, Look(pick), name, "");
            self.last(|item| item.on = Some(on));
            match pick {
                L::Colors(i) => c.gradient(r, 8., COLORS[i]),
                _ => c.fill(r, 8., t.control),
            }
            match pick {
                L::None => c.icon(Icon::Close, r, 14., t.sub),
                L::Capture => c.icon(Icon::Droplet, r, 15., t.sub),
                _ => c.border(r, 8., 0.5, t.line),
            }
            if on || over {
                let ring = if on { t.glow } else { t.faint };
                c.border(r.inset(-3.), 11., 2., ring);
            }
        }
        y = cell(9).bottom() + 12.;
        let own = look.is_some_and(|b| b.fill == Fill::Picture);
        let r = rect(x, y, wide, 24.);
        let label = if own {
            "Another Picture…"
        } else {
            "Your Own Picture…"
        };
        y = self.row_button(c, r, Look(L::Picture), (None, label), Tone::Plain, true);
        if !v.looks.is_empty() {
            y = self.looks(c, v, y + 6., cell);
        }
        y += 6.;
        let Some(look) = look else {
            // Whoever takes it away may want that for the next ones too.
            if v.editor.fps == 0 && v.dress.is_some() {
                let words = ("Backdrop behind new pictures", "They get one right away");
                let r = rect(x, y - 6., wide, 28.);
                y = self.switch(c, r, Look(L::Always(false)), words, true);
            }
            return y;
        };
        let sliders = [
            (Slider::Padding, "Padding"),
            // A window brings its own corners.
            (Slider::Corners, "Corners"),
            (Slider::Shadow, "Shadow"),
        ];
        let window = v.poster.is_some_and(|p| p.translucent());
        for (slider, name) in sliders {
            if slider != Slider::Corners || !window {
                y = self.slider(c, v.editor, (x, y), wide, (slider, name));
            }
        }
        c.text("Shape", line((x, y + 8.), wide), BODY, t.ink);
        y += 22.;
        let labels: Vec<_> = RATIOS
            .iter()
            .map(|r| r.map_or("Auto".into(), |(w, h)| format!("{w}:{h}")))
            .collect();
        let parts: Vec<_> = RATIOS
            .iter()
            .zip(&labels)
            .map(|(r, name)| (Look(L::Ratio(*r)), name.as_str(), None, look.ratio == *r))
            .collect();
        self.segments(c, rect(x, y, wide, 24.), 6., &parts);
        y += 38.;
        if let Some(part) = v.even {
            let r = rect(x, y, wide, 24.);
            let even = Fit(crate::editor::shape::Fit::Even(part));
            y = self.row_button(c, r, even, (None, "Even Margins"), Tone::Plain, true);
            self.last(|i| i.about = "Crop to the same space on every side".into());
        }
        let kept = v.looks.iter().any(|saved| saved.backdrop == look);
        if !kept && v.looks.len() < MOST {
            let r = rect(x, y, wide, 24.);
            let save = (None, "Save This Look");
            y = self.row_button(c, r, Look(L::Save), save, Tone::Plain, true);
        }
        if v.editor.fps == 0 {
            let on = v.dress.is_some_and(|dress| dress.backdrop == look);
            let words = ("Use for new pictures", "They get this backdrop right away");
            let r = rect(x, y, wide, 28.);
            y = self.switch(c, r, Look(L::Always(!on)), words, on);
        }
        y
    }

    /// The looks that someone kept. Returns where the next row goes.
    fn looks(
        &mut self,
        c: &mut Canvas,
        v: &Review<'_>,
        y: f32,
        cell: impl Fn(usize) -> Rect,
    ) -> f32 {
        let t = c.theme;
        let first = cell(0);
        let wide = cell(4).right() - first.x;
        c.text("My looks", line((first.x, y + 8.), wide), BODY, t.sub);
        let down = y + 22. - first.y;
        let mut bottom = y;
        for (i, look) in v.looks.iter().map(|look| look.backdrop).enumerate() {
            let r = cell(i);
            let r = rect(r.x, r.y + down, r.w, r.h);
            bottom = r.bottom();
            let on = v.editor.edit.backdrop == Some(look);
            let over = self.add_bare(r, Look(L::Saved(i)), &format!("My Look {}", i + 1), "");
            self.last(|item| item.on = Some(on));
            match look.fill {
                Fill::Colors | Fill::Picture => c.gradient(r, 8., look.colors),
                Fill::Capture => c.fill(r, 8., t.press),
            }
            c.border(r, 8., 0.5, t.line);
            // A small picture with the same space, corners and shadow.
            let by = 5.5 + look.padding * 0.12;
            let mut small = r.inset(by);
            if let Some((w, h)) = look.ratio {
                small = small.fit(u32::from(w), u32::from(h));
            }
            let round = (look.corners * 0.5).clamp(0.5, 5.);
            c.shadow(small, round, 4., 1., (look.shadow * 110.) as u32);
            c.fill(small, round, WHITE);
            let cross = rect(r.right() - 11., r.y - 7., 18., 18.);
            let near = over || cross.contains(self.mouse);
            if on || near {
                let ring = if on { t.glow } else { t.faint };
                c.border(r.inset(-3.), 11., 2., ring);
            }
            // The keyboard and a screen reader find it without the pointer.
            let over = self.add_bare(cross, Look(L::Forget(i)), "Remove This Look", "");
            if near {
                let ground = if over { t.red } else { t.raised };
                c.shadow(cross, 9., 3., 1., 0x00000040);
                c.fill(cross, 9., ground);
                let ink = if over { WHITE } else { t.ink };
                c.icon(Icon::Close, cross, 10., ink);
            }
        }
        bottom + 12.
    }

    fn reviewing(&mut self, c: &mut Canvas, v: &Review<'_>, (x, y): Point, wide: f32) -> f32 {
        let idle = !v.busy;
        let mut y = y;
        #[cfg(not(windows))]
        {
            y = self.finding(c, v, (x, y), wide, idle);
            y = Self::part(c, y);
            y = self.hiding(c, v, (x, y), wide, idle);
            if v.editor.fps == 0 {
                y = Self::part(c, y);
                y = self.changing(c, v, (x, y), wide, idle);
            }
        }
        if v.editor.fps == 0 || !v.can_note {
            return y;
        }
        if cfg!(not(windows)) {
            y = Self::part(c, y);
        }
        y = Self::heading(c, (x, y), "Notes");
        if v.unsaved_notes.is_some() {
            let r = rect(x, y, wide, 28.);
            let label = (None, "Try Again");
            return self.row_button(c, r, RetryMarks, label, Tone::Danger, !v.busy);
        }
        if v.notes.is_empty() {
            let text = "Mark moments while you record, or add notes here. Without any, a \
                        coding agent still gets what you said and drew.";
            y = Self::note(c, (x, y), wide, text, c.theme.sub) + 6.;
        }
        for index in 0..v.notes.len() {
            y = self.note_row(c, v, index, (x, y), wide);
        }
        if !v.notes.is_empty() {
            y += 6.;
        }
        if let Some(percent) = v.noting {
            let label = format!("Writing Notes   {percent}%");
            let r = rect(x, y, wide, 28.);
            return self.row_button(c, r, NoteClicks, (None, &label), Tone::Plain, false);
        }
        let r = rect(x, y, Self::wide(c, (None, "Add a Note")), 28.);
        self.button(c, r, AddNote, (None, "Add a Note"), Tone::Plain, idle);
        // Only macOS tells a recording about clicks.
        if !snipbara_engine::review::Review::unnoted(v.notes, &v.editor.edit).is_empty() {
            let label = (None, "Note Every Click");
            let r = rect(r.right() + 6., y, x + wide - r.right() - 6., 28.);
            self.button(c, r, NoteClicks, label, Tone::Plain, idle);
        }
        y += 36.;
        y = Self::part(c, y - 8.);
        y = Self::heading(c, (x, y), "Hand It Over");
        // An agent also gets what someone said, drew and clicked.
        let noted = v.notes.iter().any(|m| m.visible(&v.editor.edit));
        let rows = [
            ("Coding agent", CopyReview, ShareReview, idle),
            ("Guide", CopyGuide, SaveGuide, idle && noted),
        ];
        let rows = rows
            .into_iter()
            .take(if v.notes.is_empty() { 1 } else { 2 });
        for (name, copy, save, ready) in rows {
            c.text(name, line((x, y + 14.), wide - 128.), BODY, c.theme.ink);
            let r = rect(x + wide - 64., y, 64., 28.);
            self.button(c, r, save, (None, "Save…"), Tone::Plain, ready);
            let r = rect(r.x - 60., y, 54., 28.);
            self.button(c, r, copy, (None, "Copy"), Tone::Plain, ready);
            y += 34.;
        }
        y
    }

    /// The picture of a note goes to its moment and the text opens it.
    fn note_row(
        &mut self,
        c: &mut Canvas,
        v: &Review<'_>,
        index: usize,
        (x, y): Point,
        wide: f32,
    ) -> f32 {
        let t = c.theme;
        let (mark, edit) = (&v.notes[index], &v.editor.edit);
        let row = rect(x - 8., y, wide + 16., 54.);
        let picture = rect(x, y + 5., 70., 44.);
        let kept = mark.visible(edit);
        let at = stamp(edit.position(mark.tick).seconds(v.editor.fps));
        let jump = self.add_bare(picture, Visit(index), &format!("Go to {at}"), "");
        let text = rect(
            picture.right() + 4.,
            y,
            row.right() - picture.right() - 4.,
            54.,
        );
        let open = !v.busy && self.add(text, EditMarks(index), "Open Note", "");
        if open {
            c.fill(row, 8., t.hover);
        }
        c.thumbnail(picture, mark.tick, true, 6.);
        if jump {
            c.border(picture.inset(-2.), 8., 2., t.glow);
        } else {
            c.border(picture, 6., 0.5, t.line);
        }
        let small = medium(10.).even();
        let badge = rect(
            picture.x + 4.,
            picture.bottom() - 18.,
            c.width(&at, small) + 10.,
            14.,
        );
        c.fill(badge, 7., 0x000000a6);
        c.center(&at, badge, small, WHITE);
        let note = if !kept {
            "Not in the result"
        } else if mark.note.is_empty() {
            "What should people see here?"
        } else {
            &mark.note
        };
        let left = picture.right() + 12.;
        let room = x + wide - left;
        let ink = if kept && !mark.note.is_empty() {
            t.ink
        } else {
            t.sub
        };
        let rows = sound::lines(c, note, room, BODY, 2);
        let first = y + if rows.len() > 1 { 18.5 } else { 27. };
        for (row, part) in rows.into_iter().enumerate() {
            let at = (left, first + row as f32 * 17.);
            c.cut(note[part].trim_end(), line(at, room), BODY, ink);
        }
        row.bottom() + 1.
    }

    /// Type, size and what it will weigh, under the button that opens it.
    pub(super) fn saving(&mut self, c: &mut Canvas, v: &Review<'_>, right: f32) {
        let t = c.theme;
        let ed = v.editor;
        let (format, video) = (ed.edit.format, ed.fps > 0);
        let sound = video && ed.edit.audio.audible(ed.tracks);
        let jpg = !video && format.jpg;
        let rows = 2. + f32::from(video || jpg);
        let ways = 1. + f32::from(sound) + f32::from(cfg!(target_os = "macos"));
        let tall = 20. + rows * 36. + 52. + ways * 36.;
        let card = rect((right - 288.).max(8.), TOP + 6., 288., tall);
        self.cover(card);
        self.float(c, card, 16.);
        let (x, wide) = (card.x + 14., card.w - 28.);
        let mut y = card.y + 14.;
        let field = |y: f32| rect(card.right() - 14. - 186., y, 186., 24.);
        let name = |y: f32| rect(x, y, wide, 24.).before(field(y), 8.);
        if video {
            c.text("Type", name(y), BODY, t.ink);
            let parts = [
                (Format(P::Gif(false)), "MP4", None, !format.gif),
                (Format(P::Gif(true)), "GIF", None, format.gif),
            ];
            self.segments(c, field(y), 6., &parts);
            y += 36.;
        }
        if !video {
            c.text("Type", name(y), BODY, t.ink);
            let parts = [
                (Format(P::Jpg(false)), "PNG", None, !format.jpg),
                (Format(P::Jpg(true)), "JPG", None, format.jpg),
            ];
            self.segments(c, field(y), 6., &parts);
            y += 36.;
        }
        let natural = ed.edit.natural();
        let full = format.fit(natural.0, natural.1) == natural;
        c.text("Size", name(y), BODY, t.ink);
        let parts: Vec<_> = ed
            .sizes()
            .map(|(size, label)| {
                let on = format.size == size || size == Size::Full && full;
                (Format(P::Size(size)), label, None, on)
            })
            .collect();
        self.segments(c, field(y), 6., &parts);
        y += 36.;
        if video {
            let r = rect(x, y, wide, 24.);
            let about = "Good enough for a chat";
            self.switch(
                c,
                r,
                Format(P::Small),
                ("Smaller file", about),
                format.small,
            );
            y += 36.;
        }
        if jpg {
            c.text("Quality", name(y), BODY, t.ink);
            let r = field(y);
            let (_, percent) = ed.slider(Slider::Quality);
            let value = c.right(&percent, r, BODY.even(), t.sub);
            let rail = rect(r.x, r.y, r.w - value.w.max(38.) - 8., r.h);
            self.knob(c, ed, rail, (Slider::Quality, "Quality"));
            y += 36.;
        }
        c.fill(rect(x, y - 4., wide, 0.5), 0., t.line);
        y += 8.;
        let weight = v.weight.text();
        let below = line((x, y + 14.), wide);
        let (style, ink) = match v.weight {
            format::Weight::Measuring => (BODY, t.sub),
            format::Weight::About(_) | format::Weight::Unknown => (bold(15.).even(), t.ink),
        };
        let weight = c.right(&weight, below, style, ink);
        let room = wide - weight.w - 8.;
        let pixels = format::dimensions(ed);
        c.text(&pixels, line((x, y + 6.), room), HEAD.even(), t.ink);
        let under = if video {
            let length = ed.edit.length().seconds(ed.fps);
            let rate = ed.edit.format.rate(ed.fps);
            format!("{}, {rate} frames a second", stamp(length))
        } else {
            let text = match (jpg, format.quality.percent()) {
                (false, _) => "Exactly what you see",
                (_, 85..) => "Looks the same",
                (_, 65..) => "A little less sharp",
                _ => "Less sharp, for a small file",
            };
            text.into()
        };
        let small = regular(11.).even();
        c.text(&under, line((x, y + 22.), room), small, t.sub);
        y += 44.;
        let idle = !v.busy;
        let r = rect(x, y, wide, 28.);
        #[cfg(target_os = "macos")]
        let r = {
            let room = wide - 16. - c.width("Save to ", LABEL);
            let label = format!("Save to {}", c.shorten(v.folder, room, LABEL));
            y = self.row_button(c, r, SaveNow, (None, &label), Tone::Main, idle);
            rect(x, y, wide, 28.)
        };
        let tone = if cfg!(target_os = "macos") {
            Tone::Plain
        } else {
            Tone::Main
        };
        y = self.row_button(c, r, Save, (None, "Save As…"), tone, idle);
        if sound {
            let r = rect(x, y, wide, 28.);
            let label = (None, "Save Only Sound…");
            self.row_button(c, r, ExportTracks, label, Tone::Plain, idle);
        }
    }

    /// The latest captures and a way to any other picture, under the button
    /// that opens them.
    #[cfg(target_os = "macos")]
    pub(super) fn adding(&mut self, c: &mut Canvas, v: &Review<'_>) {
        use crate::draw::PROOFS;
        let t = c.theme;
        let button = self.place(AddPicture);
        let mid = button.map_or(c.size().0 / 2., |r| r.mid().0);
        let (gap, high) = (6., 54.);
        let rows = v.latest.len().div_ceil(PROOFS.0) as f32;
        let grid = if rows > 0. {
            24. + rows * (high + gap)
        } else {
            0.
        };
        let card = rect(mid - 137., TOP + 6., 274., grid + 44.);
        self.cover(card);
        self.float(c, card, 16.);
        let (x, wide) = (card.x + 10., card.w - 20.);
        let mut y = card.y + 8.;
        if rows > 0. {
            let name = line((x + 6., y + 10.), wide - 12.);
            c.text("Recent Captures", name, bold(11.), t.sub);
            y += 24.;
            let across = (wide - 2. * gap) / PROOFS.0 as f32;
            for (i, name) in v.latest.iter().enumerate() {
                let (column, row) = ((i % PROOFS.0) as f32, (i / PROOFS.0) as f32);
                let at = (x + column * (across + gap), y + row * (high + gap));
                let r = rect(at.0, at.1, across, high);
                let over = self.add_bare(r, Lay(i), name, "");
                c.fill(r, 8., t.control);
                c.proof(r, i, 8.);
                if over {
                    c.border(r.inset(-3.), 11., 3., t.glow);
                } else {
                    c.border(r, 8., 0.5, t.line);
                }
            }
            y += rows * (high + gap);
        }
        let r = rect(x, y, wide, 28.);
        let label = "Choose File…";
        let over = self.add(r, ChoosePicture, label, "");
        if over {
            c.fill(r, 9., t.accent);
        }
        let ink = if over { WHITE } else { t.ink };
        c.text(label, line((x + 6., r.mid().1), wide - 12.), BODY, ink);
    }

    /// What just happened, in front of the picture for a moment.
    pub(super) fn news(&mut self, c: &mut Canvas, v: &Review<'_>, canvas: Rect) {
        // The button that copies says so itself.
        if v.copied {
            return;
        }
        // Unsaved notes come back after every other message until they are safe.
        let (message, key) = match (v.message, v.unsaved_notes) {
            ("", None) => return,
            ("", Some(why)) => (why, Some((RetryMarks, "Try Again", Tone::Danger))),
            #[cfg(target_os = "macos")]
            (message, _) if v.saved_file && !v.busy => {
                (message, Some((ShowFile, "Show in Finder", Tone::Plain)))
            }
            (message, _) => (message, None),
        };
        let extra = key.map_or(0., |(_, label, _)| c.width(label, BODY) + 36.);
        let room = (canvas.w - 72. - extra).min(c.width(message, BODY));
        let wide = room + 32. + extra;
        // Captions are at the bottom of the picture, and shouldn't be hidden.
        let ed = v.editor;
        let busy = ed.target().is_some() || ed.tool == Tool::Shape;
        let y = if ed.edit.captioned && !ed.edit.captions().is_empty() && !busy {
            canvas.y + 10.
        } else {
            canvas.bottom() - 56.
        };
        let r = rect(canvas.mid().0 - wide / 2., y, wide, 40.);
        self.cover(r);
        self.float(c, r, 20.);
        c.cut(
            message,
            line((r.x + 16., r.mid().1), room),
            BODY,
            c.theme.ink,
        );
        if let Some((action, label, tone)) = key {
            let key = rect(r.right() - extra - 2., r.y + 6., extra - 4., 28.);
            self.button(c, key, action, (None, label), tone, true);
        }
    }
}
