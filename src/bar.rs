//! What the bar, the cards and the choice on the screen say and do. It is the
//! same on every system. How it is drawn is up to each of them.
use crate::{
    icons::Icon,
    media::Wake,
    plan::{Aim, Extra, Plan},
    shade::Shade,
};
use std::{cell::RefCell, collections::VecDeque, rc::Rc};

/// A small picture, the way the system wants it.
#[cfg(target_os = "macos")]
pub type Picture = objc2::rc::Retained<objc2_app_kit::NSImage>;
/// The same picture only if it has the same pixels in memory.
#[cfg(not(target_os = "macos"))]
#[derive(Clone)]
pub struct Picture(std::sync::Arc<[crate::capture::Frame; 2]>);
/// A place on the screen, in the system's points.
#[cfg(target_os = "macos")]
pub type Spot = objc2_core_foundation::CGRect;
#[cfg(not(target_os = "macos"))]
pub type Spot = crate::draw::Rect;

#[cfg(not(target_os = "macos"))]
impl PartialEq for Picture {
    fn eq(&self, other: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.0, &other.0)
    }
}

#[cfg(target_os = "linux")]
impl Picture {
    /// The second one is half as large.
    pub fn of(both: [crate::capture::Frame; 2]) -> Self {
        Self(std::sync::Arc::new(both))
    }

    pub fn frame(&self) -> &crate::capture::Frame {
        &self.0[0]
    }

    /// The one to draw with so many pixels from top to bottom.
    pub fn for_height(&self, high: f32) -> &crate::capture::Frame {
        let [large, half] = &*self.0;
        if half.height() as f32 >= high {
            half
        } else {
            large
        }
    }
}

/// Shortcuts as people write them on each system.
macro_rules! keys {
    ($mac:literal, $other:literal) => {
        if cfg!(target_os = "macos") {
            $mac
        } else {
            $other
        }
    };
}
pub(crate) use keys;

/// The key that goes on, as people know it.
pub const RETURN: &str = keys!("⏎", "Enter");

/// How large the newest capture is on the bar.
#[cfg(not(windows))]
pub const STACK: (f64, f64) = (39., 25.);
/// Everything that can be heard.
pub const SOUND: &str = if cfg!(target_os = "macos") {
    "Sound from This Mac"
} else {
    "Sound from This Computer"
};

/// A button.
pub fn part(press: Press, face: Face, icon: Option<Icon>, label: &str, about: &str) -> Spec {
    Spec::new(press, face, icon, label, about)
}

fn target(aim: Aim) -> (Icon, &'static str, &'static str, &'static str) {
    match aim {
        Aim::Area => (Icon::Area, "Area", "Drag over any part", "A"),
        Aim::Window => (Icon::Window, "Window", "One window by itself", "W"),
        Aim::Screen => (Icon::Screen, "Screen", "Everything on this display", "F"),
        Aim::Scroll => (
            Icon::Scroll,
            "Scrolling",
            "A whole page, longer than the screen",
            "L",
        ),
        Aim::Text => (Icon::Copytext, "Text", "Copy words you can’t select", "T"),
    }
}

/// Why the key that hides a window hid none.
#[cfg(not(windows))]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Unhidden {
    /// A picture shows what stands still already.
    Picture,
    /// There is no window under the pointer.
    Nothing,
    /// The recording has one window and nothing else.
    #[cfg(target_os = "macos")]
    Alone,
    /// The desktop can't do that.
    #[cfg(target_os = "linux")]
    Never,
}

#[cfg(not(windows))]
impl Unhidden {
    /// Long enough to read it.
    pub const SAID: std::time::Duration = std::time::Duration::from_secs(5);

    pub fn hint(self) -> Vec<Hint> {
        use Hint::{Key, Say};
        match self {
            Self::Picture => vec![
                Say("Only a recording can leave a window out."),
                Key("Tab"),
                Say("switches to one"),
            ],
            Self::Nothing => vec![
                Say("Point at a window, then press"),
                Key("H"),
                Say("to hide it"),
            ],
            #[cfg(target_os = "macos")]
            Self::Alone => vec![Say("This records one window and nothing else")],
            #[cfg(target_os = "linux")]
            Self::Never => vec![Say("Hiding a window takes KDE Plasma 6.6 or newer")],
        }
    }
}

/// Why the bar waits on the screen between captures.
#[cfg(not(windows))]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Rest {
    /// Someone asked for Snipbara, so it gets what they type.
    Asked,
    /// An editor closed. What someone types goes to the app from before, or
    /// pasting right after a copy would end up here.
    Back,
}

