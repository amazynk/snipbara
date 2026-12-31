//! What the next capture should be. The bar shows it, the selection follows
//! it and the settings keep it.
use snipbara_engine::AudioSources;

/// What a capture takes in.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Aim {
    Area,
    Window,
    Screen,
    /// A page that is longer than the screen.
    Scroll,
    /// Only the words in it.
    Text,
}

impl Aim {
    pub const ALL: [Self; std::mem::variant_count::<Self>()] = [
        Self::Area,
        Self::Window,
        Self::Screen,
        Self::Scroll,
        Self::Text,
    ];

    fn word(self) -> &'static str {
        match self {
            Self::Area => "area",
            Self::Window => "window",
            Self::Screen => "screen",
            Self::Scroll => "scroll",
            Self::Text => "text",
        }
    }

    /// Whether this system can do it so far. What it can't is not offered.
    pub fn here(self) -> bool {
        match self {
            Self::Area | Self::Screen => true,
            // On Wayland the desktop shows a list of them.
            Self::Window => cfg!(target_os = "macos") || crate::app::wayland(),
            Self::Scroll => cfg!(not(windows)),
            Self::Text => cfg!(not(windows)),
        }
    }

    /// Nobody records these.
    pub fn still(self) -> bool {
        matches!(self, Self::Scroll | Self::Text)
    }
}

/// What a recording can have besides the picture.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Extra {
    Microphone,
    System,
    Camera,
    /// The shortcuts that are pressed.
    Keys,
}

impl Extra {
    /// Whether this system can do it so far.
    pub fn here(self) -> bool {
        match self {
            Self::Microphone | Self::System => true,
            Self::Camera | Self::Keys => cfg!(target_os = "macos"),
        }
    }
}

/// What a recording leaves out for now.
#[cfg(not(windows))]
#[derive(Clone, Copy, Default)]
pub struct Off {
    pub microphone: bool,
    pub system: bool,
    pub camera: bool,
}

#[cfg(not(windows))]
impl Off {
    pub fn has(self, extra: Extra) -> bool {
        match extra {
            Extra::Microphone => self.microphone,
            Extra::System => self.system,
            Extra::Camera => self.camera,
            Extra::Keys => false,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Plan {
    /// A recording, not a picture.
    pub film: bool,
    pub aim: Aim,
    pub audio: AudioSources,
    pub camera: bool,
    pub keys: bool,
    /// Seconds to wait, to open a menu for example.
    pub delay: u64,
}

impl Default for Plan {
    fn default() -> Self {
        Self {
            film: false,
            aim: Aim::Area,
            audio: AudioSources {
                // macOS asks someone first. Other systems never do.
                microphone: cfg!(target_os = "macos"),
                system: false,
            },
            camera: false,
            keys: false,
            delay: 0,
        }
    }
}

impl Plan {
    pub const DELAYS: [u64; 4] = [0, 3, 5, 10];

    /// The next one, round and round.
    #[cfg(target_os = "linux")]
    pub fn after(delay: u64) -> u64 {
        let at = Self::DELAYS.iter().position(|d| *d == delay);
        let next = at.map_or(0, |at| (at + 1) % Self::DELAYS.len());
        Self::DELAYS[next]
    }

    /// Pictures of a whole page and of words have no recording.
    pub fn film(&mut self, on: bool) {
        self.film = on;
        if on && self.aim.still() {
            self.aim = Aim::Area;
        }
    }

    /// How an ordinary capture begins. Words and long pages are asked for by
    /// name each time, or the next picture would be one of those.
    pub fn usual(&mut self) {
        if self.aim.still() {
            self.aim = Aim::Area;
        }
    }

    pub fn aim(&mut self, aim: Aim) {
        self.aim = aim;
        if aim.still() {
            self.film = false;
        }
    }

    pub fn has(&self, extra: Extra) -> bool {
        match extra {
            Extra::Microphone => self.audio.microphone,
            Extra::System => self.audio.system,
            Extra::Camera => self.camera,
            Extra::Keys => self.keys,
        }
    }

    pub fn flip(&mut self, extra: Extra) {
        let on = match extra {
            Extra::Microphone => &mut self.audio.microphone,
            Extra::System => &mut self.audio.system,
            Extra::Camera => &mut self.camera,
            Extra::Keys => &mut self.keys,
        };
        *on = !*on;
    }

    /// One line for the settings file.
    pub fn line(&self) -> String {
        let mut words = vec![if self.film { "recording" } else { "picture" }];
        words.push(self.aim.word());
        for (word, on) in [
            ("microphone", self.audio.microphone),
            ("sound", self.audio.system),
            ("camera", self.camera),
            ("keys", self.keys),
        ] {
            if on {
                words.push(word);
            }
        }
        format!("{} {}", words.join(" "), self.delay)
    }

    pub fn read(line: &str) -> Self {
        let has = |word| line.split(' ').any(|w| w == word);
        let aim = line.split(' ').nth(1);
        let delay = line.rsplit(' ').next().and_then(|n| n.parse().ok());
        let mut plan = Self {
            film: false,
            aim: Aim::ALL
                .into_iter()
                .find(|a| Some(a.word()) == aim)
                .unwrap_or(Aim::Area),
            audio: AudioSources {
                microphone: has("microphone"),
                system: has("sound"),
            },
            camera: has("camera"),
            keys: has("keys"),
            delay: delay.filter(|d| Self::DELAYS.contains(d)).unwrap_or(0),
        };
        plan.film(line.starts_with("recording"));
        plan
    }
}
