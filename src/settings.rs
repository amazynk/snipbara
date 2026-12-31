//! What Snipbara remembers between launches, and the global shortcuts that
//! follow from it.
#[cfg(target_os = "macos")]
use crate::macos::keys;
use crate::{
    looks::{MOST, Saved},
    pile::{After, Side},
    plan::Plan,
};
use anyhow::{Context, Result};
use global_hotkey::{
    GlobalHotKeyManager,
    hotkey::{CMD_OR_CTRL, Code, HotKey, Modifiers},
};
#[cfg(not(windows))]
use snipbara_engine::media::Edit;
#[cfg(target_os = "macos")]
use snipbara_engine::pointer::Look;
use snipbara_engine::{FrameRate, capture::Area, errors::Note};
use std::{io::Write, path::PathBuf};

/// Commands that work while another app is in front.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Global {
    Capture,
    Text,
    /// The last area, without choosing it again.
    #[cfg(target_os = "macos")]
    Again,
    /// The last minute, as a recording.
    #[cfg(target_os = "macos")]
    Last,
    Stop,
    Mark,
}

impl Global {
    #[cfg(target_os = "macos")]
    pub const ALL: [Self; std::mem::variant_count::<Self>()] = [
        Self::Capture,
        Self::Text,
        Self::Again,
        Self::Last,
        Self::Stop,
        Self::Mark,
    ];
    #[cfg(not(target_os = "macos"))]
    pub const ALL: [Self; std::mem::variant_count::<Self>()] =
        [Self::Capture, Self::Text, Self::Stop, Self::Mark];

