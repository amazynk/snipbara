//! The drawing tools, their options and the handles of the selected mark.
use super::*;
use crate::editor::{
    Layout,
    markup::{COLORS, FAMILIES, family},
};
use snipbara_engine::markup::{Kind, Markup};

/// What a tool is called, and its key.
pub(super) const fn name(kind: Kind) -> (&'static str, &'static str) {
    match kind {
        Kind::Arrow => ("Arrow", "A"),
        Kind::Thin => ("Thin Arrow", "A"),
        Kind::Span => ("Arrow with Two Heads", "A"),
        Kind::Line => ("Line", "L"),
        Kind::Rectangle => ("Rectangle", "R"),
        Kind::Ellipse => ("Ellipse", "O"),
        Kind::Text => ("Text", "T"),
        Kind::Step => ("Numbers", "N"),
        Kind::Highlight => ("Highlighter", "H"),
        Kind::Pen => ("Pen", "P"),
        Kind::Spotlight => ("Spotlight", "S"),
        Kind::Redact => ("Black Out", ""),
        Kind::Blur => ("Blur", "B"),
        Kind::Pixelate => ("Pixelate", "X"),
        Kind::Magnify => ("Round Magnifier", "G"),
        Kind::Enlarge => ("Rectangular Magnifier", ""),
        Kind::Picture => ("Picture", "I"),
    }
}

const fn icon(kind: Kind) -> Icon {
    match kind {
        Kind::Arrow => Icon::Arrow,
        Kind::Thin => Icon::Thin,
        Kind::Span => Icon::Span,
        Kind::Line => Icon::Line,
        Kind::Rectangle => Icon::Rectangle,
        Kind::Ellipse => Icon::Ellipse,
        Kind::Text => Icon::Text,
        Kind::Step => Icon::Step,
        Kind::Highlight => Icon::Highlighter,
        Kind::Pen => Icon::Pencil,
        Kind::Spotlight => Icon::Spotlight,
        Kind::Redact => Icon::Hidden,
        Kind::Blur => Icon::Droplet,
        Kind::Pixelate => Icon::Grid,
        Kind::Magnify => Icon::Search,
        Kind::Enlarge => Icon::Enlarge,
        Kind::Picture => Icon::Picture,
    }
}

/// Width of the group of tools in the toolbar.
pub(super) const DOCK: f32 = 9. * 36. + 3. * 7. + 36. + 8.;

/// What a mark looks like in a list, and its name.
pub(super) const fn called(kind: Kind) -> (Icon, &'static str) {
    (icon(kind), name(kind).0)
}

/// For the tools without colors.
const fn hint(kind: Kind) -> &'static str {
    match kind {
        Kind::Redact => "Drag over it. Gone for good in the copy.",
        Kind::Blur | Kind::Pixelate => "Drag over it. Black Out is safer for secrets.",
        Kind::Magnify | Kind::Enlarge => "Drag over what to show larger",
        _ => "Drag over what matters",
    }
}

/// Colors and sizes in the order of the toolbar.
const INKS: [&str; COLORS.len()] = ["Red", "Orange", "Yellow", "Green", "Blue", "Black", "White"];
const SIZES: [&str; 3] = ["Small", "Medium", "Large"];

