//! Pages on the web that Snipbara leads to: its own, our Discord and the other
//! apps from Amazynk. Nothing is fetched here. The browser opens a page once
//! someone presses its button, and no address has anything about them in it.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Site {
    Snipbara,
    /// The Mac has it in its menus.
    #[cfg(target_os = "macos")]
    Amazynk,
    Discord,
    App(App),
}

/// Only those that run on this system.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum App {
    Zynk,
    Specular,
    Pagebara,
    Baler,
    Haul,
    Foundling,
    #[cfg(not(windows))]
    Spacebooster,
    #[cfg(target_os = "linux")]
    Dozed,
}

/// What Settings says about our Discord, next to its button.
pub const DISCORD: (&str, &str) = (
    "Snipbara on Discord",
    "Ask something, show something, or tell us what’s missing",
);
pub const MAKERS: &str = "More from Amazynk, the people who make Snipbara";

impl Site {
    pub const fn address(self) -> &'static str {
        match self {
            Self::Snipbara => "https://amazynk.com/snipbara/",
            #[cfg(target_os = "macos")]
            Self::Amazynk => "https://amazynk.com/",
            // The site knows the invite that works, and which app someone came
            // from. That is all it hears.
            Self::Discord => "https://amazynk.com/discord/?source=snipbara",
            Self::App(app) => app.address(),
        }
    }
}

impl App {
    pub const ALL: [Self; std::mem::variant_count::<Self>()] = [
        Self::Zynk,
        Self::Specular,
        Self::Pagebara,
        Self::Baler,
        Self::Haul,
        Self::Foundling,
        #[cfg(not(windows))]
        Self::Spacebooster,
        #[cfg(target_os = "linux")]
        Self::Dozed,
    ];

    const fn address(self) -> &'static str {
        match self {
            Self::Zynk => "https://zynk.it/",
            Self::Specular => "https://amazynk.com/specular/",
            Self::Pagebara => "https://amazynk.com/pagebara/",
            Self::Baler => "https://amazynk.com/baler/",
            Self::Haul => "https://amazynk.com/haul/",
            Self::Foundling => "https://amazynk.com/foundling/",
            #[cfg(not(windows))]
            Self::Spacebooster => "https://amazynk.com/spacebooster/",
            #[cfg(target_os = "linux")]
            Self::Dozed => "https://amazynk.com/dozed/",
        }
    }

    /// Its name, and what it is for.
    pub const fn words(self) -> (&'static str, &'static str) {
        match self {
            Self::Zynk => ("Zynk", "Sends files of any size between your devices"),
            Self::Specular => ("Specular", "Looks through photos, RAW, video and music"),
            Self::Pagebara => ("Pagebara", "Reads, signs and edits PDFs"),
            Self::Baler => ("Baler", "Opens and makes archives"),
            Self::Haul => (
                "Haul",
                "Downloads large files and picks up where it stopped",
            ),
            Self::Foundling => ("Foundling", "Finds files you deleted"),
            #[cfg(not(windows))]
            Self::Spacebooster => ("Spacebooster", "Finds what fills your drive"),
            #[cfg(target_os = "linux")]
            Self::Dozed => ("Dozed", "Pauses background apps to save power"),
        }
    }

    pub const fn picture(self) -> &'static [u8] {
        match self {
            Self::Zynk => include_bytes!("../packaging/icons/family/zynk.png"),
            Self::Specular => include_bytes!("../packaging/icons/family/specular.png"),
            Self::Pagebara => include_bytes!("../packaging/icons/family/pagebara.png"),
            Self::Baler => include_bytes!("../packaging/icons/family/baler.png"),
            Self::Haul => include_bytes!("../packaging/icons/family/haul.png"),
            Self::Foundling => include_bytes!("../packaging/icons/family/foundling.png"),
            #[cfg(not(windows))]
            Self::Spacebooster => include_bytes!("../packaging/icons/family/spacebooster.png"),
            #[cfg(target_os = "linux")]
            Self::Dozed => include_bytes!("../packaging/icons/family/dozed.png"),
        }
    }
}

pub const DISCORD_PICTURE: &[u8] = include_bytes!("../packaging/icons/family/discord.png");