    /// Its name in the settings file.
    fn word(self) -> &'static str {
        match self {
            Self::Capture => "capture",
            Self::Text => "text",
            #[cfg(target_os = "macos")]
            Self::Again => "again",
            #[cfg(target_os = "macos")]
            Self::Last => "last",
            Self::Stop => "stop",
            Self::Mark => "mark",
        }
    }

    /// What it does. The menus show it there.
    #[cfg(target_os = "macos")]
    pub fn command(self) -> crate::ui::Action {
        use crate::{analysis::Command, ui::Action};
        match self {
            Self::Capture => Action::Select,
            Self::Text => Action::Inspect(Command::Quick),
            Self::Again => Action::SameArea,
            Self::Last => Action::KeepLast,
            Self::Stop => Action::Stop,
            Self::Mark => Action::Mark,
        }
    }

    #[cfg(target_os = "macos")]
    pub fn title(self) -> &'static str {
        match self {
            Self::Capture => "Capture",
            Self::Text => "Copy text",
            Self::Again => "Same area again",
            Self::Last => "Keep the last minute",
            Self::Stop => "Finish a recording",
            Self::Mark => "Mark a moment",
        }
    }

    #[cfg(target_os = "macos")]
    pub fn about(self) -> &'static str {
        match self {
            Self::Capture => "Picture or recording",
            Self::Text => "Straight to dragging over words",
            Self::Again => "No dragging",
            Self::Last => "If Snipbara remembers it",
            Self::Stop => "",
            Self::Mark => "While recording",
        }
    }

    fn usual(self) -> HotKey {
        let key = match self {
            Self::Capture => Code::Digit1,
            Self::Text => Code::Digit2,
            #[cfg(target_os = "macos")]
            // macOS keeps ⇧⌘6 for the Touch Bar, even without one.
            Self::Again => {
                let mods = CMD_OR_CTRL | Modifiers::SHIFT | Modifiers::ALT;
                return HotKey::new(Some(mods), Code::Digit1);
            }
            // Like the one that ends a recording.
            #[cfg(target_os = "macos")]
            Self::Last => {
                let mods = CMD_OR_CTRL | Modifiers::SHIFT | Modifiers::ALT;
                return HotKey::new(Some(mods), Code::Enter);
            }
            Self::Stop => Code::Enter,
            Self::Mark => Code::KeyM,
        };
        HotKey::new(Some(CMD_OR_CTRL | Modifiers::SHIFT), key)
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Settings {
    keys: [Option<HotKey>; Global::ALL.len()],
    pub rate: FrameRate,
    /// Size of our own text and controls in percent.
    pub size: u16,
    /// What the desktop gave us for the screen from last time. On Wayland it
    /// doesn't ask again for that one.
    #[cfg(target_os = "linux")]
    pub screen: Option<String>,
    /// The last selection and its display.
    pub area: Option<(u32, Area)>,
    /// macOS has asked for screen recording once. It never asks again.
    #[cfg(target_os = "macos")]
    pub asked: bool,
    #[cfg(target_os = "macos")]
    pub omit: crate::capture::Omit,
    /// What was captured last, and how.
    pub plan: Plan,
    /// The capybara looks over the bar.
    #[cfg(target_os = "macos")]
    pub capybara: bool,
    /// What someone draws during a recording can still be moved or deleted.
    /// Otherwise it goes right into the pictures, and nothing is left to do at
    /// the end.
    #[cfg(not(windows))]
    pub loose: bool,
    /// Whisper listens, if it is there.
    #[cfg(target_os = "macos")]
    pub whisper: bool,
    /// Every capture is ready to paste as soon as it is taken.
    #[cfg(not(windows))]
    pub copy: bool,
    /// Look for private details in every new picture.
    #[cfg(not(windows))]
    pub private: bool,
    /// Keep the last minute of the screen.
    #[cfg(not(windows))]
    pub hindsight: bool,
    /// An area for a picture can be adjusted before it is taken.
    pub adjust: bool,
    /// Backdrops to use again.
    pub looks: Vec<Saved>,
    /// This one is behind every new picture, if someone wants that.
    pub dress: Saved,
    pub dressed: bool,
    /// Where new captures wait, and what becomes of them after a while.
    pub side: Side,
    pub after: After,
    /// Record this one while it is connected, not the default microphone.
    #[cfg(target_os = "macos")]
    pub microphone: Option<String>,
    /// New recordings show a ring around clicks.
    #[cfg(target_os = "macos")]
    pub clicks: bool,
    /// New recordings become GIFs.
    #[cfg(not(windows))]
    pub gif: bool,
    /// Save here and not where the system keeps its screenshots.
    #[cfg(not(windows))]
    pub folder: Option<PathBuf>,
    /// The first run is over. On Linux that is when it has told its shortcut.
    #[cfg(not(windows))]
    pub welcomed: bool,
    /// The version of macOS that is ready to read text for this app.
    #[cfg(target_os = "macos")]
    pub reader: Option<String>,
    /// The panel beside the picture is open.
    pub inspector: bool,
    #[cfg(not(windows))]
    pub tips: crate::tips::Tips,
    /// The size someone gave the editor, in points of the interface. Until
    /// then it is as large as each capture needs.
    pub editor: Option<(u16, u16)>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            keys: Global::ALL.map(|g| Some(g.usual())),
            rate: if cfg!(target_os = "macos") {
                FrameRate::Fps60
            } else {
                FrameRate::Fps30
            },
            size: SIZES[0].0,
            #[cfg(target_os = "linux")]
            screen: None,
            area: None,
            #[cfg(target_os = "macos")]
            asked: false,
            // A private message shouldn't end up in a recording by accident.
            #[cfg(target_os = "macos")]
            omit: crate::capture::Omit {
                icons: false,
                notifications: true,
            },
            plan: Plan::default(),
            #[cfg(target_os = "macos")]
            capybara: true,
            #[cfg(not(windows))]
            loose: true,
            #[cfg(target_os = "macos")]
            whisper: true,
            #[cfg(not(windows))]
            copy: true,
            #[cfg(not(windows))]
            private: false,
            #[cfg(not(windows))]
            hindsight: false,
            adjust: false,
            looks: vec![],
            dress: Saved::default(),
            dressed: false,
            side: Side::default(),
            after: After::default(),
            #[cfg(target_os = "macos")]
            microphone: None,
            #[cfg(target_os = "macos")]
            clicks: false,
            #[cfg(not(windows))]
            gif: false,
            #[cfg(not(windows))]
            folder: None,
            #[cfg(not(windows))]
            welcomed: false,
            #[cfg(target_os = "macos")]
            reader: None,
            inspector: false,
            #[cfg(not(windows))]
            tips: crate::tips::Tips::default(),
            editor: None,
        }
    }
}

