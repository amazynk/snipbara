//! The editor: a toolbar, the tools and the picture.
use super::markup::DOCK;
use super::*;
use crate::editor::Layout;

/// Buttons in the toolbar.
const CELL: f32 = 32.;
const TALL: f32 = 30.;
const HIGH: f32 = (TOP - TALL) / 2.;

/// The corners of a crop, just outside the picture.
pub(super) fn brackets(c: &mut Canvas, r: Rect, size: f32, stroke: f32, color: u32) {
    for (x, sx) in [(r.x, 1.), (r.right(), -1.)] {
        for (y, sy) in [(r.y, 1.), (r.bottom(), -1.)] {
            c.line((x, y), (x + sx * size, y), stroke, color);
            c.line((x, y), (x, y + sy * size), stroke, color);
        }
    }
}

impl Controls {
    pub fn review(&mut self, c: &mut Canvas, v: &Review<'_>) {
        let layout = self.stage(c, v);
        if let Some(bar) = layout.timeline {
            self.timeline(c, v, bar);
        }
        if v.editor.inspector {
            self.inspector(c, v, layout.bottom);
        }
        self.options(c, v, layout.canvas);
        self.news(c, v, layout.canvas);
        self.toolbar(c, v);
    }

    pub fn selection(&mut self, c: &mut Canvas, v: &Selection<'_>) {
        let editor = v.editor;
        self.stage(c, &Review { editor, .. });
        self.area_header(c, editor);
        self.choices(c, v);
    }

    /// The picture on its ground, between the two rules.
    fn stage(&mut self, c: &mut Canvas, v: &Review<'_>) -> Layout {
        let (w, t) = (c.size().0, c.theme);
        self.dragging = v.editor.dragging();
        let layout = v.editor.layout(c.size());
        c.fill(rect(0., TOP, w, layout.bottom - TOP), 0., t.canvas);
        self.picture(c, v, layout);
        Self::rule(c, TOP);
        Self::rule(c, layout.bottom);
        layout
    }

    /// What the tool in hand can do, floating over the picture.
    fn options(&mut self, c: &mut Canvas, v: &Review<'_>, canvas: Rect) {
        let editor = v.editor;
        let at = (canvas.mid().0, TOP + 10.);
        if let Some(kind) = editor.target() {
            self.pill(c, at, |ui, c| ui.mark_options(c, editor, kind, v.following));
            return;
        }
        if editor.tool == Tool::Shape {
            self.pill(c, at, |ui, c| ui.shape_options(c, v));
        }
    }

    /// Two or more buttons that belong together.
    fn group(c: &mut Canvas, r: Rect) {
        c.fill(r, r.h / 2., c.theme.group);
        c.border(r, r.h / 2., 0.5, c.theme.line);
    }

    /// Name, tools and the ways out.
    fn toolbar(&mut self, c: &mut Canvas, v: &Review<'_>) {
        let t = c.theme;
        let w = c.size().0;
        let editor = v.editor;
        let idle = !v.busy;
        c.fill(rect(0., 0., w, TOP - 1.), 0., t.bar);
        let mid = TOP / 2.;
        let mut x = w - 8. - 76.;
        let r = rect(x, mid - 18., 76., 36.);
        let label = if v.copied { "Copied" } else { "Copy" };
        self.button(c, r, Copy, (None, label), Tone::Main, idle);
        self.last(|i| i.keys = keys!("⌘C", "Ctrl+C").into());
        x -= 84.;
        let r = rect(x, mid - 18., 76., 36.);
        let open = editor.tool == Tool::Format;
        let save = Format(crate::editor::format::Pick::Open);
        self.button(c, r, save, (None, "Save…"), Tone::Plain, idle);
        if open {
            self.last(|i| i.on = Some(true));
            c.fill(r, 18., t.press);
        }
        let saving = r.right();
        let share = cfg!(target_os = "macos");
        let wide = if share { 78. } else { 43. };
        x -= 8. + wide;
        Self::group(c, rect(x, mid - 18., wide, 36.));
        let r = rect(x + 4., mid - 14., 35., 28.);
        let name = ("Inspector", keys!("⌥⌘I", "Ctrl+Alt+I"));
        let on = editor.inspector;
        self.icon(c, r, Inspector(None), Icon::Inspector, name, (true, on));
        #[cfg(target_os = "macos")]
        {
            let r = rect(x + 39., mid - 14., 35., 28.);
            let ready = idle && !v.finishing;
            let name = ("Share, or drag into another app", "");
            self.icon(c, r, Share, Icon::Share, name, (ready, false));
        }
        x -= 86.;
        // They come with the first change. Nothing else moves for them.
        if editor.can_undo() || editor.can_redo() {
            Self::group(c, rect(x, mid - 18., 78., 36.));
            for (i, action, icon, name, enabled) in [
                (
                    0.,
                    Undo,
                    Icon::Undo,
                    ("Undo", keys!("⌘Z", "Ctrl+Z")),
                    editor.can_undo(),
                ),
                (
                    1.,
                    Redo,
                    Icon::Redo,
                    ("Redo", keys!("⇧⌘Z", "Ctrl+Y")),
                    editor.can_redo(),
                ),
            ] {
                let r = rect(x + 4. + 35. * i, mid - 14., 35., 28.);
                self.icon(c, r, action, icon, name, (enabled, false));
            }
        }
        // In the middle of the window, as long as there is room.
        let tools = ((w - DOCK) / 2.).min(x - 16. - DOCK).max(self.lead);
        self.dock(c, editor, tools.round());
        let room = tools - 16. - self.lead - 7.;
        if room > 90. {
            let x = self.lead + 7.;
            let mut under = format::dimensions(editor);
            if editor.fps > 0 {
                let length = editor.edit.length().seconds(editor.fps);
                under = format!("{under}, {}", stamp(length));
            }
            let short = brief(v.title).filter(|_| c.width(v.title, TITLE) > room);
            let title = short.as_deref().unwrap_or(v.title);
            c.cut(title, line((x, mid - 7.), room), TITLE, t.ink);
            let small = regular(11.).even();
            c.cut(&under, line((x, mid + 9.), room), small, t.sub);
        }
        Self::rule(c, TOP);
        if open {
            self.saving(c, v, saving);
        }
        #[cfg(target_os = "macos")]
        if editor.tool == Tool::Adding {
            self.adding(c, v);
        }
    }

