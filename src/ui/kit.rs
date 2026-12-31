//! The controls every screen is made of.
use super::*;
use crate::theme::Theme;
use std::time::{Duration, Instant};

/// The icon of a button and the space before its name.
const MARK: f32 = 19.;

/// A tip appears after a short rest on a control.
const REST: Duration = Duration::from_millis(550);

pub(super) use crate::bar::keys;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Tone {
    /// No background until the pointer is over it.
    Bare,
    Plain,
    /// The one thing people usually do next.
    Main,
    Danger,
}

/// A control on screen and what it is called.
pub struct Item {
    pub rect: Rect,
    pub action: Action,
    pub name: String,
    pub keys: String,
    /// What it does, if the name alone doesn't say it.
    pub about: String,
    /// Whether a switch or a choice is on.
    pub on: Option<bool>,
    /// Where a slider's knob is in percent, and what is written beside it.
    pub level: Option<(u8, String)>,
    /// Its name isn't written on it.
    bare: bool,
}

impl Item {
    /// Only its icon shows, so its name comes in a tip.
    pub(super) fn name_it(&mut self, name: &str) {
        (self.name, self.bare) = (name.to_owned(), true);
    }
}

#[derive(Default)]
pub struct Controls {
    pub mouse: Point,
    pub pressed: Option<Action>,
    pub focus: Option<Action>,
    /// The keyboard moved the focus, so it shows where it is.
    pub keyed: bool,
    /// Something in the editor is being dragged, so no tip gets in the way.
    pub(super) dragging: bool,
    /// The text field on screen.
    pub field: Option<Rect>,
    /// Where the toolbar starts, right of the window's own buttons.
    pub lead: f32,
    /// How far the panel beside the picture is scrolled, how far it can be
    /// and where it is.
    pub(super) slide: f32,
    pub(super) slack: f32,
    pub(super) side: Option<Rect>,
    /// Where the next option of a tool goes, and its middle.
    pub(super) pen: Point,
    items: Vec<Item>,
    /// What floats above other things, and how many controls lie below it.
    covers: Vec<(usize, Rect)>,
    /// The same from the last time, for whatever is drawn before it.
    above: Vec<(usize, Rect)>,
    /// The control under the pointer and when it got there.
    over: Option<(Action, Instant)>,
    /// A tip is on screen, so the next one can follow at once.
    warm: bool,
    #[cfg(not(target_os = "macos"))]
    pub(super) sill: super::bar::Sill,
}

impl Controls {
    /// Start over for another screen under the same pointer.
    pub fn renew(&mut self) {
        *self = Self {
            mouse: self.mouse,
            lead: self.lead,
            ..Default::default()
        };
    }

    pub fn items(&self) -> &[Item] {
        &self.items
    }

    pub fn hit(&self) -> Option<Action> {
        self.item().map(|i| i.action)
    }

    /// Where the button for this is.
    #[cfg(target_os = "linux")]
    pub fn place_of(&self, action: Action) -> Option<Rect> {
        let item = self.items.iter().find(|i| i.action == action);
        item.map(|i| i.rect)
    }

    /// Where that is.
    #[cfg(target_os = "linux")]
    pub fn spot(&self) -> Option<Rect> {
        self.item().map(|i| i.rect)
    }

    fn item(&self) -> Option<&Item> {
        let covers = self.covers.iter().filter(|(_, r)| r.contains(self.mouse));
        let below = covers.map(|(below, _)| *below).max().unwrap_or(0);
        self.items[below.min(self.items.len())..]
            .iter()
            .rev()
            .find(|i| i.rect.contains(self.mouse))
    }

    pub(super) fn place(&self, action: Action) -> Option<Rect> {
        let mut items = self.items.iter();
        items.find(|i| i.action == action).map(|i| i.rect)
    }

    /// Where a slider's knob can go.
    pub fn rail(&self, slider: Slider) -> Option<Rect> {
        self.place(Slide(slider)).map(|r| r.inset(10.))
    }

    pub fn tab(&mut self, back: bool) {
        let count = self.items.len();
        if count == 0 {
            return;
        }
        self.keyed = true;
        let current = self.items.iter().position(|i| self.focus == Some(i.action));
        let next = if back {
            (current.unwrap_or(0) + count - 1) % count
        } else {
            current.map_or(0, |i| (i + 1) % count)
        };
        self.focus = Some(self.items[next].action);
    }