/// macOS keeps its own text size for a fixed list of Apple's apps.
pub const SIZES: [(u16, &str); 4] = [
    (100, "Standard"),
    (115, "Large"),
    (130, "Larger"),
    (150, "Largest"),
];

const HEADER: &str = "Snipbara settings 1";

fn file() -> Result<PathBuf> {
    #[cfg(target_os = "macos")]
    let base = std::env::home_dir().map(|dir| dir.join("Library/Application Support"));
    #[cfg(windows)]
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    #[cfg(target_os = "linux")]
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::home_dir().map(|dir| dir.join(".config")));
    let base = base
        .filter(|dir| dir.is_absolute())
        .context("Cannot locate a folder for the settings")?;
    Ok(base
        .join(if cfg!(target_os = "linux") {
            "snipbara"
        } else {
            "Snipbara"
        })
        .join("settings"))
}

/// A file next to the settings.
pub fn beside(name: &str) -> Result<PathBuf> {
    Ok(file()?.with_file_name(name))
}

impl Settings {
    /// Anything missing or unreadable keeps its usual value.
    pub fn load() -> Self {
        // There are none before the first start.
        let there = file().ok().filter(|path| path.exists());
        let text = there
            .and_then(|path| std::fs::read_to_string(path).or_note("The settings can’t be read"));
        text.map_or_else(Self::default, |text| Self::read(&text))
    }

    fn read(text: &str) -> Self {
        let mut out = Self::default();
        let mut lines = text.lines();
        if lines.next() != Some(HEADER) {
            return out;
        }
        // Older versions had no first run to finish.
        #[cfg(target_os = "macos")]
        {
            out.welcomed = true;
        }
        for (word, value) in lines.filter_map(|l| l.split_once(' ')) {
            if let Some(i) = Global::ALL.iter().position(|g| g.word() == word) {
                if value == "off" {
                    out.keys[i] = None;
                } else if let Ok(key) = value.parse() {
                    out.keys[i] = Some(key);
                }
            } else if word == "rate" {
                out.rate = match value {
                    "30" => FrameRate::Fps30,
                    "60" => FrameRate::Fps60,
                    _ => out.rate,
                };
            } else if word == "size"
                && let Ok(size) = value.parse()
                && SIZES.iter().any(|s| s.0 == size)
            {
                out.size = size;
            }
            #[cfg(target_os = "linux")]
            if word == "screen" {
                out.screen = Some(value.into());
            }
            #[cfg(target_os = "macos")]
            if word == "asked" {
                out.asked = value == "screen";
            }
            #[cfg(target_os = "macos")]
            if word == "icons" {
                out.omit.icons = value == "hide";
            } else if word == "notifications" {
                out.omit.notifications = value != "show";
            }
            if word == "inspector" {
                out.inspector = value == "on";
            }
            if word == "editor"
                && let Some((w, h)) = value.split_once(' ')
                && let (Ok(w), Ok(h)) = (w.parse(), h.parse())
            {
                out.editor = Some((w, h));
            }
            if word == "capture-as" {
                out.plan = Plan::read(value);
            }
            #[cfg(not(windows))]
            if word == "copy" {
                out.copy = value != "off";
            } else if word == "tips" {
                out.tips = crate::tips::Tips::read(value);
            } else if word == "gif" {
                out.gif = value == "on";
            } else if word == "folder" {
                out.folder = Some(value.into());
            } else if word == "private" {
                out.private = value == "on";
            } else if word == "hindsight" {
                out.hindsight = value == "on";
            }
            if word == "look"
                && out.looks.len() < MOST
                && let Some(look) = Saved::read(value)
            {
                out.looks.push(look);
            } else if word == "new-look"
                && let Some(look) = Saved::read(value)
            {
                out.dress = look;
            } else if word == "dressed" {
                out.dressed = value == "on";
            }
            if word == "adjust" {
                out.adjust = value == "on";
            } else if word == "corner" {
                out.side = match value {
                    "left" => Side::Left,
                    _ => Side::Right,
                };
            } else if word == "cards" {
                out.after = match value {
                    "stay" => After::Stay,
                    "close" => After::Close,
                    _ => After::Lean,
                };
            }
            #[cfg(not(windows))]
            if word == "loose-drawings" {
                out.loose = value != "off";
            }
            #[cfg(not(windows))]
            if word == "welcomed" {
                out.welcomed = value == "on";
            }
            #[cfg(target_os = "macos")]
            if word == "capybara" {
                out.capybara = value != "off";
            } else if word == "whisper" {
                out.whisper = value != "off";
            } else if word == "clicks" {
                out.clicks = value == "on";
            } else if word == "microphone" {
                out.microphone = Some(value.into());
            } else if word == "reader" {
                out.reader = Some(value.into());
            }
            if word == "area" {
                let n: Vec<u32> = value.split(' ').flat_map(str::parse).collect();
                if let [display, x, y, w, h] = n[..] {
                    out.area = Some((display, Area { x, y, w, h }));
                }
            }
        }
        out
    }

