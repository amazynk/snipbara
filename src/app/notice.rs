//! What the window says about the last command. Its kind decides how long it
//! stays and what someone can do with it, and never its words.
use std::{borrow::Cow, time::Duration};

#[derive(Clone, PartialEq, Eq, Default)]
pub(super) enum Notice {
    #[default]
    Nothing,
    News(Cow<'static, str>),
    /// Something still runs. Whatever ends it says how it went.
    Work(&'static str),
    /// Another app still waits for a file that was dropped there.
    #[cfg(target_os = "macos")]
    Dropping,
    /// The button that copies says it, so no other message has to.
    Copied,
    /// The file is where Open's `saved_file` says.
    Saved(String),
}

impl Notice {
    pub fn news(text: impl Into<Cow<'static, str>>) -> Self {
        Self::News(text.into())
    }

    pub fn text(&self) -> &str {
        match self {
            Self::Nothing => "",
            Self::News(text) => text,
            Self::Work(text) => text,
            #[cfg(target_os = "macos")]
            Self::Dropping => "Finishing the dropped clip…",
            Self::Copied => "Copied",
            Self::Saved(text) => text,
        }
    }

    /// When it leaves by itself. Work ends with a message of its own.
    pub fn stays(&self) -> Option<Duration> {
        match self {
            Self::Nothing | Self::Work(_) => None,
            #[cfg(target_os = "macos")]
            Self::Dropping => None,
            Self::Copied => Some(Duration::from_millis(1600)),
            Self::News(_) | Self::Saved(_) => Some(Duration::from_secs(6)),
        }
    }
}