/// What to do next, or in the same step what the button for shortcuts does.
/// `picks` says that a window can be chosen as well.
pub fn hints(
    plan: Plan,
    phase: Phase,
    picks: bool,
    last: bool,
    explaining: Option<Phase>,
) -> Vec<Hint> {
    use Hint::{Key, Say};
    if explaining == Some(phase) {
        return vec![
            Say("Shows shortcuts,"),
            Key("Esc"),
            Say("and arrows, never what you type"),
        ];
    }
    if phase == Phase::Set {
        let what = if plan.film { "starts," } else { "takes it," };
        return vec![
            Say("Drag to adjust."),
            Key(RETURN),
            Say(what),
            Key("Esc"),
            Say("goes back"),
        ];
    }
    match plan.aim {
        Aim::Area if !picks => vec![
            Say("Drag over an area."),
            Key(RETURN),
            Say(if last {
                "uses the last area,"
            } else {
                "takes the whole screen,"
            }),
            Key("Esc"),
            Say("goes back"),
        ],
        Aim::Area => vec![
            Say("Drag over an area."),
            Key("Space"),
            Say("picks a window,"),
            Key(RETURN),
            Say(if last {
                "uses the last area"
            } else {
                "uses the whole screen"
            }),
        ],
        Aim::Window => vec![Say("Click a window, or drag over part of the screen")],
        Aim::Screen => vec![Say("Click for the whole screen, or drag over part of it")],
        Aim::Scroll => vec![Say("Click the part that scrolls, or drag over it")],
        Aim::Text => vec![Say("Drag over any words, even in a picture or a video")],
    }
}

/// While someone types the size of an area.
pub fn sizing() -> Vec<Hint> {
    use Hint::{Key, Say};
    vec![
        Say("Pixels or a shape like 16:9."),
        Key(RETURN),
        Say("takes it,"),
        Key("Esc"),
        Say("goes back"),
    ]
}

/// The button on the window that someone points at before a recording.
#[cfg(not(windows))]
pub fn hider(hidden: bool) -> Spec {
    let (label, about) = if hidden {
        ("Show Window", "Let it into the recording again")
    } else {
        (
            "Hide Window",
            "You still see it. The recording shows what is behind it.",
        )
    };
    Spec::new(Press::Hide, Face::Over, Some(Icon::Hidden), label, about).keys("H")
}

pub fn delays(now: u64) -> Vec<Entry> {
    let titles = ["No Wait", "3 Seconds", "5 Seconds", "10 Seconds"];
    let each = titles.into_iter().zip(Plan::DELAYS);
    let each = each.map(|(title, wait)| Entry::One(title, Press::Wait(wait), wait == now));
    [Entry::Head("Start After")]
        .into_iter()
        .chain(each)
        .collect()
}

/// What there is to offer besides the capture itself.
#[derive(Default)]
pub struct Around {
    /// Captures from before, with a picture of the newest one if the bar
    /// can't draw it by itself.
    pub past: Option<Option<Picture>>,
    /// There is another screen, and only the desktop can show it to us.
    pub more: bool,
    /// Something can float on the screen, like a countdown, or the bar beside a
    /// page that someone scrolls.
    pub floats: bool,
}