    pub fn save(&self) -> Result<()> {
        let path = file()?;
        let dir = path.parent().context("Cannot save the settings")?;
        std::fs::create_dir_all(dir)?;
        // A crash halfway leaves the previous file.
        let mut out = tempfile::NamedTempFile::new_in(dir)?;
        self.write(&mut out)?;
        out.persist(path).context("Cannot save the settings")?;
        Ok(())
    }

    fn write(&self, out: &mut impl Write) -> Result<()> {
        writeln!(out, "{HEADER}")?;
        for g in Global::ALL {
            let key = self.key(g).map_or("off".into(), HotKey::into_string);
            writeln!(out, "{} {key}", g.word())?;
        }
        writeln!(out, "rate {}", self.rate.fps())?;
        writeln!(out, "size {}", self.size)?;
        let inspector = if self.inspector { "on" } else { "off" };
        writeln!(out, "inspector {inspector}")?;
        if let Some((w, h)) = self.editor {
            writeln!(out, "editor {w} {h}")?;
        }
        #[cfg(target_os = "linux")]
        if let Some(screen) = &self.screen {
            writeln!(out, "screen {screen}")?;
        }
        if let Some((display, Area { x, y, w, h })) = self.area {
            writeln!(out, "area {display} {x} {y} {w} {h}")?;
        }
        #[cfg(target_os = "macos")]
        for (word, hide) in [
            ("icons", self.omit.icons),
            ("notifications", self.omit.notifications),
        ] {
            writeln!(out, "{word} {}", if hide { "hide" } else { "show" })?;
        }
        writeln!(out, "capture-as {}", self.plan.line())?;
        writeln!(out, "adjust {}", if self.adjust { "on" } else { "off" })?;
        for look in &self.looks {
            writeln!(out, "look {}", look.line()?)?;
        }
        writeln!(out, "new-look {}", self.dress.line()?)?;
        writeln!(out, "dressed {}", if self.dressed { "on" } else { "off" })?;
        let side = match self.side {
            Side::Left => "left",
            Side::Right => "right",
        };
        writeln!(out, "corner {side}")?;
        let after = match self.after {
            After::Stay => "stay",
            After::Lean => "lean",
            After::Close => "close",
        };
        writeln!(out, "cards {after}")?;
        // A name with a line break can't be read back.
        #[cfg(not(windows))]
        let name = |name: Option<&str>| {
            name.filter(|n| !n.contains(['\n', '\r']))
                .map(str::to_owned)
        };
        #[cfg(not(windows))]
        {
            writeln!(out, "copy {}", if self.copy { "on" } else { "off" })?;
            writeln!(out, "tips {}", self.tips.line())?;
            writeln!(out, "gif {}", if self.gif { "on" } else { "off" })?;
            writeln!(out, "private {}", if self.private { "on" } else { "off" })?;
            let hindsight = if self.hindsight { "on" } else { "off" };
            writeln!(out, "hindsight {hindsight}")?;
            let loose = if self.loose { "on" } else { "off" };
            writeln!(out, "loose-drawings {loose}")?;
            let welcomed = if self.welcomed { "on" } else { "off" };
            writeln!(out, "welcomed {welcomed}")?;
            if let Some(folder) = name(self.folder.as_ref().and_then(|f| f.to_str())) {
                writeln!(out, "folder {folder}")?;
            }
        }
        #[cfg(target_os = "macos")]
        {
            for (word, on) in [
                ("capybara", self.capybara),
                ("clicks", self.clicks),
                ("whisper", self.whisper),
            ] {
                writeln!(out, "{word} {}", if on { "on" } else { "off" })?;
            }
            for (word, kept) in [
                ("microphone", self.microphone.as_deref()),
                ("reader", self.reader.as_deref()),
            ] {
                if let Some(kept) = name(kept) {
                    writeln!(out, "{word} {kept}")?;
                }
            }
        }
        #[cfg(target_os = "macos")]
        if self.asked {
            writeln!(out, "asked screen")?;
        }
        Ok(())
    }