    fn picture(&mut self, c: &mut Canvas, v: &Review<'_>, layout: Layout) {
        let editor = v.editor;
        let t = c.theme;
        #[cfg(not(windows))]
        let inspecting = v.panel.is_some();
        #[cfg(windows)]
        let inspecting = false;
        let staged = layout.stage.is_some();
        let overlays = |c: &mut Canvas| {
            if layout.zoomed {
                return;
            }
            // The engine paints everything else into the picture.
            let r = editor.selection(layout.image);
            let img = layout.image;
            let shades = [
                rect(img.x, img.y, img.w, r.y - img.y),
                rect(img.x, r.bottom(), img.w, img.bottom() - r.bottom()),
                rect(img.x, r.y, r.x - img.x, r.h),
                rect(r.right(), r.y, img.right() - r.right(), r.h),
            ];
            for shade in shades.into_iter().filter(|_| editor.framing()) {
                c.fill(shade, 0., SHADE);
            }
            if inspecting {
                #[cfg(not(windows))]
                if let Some(panel) = v.panel
                    && cfg_select! {
                        target_os = "macos" => !v.waiting,
                        _ => true,
                    }
                {
                    Self::inspection_overlays(c, editor, panel);
                }
                return;
            }
            if editor.tool == Tool::Camera {
                Self::camera_frame(c, editor, layout);
                return;
            }
            if editor.caption().is_some() {
                Self::caption_frame(c, editor, layout);
                return;
            }
            if editor.closeup().is_some() {
                Self::closeup_frame(c, editor, layout);
                return;
            }
            if matches!(editor.tool, Tool::Mark(_)) || editor.selected.is_some() {
                Self::mark_handles(c, editor, layout);
                return;
            }
            if !editor.framing() {
                return;
            }
            c.border(r.inset(-1.), 0., 1., 0x0000004d);
            c.border(r, 0., 1., 0xffffffb0);
            let arm = 16f32.min(r.w / 2.).min(r.h / 2.);
            brackets(c, r, arm, 5., 0x0000007a);
            brackets(c, r, arm, 3.5, WHITE);
            if r.w > 80. && r.h > 60. {
                for x in [r.x, r.right()] {
                    let bar = rect(x - 1.75, r.mid().1 - 11., 3.5, 22.);
                    c.fill(bar.inset(-0.75), 2.5, 0x0000007a);
                    c.fill(bar, 1.75, WHITE);
                }
                for y in [r.y, r.bottom()] {
                    let bar = rect(r.mid().0 - 11., y - 1.75, 22., 3.5);
                    c.fill(bar.inset(-0.75), 2.5, 0x0000007a);
                    c.fill(bar, 1.75, WHITE);
                }
            }
        };
        // The space in one that is see-through would show it.
        let solid = v.poster.is_none_or(|p| !p.translucent());
        if solid && !staged && v.page.is_none() {
            c.shadow(layout.crop, 0., 22., 6., t.shadow);
        }
        let face = |c: &mut Canvas| {
            if let Some(r) = v.face {
                c.bubble(r);
            }
        };
        if let Some(page) = v.page {
            c.load_page(page, &editor.edit, layout.image, layout.view);
        }
        if layout.stage.is_some() {
            c.clip_overlays(layout.view, |c| {
                Self::staged(c, v, layout);
                face(c);
                overlays(c);
            });
        } else if v.page.is_some() {
            let view = layout.view;
            c.piece(layout.image, view, 0.);
            // Handles stay whole, except where the page goes on.
            let image = layout.image;
            let edge = |on: bool| if on { 7. } else { 0. };
            let (left, top) = (edge(image.x >= view.x), edge(image.y >= view.y));
            let bounds = rect(
                view.x - left,
                view.y - top,
                view.w + left + edge(image.right() <= view.right()),
                view.h + top + edge(image.bottom() <= view.bottom()),
            );
            c.clip_overlays(bounds, overlays);
        } else if layout.zoomed {
            c.piece(layout.image, layout.crop, 0.);
            face(c);
            if editor.tool == Tool::Camera {
                Self::camera_frame(c, editor, layout);
            }
        } else {
            if editor.framing() {
                c.image(layout.image);
            } else {
                c.piece(layout.image, layout.crop, 0.);
            }
            face(c);
            c.clip_overlays(layout.canvas, overlays);
        }
        if let Some(thumb) = editor.scroll_thumb(layout) {
            c.fill(thumb, 2.5, t.faint);
        }
    }

