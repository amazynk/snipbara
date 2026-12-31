//! What someone can do with a recording while it runs. The bar offers it on
//! every system that has one, so the rules are the same everywhere.
use super::*;
#[cfg(not(windows))]
use crate::bar::Hint;
#[cfg(target_os = "linux")]
use crate::linux::Watch;
use crate::{
    bar::{Face, Item, Press, SOUND, Spec, part},
    icons::Icon,
    plan::Extra,
    settings::Global,
    ui::stamp,
};
use record::Live;
use snipbara_engine::AudioLevels;

/// What the bar asks before it throws a recording away.
pub(super) fn question(live: &Live) -> Vec<Item> {
    let time = live.clock.elapsed().unwrap_or_default();
    let time = stamp(time.as_secs_f64());
    vec![
        Item::Words(format!("Throw away {time} of recording?")),
        Item::Part(part(Press::Discard, Face::Danger, None, "Start Over", "")),
        Item::Part(part(Press::Keep, Face::Main, None, "Keep It", "")),
    ]
}

/// What it says above that. `hidden` windows stay out of the recording.
#[cfg(not(windows))]
pub(super) fn hint(live: &Live, hidden: usize) -> Vec<Hint> {
    if live.asking.is_some() || live.note.is_some() {
        vec![]
    } else if live.drawing {
        vec![
            Hint::Say("Draw on the screen. It fades after a moment."),
            Hint::Key("Esc"),
            Hint::Say("stops drawing"),
        ]
    } else if live.clock.paused() {
        vec![Hint::Say("Paused. Nothing is recorded until you continue.")]
    } else if live.told > Instant::now() {
        vec![Hint::Say(match hidden {
            0 => "This bar stays out of the recording",
            1 => "This bar and the hidden window stay out of the recording",
            _ => "This bar and the hidden windows stay out of the recording",
        })]
    } else {
        vec![]
    }
}

#[cfg(not(windows))]
fn pen(drawing: bool) -> Spec {
    let about = if drawing {
        "Stop Drawing"
    } else {
        "Draw on the Screen"
    };
    let pen = part(Press::Draw, Face::Round, Some(Icon::Pencil), "", about);
    if drawing {
        pen.on(true).keys("Esc")
    } else {
        pen
    }
}

impl Live {
    /// Off and on again. What is off is not recorded at all, so it can't be
    /// brought back later.
    fn mute(&mut self, extra: Extra) {
        if !self.clock.ready() {
            return;
        }
        let shot = &mut self.shot;
        let switch = match extra {
            Extra::Microphone if shot.audio.microphone => &mut shot.off.microphone,
            Extra::System if shot.audio.system => &mut shot.off.system,
            #[cfg(target_os = "macos")]
            Extra::Camera if shot.film => &mut shot.off.camera,
            Extra::Microphone | Extra::System | Extra::Camera | Extra::Keys => return,
        };
        *switch = !*switch;
        self.tell_quiet();
    }

    /// Tell the recorder what is off.
    pub fn tell_quiet(&self) {
        let off = self.shot.off;
        #[cfg(target_os = "macos")]
        if let Some(bubble) = &self.shot.bubble {
            bubble.hide(off.camera);
        }
        self.recording.command(Control::Listen(AudioSources {
            microphone: !off.microphone,
            system: !off.system,
        }));
        #[cfg(target_os = "macos")]
        self.recording.command(Control::Look(!off.camera));
    }

    /// How loud it is, without what is off.
    pub fn heard(&self) -> AudioLevels {
        let (mut levels, off) = (self.levels, self.shot.off);
        if off.microphone {
            levels.microphone = 0.;
        }
        if off.system {
            levels.system = 0.;
        }
        levels
    }
}

impl App {
    pub(super) fn stop_keys(&self) -> Option<String> {
        #[cfg(target_os = "linux")]
        if let Some(keys) = self.desktop.keys(Watch::Capture) {
            return Some(keys);
        }
        let keys = self.shortcuts.label(Global::Stop)?;
        Some(keys.replace("Return", crate::bar::RETURN))
    }

    fn mark_keys(&self) -> Option<String> {
        #[cfg(target_os = "linux")]
        if let Some(keys) = self.desktop.keys(Watch::Mark) {
            return Some(keys);
        }
        self.shortcuts.label(Global::Mark).map(Into::into)
    }