    pub fn key(&self, g: Global) -> Option<HotKey> {
        self.keys[g as usize]
    }

    #[cfg(target_os = "macos")]
    pub fn restore_keys(&mut self) {
        self.keys = Self::default().keys;
    }

    /// How someone wants new recordings to look, if this one differs from it.
    #[cfg(not(windows))]
    pub fn styled(&self, mut edit: Edit) -> Option<Edit> {
        #[cfg(target_os = "macos")]
        let clicks = self.clicks && edit.trail().is_some_and(|t| t.presses().next().is_some());
        // Wayland tells nobody about them.
        #[cfg(target_os = "linux")]
        let clicks = false;
        #[cfg(target_os = "macos")]
        if clicks {
            edit.pointer = Some(Look {
                size: 100,
                smooth: false,
                clicks: true,
            });
        }
        if self.gif {
            edit.format.gif = true;
            edit.format.size = crate::editor::format::GIF;
        }
        (clicks || self.gif).then_some(edit)
    }

    #[cfg(target_os = "macos")]
    pub fn usual_keys(&self) -> bool {
        self.keys == Self::default().keys
    }

    #[cfg(target_os = "macos")]
    pub fn set(&mut self, g: Global, key: Option<HotKey>) {
        self.keys[g as usize] = key;
    }
}

pub fn symbols(mods: Modifiers) -> String {
    let mac = cfg!(target_os = "macos");
    let mut out = String::new();
    for (modifier, symbol, name) in [
        (Modifiers::CONTROL, "⌃", "Ctrl + "),
        (Modifiers::ALT, "⌥", "Alt + "),
        (Modifiers::SHIFT, "⇧", "Shift + "),
        (Modifiers::META, "⌘", "Super + "),
    ] {
        if mods.contains(modifier) {
            out.push_str(if mac { symbol } else { name });
        }
    }
    out
}

/// How the shortcut looks on this system, like ⇧⌘1 or Ctrl + Shift + M.
pub fn label(key: HotKey) -> String {
    let mut out = symbols(key.mods);
    #[cfg(target_os = "macos")]
    out.push_str(&keys::name(key.key));
    #[cfg(not(target_os = "macos"))]
    {
        let name = key.key.to_string();
        let short = name.strip_prefix("Key").or(name.strip_prefix("Digit"));
        out.push_str(short.unwrap_or(&name));
    }
    out
}

/// Whether the keys would stop doing something useful in other apps, because
/// most of them use a single modifier.
#[cfg(target_os = "macos")]
pub fn risky(key: HotKey) -> bool {
    let name = key.key.to_string();
    let function = name
        .strip_prefix('F')
        .is_some_and(|n| n.parse::<u8>().is_ok());
    let strong = key.mods.intersects(Modifiers::META | Modifiers::CONTROL);
    !function && !(strong && key.mods.iter().count() > 1)
}