    fn area_header(&mut self, c: &mut Canvas, editor: &Editor) {
        let name = ("Back", keys!("⌘W", "Esc"));
        let r = rect(self.lead, HIGH, CELL, TALL);
        self.icon(c, r, Back, Icon::Back, name, (true, false));
        Self::divide(c, self.lead + CELL + 6., TOP / 2.);
        let mut x = c.size().0 - 12.;
        for (action, icon, name, enabled) in [
            (
                Redo,
                Icon::Redo,
                ("Redo", keys!("⇧⌘Z", "Ctrl+Y")),
                editor.can_redo(),
            ),
            (
                Undo,
                Icon::Undo,
                ("Undo", keys!("⌘Z", "Ctrl+Z")),
                editor.can_undo(),
            ),
        ] {
            x -= CELL;
            let r = rect(x, HIGH, CELL, TALL);
            self.icon(c, r, action, icon, name, (enabled, false));
        }
        #[cfg(not(windows))]
        self.copy_text_button(c, editor, self.lead + CELL + 13.);
        let size = format::dimensions(editor);
        c.center(&size, rect(0., 0., c.size().0, TOP), BODY, c.theme.sub);
    }

    /// What to do with the selected area.
    fn choices(&mut self, c: &mut Canvas, v: &Selection<'_>) {
        let t = c.theme;
        let (w, h) = c.size();
        let y = h - 50.;
        let mut left = 16.;
        #[allow(unused_mut)]
        let mut switches = vec![
            (
                Mic,
                Icon::Mic,
                if v.sample { "Mic tone" } else { "Microphone" },
                v.audio.microphone,
            ),
            (
                SystemSound,
                Icon::Sound,
                if v.sample {
                    "System tone"
                } else {
                    "System audio"
                },
                v.audio.system,
            ),
        ];
        #[cfg(target_os = "macos")]
        switches.push((
            Webcam,
            Icon::Webcam,
            if v.sample { "Face" } else { "Camera" },
            v.camera,
        ));
        for (action, icon, label, on) in switches {
            let r = rect(left, y, Self::wide(c, (Some(icon), label)), 36.);
            let over = self.add(r, action, label, "");
            self.last(|i| i.on = Some(on));
            let ground = match (on, over) {
                (true, _) => t.tint,
                (_, true) => t.hover,
                _ => t.control,
            };
            c.fill(r, 18., ground);
            let ink = if on { t.glow } else { t.ink };
            c.icon(icon, rect(r.x + 12., r.y, 15., r.h), 15., ink);
            let name = line((r.x + 33., r.mid().1), r.w - 43.);
            c.text(label, name, LABEL, ink);
            left = r.right() + 8.;
        }
        let mut right = w - 16.;
        for (action, icon, label, tone) in [
            (Record, Icon::Dot, "Record", Tone::Danger),
            (Still, Icon::Camera, "Screenshot", Tone::Plain),
        ] {
            let label = (Some(icon), label);
            let wide = Self::wide(c, label);
            right -= wide;
            self.button(c, rect(right, y, wide, 36.), action, label, tone, true);
            right -= 8.;
        }
        let hint = if v.sample {
            "A test picture to practice with. Press Record"
        } else {
            cfg_select! {
                target_os = "linux" => v.way_to_stop,
                _ => keys!(
                    "Return records, S takes a screenshot",
                    "Enter records, S takes a screenshot"
                ),
            }
        };
        let room = line((left + 12., y + 18.), right - left - 24.);
        if c.width(hint, SMALL) < room.w {
            c.right(hint, room, SMALL, t.sub);
        }
    }
}

/// What a capture is and when it was taken, for where its name doesn't fit.
fn brief(title: &str) -> Option<String> {
    let (first, time) = title.split_once(" at ")?;
    let (what, date) = first.rsplit_once(' ')?;
    let digits = |text: &str, mark: char| {
        let clean = text.chars().all(|c| c.is_ascii_digit() || c == mark);
        clean && text.matches(mark).count() == 2
    };
    if !digits(date, '-') || !digits(time, '.') {
        return None;
    }
    let (time, _) = time.rsplit_once('.')?;
    Some(format!("{what}, {}", time.replace('.', ":")))
}

#[test]
fn only_a_name_of_ours_gets_shorter() {
    let short = brief("Screenshot 2026-12-30 at 04.28.02");
    assert_eq!(short.as_deref(), Some("Screenshot, 04:28"));
    for name in ["Meeting at 5", "Notes 2026-12-30 at home", "Screenshot"] {
        assert_eq!(brief(name), None);
    }
}
