use super::*;
use crate::analysis::{Command as C, Mode, Panel};

impl Controls {
    /// Copy the text in an area before there is a capture.
    pub(super) fn copy_text_button(&mut self, c: &mut Canvas, editor: &Editor, x: f32) {
        let label = (Some(Icon::Copytext), "Copy Text");
        let r = rect(x, TOP / 2. - 15., Self::wide(c, label), 30.);
        self.button(
            c,
            r,
            Inspect(C::Quick),
            label,
            Tone::Bare,
            !editor.dragging(),
        );
    }

    /// Someone waits for the text in the selected area.
    pub fn reading(&mut self, c: &mut Canvas) {
        let t = c.theme;
        let (w, h) = c.size();
        self.clear(c);
        c.fill(rect(0., 0., w, h), 0., 0x00000066);
        let card = rect((w - 380.) / 2., h / 2. - 32., 380., 64.);
        c.shadow(card, 14., 26., 8., t.shadow);
        c.fill(card, 14., if t.dark { 0x2a2b2fff } else { t.raised });
        c.border(card, 14., 1., t.line);
        let r = rect(card.right() - 92., h / 2. - 16., 76., 32.);
        self.button(c, r, Inspect(C::Close), (None, "Cancel"), Tone::Plain, true);
        let words = line((card.x + 20., h / 2.), card.w - 20.).before(r, 12.);
        c.text("Reading text…", words, medium(14.), t.ink);
    }

    pub(super) fn inspection_overlays(c: &mut Canvas, ed: &Editor, p: &Panel) {
        let layout = ed.layout(c.size());
        let t = c.theme;
        match p.mode {
            Mode::Text => p.highlights(ed, layout, |r, selected| {
                if selected {
                    c.fill(r.inset(-2.), 3., 0x2f9fe052);
                } else {
                    c.fill(rect(r.x, r.bottom(), r.w, 1.5), 0., 0x14b8a6d0);
                }
            }),
            Mode::Privacy => {
                for (i, s) in p.masks.iter().enumerate() {
                    let r = ed.image_rect(layout.image, s.area);
                    if r.y > layout.view.bottom() || r.bottom() < layout.view.y {
                        continue;
                    }
                    let current = i == p.current;
                    if s.selected {
                        c.fill(r, 4., t.accent & 0xffffff00 | 0x40);
                        c.border(r, 4., if current { 2.5 } else { 1.5 }, t.accent_hover);
                    } else {
                        c.border(r, 4., if current { 2.5 } else { 1.5 }, 0x8e8e93ff);
                    }
                }
            }
            Mode::Find => {
                if let Some(hit) = p.hit() {
                    let r = ed.image_rect(layout.image, hit.area).inset(-2.);
                    c.fill(r, 3., 0xffcd3459);
                    c.border(r, 3., 1.5, 0xf58c0bff);
                }
            }
            Mode::Changes => Self::changes(c, ed, p),
            #[cfg(target_os = "macos")]
            Mode::Speech => {}
        }
    }

    /// A box around what is different, on either picture.
    fn changes(c: &mut Canvas, ed: &Editor, p: &Panel) {
        let layout = ed.layout(c.size());
        let t = c.theme;
        let Some(since) = &p.since else { return };
        for (i, area) in since.areas().into_iter().enumerate() {
            let r = ed.image_rect(layout.image, area);
            if r.y > layout.view.bottom() || r.bottom() < layout.view.y {
                continue;
            }
            let wide = if i == p.current { 2.5 } else { 1.5 };
            if area.h == 0 {
                // Something was between these two.
                let line = rect(r.x, r.y - wide / 2., r.w, wide);
                c.fill(line, wide / 2., t.accent_hover);
                for x in [line.x, line.right()] {
                    c.fill(rect(x - 4., r.y - 4., 8., 8.), 4., t.accent_hover);
                }
            } else {
                c.border(r.inset(-5.), 6., wide, t.accent_hover);
            }
        }
        if since.back {
            let words = "Before";
            let wide = c.width(words, medium(13.)) + 22.;
            let view = layout.view;
            let corner = (
                layout.image.x.max(view.x) + 10.,
                layout.image.y.max(view.y) + 10.,
            );
            let chip = rect(corner.0, corner.1, wide, 26.);
            c.fill(chip, 13., 0x1e1f22e6);
            c.center(words, chip, medium(13.), WHITE);
        }
    }

