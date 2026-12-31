//! How far a save is, on our icon in the taskbar. KDE follows this, and so do
//! several docks. Nobody else hears it.
use super::ID;
use snipbara_engine::errors::Note;
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};
use zbus::{blocking::Connection, zvariant::Value};

/// Something that is over sooner would only flicker there.
const SOON: Duration = Duration::from_millis(600);

#[derive(Default)]
pub struct Taskbar {
    said: Option<u8>,
    since: Option<Instant>,
}

impl Taskbar {
    pub fn tell(&mut self, line: &Connection, percent: Option<u8>) {
        self.since = percent.and(self.since).or(percent.map(|_| Instant::now()));
        let percent = percent.filter(|_| self.since.is_some_and(|since| since.elapsed() > SOON));
        if self.said == percent {
            return;
        }
        self.said = percent;
        let app = format!("application://{ID}.desktop");
        let about = HashMap::from([
            ("progress-visible", Value::from(percent.is_some())),
            (
                "progress",
                Value::from(f64::from(percent.unwrap_or(0)) / 100.),
            ),
        ]);
        let told = line.emit_signal(
            None::<&str>,
            "/com/amazynk/snipbara",
            "com.canonical.Unity.LauncherEntry",
            "Update",
            &(app, about),
        );
        told.or_note("No progress in the taskbar");
    }
}
