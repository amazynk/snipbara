//! What someone chose for every app on their desktop: dark or light, more
//! contrast, less motion. The portal knows it and says when it changes.
use crate::{jobs, media::Wake};
use anyhow::Result;
use snipbara_engine::{errors::Note, portal};
use std::{collections::HashMap, sync::nonpoison::Mutex};
use zbus::{
    blocking::Connection,
    zvariant::{OwnedValue, Value},
};

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub struct Taste {
    pub dark: bool,
    pub contrast: bool,
    /// Nothing should fly around.
    pub calm: bool,
}

static NOW: Mutex<Taste> = Mutex::new(Taste {
    dark: false,
    contrast: false,
    calm: false,
});

pub fn now() -> Taste {
    *NOW.lock()
}

const COMMON: &str = "org.freedesktop.appearance";
const KDE: &str = "org.kde.kdeglobals.KDE";
const GNOME: &str = "org.gnome.desktop.interface";

/// What the desktop says about it. Older ones don't have the common word for
/// less motion, only their own.
#[derive(Default)]
struct Facts {
    dark: bool,
    contrast: bool,
    calm: [bool; 3],
}

impl Facts {
    fn learn(&mut self, space: &str, key: &str, value: &Value<'_>) {
        let one = matches!(value, Value::U32(1));
        match (space, key) {
            (COMMON, "color-scheme") => self.dark = one,
            (COMMON, "contrast") => self.contrast = one,
            (COMMON, "reduced-motion") => self.calm[0] = one,
            // How long they take, times this. It comes as a text.
            (KDE, "AnimationDurationFactor") => {
                let factor = match value {
                    Value::Str(text) => text.parse().ok(),
                    Value::F64(factor) => Some(*factor),
                    _ => None,
                };
                self.calm[1] = factor.is_some_and(|factor: f64| factor <= 0.);
            }
            (GNOME, "enable-animations") => self.calm[2] = matches!(value, Value::Bool(false)),
            _ => {}
        }
    }

    fn taste(&self) -> Taste {
        Taste {
            dark: self.dark,
            contrast: self.contrast,
            calm: self.calm.contains(&true),
        }
    }
}

/// Keep up with it from now on.
pub fn follow(wake: Wake) {
    let end = |result: Result<()>| {
        result.or_note("The desktop doesn’t say whether it is dark");
    };
    drop(jobs::run("taste", move || listen(&wake), end).or_note("No light or dark"));
}

fn listen(wake: &Wake) -> Result<()> {
    let conn = Connection::session()?;
    let portal = portal::open(&conn, "org.freedesktop.portal.Settings")?;
    // Before asking, or a change in between gets lost.
    let changes = portal.receive_signal("SettingChanged")?;
    type All = HashMap<String, HashMap<String, OwnedValue>>;
    let all: All = portal.call("ReadAll", &([COMMON, KDE, GNOME].as_slice(),))?;
    let mut facts = Facts::default();
    for (space, values) in &all {
        for (key, value) in values {
            facts.learn(space, key, value);
        }
    }
    let tell = |facts: &Facts| {
        let taste = facts.taste();
        if std::mem::replace(&mut *NOW.lock(), taste) != taste {
            wake();
        }
    };
    tell(&facts);
    for change in changes {
        let (space, key, value): (String, String, OwnedValue) = change.body().deserialize()?;
        facts.learn(&space, &key, &value);
        tell(&facts);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Snipbara stayed white on a dark desktop and flew around on one without
    /// motion.
    #[test]
    fn the_desktop_says_how_it_looks_and_moves() {
        let mut facts = Facts::default();
        facts.learn(COMMON, "color-scheme", &Value::U32(1));
        facts.learn(KDE, "AnimationDurationFactor", &Value::from("1.0"));
        facts.learn(GNOME, "enable-animations", &Value::from(true));
        let dark = Taste {
            dark: true,
            ..Taste::default()
        };
        assert_eq!(facts.taste(), dark);
        facts.learn(KDE, "AnimationDurationFactor", &Value::from("0"));
        assert_eq!(facts.taste(), Taste { calm: true, ..dark });
        // Two asks for light, and zero for nothing in particular.
        facts.learn(COMMON, "color-scheme", &Value::U32(2));
        assert!(!facts.taste().dark);
    }
}