    /// Call after the pointer moved.
    pub fn moved(&mut self) {
        let now = self.hit();
        if now != self.over.map(|(a, _)| a) {
            self.over = now.map(|a| (a, Instant::now()));
            if now.is_none() {
                self.warm = false;
            }
        }
    }

    /// When the tip of the control under the pointer is due.
    pub fn tip_due(&self) -> Option<Instant> {
        let (action, since) = self.over?;
        let waiting = !self.warm
            && self.pressed.is_none()
            && !self.dragging
            && self.item().is_some_and(|i| i.action == action && i.bare);
        waiting.then(|| since + REST)
    }

    pub fn begin(&mut self, c: &mut Canvas) {
        self.items.clear();
        self.above = std::mem::take(&mut self.covers);
        self.side = None;
        self.field = None;
        self.dragging = false;
        let (w, h) = c.size();
        c.fill(rect(0., 0., w, h), 0., c.theme.bar);
    }

    /// The same for something that floats, with nothing behind it.
    #[cfg(target_os = "linux")]
    pub(super) fn renew_below(&mut self) {
        self.items.clear();
        self.above = std::mem::take(&mut self.covers);
        self.field = None;
    }

    /// What was drawn is there only to look at.
    #[cfg(not(target_os = "macos"))]
    pub(super) fn forget(&mut self) {
        self.items.clear();
    }

    /// Cover everything drawn so far.
    pub fn clear(&mut self, c: &mut Canvas) {
        self.items.clear();
        if let Some(heard) = &mut c.heard {
            heard.clear();
        }
    }

    /// Returns true if the panel beside the picture takes this.
    pub fn scroll_side(&mut self, by: f32) -> bool {
        let over = self.side.is_some_and(|r| r.contains(self.mouse));
        if over {
            self.slide = (self.slide + by).clamp(0., self.slack);
        }
        over
    }

    /// Draw a part of the window that scrolls. Nothing outside of it can be
    /// seen or clicked.
    pub(super) fn scrolled(
        &mut self,
        c: &mut Canvas,
        view: Rect,
        draw: impl FnOnce(&mut Self, &mut Canvas, f32) -> f32,
    ) {
        let known = self.items.len();
        let top = view.y - self.slide;
        let mut tall = 0.;
        c.clip_overlays(view, |c| tall = draw(self, c, top) - top);
        self.confine(known, view);
        self.slack = (tall - view.h).max(0.);
        self.slide = self.slide.min(self.slack);
        self.side = Some(view);
        if self.slack > 0. {
            let long = (view.h * view.h / tall).max(24.);
            let at = (view.h - long) * self.slide / self.slack;
            let bar = rect(view.right() - 7., view.y + at, 4., long);
            c.fill(bar, 2., c.theme.press);
        }
    }

    /// Controls that came after the first `known` ones can only be reached
    /// where they show.
    pub(super) fn confine(&mut self, known: usize, view: Rect) {
        for item in self.items.drain(known..).collect::<Vec<_>>() {
            let r = item.rect;
            let (from, to) = (r.y.max(view.y), r.bottom().min(view.bottom()));
            if to - from > 8. {
                let rect = rect(r.x, from, r.w, to - from);
                self.items.push(Item { rect, ..item });
            }
        }
    }

    /// Something floats here. Nothing below it feels the pointer.
    pub(super) fn cover(&mut self, r: Rect) {
        self.covers.push((self.items.len(), r));
    }

    /// The pointer is on something that floats over the picture.
    pub fn covered(&self) -> bool {
        self.covers.iter().any(|(_, r)| r.contains(self.mouse))
    }

    /// Make an area respond to clicks. Returns true under the pointer.
    pub(super) fn add(&mut self, r: Rect, action: Action, name: &str, keys: &str) -> bool {
        self.items.push(Item {
            rect: r,
            action,
            name: name.to_owned(),
            keys: keys.to_owned(),
            about: String::new(),
            on: None,
            level: None,
            bare: false,
        });
        let known = self.items.len();
        let hidden = |(below, r): &(usize, Rect)| *below >= known && r.contains(self.mouse);
        r.contains(self.mouse) && !self.above.iter().any(hidden)
    }

    /// The same for a control that only shows an icon.
    pub(super) fn add_bare(&mut self, r: Rect, action: Action, name: &str, keys: &str) -> bool {
        let over = self.add(r, action, name, keys);
        if let Some(item) = self.items.last_mut() {
            item.bare = true;
        }
        over
    }