impl Controls {
    /// The tools, in the toolbar from `x` on.
    pub(super) fn dock(&mut self, c: &mut Canvas, ed: &Editor, x: f32) {
        let t = c.theme;
        let top = (TOP - 36.) / 2.;
        let group = rect(x, top, DOCK, 36.);
        c.fill(group, 18., t.group);
        c.border(group, 18., 0.5, t.line);
        let held = match ed.tool {
            Tool::Mark(kind) => Some(kind),
            _ => None,
        };
        let shared = |i: usize| ed.member(i);
        let draw = |kind| (Draw(kind), icon(kind), name(kind), held == Some(kind));
        let family = |i: usize, name: &'static str, key| {
            let kind = shared(i);
            let on = held.is_some_and(|k| FAMILIES[i].contains(&k));
            (Draw(kind), icon(kind), (name, key), on)
        };
        #[cfg(target_os = "macos")]
        let adding = ed.tool == Tool::Adding;
        #[cfg(not(target_os = "macos"))]
        let adding = false;
        let tools = [
            (
                Choose,
                Icon::Pointer,
                ("Select", "V"),
                ed.tool == Tool::Select,
            ),
            family(0, "Arrow", "A"),
            family(1, "Shapes", "R"),
            family(2, "Draw", "P"),
            draw(Kind::Text),
            draw(Kind::Step),
            (AddPicture, Icon::Picture, ("Add Picture", "I"), adding),
            family(3, "Blur or Hide", "B"),
            family(4, "Spotlight or Magnify", "S"),
            (
                Fit(crate::editor::shape::Fit::Open),
                Icon::Crop,
                ("Crop", "C"),
                ed.tool == Tool::Shape,
            ),
        ];
        let mut x = group.x + 4.;
        for (i, (action, icon, (name, key), on)) in tools.into_iter().enumerate() {
            if matches!(i, 1 | 7 | 9) {
                c.fill(rect(x + 3., TOP / 2. - 8., 1., 16.), 0., t.line);
                x += 7.;
            }
            let r = rect(x, TOP / 2. - 14., 36., 28.);
            self.icon(c, r, action, icon, (name, key), (true, on));
            x += 36.;
        }
    }

    /// Kind, color, size and fill for the tool in hand or the selected mark.
    pub(super) fn mark_options(
        &mut self,
        c: &mut Canvas,
        ed: &Editor,
        kind: Kind,
        following: Option<u8>,
    ) {
        let t = c.theme;
        let (mut x, y) = self.pen;
        // A line has no corners to turn into a rectangle's.
        let same = |k: &Kind| {
            ed.selected.is_none() || k.boxed() == kind.boxed() && k.straight() == kind.straight()
        };
        let family: Vec<_> = family(kind).iter().copied().filter(same).collect();
        if family.len() > 1 {
            let wide = 34. * family.len() as f32;
            let parts: Vec<_> = family
                .iter()
                .map(|k| (Draw(*k), name(*k).0, Some(icon(*k)), *k == kind))
                .collect();
            self.segments(c, rect(x, y - 14., wide, 28.), 14., &parts);
            x += wide + 6.;
        }
        if kind.colored() {
            x += 2.;
            for (i, color) in COLORS.into_iter().enumerate() {
                let r = rect(x, y - 14., 26., 28.);
                let key = (i + 1).to_string();
                let over = self.add_bare(r, Ink(color), INKS[i], &key);
                let on = ed.color() == color;
                self.last(|i| i.on = Some(on));
                Self::ink(c, r, Some(color), (on, over));
                x += 26.;
            }
            #[cfg(target_os = "macos")]
            {
                let r = rect(x, y - 14., 26., 28.);
                let over = self.add_bare(r, AnyInk, "Any Color", "");
                let now = ed.color();
                let on = !COLORS.contains(&now);
                self.last(|i| i.on = Some(on));
                let own = if on { Some(now) } else { ed.own() };
                Self::ink(c, r, None, (on, over));
                if let Some(own) = own {
                    let size = if on { 8. } else { 9. };
                    let ring = c.disc(r, size + 3., WHITE);
                    c.border(ring, ring.w / 2., 0.5, 0x00000047);
                    c.disc(r, size, own);
                }
                x += 26.;
            }
            x += 2.;
        }
        if kind.weighted() {
            for (i, name) in SIZES.iter().enumerate() {
                let r = rect(x, y - 14., 28., 28.);
                let over = self.add_bare(r, Weight(i), name, "");
                let on = ed.weight() == Some(i);
                self.last(|i| i.on = Some(on));
                self.chosen(c, r, Weight(i), over, on);
                let size = [5., 8., 12.][i];
                c.disc(r, size, if on { t.ink } else { t.sub });
                x += 28.;
            }
            let r = rect(x + 6., y - 12., 78., 24.);
            self.knob(c, ed, r, (Slider::Weight, "Size"));
            x = r.right() + 12.;
        }
        if kind.fillable() {
            let label = if kind == Kind::Text { "Label" } else { "Fill" };
            x = self.choice(c, (x, y), Fill, label, label, ed.filled()) + 4.;
        }
        let Some(index) = ed.selected else {
            if !kind.colored() {
                // The pill grows with it.
                let tip = line((x + 4., y), f32::INFINITY);
                x = c.text(hint(kind), tip, BODY, t.sub).right() + 8.;
            }
            self.pen.0 = x;
            return;
        };
        if kind == Kind::Picture && ed.fps == 0 {
            let label = (None, "Place Beside");
            let r = rect(x, y - 14., Self::wide(c, label), 28.);
            self.button(c, r, Beside, label, Tone::Bare, true);
            x = r.right() + 4.;
        }
        if ed.fps > 0 {
            let on = ed.edit.marks().get(index).is_some_and(Markup::follows);
            let label = match following {
                Some(percent) => format!("Looking… {percent}%"),
                None => "Follow Page".into(),
            };
            let name = "Moves along when the page scrolls";
            x = self.choice(c, (x, y), Follow, &label, name, on) + 4.;
        }
        Self::divide(c, x + 2., y);
        x += 9.;
        for (action, icon, name) in [
            (
                Duplicate,
                Icon::Duplicate,
                ("Duplicate", keys!("⌘D", "Ctrl+D")),
            ),
            (Erase, Icon::Trash, ("Delete", keys!("⌫", "Del"))),
        ] {
            let r = rect(x, y - 14., 32., 28.);
            self.icon(c, r, action, icon, name, (true, false));
            x += 32.;
        }
        self.pen.0 = x;
    }

    /// A round sample of a color, or of all of them.
    fn ink(c: &mut Canvas, r: Rect, color: Option<u32>, (on, over): (bool, bool)) {
        let t = c.theme;
        let size = match (on, over) {
            (true, _) => 14.,
            (_, true) => 20.,
            _ => 18.,
        };
        let dot = match color {
            Some(color) => c.disc(r, size, color),
            #[cfg(target_os = "macos")]
            None => c.wheel(r, size),
            #[cfg(not(target_os = "macos"))]
            None => return,
        };
        if on {
            c.border(dot.inset(-4.), dot.w / 2. + 4., 1.5, t.ink);
        }
        // Black needs more of an edge on the dark plate than white on the light one.
        let (wide, edge) = if t.dark {
            (1., 0xffffff73)
        } else {
            (0.5, 0x00000047)
        };
        c.border(dot, dot.w / 2., wide, edge);
    }

    pub(super) fn mark_handles(c: &mut Canvas, ed: &Editor, layout: Layout) {
        let image = layout.image;
        let Some(mark) = ed.selection_mark() else {
            return;
        };
        let handles = ed.handles(image);
        // On an even ground nothing else shows where one of these is.
        let faint = matches!(
            mark.kind(),
            Kind::Blur
                | Kind::Pixelate
                | Kind::Spotlight
                | Kind::Magnify
                | Kind::Enlarge
                | Kind::Picture
        );
        if faint && let [a, _, b, _] = handles[..] {
            let (x, y) = (a.0.min(b.0), a.1.min(b.1));
            let frame = rect(x, y, (a.0 - b.0).abs(), (a.1 - b.1).abs());
            c.border(frame.inset(-0.5), 0., 1., c.theme.accent_hover);
        }
        let letters = mark.kind() == Kind::Text;
        if letters || handles.is_empty() || ed.typing.is_some() {
            let [l, t, r, b] = mark.outline();
            let (x, y) = ed.to_screen(image, (l, t));
            let (right, bottom) = ed.to_screen(image, (r, b));
            let frame = rect(x, y, right - x, bottom - y).inset(-4.);
            c.border(
                frame,
                if letters { 0. } else { 5. },
                1.5,
                c.theme.accent_hover,
            );
        }
        for (index, (x, y)) in handles.into_iter().enumerate() {
            // The one that bends a line looks different from its ends.
            let bend = index == 2 && mark.kind().bends();
            if letters && index > 3 {
                // A bar says that a side moves on its own.
                let bar = rect(x - 3., y - 8., 6., 16.);
                c.shadow(bar, 3., 3., 1., 0x00000059);
                c.fill(bar, 3., c.theme.accent);
                c.fill(bar.inset(1.5), 1.5, WHITE);
                continue;
            }
            let half = if bend { 5.5 } else { 6. };
            let knob = rect(x - half, y - half, half * 2., half * 2.);
            c.shadow(knob, half, 3., 1., 0x00000059);
            let (ring, middle) = if bend {
                (WHITE, c.theme.accent)
            } else {
                (c.theme.accent, WHITE)
            };
            c.fill(knob, half, ring);
            c.fill(knob.inset(2.), half - 2., middle);
        }
        Self::caret(c, ed, image, &mark);
    }

    /// Where the next letter goes, or everything if that is selected.
    pub(super) fn caret(c: &mut Canvas, ed: &Editor, image: Rect, mark: &Markup) {
        if let (Some(typing), Some((p, height))) = (&ed.typing, ed.typing_caret()) {
            if let Some(part) = typing.caret.part() {
                for [l, t, r, b] in mark.highlight(part) {
                    let (x, y) = ed.to_screen(image, (l, t));
                    let (right, bottom) = ed.to_screen(image, (r, b));
                    c.fill(rect(x, y, right - x, bottom - y), 2., 0x2f9bff66);
                }
            } else {
                let (x, y) = ed.to_screen(image, p);
                let (_, bottom) = ed.to_screen(image, (p.0, p.1 + height));
                c.fill(rect(x - 1.25, y, 2.5, bottom - y), 1., 0x06141a88);
                c.fill(rect(x - 0.75, y + 0.5, 1.5, bottom - y - 1.), 0., WHITE);
            }
        }
    }
}