/// Whether the keys can be registered. An app that shares its shortcut
/// can't be noticed this way.
#[cfg(target_os = "macos")]
pub fn free(key: HotKey) -> bool {
    GlobalHotKeyManager::new().is_ok_and(|m| m.register(key).is_ok())
}

/// The global shortcuts that are in place right now. Another app may hold
/// some of them.
#[derive(Default)]
pub struct Shortcuts {
    pub wanted: Vec<Global>,
    live: Vec<(Global, HotKey, String)>,
    /// Releases every shortcut when it goes away.
    _manager: Option<GlobalHotKeyManager>,
}

impl Shortcuts {
    /// Drop the previous ones first. A key can only be held once.
    pub fn install(settings: &Settings, wanted: Vec<Global>) -> Self {
        let manager = (!wanted.is_empty())
            .then(|| GlobalHotKeyManager::new().ok())
            .flatten();
        let mut live = vec![];
        if let Some(manager) = &manager {
            for &g in &wanted {
                if let Some(key) = settings.key(g)
                    && manager.register(key).is_ok()
                {
                    live.push((g, key, label(key)));
                }
            }
        }
        Self {
            wanted,
            live,
            _manager: manager,
        }
    }

    /// The keys to show for a command that works right now.
    pub fn label(&self, g: Global) -> Option<&str> {
        let (_, _, label) = self.live.iter().find(|(l, ..)| *l == g)?;
        Some(label)
    }

    pub fn find(&self, id: u32) -> Option<Global> {
        let (g, ..) = self.live.iter().find(|(_, key, _)| key.id() == id)?;
        Some(*g)
    }
}

/// Two settings were on a page and never in the file, so they were gone after
/// the next start. A new one doesn't compile until it is here.
#[test]
fn every_setting_is_still_there_after_a_start() {
    let usual = Settings::default();
    let mut other_look = Saved::default();
    other_look.backdrop.padding = 12.5;
    let other = Settings {
        keys: [None; Global::ALL.len()],
        rate: match usual.rate {
            FrameRate::Fps30 => FrameRate::Fps60,
            FrameRate::Fps60 => FrameRate::Fps30,
        },
        size: 130,
        #[cfg(target_os = "linux")]
        screen: Some("a token".into()),
        area: Some((7, Area::full(640, 480))),
        #[cfg(target_os = "macos")]
        asked: true,
        #[cfg(target_os = "macos")]
        omit: crate::capture::Omit {
            icons: true,
            notifications: false,
        },
        plan: Plan {
            film: true,
            delay: 5,
            ..usual.plan
        },
        #[cfg(target_os = "macos")]
        capybara: false,
        #[cfg(not(windows))]
        loose: false,
        #[cfg(target_os = "macos")]
        whisper: false,
        #[cfg(not(windows))]
        copy: false,
        #[cfg(not(windows))]
        private: true,
        #[cfg(not(windows))]
        hindsight: true,
        adjust: true,
        looks: vec![Saved::default(), other_look.clone()],
        dress: other_look,
        dressed: true,
        side: Side::Left,
        after: After::Close,
        #[cfg(target_os = "macos")]
        microphone: Some("A microphone".into()),
        #[cfg(target_os = "macos")]
        clicks: true,
        #[cfg(not(windows))]
        gif: true,
        #[cfg(not(windows))]
        folder: Some("/a folder/with spaces".into()),
        #[cfg(not(windows))]
        welcomed: true,
        #[cfg(target_os = "macos")]
        reader: Some("Version 27".into()),
        inspector: true,
        #[cfg(not(windows))]
        tips: crate::tips::Tips::read("off 4"),
        editor: Some((1200, 800)),
    };
    let mut file = vec![];
    other.write(&mut file).unwrap();
    assert_eq!(Settings::read(&String::from_utf8(file).unwrap()), other);
}
