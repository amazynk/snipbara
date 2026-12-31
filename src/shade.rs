//! Colors of everything that floats over other apps. They are the same on every
//! system and follow its light and dark appearance.

/// The same names as in the design, so both can be compared.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shade {
    Ink,
    Sub,
    Faint,
    Line,
    Fill,
    Press,
    Hover,
    /// Behind rows that belong together.
    Group,
    /// Behind a shortcut on a button, and on a button with a color.
    Key,
    KeyLoud,
    Accent,
    AccentOver,
    AccentInk,
    Red,
    Light,
    Record,
    RecordOver,
    White,
    Glass,
    /// The same where the desktop blurs what is behind it.
    #[cfg(target_os = "linux")]
    Frost,
    Edge,
    /// A label straight on someone else's picture.
    Dark,
    /// What a picture that doesn't fill its place lies on.
    Under,
    Paper,
    /// The strongest ground, for a small button under the pointer.
    Solid,
}

/// A color and how much of it covers what is below, in percent.
pub type Tint = (u32, u8);

impl Shade {
    const fn pair(self) -> (Tint, Tint) {
        match self {
            Self::Ink => ((0, 85), (0xffffff, 87)),
            Self::Sub => ((0, 64), (0xffffff, 68)),
            Self::Faint => ((0, 57), (0xffffff, 58)),
            Self::Line => ((0, 10), (0xffffff, 12)),
            Self::Fill => ((0, 8), (0xffffff, 9)),
            Self::Press => ((0, 13), (0xffffff, 16)),
            Self::Hover => ((0, 5), (0xffffff, 6)),
            Self::Group => ((0, 4), (0xffffff, 5)),
            Self::Key => ((0, 9), (0xffffff, 9)),
            Self::KeyLoud => ((0, 20), (0, 22)),
            Self::Accent => ((0x0a7d74, 100), (0x0c8177, 100)),
            Self::AccentOver => ((0x096e66, 100), (0x0d867c, 100)),
            Self::AccentInk => ((0x076a62, 100), (0x4fcabd, 100)),
            Self::Red => ((0xe3242b, 100), (0xff6165, 100)),
            Self::Light => ((0xff383c, 100), (0xff4245, 100)),
            Self::Record => ((0xdf2229, 100), (0xdf2229, 100)),
            Self::RecordOver => ((0xea3138, 100), (0xea3138, 100)),
            Self::White => ((0xffffff, 100), (0xffffff, 100)),
            Self::Glass => ((0xfafafa, 91), (0x2c2c2b, 90)),
            #[cfg(target_os = "linux")]
            Self::Frost => ((0xfafafa, 80), (0x2c2c2b, 82)),
            Self::Edge => ((0, 20), (0xffffff, 16)),
            Self::Dark => ((0x1e1e1e, 86), (0x1e1e1e, 86)),
            Self::Under => ((0xf6f6f6, 100), (0x1e1e1e, 100)),
            Self::Paper => ((0xffffff, 100), (0x282827, 100)),
            Self::Solid => ((0x262626, 100), (0xe0e0df, 100)),
        }
    }

    pub fn tint(self, dark: bool, plain: bool) -> Tint {
        let (light, night) = self.pair();
        let (rgb, part) = if dark { night } else { light };
        match self {
            // More contrast makes quiet text as strong as the rest.
            Self::Sub | Self::Faint if plain => Self::Ink.tint(dark, false),
            Self::Line | Self::Edge if plain => (rgb, 60),
            Self::Glass | Self::Dark if plain => (rgb, 100),
            _ => (rgb, part),
        }
    }
}

#[cfg(not(target_os = "macos"))]
impl Shade {
    /// The same for the renderer of our window.
    pub fn paint(self, dark: bool) -> crate::theme::Color {
        let (rgb, part) = self.tint(dark, false);
        (rgb << 8) | (u32::from(part) * 255 / 100)
    }
}
