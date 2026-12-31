//! What people can set, and what the window for that says. The words are the
//! same on every system. The Mac shows them in controls of its own, the others
//! in `ui/settings.rs`.
#[cfg(not(windows))]
use crate::pile::{After, Side};
use crate::settings::Settings;
use snipbara_engine::FrameRate;

/// Something that is on or off.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Switch {
    /// Put every finished capture on the clipboard.
    #[cfg(not(windows))]
    Copy,
    /// Look for private details in every new picture.
    #[cfg(not(windows))]
    Private,
    /// Keep the handles of an area until Return.
    Adjust,
    /// Put a backdrop behind every new picture.
    Dress,
    #[cfg(target_os = "macos")]
    Icons,
    #[cfg(target_os = "macos")]
    Notifications,
    #[cfg(target_os = "macos")]
    Capybara,
    #[cfg(not(windows))]
    Tips,
    /// Open Snipbara when someone logs in.
    #[cfg(not(windows))]
    Login,
    /// Keep the last minute of the screen, in case someone wants it.
    #[cfg(not(windows))]
    Hindsight,
    #[cfg(target_os = "macos")]
    Clicks,
    /// Show the shortcuts that are pressed.
    #[cfg(target_os = "macos")]
    Keys,
    /// What is drawn during a recording can still be changed afterwards.
    #[cfg(not(windows))]
    Loose,
    /// Turn speech into text with Whisper, for whoever has it. The others have
    /// nothing else that could listen.
    #[cfg(target_os = "macos")]
    Whisper,
}

/// Switches that belong together share a box.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Group {
    New,
    #[cfg(target_os = "macos")]
    Clean,
    #[cfg(not(windows))]
    Habits,
    #[cfg(not(windows))]
    Recording,
}

impl Switch {
    /// Everything in `ALL` gets its place on a page from this.
    pub const fn group(self) -> Group {
        match self {
            #[cfg(not(windows))]
            Self::Copy => Group::New,
            #[cfg(not(windows))]
            Self::Private => Group::New,
            Self::Adjust | Self::Dress => Group::New,
            #[cfg(target_os = "macos")]
            Self::Icons | Self::Notifications => Group::Clean,
            #[cfg(target_os = "macos")]
            Self::Capybara => Group::Habits,
            #[cfg(not(windows))]
            Self::Tips | Self::Login => Group::Habits,
            #[cfg(not(windows))]
            Self::Hindsight | Self::Loose => Group::Recording,
            #[cfg(target_os = "macos")]
            Self::Clicks | Self::Keys | Self::Whisper => Group::Recording,
        }
    }

    pub const ALL: [Self; std::mem::variant_count::<Self>()] = [
        #[cfg(not(windows))]
        Self::Copy,
        #[cfg(not(windows))]
        Self::Private,
        Self::Adjust,
        Self::Dress,
        #[cfg(target_os = "macos")]
        Self::Icons,
        #[cfg(target_os = "macos")]
        Self::Notifications,
        #[cfg(target_os = "macos")]
        Self::Capybara,
        #[cfg(not(windows))]
        Self::Tips,
        #[cfg(not(windows))]
        Self::Login,
        #[cfg(target_os = "macos")]
        Self::Clicks,
        #[cfg(target_os = "macos")]
        Self::Keys,
        #[cfg(not(windows))]
        Self::Loose,
        #[cfg(target_os = "macos")]
        Self::Whisper,
        #[cfg(not(windows))]
        Self::Hindsight,
    ];

    /// Its name, and what it does if the name alone doesn't say it.
    pub const fn words(self) -> (&'static str, Option<&'static str>) {
        match self {
            #[cfg(not(windows))]
            Self::Copy => (
                "Copy captures right away",
                Some("Ready to paste the moment you take one"),
            ),
            #[cfg(not(windows))]
            Self::Private => (
                "Look for private details in pictures",
                Some(if cfg!(target_os = "macos") {
                    "The card then offers to cover them. Your Mac reads the picture by itself."
                } else {
                    "The card then offers to cover them. Nothing leaves this computer."
                }),
            ),
            Self::Adjust => (
                "Adjust before taking a picture",
                Some(if cfg!(target_os = "macos") {
                    "Keeps the handles after you drag, until you press Return"
                } else {
                    "Keeps the handles after you drag, until you press Enter"
                }),
            ),
            Self::Dress => (
                "Put a backdrop behind new pictures",
                Some("The one you chose for that in the editor, under Look"),
            ),
            #[cfg(target_os = "macos")]
            Self::Icons => ("Hide desktop icons in captures", None),
            #[cfg(target_os = "macos")]
            Self::Notifications => ("Keep notifications out of recordings", None),
            #[cfg(target_os = "macos")]
            Self::Capybara => (
                "Peeking capybara",
                Some("Looks over the bar and keeps its light on while recording"),
            ),
            #[cfg(not(windows))]
            Self::Tips => (
                "Show tips",
                Some("At most one a day, after you did something the long way"),
            ),
            // The Mac says here if something is in the way.
            #[cfg(target_os = "macos")]
            Self::Login => ("Open at login", Some("")),
            #[cfg(target_os = "linux")]
            Self::Login => (
                "Open at login",
                Some("Waits in the tray, so its shortcuts always work"),
            ),
            #[cfg(not(windows))]
            Self::Hindsight => (
                "Remember the last minute",
                Some(cfg_select! {
                    target_os = "linux" => {
                        "For when something has already happened. It has no sound and is deleted unless you keep it. Your desktop may hold back notifications meanwhile."
                    }
                    _ => {
                        "For when something has already happened. It has no sound and is deleted unless you keep it."
                    }
                }),
            ),
            #[cfg(target_os = "macos")]
            Self::Clicks => (
                "Show clicks",
                Some("A soft ring wherever you click. You can change it later."),
            ),
            #[cfg(target_os = "macos")]
            Self::Keys => (
                "Show shortcuts you press",
                Some("Only shortcuts. What you type is never shown."),
            ),
            #[cfg(not(windows))]
            Self::Loose => (
                "Keep drawings editable",
                Some("Move or delete them later. Without this, long recordings are ready sooner."),
            ),
            #[cfg(target_os = "macos")]
            Self::Whisper => (
                "Turn speech into text with Whisper",
                Some("If you have whisper-cli and a model. Without them, macOS does it."),
            ),
        }
    }