    /// Describe the control that was added last.
    pub(super) fn last(&mut self, change: impl FnOnce(&mut Item)) {
        if let Some(item) = self.items.last_mut() {
            change(item);
        }
    }

    pub(super) fn held(&self, action: Action) -> bool {
        self.pressed == Some(action) && self.hit() == Some(action)
    }

    /// A tip next to the control under the pointer, and the focus ring. Draw
    /// this last.
    pub fn finish(&mut self, c: &mut Canvas) {
        // A tip repeats what the control says about itself.
        let heard = c.heard.take();
        self.explain(c);
        c.heard = heard;
    }

    fn explain(&mut self, c: &mut Canvas) {
        let t = c.theme;
        let mut items = self.items.iter().filter(|_| self.keyed);
        if let Some(item) = items.find(|i| self.focus == Some(i.action)) {
            let round = (item.rect.h / 2.).min(18.);
            c.border(item.rect.inset(-3.), round + 3., 2., t.glow);
        }
        let Some(item) = self
            .item()
            .filter(|i| i.bare && self.pressed.is_none() && !self.dragging)
        else {
            return;
        };
        let rested = self
            .over
            .is_some_and(|(a, since)| a == item.action && since.elapsed() >= REST);
        if !rested && !self.warm {
            return;
        }
        let (w, h) = c.size();
        let r = item.rect;
        let gap = if item.keys.is_empty() { 0. } else { 8. };
        let wide = c.width(&item.name, medium(12.)) + gap + c.width(&item.keys, SMALL) + 18.;
        let wide = wide.min(w - 12.);
        let tall = 26.;
        // Below the toolbar and its options, above everything else.
        let (x, y) = if r.y < TOP + 52. {
            (r.mid().0 - wide / 2., r.bottom() + 7.)
        } else {
            (r.mid().0 - wide / 2., r.y - tall - 7.)
        };
        let tip = rect(x.min(w - wide - 6.).max(6.), y, wide, tall);
        // The strip of a recording has no room for one.
        if tip.bottom() > h {
            return;
        }
        c.shadow(tip, 6., 10., 3., t.shadow);
        c.fill(tip, 6., t.raised);
        c.border(tip, 6., 1., t.line);
        let inner = rect(tip.x + 9., tip.y, tip.w - 18., tip.h);
        let keys = c.right(&item.keys, inner, SMALL, t.sub);
        c.cut(&item.name, inner.before(keys, gap), medium(12.), t.ink);
        self.warm = true;
    }

    fn ground(&self, t: &Theme, action: Action, tone: Tone, over: bool) -> u32 {
        let held = over && self.pressed == Some(action);
        match tone {
            Tone::Bare if held => t.press,
            Tone::Bare if over => t.hover,
            Tone::Bare => 0,
            Tone::Plain if held => t.press,
            Tone::Plain if over => t.over,
            Tone::Plain => t.control,
            Tone::Main if over => t.accent_hover,
            Tone::Main => t.accent,
            Tone::Danger if over => t.red_hover,
            Tone::Danger => t.red,
        }
    }

    /// How wide a button with this on it is.
    pub(super) fn wide(c: &Canvas, (icon, label): (Option<Icon>, &str)) -> f32 {
        c.width(label, LABEL) + 24. + if icon.is_some() { MARK } else { 0. }
    }

    pub(super) fn button(
        &mut self,
        c: &mut Canvas,
        r: Rect,
        action: Action,
        (icon, label): (Option<Icon>, &str),
        tone: Tone,
        enabled: bool,
    ) {
        let t = c.theme;
        let over = enabled && self.add(r, action, label, "");
        let strong = matches!(tone, Tone::Main | Tone::Danger);
        let ground = self.ground(&t, action, tone, over);
        let ground = if enabled || !strong {
            ground
        } else {
            t.control
        };
        c.fill(r, r.h / 2., ground);
        let ink = match (enabled, strong) {
            (false, _) => t.faint,
            (true, true) => WHITE,
            (true, false) => t.ink,
        };
        let font = if strong { LABEL } else { BODY };
        let mark = match icon {
            Some(_) if label.is_empty() => 14.,
            Some(_) => MARK,
            None => 0.,
        };
        let room = r.w - mark - 16.;
        let both = c.width(label, font).min(room) + mark;
        let inner = rect(r.mid().0 - both / 2., r.y, both, r.h);
        if let Some(icon) = icon {
            c.icon(icon, rect(inner.x, r.y, 14., r.h), 14., ink);
        }
        let name = rect(inner.x + mark, r.y, both - mark, r.h);
        c.text(label, name, font, ink);
    }