    /// Words in the picture: a field, what it finds, and text to select.
    pub(super) fn finding(
        &mut self,
        c: &mut Canvas,
        v: &Review<'_>,
        (x, mut y): Point,
        wide: f32,
        idle: bool,
    ) -> f32 {
        let t = c.theme;
        let video = v.editor.fps > 0;
        y = Self::heading(c, (x, y), "Find Words");
        let panel = v.panel.filter(|p| p.mode.reading());
        let search = panel.filter(|p| p.mode.searching());
        let r = rect(x, y, wide, 28.);
        y += 38.;
        self.field = search.map(|_| r);
        c.fill(r, 14., t.control);
        let words = if video {
            "On screen or spoken"
        } else {
            "Words in the picture"
        };
        let icon = rect(r.x + 9., r.y, 14., r.h);
        let left = r.x + 30.;
        let end = r.right() - 32.;
        let mid = r.mid().1;
        let room = line((left, mid), end - left);
        let Some(p) = search else {
            let action = Inspect(C::Open(Mode::Find));
            let over = idle && self.add(r, action, "Find Words", "⌘F");
            c.border(r, 14., 1., if over { t.faint } else { t.line });
            c.icon(Icon::Search, icon, 14., t.sub);
            c.text(words, room, BODY, t.sub);
            if let Some(p) = panel {
                return self.selecting_text(c, v, p, (x, y), wide);
            }
            let r = rect(x, y, wide, 28.);
            let label = (Some(Icon::Copytext), "Select Text");
            let action = Inspect(C::Open(Mode::Text));
            return self.row_button(c, r, action, label, Tone::Plain, idle);
        };
        c.border(r.inset(-1.), 15., 2.5, t.glow);
        c.icon(Icon::Search, icon, 14., t.sub);
        let mut query = p.query.as_str();
        while !query.is_empty() && c.width(query, BODY) > end - left {
            query = &query[query.chars().next().unwrap().len_utf8()..];
        }
        let long = c.width(query, BODY);
        if p.replace && !query.is_empty() {
            c.fill(rect(left - 1.5, mid - 9., long + 3., 18.), 3., t.tint);
        } else {
            c.fill(rect(left + long + 1., mid - 8., 1.5, 16.), 0., t.glow);
        }
        if p.query.is_empty() {
            c.text(words, line((left + 5., mid), end - left), BODY, t.sub);
        } else {
            c.cut(query, room, BODY, t.ink);
            let clear = rect(r.right() - 26., r.y + 2., 24., 24.);
            let action = Inspect(C::Clear);
            self.icon(c, clear, action, Icon::Close, ("Clear", ""), (true, false));
        }
        // Only macOS brings something that understands speech.
        #[cfg(target_os = "macos")]
        if video {
            let usable = v.editor.edit.audio.audible(v.editor.tracks);
            let parts = [
                (
                    Inspect(C::Open(Mode::Find)),
                    "Screen",
                    None,
                    p.mode == Mode::Find,
                ),
                (
                    Inspect(C::Open(Mode::Speech)),
                    "Speech",
                    None,
                    p.mode == Mode::Speech,
                ),
            ];
            let shown = if usable { &parts[..] } else { &parts[..1] };
            self.segments(c, rect(x, y, wide, 24.), 6., shown);
            y += 34.;
        }
        let status = if !p.message.is_empty() {
            p.message.clone()
        } else if p.preparing {
            "Getting ready to read. The first time can take a minute.".into()
        } else if p.query.is_empty() {
            String::new()
        } else if let Some(n) = p.progress() {
            format!("{}, {n}% read", p.counter())
        } else {
            p.counter()
        };
        if !status.is_empty() {
            let ink = if p.message.is_empty() { t.sub } else { t.alarm };
            y = Self::note(c, (x, y), wide, &status, ink) + 4.;
        }
        for (index, tick, text) in p.rows(40) {
            let r = rect(x - 6., y, wide + 12., 28.);
            let over = self.add(r, Inspect(C::Pick(index)), text, "");
            let on = index == p.current;
            self.last(|i| i.on = Some(on));
            if on {
                c.fill(r, 7., t.tint);
            } else if over {
                c.fill(r, 7., t.hover);
            }
            let mut room = line((x, r.mid().1), wide);
            if video {
                let at = v.editor.edit.position(tick).seconds(v.editor.fps);
                let at = c.right(&stamp(at), room, SMALL.even(), t.sub);
                room = room.before(at, 8.);
            }
            c.cut(text, room, BODY, t.ink);
            y += 29.;
        }
        if video && p.count() > 0 {
            let r = rect(x, y + 6., wide, 28.);
            let label = (Some(Icon::Play), "Play from Here");
            y = self.row_button(c, r, Inspect(C::Listen), label, Tone::Plain, true);
        }
        let r = rect(x, y + 6., wide, 28.);
        self.row_button(c, r, Inspect(C::Close), (None, "Done"), Tone::Plain, true)
    }