    /// What the bar offers while it runs.
    pub(super) fn running(&self, live: &Live) -> Vec<Item> {
        let time = live.clock.elapsed();
        let time = time.map_or("Starting…".into(), |t| stamp(t.as_secs_f64()));
        let (ready, paused) = (live.clock.ready(), live.clock.paused());
        let (shot, session) = (&live.shot, &live.feedback.session);
        let mut items = vec![Item::Lamp { paused }, Item::Time(time)];
        for (extra, on, icons, name) in [
            (
                Extra::Microphone,
                shot.audio.microphone,
                (Icon::Mic, Icon::MicOff),
                "Microphone",
            ),
            (
                Extra::System,
                shot.audio.system,
                (Icon::Sound, Icon::SoundOff),
                SOUND,
            ),
        ] {
            if !on {
                continue;
            }
            let lost = match extra {
                Extra::Microphone => live.offline.microphone,
                _ => live.offline.system,
            };
            let muted = shot.off.has(extra);
            let about = match (muted, lost) {
                (true, _) => format!("Unmute {name}"),
                (_, true) => format!("Reconnecting {name}"),
                _ => format!("Mute {name}"),
            };
            let icon = if muted || lost { icons.1 } else { icons.0 };
            let mut meter = part(Press::Flip(extra), Face::Meter, Some(icon), "", &about);
            meter.off = muted || lost;
            meter.able = ready;
            items.push(Item::Part(meter));
        }
        #[cfg(target_os = "macos")]
        if shot.film {
            let hidden = shot.off.camera;
            let (icon, about) = if hidden {
                (Icon::WebcamOff, "Show Camera")
            } else {
                (Icon::Webcam, "Hide Camera")
            };
            let press = Press::Flip(Extra::Camera);
            let mut camera = part(press, Face::Round, Some(icon), "", about);
            camera.off = hidden;
            camera.able = ready;
            items.push(Item::Part(camera));
        }
        items.push(Item::Rule);
        let able = |spec: Spec| {
            Item::Part(Spec {
                able: ready,
                ..spec
            })
        };
        items.push(able(if paused {
            part(Press::Pause, Face::Plain, Some(Icon::Dot), "Continue", "")
        } else {
            part(Press::Pause, Face::Round, Some(Icon::Pause), "", "Pause")
        }));
        let marks = session.marks().len();
        let mut mark = part(
            Press::Mark,
            Face::Round,
            Some(Icon::Flag),
            "",
            "Mark This Moment",
        );
        if let Some(keys) = self.mark_keys() {
            mark = mark.keys(&keys);
        }
        mark.able = ready && session.can_add();
        if marks > 0 {
            mark.about = format!("Mark This Moment, {marks} so far");
        }
        // Until a failed mark is written, the same button writes it again.
        if session.failed() {
            mark.icon = Some(Icon::Reset);
            mark.about = "Save the Mark Again".into();
            (mark.able, mark.on) = (true, Some(true));
        }
        items.push(Item::Part(mark));
        #[cfg(target_os = "macos")]
        items.push(able(pen(live.drawing)));
        #[cfg(target_os = "linux")]
        if self.may_draw(live) {
            items.push(able(pen(live.drawing)));
        }
        items.push(able(part(
            Press::Again,
            Face::Round,
            Some(Icon::Reset),
            "",
            "Start Over",
        )));
        let mut stop = part(Press::Stop, Face::Record, Some(Icon::Stop), "Stop", "Stop");
        if let Some(keys) = self.stop_keys() {
            stop.about = format!("Stop   {keys}");
        }
        items.push(Item::Part(stop));
        items
    }

    /// Someone pressed a button of the bar.
    pub(super) fn steer(&mut self, press: Press) -> Result<()> {
        match press {
            Press::Flip(extra) => {
                if let Now::Recording(live) = &mut self.now {
                    live.mute(extra);
                    #[cfg(target_os = "macos")]
                    self.show_levels();
                }
            }
            Press::Pause => self.act(Pause),
            Press::Mark => self.act(Mark),
            Press::Again => self.ask_again()?,
            Press::Keep => {
                let live = self.now.live_mut();
                if live.and_then(|live| live.asking.take()) == Some(false) {
                    self.pause();
                }
            }
            Press::Discard => {
                if let Now::Recording(live) = &mut self.now {
                    live.asking = None;
                }
                self.start_over()?;
            }
            Press::Stop => self.act(Stop),
            #[cfg(not(windows))]
            Press::Step => self.draw_on_screen(false)?,
            #[cfg(not(windows))]
            Press::Draw => {
                let drawing = self.now.live().is_some_and(|live| live.drawing);
                self.draw_on_screen(!drawing)?;
            }
            #[cfg(windows)]
            Press::Step | Press::Draw => {}
            #[cfg(not(target_os = "macos"))]
            Press::Size => {}
            // The bar shows none of them now.
            Press::Shots
            | Press::Film(_)
            | Press::Swap
            | Press::Aim(_)
            | Press::Hide
            | Press::Color(_)
            | Press::Elsewhere
            | Press::Delay
            | Press::Wait(_)
            | Press::Closed
            | Press::Go
            | Press::Away
            | Press::Now
            | Press::Roll
            | Press::Finish
            | Press::News
            | Press::Card(_)
            | Press::On(..)
            | Press::Empty
            | Press::Page(_)
            | Press::Choose(_)
            | Press::Grab(_)
            | Press::Lift(_)
            | Press::Turn(_)
            | Press::Find
            | Press::Typed
            | Press::Left => {
                if cfg!(debug_assertions) {
                    note!("{press:?} does nothing while recording");
                }
            }
        }
        Ok(())
    }

    /// A short recording is not worth a question.
    pub(super) fn ask_again(&mut self) -> Result<()> {
        let live = self.now.live().filter(|live| live.again.is_none());
        let Some(time) = live.and_then(|live| live.clock.elapsed()) else {
            return Ok(());
        };
        if time < Duration::from_millis(2500) {
            return self.start_over();
        }
        #[cfg(not(windows))]
        self.draw_on_screen(false)?;
        let Now::Recording(live) = &mut self.now else {
            return Ok(());
        };
        #[cfg(not(windows))]
        live.close_note(&self.wake);
        let paused = live.clock.paused();
        live.asking = Some(paused);
        if !paused {
            self.pause();
        }
        Ok(())
    }
}
