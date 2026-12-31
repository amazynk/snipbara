//! The settings on Linux and Windows. They have the window to themselves, or
//! lie over the editor. What they say comes from `prefs.rs`.
use super::*;
use crate::{
    family::{self, Site},
    prefs::{self, Group, Line as Named, Switch},
    settings::{SIZES, Settings as Values},
};
#[cfg(not(windows))]
use crate::{
    pile::{After, Side},
    prefs::{AFTERS, SIDES},
};
use snipbara_engine::FrameRate;
use std::borrow::Cow;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Page {
    #[default]
    General,
    Recording,
    Shortcuts,
    #[cfg(not(windows))]
    Saving,
    Help,
    /// Other apps by the same people.
    More,
}

impl Page {
    pub const ALL: [Self; std::mem::variant_count::<Self>()] = [
        Self::General,
        Self::Recording,
        Self::Shortcuts,
        #[cfg(not(windows))]
        Self::Saving,
        Self::Help,
        Self::More,
    ];

    /// The same names as on the Mac.
    const fn words(self) -> (&'static str, Icon) {
        match self {
            Self::General => ("General", Icon::Settings),
            Self::Recording => ("Recording", Icon::Video),
            Self::Shortcuts => ("Shortcuts", Icon::Keyboard),
            #[cfg(not(windows))]
            Self::Saving => ("Saving", Icon::Folder),
            Self::Help => ("Help", Icon::Bulb),
            Self::More => ("More Apps", Icon::Grid),
        }
    }
}

/// What a control in there does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Change {
    Page(Page),
    Flip(Switch, bool),
    #[cfg(not(windows))]
    Side(Side),
    #[cfg(not(windows))]
    After(After),
    /// Show our text and controls at this size, in percent.
    Size(u16),
    Rate(FrameRate),
    #[cfg(not(windows))]
    Gif(bool),
    /// Save somewhere else, or where the system keeps its own again.
    #[cfg(not(windows))]
    Folder,
    #[cfg(not(windows))]
    UsualFolder,
    /// The desktop looks after the shortcuts.
    #[cfg(target_os = "linux")]
    Keys,
    /// Delete every recent capture, after another question.
    #[cfg(not(windows))]
    Empty,
    #[cfg(not(windows))]
    Emptied,
    #[cfg(not(windows))]
    Keep,
    #[cfg(target_os = "linux")]
    CopyLog,
    Close,
}

/// What the window shows besides the settings.
pub struct Prefs<'a> {
    pub page: Page,
    pub values: &'a Values,
    /// Keys and what they do.
    pub keys: &'a [(&'static str, String)],
    /// The desktop has a place to change them.
    #[cfg(target_os = "linux")]
    pub desktop_keys: bool,
    /// Where a save without a question goes.
    #[cfg(not(windows))]
    pub folder: &'a str,
    /// How many captures are kept and how much room they take.
    #[cfg(not(windows))]
    pub kept: (usize, u64),
    /// Someone has to confirm that all of them go.
    #[cfg(not(windows))]
    pub asking: bool,
    /// They have the window to themselves.
    pub alone: bool,
}

const SIZE: (f32, f32) = (744., 500.);
const SIDE: f32 = 176.;
const EDGE: f32 = 20.;
const ROUND: f32 = 12.;

/// The control of a row, from its right side.
type Control<'a> = Box<dyn FnOnce(&mut Controls, &mut Canvas, Rect) -> Rect + 'a>;

struct Row<'a> {
    title: &'a str,
    /// It has its own picture.
    site: Option<Site> = None,
    hint: Cow<'a, str>,
    /// How much of the width the hint gets. A longer one goes on below. The
    /// others are cut, like the name of a folder.
    folds: Option<f32> = None,
    control: Control<'a>,
}

/// From one line of a hint to the next.
const STEP: f32 = 16.;

fn named<'a>(line: Named, control: Control<'a>) -> Row<'a> {
    let (title, hint) = line.words();
    Row {
        title,
        hint: hint.unwrap_or_default().into(),
        control,
        ..
    }
}