/// What someone can choose from. Without a phase nothing has begun, and the
/// bar only waits.
pub fn choices(plan: Plan, phase: Option<Phase>, around: Around) -> Vec<Item> {
    let mut items = vec![];
    if let Some(newest) = around.past {
        let mut shot = part(Press::Shots, Face::Shot, None, "", "Recent Captures").keys("R");
        shot.shot = newest;
        items.push(Item::Part(shot));
    }
    for (film, icon, label) in [
        (false, Icon::Camera, "Picture"),
        (true, Icon::Dot, "Recording"),
    ] {
        let half = part(Press::Film(film), Face::Half, Some(icon), label, "");
        items.push(Item::Part(half.keys("Tab").on(plan.film == film)));
    }
    items.push(Item::Rule);
    for aim in Aim::ALL {
        let bound = aim == Aim::Scroll && !around.floats;
        if !aim.here() || bound || plan.film && aim.still() {
            continue;
        }
        let (icon, label, about, keys) = target(aim);
        let spec = part(Press::Aim(aim), Face::Target, Some(icon), label, about).keys(keys);
        items.push(Item::Part(if phase.is_some() {
            spec.on(plan.aim == aim)
        } else {
            spec
        }));
    }
    if around.more {
        let about = "Choose on another display";
        items.push(Item::Part(part(
            Press::Elsewhere,
            Face::Target,
            Some(Icon::Screen),
            "Other Screen",
            about,
        )));
    }
    items.push(Item::Rule);
    if plan.film {
        for (extra, on, off, about, keys) in [
            (
                Extra::Microphone,
                Icon::Mic,
                Icon::MicOff,
                "Microphone",
                "M",
            ),
            (Extra::System, Icon::Sound, Icon::SoundOff, SOUND, "U"),
            (
                Extra::Camera,
                Icon::Webcam,
                Icon::Webcam,
                "Your Camera",
                "C",
            ),
            (
                Extra::Keys,
                Icon::Keyboard,
                Icon::Keyboard,
                "Show Shortcuts, Not What You Type",
                "K",
            ),
        ] {
            if !extra.here() {
                continue;
            }
            let has = plan.has(extra);
            let icon = if has { on } else { off };
            let spec = part(Press::Flip(extra), Face::Switch, Some(icon), "", about);
            items.push(Item::Part(spec.keys(keys).on(has)));
        }
    }
    if around.floats {
        items.push(Item::Part(timer(plan)));
    }
    if phase == Some(Phase::Set) {
        let go = if plan.film {
            part(Press::Go, Face::Record, Some(Icon::Dot), "Record", "")
        } else {
            part(
                Press::Go,
                Face::Main,
                Some(Icon::Camera),
                "Take Picture",
                "",
            )
        };
        items.push(Item::Part(go.keys(RETURN)));
    }
    let away = if phase.is_none() {
        "Put Away"
    } else {
        "Cancel"
    };
    let away = part(Press::Away, Face::Round, Some(Icon::Close), "", away);
    items.push(Item::Part(away.keys("Esc")));
    items
}

/// What the bar says while a recording is put together again.
#[cfg(not(windows))]
pub fn recovering(again: bool, percent: u8) -> Vec<Item> {
    let words = if again {
        "Opening your recording"
    } else {
        "Recovering your recording"
    };
    vec![
        Item::Words(words.into()),
        Item::Size(format!("{percent}%")),
        Item::Part(part(Press::Step, Face::Bare, None, "Cancel", "")),
    ]
}

fn timer(plan: Plan) -> Spec {
    let wait = if plan.film {
        "Wait Before Recording"
    } else {
        "Wait Before Capturing"
    };
    let (label, about) = match plan.delay {
        0 => (String::new(), wait.to_owned()),
        n => (format!("{n} s"), format!("{wait}, {n} seconds")),
    };
    let timer = part(
        Press::Delay,
        Face::Switch,
        Some(Icon::Timer),
        &label,
        &about,
    )
    .menu(delays(plan.delay));
    timer.keys("D").on(plan.delay != 0)
}

/// The letters that work while choosing.
pub fn letter(text: &str) -> Option<Press> {
    Some(match text {
        "a" => Press::Aim(Aim::Area),
        "w" => Press::Aim(Aim::Window),
        "f" => Press::Aim(Aim::Screen),
        "l" => Press::Aim(Aim::Scroll),
        "t" => Press::Aim(Aim::Text),
        "m" => Press::Flip(Extra::Microphone),
        "u" => Press::Flip(Extra::System),
        "c" => Press::Flip(Extra::Camera),
        "k" => Press::Flip(Extra::Keys),
        "d" => Press::Delay,
        "h" => Press::Hide,
        "r" => Press::Shots,
        _ => return None,
    })
}

/// What someone asked for, with a button or a key.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Press {
    /// The captures from before.
    Shots,
    Film(bool),
    /// From a picture to a recording, or back.
    Swap,
    Aim(Aim),
    Flip(Extra),
    Delay,
    /// Start after this many seconds.
    Wait(u64),
    /// A menu is closed again.
    Closed,
    Go,
    /// Type the size of an area.
    #[cfg(not(target_os = "macos"))]
    Size,
    /// Keep the window under the pointer out of the recording, or let it in
    /// again.
    Hide,
    /// Copy the color of a pixel.
    Color(u32),
    /// Choose on another screen, which the desktop has to share first.
    Elsewhere,
    /// One step back.
    Step,
    /// Put everything away.
    Away,
    /// Don't wait for the countdown.
    Now,
    Pause,
    Mark,
    Draw,
    Again,
    /// Throw the recording away.
    Discard,
    Keep,
    Stop,
    /// Scroll the page for me.
    Roll,
    Finish,
    /// The button in the news.
    News,
    /// Something to do with one capture.
    Card(Tap),
    /// The same with one of the captures from before, chosen or not.
    On(usize, Tap),
    /// Delete all of them.
    Empty,
    /// On to the ones further right, or back.
    Page(bool),
    /// Another one of the captures from before.
    Choose(usize),
    /// Someone holds it and may drag it out.
    Grab(usize),
    Lift(usize),
    Turn(Turn),
    /// Look for one, and what to look for changed.
    Find,
    Typed,
    /// The keyboard went to something else.
    Left,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Turn {
    Back,
    On,
    First,
    Last,
}

