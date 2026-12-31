//! Short news at the bottom of the screen, for when there is no window to say
//! it in. Some of it comes with one thing to do about it.
use super::*;
use crate::{
    bar::{Face, Item, Press, Tap, part},
    icons::Icon,
    shade::Shade,
};

/// What the button in the news does.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) enum Offer {
    Recover,
    /// Bring back what was deleted.
    Undo,
    /// Show the file in its folder.
    Show(PathBuf),
    /// Let clicks reach the pinned pictures again.
    #[cfg(not(windows))]
    Unlock,
    /// Capture a page while it scrolls.
    #[cfg(not(windows))]
    Page,
    /// Find private details in the open picture.
    #[cfg(not(windows))]
    Private,
    /// Compare the newest picture with the one before.
    #[cfg(not(windows))]
    Changes,
    /// Remember the last minute from now on.
    #[cfg(not(windows))]
    Remember,
    /// Copy the command that installs what reads text.
    #[cfg(target_os = "linux")]
    Reader(&'static str),
    /// Open System Settings where macOS wants a permission.
    #[cfg(target_os = "macos")]
    Allow(crate::macos::grant::Need),
}

impl Offer {
    /// Whether its button still does something there. The one that brings back
    /// a recording lay over the timeline of another one.
    #[cfg(not(windows))]
    pub(super) fn holds(&self, stage: Stage) -> bool {
        match self {
            Self::Recover => stage == Stage::Home,
            Self::Private => stage == Stage::Review,
            Self::Undo | Self::Show(_) | Self::Unlock | Self::Page | Self::Changes => true,
            Self::Remember => true,
            #[cfg(target_os = "linux")]
            Self::Reader(_) => true,
            #[cfg(target_os = "macos")]
            Self::Allow(_) => true,
        }
    }

    const fn label(&self) -> &'static str {
        match self {
            Self::Recover => "Recover",
            Self::Undo => "Undo",
            Self::Show(_) => "Show",
            #[cfg(not(windows))]
            Self::Unlock => "Unlock",
            #[cfg(not(windows))]
            Self::Page => "Capture a Page",
            #[cfg(not(windows))]
            Self::Private => "Look for Them",
            #[cfg(not(windows))]
            Self::Changes => "Show Me",
            #[cfg(not(windows))]
            Self::Remember => "Turn On",
            #[cfg(target_os = "linux")]
            Self::Reader(_) => "Copy Command",
            #[cfg(target_os = "macos")]
            Self::Allow(_) => "Open Settings",
        }
    }

    /// Nobody waits for these.
    const fn brief(&self) -> bool {
        match self {
            Self::Recover => false,
            Self::Undo | Self::Show(_) => true,
            #[cfg(not(windows))]
            Self::Unlock => true,
            // A tip is something to read first.
            #[cfg(not(windows))]
            Self::Page => false,
            #[cfg(not(windows))]
            Self::Private | Self::Changes | Self::Remember => false,
            #[cfg(target_os = "linux")]
            Self::Reader(_) => false,
            #[cfg(target_os = "macos")]
            Self::Allow(_) => false,
        }
    }
}

/// What it says and how long it stays. The words in quotes are someone else's.
pub(super) fn line(
    icon: Icon,
    text: &str,
    quote: &str,
    offer: Option<&Offer>,
) -> (Vec<Item>, Duration) {
    let bad = icon == Icon::Warning;
    let shade = if bad { Shade::Red } else { Shade::AccentInk };
    let mut items = vec![Item::Icon(icon, shade), Item::Words(text.into())];
    if !quote.is_empty() {
        items.push(Item::Quote(quote.into()));
    }
    if let Some(offer) = offer {
        let button = part(Press::News, Face::Small, None, offer.label(), "");
        items.push(Item::Part(button));
    }
    let time = match offer {
        Some(offer) if offer.brief() => 5200,
        _ if bad || icon == Icon::Bulb || offer.is_some() => 9000,
        _ => 2800,
    };
    (items, Duration::from_millis(time))
}

impl App {
    /// Say once what an interrupted recording left behind.
    pub(super) fn tell_pending(&mut self) {
        let Some(take) = self.pending.first() else {
            return;
        };
        let text = match take.recorded_at().map(crate::ui::age) {
            Some(age) if self.pending.len() == 1 => {
                format!("A recording was cut short ({}).", age.to_lowercase())
            }
            _ => "Recordings were cut short.".into(),
        };
        self.tell(
            Icon::Video,
            &text,
            "What was recorded is still here.",
            Some(Offer::Recover),
        );
    }

    /// Someone pressed the button in the news.
    pub(super) fn take_up(&mut self, offer: Offer) -> Result<()> {
        match offer {
            Offer::Recover if matches!(self.now, Now::Home) => self.act(Recover),
            Offer::Recover => {}
            Offer::Undo => self.undo_delete()?,
            Offer::Show(path) => reveal(path),
            #[cfg(not(windows))]
            Offer::Unlock => self.shelf.unlock_pins(),
            #[cfg(target_os = "macos")]
            Offer::Page => self.act(Start(Some(false), crate::plan::Aim::Scroll)),
            #[cfg(target_os = "linux")]
            Offer::Page => {
                self.plan(|p| {
                    p.film(false);
                    p.aim(crate::plan::Aim::Scroll);
                });
                self.act(Select);
            }
            #[cfg(not(windows))]
            Offer::Private => {
                self.act(Inspect(crate::analysis::Command::Open(
                    crate::analysis::Mode::Privacy,
                )));
            }
            #[cfg(not(windows))]
            Offer::Changes => {
                if let Some(recent) = self.past.list.first() {
                    let kept = recent.kept.clone();
                    self.reopen(kept).waiting.push_back(Tap::Changes);
                    (self.wake)();
                }
            }
            #[cfg(not(windows))]
            Offer::Remember => self.remember_last(),
            #[cfg(target_os = "linux")]
            Offer::Reader(command) => self.overwrite()?.set_text(command)?,
            #[cfg(target_os = "macos")]
            Offer::Allow(need) => crate::macos::grant::open_settings(need.pane()),
        }
        Ok(())
    }
}