/// Choices side by side. Each is as wide as its name needs.
fn among<'a>(parts: Vec<(Change, &'a str, bool)>) -> Control<'a> {
    Box::new(move |ui, c, r| {
        let t = c.theme;
        let wide = |c: &Canvas, name: &str| c.width(name, LABEL) + 26.;
        let all: f32 = parts.iter().map(|(_, name, _)| wide(c, name)).sum();
        let track = rect(r.right() - all, r.mid().1 - 14., all, 28.);
        c.fill(track, 14., t.control);
        let mut x = track.x;
        for (change, name, on) in parts {
            let part = rect(x, track.y, wide(c, name), track.h);
            let over = ui.add(part, Action::Change(change), name, "");
            ui.last(|item| item.on = Some(on));
            if on {
                let face = part.inset(2.);
                c.shadow(face, 12., 3., 1., t.shadow);
                c.fill(face, 12., if t.dark { t.press } else { t.raised });
            } else if over {
                c.fill(part.inset(2.), 12., t.hover);
            }
            c.center(name, part, if on { LABEL } else { BODY }, t.ink);
            x = part.right();
        }
        track
    })
}

/// Buttons, the last one at the right.
fn buttons<'a>(parts: Vec<(Action, &'a str, Tone, bool)>) -> Control<'a> {
    Box::new(move |ui, c, r| {
        let mut left = r.right();
        for (action, name, tone, enabled) in parts.into_iter().rev() {
            let wide = Controls::wide(c, (None, name));
            let part = rect(left - wide, r.mid().1 - 14., wide, 28.);
            ui.button(c, part, action, (None, name), tone, enabled);
            left = part.x - 8.;
        }
        rect(left + 8., r.y, r.right() - left - 8., r.h)
    })
}

/// Something with a picture and a button that opens its page.
fn leads<'a>(site: Site, name: &'a str) -> Row<'a> {
    Row {
        title: "",
        site: Some(site),
        hint: "".into(),
        control: buttons(vec![(Browse(site), name, Tone::Plain, true)]),
        ..
    }
}

fn flips<'a>(values: &'a Values, group: Group) -> Vec<Row<'a>> {
    let own = Switch::ALL.into_iter().filter(|s| s.group() == group);
    own.map(|switch| {
        let (title, hint) = switch.words();
        let on = switch.of(values);
        let control: Control<'a> = Box::new(move |ui, c, r| {
            let flip = Action::Change(Change::Flip(switch, !on));
            ui.toggle(c, r, flip, (title, hint.unwrap_or_default()), on)
        });
        Row {
            title,
            hint: hint.unwrap_or_default().into(),
            // The switch is as wide everywhere.
            folds: Some(SIZE.0 - SIDE - 2. * EDGE - 28. - 60.),
            control,
            ..
        }
    })
    .collect()
}

impl<'a> Prefs<'a> {
    pub const SIZE: (f64, f64) = (SIZE.0 as f64, SIZE.1 as f64);