    /// Words get selected in the picture itself.
    fn selecting_text(
        &mut self,
        c: &mut Canvas,
        _v: &Review<'_>,
        p: &Panel,
        (x, mut y): Point,
        wide: f32,
    ) -> f32 {
        let t = c.theme;
        let chosen;
        let line = if !p.message.is_empty() {
            &p.message
        } else if p.preparing {
            "Getting ready to read. The first time can take a minute."
        } else if p.progress().is_some() {
            "Reading…"
        } else if p.chosen() {
            // Nobody can read a code by looking at it.
            chosen = p.copy_text().replace('\n', " ");
            &chosen
        } else if p.count() == 0 {
            "No text here."
        } else {
            "Click a word or drag across several."
        };
        let ink = if p.message.is_empty() { t.sub } else { t.alarm };
        let short: String = line.chars().take(160).collect();
        y = Self::note(c, (x, y), wide, &short, ink) + 6.;
        let r = rect(x, y, wide, 28.);
        let label = (Some(Icon::Copy), p.copy_label());
        y = self.row_button(c, r, Inspect(C::Copy), label, Tone::Main, p.can_copy());
        let r = rect(x, y, wide, 28.);
        self.row_button(c, r, Inspect(C::Close), (None, "Done"), Tone::Plain, true)
    }

    /// What is different from an earlier picture of the same place.
    pub(super) fn changing(
        &mut self,
        c: &mut Canvas,
        v: &Review<'_>,
        (x, mut y): Point,
        wide: f32,
        idle: bool,
    ) -> f32 {
        let t = c.theme;
        y = Self::heading(c, (x, y), "What Changed");
        let since = v.panel.and_then(|p| Some((p, p.since.as_ref()?)));
        let Some((p, since)) = since else {
            let text = "Compares this with an earlier picture of the same place. \
                        What only moved doesn’t count.";
            y = Self::note(c, (x, y), wide, text, t.sub) + 6.;
            let r = rect(x, y, wide, 28.);
            let label = (Some(Icon::Compare), "Show What Changed");
            let start = Inspect(C::Open(Mode::Changes));
            return self.row_button(c, r, start, label, Tone::Plain, idle);
        };
        let count = p.count();
        let age = since.found.as_ref().map(|found| age(found.at));
        let age = age.unwrap_or_default().to_lowercase();
        let from = format!("The earlier picture is from {age}.");
        let (status, ink) = if !p.message.is_empty() {
            (p.message.clone(), t.alarm)
        } else if since.looking() {
            ("Looking for an earlier one…".to_owned(), t.sub)
        } else if since.found.is_none() {
            let text = "No earlier picture shows this place. Take the same area again \
                        after something changed, and come back here.";
            (text.to_owned(), t.sub)
        } else {
            match count {
                0 => (format!("Nothing changed. {from}"), t.sub),
                1 => (format!("1 change. {from}"), t.ink),
                n => (format!("{n} changes. {from}"), t.ink),
            }
        };
        y = Self::note(c, (x, y), wide, &status, ink) + 6.;
        if count > 0 {
            let parts = [(false, "Now"), (true, "Before")]
                .map(|(back, name)| (Inspect(C::Turn(back)), name, None, since.back == back));
            self.segments(c, rect(x, y, wide, 24.), 6., &parts);
            y += 32.;
            let text = "Click the picture or press Space to go back and forth.";
            y = Self::note(c, (x, y), wide, text, t.sub) + 6.;
            let label = match count {
                1 => "Outline It".to_owned(),
                n => format!("Outline {n} Changes"),
            };
            let r = rect(x, y, wide, 28.);
            y = self.row_button(c, r, Inspect(C::Apply), (None, &label), Tone::Main, idle);
            let r = rect(x, y, wide, 28.);
            let label = (None, "Put Both in One Picture");
            y = self.row_button(c, r, Inspect(C::Beside), label, Tone::Plain, idle);
        }
        let r = rect(x, y, wide, 28.);
        let label = if since.looking() { "Cancel" } else { "Done" };
        self.row_button(c, r, Inspect(C::Close), (None, label), Tone::Plain, true)
    }