    pub fn of(self, settings: &Settings) -> bool {
        match self {
            #[cfg(not(windows))]
            Self::Copy => settings.copy,
            #[cfg(not(windows))]
            Self::Private => settings.private,
            Self::Adjust => settings.adjust,
            Self::Dress => settings.dressed,
            #[cfg(target_os = "macos")]
            Self::Icons => settings.omit.icons,
            #[cfg(target_os = "macos")]
            Self::Notifications => settings.omit.notifications,
            #[cfg(target_os = "macos")]
            Self::Capybara => settings.capybara,
            #[cfg(not(windows))]
            Self::Tips => settings.tips.on,
            // The system keeps this one, and people can change it there.
            #[cfg(target_os = "macos")]
            Self::Login => crate::macos::login::state() != crate::macos::login::Login::Off,
            #[cfg(target_os = "linux")]
            Self::Login => crate::linux::entry::starts(),
            #[cfg(not(windows))]
            Self::Hindsight => settings.hindsight,
            #[cfg(target_os = "macos")]
            Self::Clicks => settings.clicks,
            #[cfg(target_os = "macos")]
            Self::Keys => settings.plan.keys,
            #[cfg(not(windows))]
            Self::Loose => settings.loose,
            #[cfg(target_os = "macos")]
            Self::Whisper => settings.whisper,
        }
    }

    /// The system keeps `Login`, so that one changes nothing here.
    pub fn set(self, settings: &mut Settings, on: bool) {
        match self {
            #[cfg(not(windows))]
            Self::Copy => settings.copy = on,
            #[cfg(not(windows))]
            Self::Private => settings.private = on,
            Self::Adjust => settings.adjust = on,
            Self::Dress => settings.dressed = on,
            #[cfg(target_os = "macos")]
            Self::Icons => settings.omit.icons = on,
            #[cfg(target_os = "macos")]
            Self::Notifications => settings.omit.notifications = on,
            #[cfg(target_os = "macos")]
            Self::Capybara => settings.capybara = on,
            #[cfg(not(windows))]
            Self::Tips => settings.tips.on = on,
            #[cfg(not(windows))]
            Self::Login => {}
            #[cfg(not(windows))]
            Self::Hindsight => settings.hindsight = on,
            #[cfg(target_os = "macos")]
            Self::Clicks => settings.clicks = on,
            #[cfg(target_os = "macos")]
            Self::Keys => settings.plan.keys = on,
            #[cfg(not(windows))]
            Self::Loose => settings.loose = on,
            #[cfg(target_os = "macos")]
            Self::Whisper => settings.whisper = on,
        }
    }
}

/// Something with more than two answers, or with a button.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Line {
    #[cfg(not(windows))]
    Side,
    #[cfg(not(windows))]
    After,
    Size,
    Rate,
    #[cfg(not(windows))]
    Format,
    #[cfg(not(windows))]
    Folder,
    #[cfg(not(windows))]
    Kept,
    Log,
}

impl Line {
    /// What goes below the name can depend on what is set.
    pub const fn words(self) -> (&'static str, Option<&'static str>) {
        match self {
            #[cfg(not(windows))]
            Self::Side => ("New captures wait in the corner", None),
            #[cfg(not(windows))]
            Self::After => (
                "When you leave them alone",
                Some("Every capture stays for 7 days either way"),
            ),
            Self::Size => ("Text size", Some("Snipbara’s own text and controls")),
            Self::Rate => ("Frame rate", Some("")),
            #[cfg(not(windows))]
            Self::Format => ("Recordings", Some("GIF is larger and has no sound")),
            #[cfg(not(windows))]
            Self::Folder => ("Save to", Some("")),
            #[cfg(not(windows))]
            Self::Kept => ("Recent captures", Some("")),
            Self::Log => ("Log", Some("What went wrong, to send with a bug report")),
        }
    }
}

/// What someone gets from this many pictures.
pub fn about_rate(rate: FrameRate) -> &'static str {
    match rate {
        FrameRate::Fps60 => "Best for scrolling and motion",
        FrameRate::Fps30 => "Smaller files, fine for slides",
    }
}

/// How many captures there are, and how much room they take.
#[cfg(not(windows))]
pub fn about_kept((count, bytes): (usize, u64)) -> String {
    let now = match count {
        0 => "Nothing kept now.".into(),
        _ => format!("Now {}.", crate::ui::format::amount(bytes)),
    };
    format!("Kept for 7 days, up to 10 GB. {now}")
}

/// From the left to the right, like on the screen.
#[cfg(not(windows))]
pub const SIDES: [(Side, &str); std::mem::variant_count::<Side>()] =
    [(Side::Left, "Left"), (Side::Right, "Right")];

#[cfg(not(windows))]
pub const AFTERS: [(After, &str); std::mem::variant_count::<After>()] = [
    (After::Stay, "Stay"),
    (After::Lean, "Lean Aside"),
    (After::Close, "Close"),
];