    /// What is on the page.
    fn boxes(&self) -> Vec<Vec<Row<'a>>> {
        let values = self.values;
        match self.page {
            Page::General => self.general(),
            Page::Recording => {
                let rates = [(FrameRate::Fps30, "30 fps"), (FrameRate::Fps60, "60 fps")];
                let rates =
                    rates.map(|(rate, name)| (Change::Rate(rate), name, rate == values.rate));
                let rate = Row {
                    hint: prefs::about_rate(values.rate).into(),
                    ..named(Named::Rate, among(rates.into()))
                };
                #[cfg(not(windows))]
                let gif = {
                    let gifs = [(false, "MP4"), (true, "GIF")];
                    let gifs = gifs.map(|(gif, name)| (Change::Gif(gif), name, gif == values.gif));
                    named(Named::Format, among(gifs.into()))
                };
                let rows = [
                    rate,
                    #[cfg(not(windows))]
                    gif,
                ];
                cfg_select! {
                    windows => vec![rows.into()],
                    _ => vec![rows.into(), flips(values, Group::Recording)],
                }
            }
            Page::Shortcuts => {
                let rows = self.keys.iter().map(|(title, keys)| Row {
                    title,
                    hint: "".into(),
                    control: Box::new(move |_, c: &mut Canvas, r: Rect| {
                        c.right(keys, line((r.x, r.mid().1), r.w), BODY, c.theme.sub)
                    }),
                    ..
                });
                vec![rows.collect()]
            }
            #[cfg(not(windows))]
            Page::Saving => vec![vec![self.folder()], vec![self.kept()]],
            Page::Help => {
                let ways = [
                    (ShowLog, "Show", Tone::Plain, true),
                    #[cfg(target_os = "linux")]
                    (Action::Change(Change::CopyLog), "Copy", Tone::Plain, true),
                ];
                let version = Row {
                    title: concat!("Snipbara ", env!("CARGO_PKG_VERSION")),
                    hint: "Free and open source".into(),
                    ..leads(Site::Snipbara, "Website")
                };
                let (title, hint) = family::DISCORD;
                let discord = Row {
                    title,
                    hint: hint.into(),
                    ..leads(Site::Discord, "Join")
                };
                vec![
                    vec![discord, version],
                    vec![named(Named::Log, buttons(ways.into()))],
                ]
            }
            Page::More => {
                let rows = family::App::ALL.into_iter().map(|app| Row {
                    title: app.words().0,
                    hint: app.words().1.into(),
                    ..leads(Site::App(app), "Get")
                });
                vec![rows.collect()]
            }
        }
    }

    fn general(&self) -> Vec<Vec<Row<'a>>> {
        let values = self.values;
        let sizes = SIZES.map(|(size, name)| (Change::Size(size), name, size == values.size));
        let size = vec![named(Named::Size, among(sizes.into()))];
        cfg_select! {
            windows => vec![flips(values, Group::New), size],
            _ => {{
                let sides =
                    SIDES.map(|(side, name)| (Change::Side(side), name, side == values.side));
                let afters =
                    AFTERS.map(|(after, name)| (Change::After(after), name, after == values.after));
                let cards = vec![
                    named(Named::Side, among(sides.into())),
                    named(Named::After, among(afters.into())),
                ];
                let habits = size.into_iter().chain(flips(values, Group::Habits));
                vec![flips(values, Group::New), cards, habits.collect()]
            }}
        }
    }

    #[cfg(not(windows))]
    fn folder(&self) -> Row<'a> {
        let choose = Action::Change(Change::Folder);
        let mut ways = vec![(choose, "Choose…", Tone::Plain, true)];
        if self.values.folder.is_some() {
            let usual = Action::Change(Change::UsualFolder);
            ways.insert(0, (usual, "Use Default", Tone::Bare, true));
        }
        Row {
            hint: self.folder.into(),
            ..named(Named::Folder, buttons(ways))
        }
    }

    #[cfg(not(windows))]
    fn kept(&self) -> Row<'a> {
        if self.asking {
            let (keep, gone) = (Change::Keep, Change::Emptied);
            return Row {
                title: "Delete all of them?",
                hint: "This can’t be undone. Files you saved stay.".into(),
                control: buttons(vec![
                    (Action::Change(keep), "Keep", Tone::Plain, true),
                    (Action::Change(gone), "Delete All", Tone::Danger, true),
                ]),
                ..
            };
        }
        let (ask, any) = (Action::Change(Change::Empty), self.kept.0 > 0);
        let ways = vec![(ask, "Delete All…", Tone::Plain, any)];
        Row {
            hint: prefs::about_kept(self.kept).into(),
            ..named(Named::Kept, buttons(ways))
        }
    }
}