pub struct Inbox {
    presses: RefCell<VecDeque<Press>>,
    wake: Wake,
}

impl Inbox {
    pub fn new(wake: Wake) -> Rc<Self> {
        Rc::new(Self {
            presses: RefCell::default(),
            wake,
        })
    }

    pub fn send(&self, press: Press) {
        self.presses.borrow_mut().push_back(press);
        (self.wake)();
    }

    pub fn next(&self) -> Option<Press> {
        self.presses.borrow_mut().pop_front()
    }

    /// For whatever sends something else than a press.
    pub fn wake(&self) -> Wake {
        self.wake.clone()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Name {
    Rest,
    Pick,
    Count,
    Live,
    Ask,
    Scroll,
    Done,
    /// The captures from before.
    Reel,
    /// Short news in a panel of its own.
    News,
}

#[derive(Clone, PartialEq)]
pub enum Item {
    Part(Spec),
    /// A thin line between groups.
    Rule,
    Words(String),
    Time(String),
    /// Something counted, quieter than a time.
    Size(String),
    Lamp {
        paused: bool,
    },
    Icon(Icon, Shade),
    /// Something that isn't ours to say, like copied words.
    Quote(String),
    /// What it is, and when that was.
    Name(String, String),
    /// A field to look for one. The bar knows what it says.
    Find,
    /// Pushes what follows to the end.
    Spring,
}

/// A piece of the hint. Keys stand out.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Hint {
    Say(&'static str),
    Key(&'static str),
}

#[derive(Clone, PartialEq)]
pub struct View {
    pub name: Name,
    pub items: Vec<Item>,
    /// Above the items.
    pub reel: Option<Reel>,
    pub hint: Vec<Hint>,
    /// Stay clear of this part of the screen, in the system's points.
    pub avoid: Option<Spot>,
    pub mood: Mood,
    /// Above the selection, which covers everything else.
    pub above: bool,
    /// Letters work until someone clicks into another app.
    pub keyed: bool,
    /// Out of the way of a drag.
    pub aside: bool,
    /// Something went wrong that can still be put right.
    pub warn: bool,
}

impl View {
    pub fn new(name: Name, items: Vec<Item>) -> Self {
        Self {
            name,
            items,
            reel: None,
            hint: vec![],
            avoid: None,
            mood: Mood::Away,
            above: false,
            keyed: false,
            aside: false,
            warn: false,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Face {
    /// Only an icon.
    Round,
    /// An icon above its name.
    Target,
    /// One half of a choice.
    Half,
    /// Something to switch on.
    Switch,
    /// A capsule with a name.
    Plain,
    Bare,
    /// Plain, for one line of news.
    Small,
    /// A name in red, for what can't be undone.
    Danger,
    Main,
    Record,
    /// The last capture.
    Shot,
    /// The level of a sound. Pressing it mutes.
    Meter,
    /// Main, once it was done.
    Done,
    /// The first thing to do with a capture, and the same once it was done.
    Act,
    Did,
    /// A small icon beside it.
    Tool,
    /// Closes what it sits on the corner of.
    Shut,
    /// As wide as a card, with its name in the middle.
    Wide,
    /// On a picture, with a name or only an icon.
    Over,
    Dots,
    /// On to more of the same.
    Arrow,
}

/// What a button shows. Changing it never replaces the button.
#[derive(Clone, PartialEq)]
pub struct Spec {
    pub press: Press,
    pub face: Face,
    pub icon: Option<Icon>,
    pub label: String,
    /// The keys that do the same.
    pub keys: String,
    /// What it does, when the label alone doesn't say it.
    pub about: String,
    pub on: Option<bool>,
    /// Off, or unplugged.
    pub off: bool,
    pub able: bool,
    pub shot: Option<Picture>,
    /// Opens instead of sending the press.
    pub menu: Vec<Entry>,
}

impl Spec {
    pub fn new(press: Press, face: Face, icon: Option<Icon>, label: &str, about: &str) -> Self {
        Self {
            press,
            face,
            icon,
            label: label.into(),
            keys: String::new(),
            about: about.into(),
            on: None,
            off: false,
            able: true,
            shot: None,
            menu: vec![],
        }
    }

    pub fn menu(self, menu: Vec<Entry>) -> Self {
        Self { menu, ..self }
    }

    pub fn keys(self, keys: &str) -> Self {
        let keys = keys.to_owned();
        Self { keys, ..self }
    }

    pub fn on(self, on: bool) -> Self {
        Self {
            on: Some(on),
            ..self
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Mood {
    #[default]
    Away,
    Watch,
    Live,
    Nap,
    Happy,
}

#[derive(Clone, PartialEq)]
pub struct Still {
    pub name: String,
    /// How wide it gets for a height of 1.
    pub ratio: f64,
    /// Smaller than its place. It isn't blown up.
    pub tiny: bool,
    pub movie: bool,
    /// Of a recording. Empty for a picture.
    pub length: String,
    /// Nothing until it was read.
    pub picture: Option<Picture>,
}

#[derive(Clone, PartialEq)]
pub struct Reel {
    pub stills: Vec<Still>,
    pub chosen: usize,
    /// Said when there are none.
    pub none: String,
}

/// One line of a menu.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Entry {
    /// What it says, what it does and the keys that do the same.
    Do(&'static str, Press, &'static str),
    /// One of several, and whether it is the one.
    One(&'static str, Press, bool),
    /// A name for the ones after it.
    Head(&'static str),
    Line,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tap {
    Close,
    Edit,
    Copy,
    /// Copy what a coding agent needs of a recording.
    Agent,
    Save,
    /// A bigger look without opening anything.
    Look,
    /// The button with everything else.
    More,
    Share,
    Text,
    /// Cover private details in it.
    Hide,
    /// Show what is different from an earlier one.
    Changes,
    Pin,
    /// A pinned one stays where it is and lets clicks through.
    Lock,
    Trash,
    Reveal,
    Dropped,
    /// The captures from before.
    Past,
}

impl Tap {
    /// Whether this system can do it so far. What it can't is not offered.
    pub fn here(self) -> bool {
        match self {
            Self::Share => cfg!(target_os = "macos"),
            Self::Look
            | Self::Past
            | Self::Pin
            | Self::Lock
            | Self::Text
            | Self::Hide
            | Self::Agent
            | Self::Changes => cfg!(not(windows)),
            Self::Close
            | Self::Edit
            | Self::Copy
            | Self::Save
            | Self::More
            | Self::Trash
            | Self::Reveal
            | Self::Dropped => true,
        }
    }
}

/// Everything to do with a capture, always in the same order. The keys only
/// work in the strip of the ones from before.
pub fn deeds(movie: bool, strip: bool, press: impl Fn(Tap) -> Press) -> Vec<Entry> {
    let one = |title, tap: Tap, keys| {
        let entry = Entry::Do(title, press(tap), if strip { keys } else { "" });
        tap.here().then_some(entry)
    };
    let mut list = vec![
        one("Edit", Tap::Edit, RETURN),
        one("Copy", Tap::Copy, keys!("⌘C", "Ctrl+C")),
        one("Copy for Agent", Tap::Agent, "").filter(|_| movie),
        one("Quick Look", Tap::Look, "Space"),
        Some(Entry::Line),
        one("Save", Tap::Save, keys!("⌘S", "Ctrl+S")),
        one("Share…", Tap::Share, ""),
    ];
    if !movie {
        list.push(one("Pin Above Everything", Tap::Pin, ""));
        list.push(one("Copy Text", Tap::Text, ""));
        list.push(one("Cover Private Details", Tap::Hide, ""));
        list.push(one("Show What Changed", Tap::Changes, ""));
    }
    list.push(Some(Entry::Line));
    if strip {
        list.push(one("Delete", Tap::Trash, keys!("⌫", "Del")));
        // It asks first, and only the Mac can do that without our window.
        if cfg!(target_os = "macos") {
            list.push(Some(Entry::Do("Delete All…", Press::Empty, "")));
        }
    } else {
        list.push(one("Show All Captures", Tap::Past, ""));
        list.push(one("Put Away", Tap::Close, ""));
        list.push(one("Delete", Tap::Trash, ""));
    }
    list.into_iter().flatten().collect()
}

/// How far choosing is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    Aim,
    Drag,
    /// Something is chosen and can still be changed.
    Set,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// After choosing an area the hint still explained the button.
    #[test]
    fn a_hint_about_a_button_ends_with_its_step() {
        let hint = |phase| hints(Plan::default(), phase, true, false, Some(Phase::Aim));
        assert!(hint(Phase::Aim).contains(&Hint::Say("Shows shortcuts,")));
        assert!(hint(Phase::Set).contains(&Hint::Say("Drag to adjust.")));
    }
}