    /// An icon that explains itself in a tip.
    pub(super) fn icon(
        &mut self,
        c: &mut Canvas,
        r: Rect,
        action: Action,
        icon: Icon,
        (name, keys): (&str, &str),
        (enabled, on): (bool, bool),
    ) {
        let t = c.theme;
        let over = enabled && self.add_bare(r, action, name, keys);
        if enabled && on {
            self.last(|i| i.on = Some(true));
        }
        let ground = if on {
            t.press
        } else {
            self.ground(&t, action, Tone::Bare, over)
        };
        c.fill(r, r.h / 2., ground);
        c.icon(icon, r, 16., if enabled { t.ink } else { t.faint });
    }

    /// One choice in a toolbar. Returns where the next one starts.
    pub(super) fn choice(
        &mut self,
        c: &mut Canvas,
        (x, y): Point,
        action: Action,
        label: &str,
        name: &str,
        on: bool,
    ) -> f32 {
        let r = rect(x, y - 14., c.width(label, LABEL) + 20., 28.);
        let over = self.add(r, action, label, "");
        self.last(|i| {
            i.on = Some(on);
            if name != label {
                i.about = name.to_owned();
            }
        });
        self.chosen(c, r, action, over, on);
        c.center(label, r, BODY, c.theme.ink);
        r.right() + 2.
    }

    /// The background of a choice.
    pub(super) fn chosen(&self, c: &mut Canvas, r: Rect, action: Action, over: bool, on: bool) {
        let t = c.theme;
        if on {
            c.fill(r, r.h / 2., t.press);
        } else if over {
            c.fill(r, r.h / 2., self.ground(&t, action, Tone::Bare, over));
        }
    }

    /// Options of a tool, floating over the picture. `draw` starts at the pen
    /// and leaves it behind what it drew.
    pub(super) fn pill(
        &mut self,
        c: &mut Canvas,
        (middle, top): Point,
        draw: impl Fn(&mut Self, &mut Canvas),
    ) {
        let known = self.items.len();
        self.pen = (0., top + 20.);
        let wide = c.measure(|c| {
            draw(self, c);
            self.pen.0 + 12.
        });
        self.items.truncate(known);
        let r = rect((middle - wide / 2.).round().max(8.), top, wide, 40.);
        self.cover(r);
        self.float(c, r, 20.);
        self.pen = (r.x + 6., top + 20.);
        draw(self, c);
    }

    /// The ground of something that floats over the picture.
    pub(super) fn float(&mut self, c: &mut Canvas, r: Rect, radius: f32) {
        let t = c.theme;
        c.shadow(r, radius, 14., 8., t.shadow);
        c.fill(r, radius, t.glass);
        c.border(r.inset(-0.5), radius + 0.5, 0.5, t.line);
    }

    /// Choices of which one is on, side by side on one ground. Returns where
    /// it ends.
    pub(super) fn segments(
        &mut self,
        c: &mut Canvas,
        r: Rect,
        round: f32,
        parts: &[(Action, &str, Option<Icon>, bool)],
    ) {
        let t = c.theme;
        c.fill(r, round, t.control);
        let wide = r.w / parts.len() as f32;
        for (i, (action, name, icon, on)) in parts.iter().enumerate() {
            let part = rect(r.x + wide * i as f32, r.y, wide, r.h);
            let over = match icon {
                Some(_) => self.add_bare(part, *action, name, ""),
                None => self.add(part, *action, name, ""),
            };
            self.last(|item| item.on = Some(*on));
            if *on {
                c.fill(part, round, t.press);
            } else if over {
                c.fill(part, round, t.hover);
            }
            match icon {
                Some(icon) => c.icon(*icon, part, 15., t.ink),
                None => {
                    c.center(name, part, BODY, t.ink);
                }
            }
        }
    }

    /// A thin line between groups in a toolbar.
    pub(super) fn divide(c: &mut Canvas, x: f32, y: f32) {
        c.fill(rect(x, y - 9., 1., 18.), 0., c.theme.line);
    }

    /// The hairline under the toolbar.
    pub(super) fn rule(c: &mut Canvas, y: f32) {
        let w = c.size().0;
        c.fill(rect(0., y - 1., w, 1.), 0., c.theme.line);
    }
}