    /// Look for things that nobody else should see, and cover them.
    pub(super) fn hiding(
        &mut self,
        c: &mut Canvas,
        v: &Review<'_>,
        (x, mut y): Point,
        wide: f32,
        idle: bool,
    ) -> f32 {
        let t = c.theme;
        y = Self::heading(c, (x, y), "Private Details");
        let start = Inspect(C::Open(Mode::Privacy));
        let Some(p) = v.panel.filter(|p| p.mode == Mode::Privacy) else {
            let text = if cfg!(target_os = "macos") {
                "Finds email and street addresses, phone and card numbers, codes and \
                 faces. You choose what gets covered."
            } else {
                "Finds email and street addresses, phone and card numbers, passwords \
                 and keys. You choose what gets covered. Look for faces yourself."
            };
            y = Self::note(c, (x, y), wide, text, t.sub) + 6.;
            let r = rect(x, y, wide, 28.);
            let label = (Some(Icon::Shield), "Look for Them");
            return self.row_button(c, r, start, label, Tone::Plain, idle);
        };
        let reading = p.progress().is_some();
        let status = if !p.message.is_empty() {
            Some((p.message.as_str(), t.alarm))
        } else if p.preparing {
            let text = "Getting ready to read. The first time can take a minute.";
            Some((text, t.sub))
        } else if reading {
            Some(("Reading…", t.sub))
        } else if p.count() == 0 {
            let text = "Nothing found. Have a look yourself before you share it, because \
                        it can miss things.";
            Some((text, t.sub))
        } else {
            None
        };
        if let Some((text, ink)) = status {
            y = Self::note(c, (x, y), wide, text, ink) + 6.;
        }
        for (i, s) in p.masks.iter().enumerate() {
            let two = !s.text.is_empty();
            let r = rect(x - 6., y, wide + 12., if two { 41. } else { 31. });
            let name = if two { s.text.as_str() } else { s.kind };
            let over = self.add(r, Inspect(C::Pick(i)), name, "");
            self.last(|item| {
                item.on = Some(s.selected);
                item.about = s.kind.to_owned();
            });
            if over {
                c.fill(r, 7., t.hover);
            }
            let tick = rect(x, r.mid().1 - 8., 16., 16.);
            if s.selected {
                c.fill(tick, 5., t.accent);
                c.icon(Icon::Check, tick, 11., WHITE);
            } else {
                c.border(tick, 5., 1.5, t.faint);
            }
            let row = |middle: f32| line((x + 25., middle), wide - 25.);
            if two {
                c.cut(name, row(r.y + 14.), BODY, t.ink);
                c.text(s.kind, row(r.y + 29.), SMALL, t.sub);
            } else {
                c.text(name, row(r.mid().1), BODY, t.ink);
            }
            y = r.bottom() + 1.;
        }
        if p.count() > 0 {
            y += 8.;
            let parts = [
                (Kind::Blur, "Blur"),
                (Kind::Pixelate, "Pixels"),
                (Kind::Redact, "Black"),
            ]
            .map(|(kind, name)| (Inspect(C::Cover(kind)), name, None, p.cover == kind));
            self.segments(c, rect(x, y, wide, 24.), 6., &parts);
            y += 34.;
            if p.cover != Kind::Redact {
                let text = "Somebody could still work out blurred text. Black is safe.";
                y = Self::note(c, (x, y), wide, text, t.sub) + 6.;
            }
            let count = p.selected().count();
            let label = match count {
                0 => "Pick at Least One".to_owned(),
                n => format!("Cover {n}"),
            };
            let r = rect(x, y, wide, 28.);
            let ready = count > 0 && !reading;
            y = self.row_button(c, r, Inspect(C::Apply), (None, &label), Tone::Main, ready);
        }
        let r = rect(x, y, wide, 28.);
        let label = if reading { "Cancel" } else { "Done" };
        self.row_button(c, r, Inspect(C::Close), (None, label), Tone::Plain, true)
    }
}