impl Controls {
    pub fn settings(&mut self, c: &mut Canvas, v: &Prefs<'_>) {
        let t = c.theme;
        let (w, h) = c.size();
        self.clear(c);
        let all = if v.alone {
            c.fill(rect(0., 0., w, h), 0., t.canvas);
            rect(0., 0., w, h)
        } else {
            c.fill(rect(0., 0., w, h), 0., 0x00000059);
            let (wide, high) = SIZE;
            let sheet = rect((w - wide) / 2., (h - high) / 2., wide, high);
            c.shadow(sheet, ROUND, 30., 10., t.shadow);
            c.fill(sheet, ROUND, t.canvas);
            sheet
        };
        let side = rect(all.x, all.y, SIDE, all.h);
        if v.alone {
            c.fill(side, 0., t.bar);
        } else {
            c.fill(side, ROUND, t.bar);
            c.fill(
                rect(side.x + ROUND, side.y, SIDE - ROUND, side.h),
                0.,
                t.bar,
            );
        }
        c.fill(rect(side.right(), side.y, 0.5, side.h), 0., t.line);
        for (i, page) in Page::ALL.into_iter().enumerate() {
            let (name, icon) = page.words();
            let r = rect(side.x + 10., side.y + 12. + 38. * i as f32, SIDE - 20., 34.);
            let on = page == v.page;
            let over = self.add(r, Action::Change(Change::Page(page)), name, "");
            self.last(|item| item.on = Some(on));
            if on {
                c.fill(r, 9., t.press);
            } else if over {
                c.fill(r, 9., t.hover);
            }
            c.icon(icon, rect(r.x + 10., r.y, 16., r.h), 16., t.ink);
            let label = rect(r.x + 36., r.y, r.w - 44., r.h);
            c.text(name, label, if on { LABEL } else { BODY }, t.ink);
        }
        let room = rect(side.right() + EDGE, all.y, all.w - SIDE - 2. * EDGE, all.h);
        let head = line((room.x + 2., room.y + 28.), room.w - 40.);
        c.text(v.page.words().0, head, bold(17.), t.ink);
        if v.page == Page::More {
            // The way out of the settings is at the right end.
            let wide = head.w - if v.alone { -36. } else { 0. };
            c.right(
                family::MAKERS,
                line((head.x, head.mid().1), wide),
                SMALL,
                t.sub,
            );
        }
        if !v.alone {
            let r = rect(room.right() - 24., room.y + 14., 28., 28.);
            let words = ("Close", "Esc");
            let close = Action::Change(Change::Close);
            self.icon(c, r, close, Icon::Close, words, (true, false));
        }
        let mut y = room.y + 52.;
        for rows in v.boxes() {
            y = self.rows(c, (room.x, y), room.w, rows);
        }
        #[cfg(target_os = "linux")]
        if v.page == Page::Shortcuts && v.desktop_keys {
            let name = "Change…";
            let wide = Self::wide(c, (None, name));
            let r = rect(room.right() - wide, y, wide, 28.);
            let note = "The desktop looks after these keys, so they work in every app.";
            let wide = r.x - room.x - 18.;
            Self::note(c, (room.x + 2., y + 6.), wide, note, t.sub);
            let change = Action::Change(Change::Keys);
            self.button(c, r, change, (None, name), Tone::Plain, true);
        }
    }

    /// Rows that belong together in a box. Returns where the next box goes.
    fn rows(&mut self, c: &mut Canvas, (x, y): Point, wide: f32, rows: Vec<Row<'_>>) -> f32 {
        let t = c.theme;
        let parts = |c: &Canvas, row: &Row<'_>| match row.folds {
            Some(wide) => super::sound::wrap(c, &row.hint, wide, SMALL),
            None => super::sound::lines(c, &row.hint, wide, SMALL, 1),
        };
        let rows: Vec<_> = rows.into_iter().map(|row| (parts(c, &row), row)).collect();
        let tall = |(parts, row): &(Vec<_>, Row<'_>)| {
            let more = STEP * parts.len().saturating_sub(1) as f32;
            more + if row.hint.is_empty() { 44. } else { 52. }
        };
        let high: f32 = rows.iter().map(tall).sum();
        let all = rect(x, y, wide, high);
        c.fill(all, ROUND, t.bar);
        c.border(all, ROUND, 0.5, t.line);
        let mut top = y;
        for row in rows {
            let r = rect(x + 14., top, wide - 28., tall(&row));
            let (parts, row) = row;
            if top > y {
                c.fill(rect(r.x, top, r.w + 14., 0.5), 0., t.line);
            }
            top = r.bottom();
            let taken = (row.control)(self, c, r);
            let mut room = r.before(taken, 16.);
            if let Some(site) = row.site {
                let picture = rect(r.x - 2., r.mid().1 - 16., 32., 32.);
                c.site(site, picture);
                room = room.after(picture, 12.);
            }
            if row.hint.is_empty() {
                c.cut(row.title, room, BODY, t.ink);
            } else {
                let first = r.y + 17.;
                c.cut(row.title, line((room.x, first), room.w), BODY, t.ink);
                for (i, part) in parts.into_iter().enumerate() {
                    let at = line((room.x, first + 18. + STEP * i as f32), room.w);
                    c.cut(row.hint[part].trim_end(), at, SMALL, t.sub);
                }
            }
        }
        all.bottom() + 14.
    }
}
