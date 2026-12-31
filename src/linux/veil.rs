//! Keep what floats out of recordings and pictures. KWin can do that since
//! Plasma 6.6, but it has no protocol for it, only a script. Ours changes
//! nothing except our own surfaces and the windows that someone has hidden.
//! It goes when Snipbara quits.
use super::ID;
use crate::{
    draw::{Rect, rect},
    jobs,
    media::Wake,
    note,
};
use anyhow::{Context, Result};
use snipbara_engine::errors::{Fill, Note};
use std::{
    io::Write,
    path::PathBuf,
    sync::{Arc, OnceLock, nonpoison::Mutex},
    time::{Duration, Instant},
};
use zbus::blocking::{Connection, Proxy, connection::Builder};

const KWIN: &str = "org.kde.KWin";
const SCRIPT: &str = "snipbara-stays-out-of-recordings";
const LOOK: &str = "snipbara-looks-around";
const HIDE: &str = "snipbara-hides-windows";

/// What KWin has said.
#[derive(Default)]
struct Said {
    /// It is too old for this.
    never: bool,
    can: bool,
    /// It has answered the last question about the windows.
    looked: bool,
    windows: Vec<(String, Rect)>,
    /// The windows that someone wants to hide, and how often that changed.
    wanted: (Vec<String>, i32),
    /// Up to which change KWin has followed, and what is hidden because of us.
    done: (Vec<String>, i32),
    /// How large the surfaces are that it hides now.
    hidden: Vec<(i32, i32)>,
}

pub struct Veil {
    said: Arc<Mutex<Said>>,
    line: Arc<OnceLock<Connection>>,
    /// One change after the other.
    turn: Arc<Mutex<()>>,
    /// What is hidden is written down there. After a crash the next start lets
    /// it be seen again.
    list: PathBuf,
}

/// Proof that nobody sees a surface in a recording: KWin's answer about that
/// very surface, or its place. Nothing can be drawn there without it.
pub struct Unseen(());

impl Unseen {
    /// Nothing looks at the screen now. Ask for this again with every picture.
    pub const fn unwatched() -> Self {
        Self(())
    }

    /// Nothing has to hide it if it isn't in front of what is recorded. A
    /// single window is recorded without whatever covers it.
    pub fn beside(at: Rect, recorded: Option<Rect>) -> Option<Self> {
        recorded
            .is_none_or(|zone| !zone.touches(at))
            .then_some(Self(()))
    }
}

struct Ear {
    said: Arc<Mutex<Said>>,
    wake: Wake,
}

/// A script of KWin sends whole numbers as `i32`. For any other kind nobody
/// hears it, and nothing says so.
#[zbus::interface(name = "com.amazynk.snipbara.Float")]
impl Ear {
    fn hides(&self, w: i32, h: i32) {
        self.said.lock().hidden.push((w, h));
        (self.wake)();
    }

    /// Where the windows are, the front one first. Our own one is out of the
    /// picture now, or back in it.
    fn looked(&self, windows: &str) {
        let mut said = self.said.lock();
        (said.looked, said.windows) = (true, places(windows));
    }

    fn concealed(&self, number: i32, windows: &str) {
        self.said.lock().done = (names(windows), number);
        (self.wake)();
    }

    fn can(&self) {
        self.said.lock().can = true;
    }

    fn cannot(&self) {
        note!("Nothing can be kept out of recordings here");
        self.said.lock().never = true;
        (self.wake)();
    }
}

impl Veil {
    /// The answers come later. Until then nothing is hidden.
    pub fn new(wake: Wake, list: PathBuf) -> Result<Self> {
        let veil = Self {
            said: Arc::default(),
            line: Arc::default(),
            turn: Arc::default(),
            list,
        };
        // From one that has crashed.
        if let Ok(before) = std::fs::read_to_string(&veil.list) {
            let mut said = veil.said.lock();
            (said.done, said.wanted) = ((names(&before), 0), (vec![], 1));
        }
        let ear = Ear {
            said: veil.said.clone(),
            wake,
        };
        let line = veil.line.clone();
        let change = veil.change();
        jobs::run(
            "veil",
            move || ask(ear, &line, change),
            |result| {
                result.or_note("What floats would be in recordings");
            },
        )?;
        Ok(veil)
    }

    /// Ask where all windows are. Keep our own out of what comes next, or let
    /// it be seen again. This waits for the answer, so never call it on the
    /// main thread. Nothing if KWin can't do that.
    pub fn look(&self, cover: Option<bool>) -> Option<impl FnOnce() + Send + 'static> {
        let (said, line) = (self.said.clone(), self.line.clone());
        let can = said.lock().can;
        can.then_some(move || {
            said.lock().looked = false;
            let Some(line) = line.get() else {
                return;
            };
            if look(line, cover)
                .or_note("Nobody knows the windows")
                .is_some()
            {
                let start = Instant::now();
                while !said.lock().looked && start.elapsed() < Duration::from_millis(300) {
                    std::thread::sleep(Duration::from_millis(3));
                }
            }
        })
    }

    /// Where they were when somebody last looked, the front one first.
    pub fn windows(&self) -> Vec<(String, Rect)> {
        self.said.lock().windows.clone()
    }

    /// Hide these windows and what belongs to them, and nothing else. They
    /// stay on the screen.
    pub fn conceal(&self, windows: Vec<String>) {
        {
            let mut said = self.said.lock();
            said.wanted = (windows, said.wanted.1 + 1);
        }
        let done = jobs::run("hide", self.change(), |result| {
            result.or_note("A window can’t be hidden");
        });
        done.or_note("A window can’t be hidden");
    }

    /// KWin has followed the last change.
    pub fn concealed(&self) -> bool {
        let said = self.said.lock();
        said.done.1 == said.wanted.1
    }

    /// Whatever has changed since the last time.
    fn change(&self) -> impl FnOnce() -> Result<()> + Send + 'static {
        let (said, line) = (self.said.clone(), self.line.clone());
        let (turn, list) = (self.turn.clone(), self.list.clone());
        move || {
            let _turn = turn.lock();
            let ((wanted, number), (ours, done)) = {
                let said = said.lock();
                (said.wanted.clone(), said.done.clone())
            };
            if number == done {
                return Ok(());
            }
            let line = line.get().context("KWin doesn’t answer")?;
            if !wanted.is_empty() {
                let all: Vec<_> = wanted.iter().chain(&ours).cloned().collect();
                std::fs::write(&list, all.join(";"))?;
            }
            let _file = hide(line, &wanted, &ours, number)?;
            let start = Instant::now();
            while said.lock().done.1 != number && start.elapsed() < Duration::from_secs(1) {
                std::thread::sleep(Duration::from_millis(3));
            }
            if wanted.is_empty() && said.lock().done.1 == number {
                std::fs::remove_file(&list)?;
            }
            Ok(())
        }
    }

    pub fn never(&self) -> bool {
        self.said.lock().never
    }

    /// Something new comes. What was as wide before doesn't count. The desktop
    /// can still change its height.
    pub fn expect(&self, wide: f32) {
        let mut said = self.said.lock();
        said.hidden.retain(|(w, _)| *w != wide as i32);
    }

    /// KWin tells nobody which surface it means, only its size. So everything
    /// of ours that floats at the same time has another width.
    pub fn covers(&self, (w, h): (f32, f32)) -> Option<Unseen> {
        let size = (w as i32, h as i32);
        let hidden = self.said.lock().hidden.contains(&size);
        hidden.then_some(Unseen(()))
    }
}

impl Drop for Veil {
    fn drop(&mut self) {
        let hides = !self.said.lock().wanted.0.is_empty();
        if hides {
            let mut said = self.said.lock();
            said.wanted = (vec![], said.wanted.1 + 1);
        }
        if hides {
            self.change()().or_note("A window stays hidden until the next start");
        }
        if let Some(line) = self.line.get() {
            unload(line, SCRIPT).or_note("The script stays until the next start");
            unload(line, HIDE).or_note("Another script stays");
        }
    }
}

/// The name of each window, and four numbers.
fn places(windows: &str) -> Vec<(String, Rect)> {
    let one = |window: &str| {
        let mut parts = window.split(' ');
        let name = named(parts.next()?)?;
        let mut numbers = parts.map(str::parse::<f32>);
        let mut next = || numbers.next()?.ok().filter(|n| n.is_finite());
        Some((name, rect(next()?, next()?, next()?, next()?)))
    };
    windows.split(';').filter_map(one).collect()
}

/// KWin's name for a window. It goes back into a script, so nothing else can
/// be in there.
fn named(name: &str) -> Option<String> {
    let fine = |c: char| c.is_ascii_hexdigit() || matches!(c, '{' | '}' | '-');
    (!name.is_empty() && name.chars().all(fine)).then(|| name.to_owned())
}

fn names(all: &str) -> Vec<String> {
    all.split(';').filter_map(named).collect()
}

/// Hide some windows, with their dialogs and menus. `ours` were hidden by us
/// before. Whatever someone has hidden in KWin stays that way.
fn hide(
    line: &Connection,
    wanted: &[String],
    ours: &[String],
    number: i32,
) -> Result<tempfile::NamedTempFile> {
    let name = line.unique_name().context("No name on the bus")?;
    let list = |all: &[String]| {
        let all: Vec<_> = all.iter().map(|name| format!("\"{name}\"")).collect();
        all.join(",")
    };
    let js = format!(
        r#"const wanted = [{}], ours = [{}], hidden = [];
const among = (w, all) => {{
  for (let t = w; t; t = t.transientFor) if (all.includes(String(t.internalId))) return true;
  return false;
}};
for (const w of workspace.stackingOrder) {{
  if (among(w, wanted)) {{
    if (w.excludeFromCapture && !among(w, ours)) continue;
    w.excludeFromCapture = true;
    hidden.push(String(w.internalId));
  }} else if (among(w, ours)) w.excludeFromCapture = false;
}}
if (wanted.length) workspace.windowAdded.connect(w => {{
  if (among(w, wanted)) w.excludeFromCapture = true;
}});
callDBus("{name}", "/float", "com.amazynk.snipbara.Float", "Concealed", {number}, hidden.join(";"));
"#,
        list(wanted),
        list(ours),
    );
    run(line, HIDE, &js)
}

/// Other apps may well record our window, so it is only covered while we do.
/// Panels and what lies on the desktop are no windows.
fn look(line: &Connection, cover: Option<bool>) -> Result<()> {
    let name = line.unique_name().context("No name on the bus")?;
    let cover = cover.map_or("null".into(), |on| on.to_string());
    let js = format!(
        r#"const cover = {cover}, seen = [];
for (const w of workspace.stackingOrder) {{
  if (w.pid == {}) {{
    if (cover !== null && w.resourceClass == "{ID}") w.excludeFromCapture = cover;
  }} else if ((w.normalWindow || w.dialog || w.utility) && !w.minimized && !w.hidden
      && (w.onAllDesktops || w.desktops.includes(workspace.currentDesktop))) {{
    const at = w.frameGeometry;
    seen.unshift([w.internalId, at.x, at.y, at.width, at.height].join(" "));
  }}
}}
callDBus("{name}", "/float", "com.amazynk.snipbara.Float", "Looked", seen.join(";"));
"#,
        std::process::id(),
    );
    let _file = run(line, LOOK, &js)?;
    Ok(())
}

/// The file has to stay until KWin has read it.
fn run(line: &Connection, name: &str, js: &str) -> Result<tempfile::NamedTempFile> {
    unload(line, name)?;
    let mut file = tempfile::Builder::new().suffix(".js").tempfile()?;
    file.write_all(js.as_bytes())?;
    let path = file.path().to_string_lossy().into_owned();
    let all = scripting(line)?;
    let _: i32 = all.call("loadScript", &(path, name))?;
    // The number it gets can belong to another script that still runs, because
    // KWin counts them. So this starts whatever hasn't started yet.
    all.call::<_, _, ()>("start", &())?;
    Ok(file)
}

fn scripting(line: &Connection) -> zbus::Result<Proxy<'_>> {
    Proxy::new(line, KWIN, "/Scripting", "org.kde.kwin.Scripting")
}

fn unload(line: &Connection, name: &str) -> zbus::Result<bool> {
    scripting(line)?.call("unloadScript", &(name,))
}

/// `next` runs once KWin can be asked for more.
fn ask(ear: Ear, line: &OnceLock<Connection>, next: impl FnOnce() -> Result<()>) -> Result<()> {
    let conn = Builder::session()?.serve_at("/float", ear)?.build()?;
    let name = conn.unique_name().map(ToString::to_string);
    // KWin names these surfaces after the program, so only the process says
    // that they are ours. Our window has a name of its own and stays visible.
    let js = format!(
        r#"const tell = (what, ...about) => callDBus("{}", "/float", "com.amazynk.snipbara.Float", what, ...about);
const hide = w => {{
  if (!w || w.pid != {} || w.resourceClass == "{ID}") return;
  w.excludeFromCapture = true;
  // A window rule or another script can insist on showing it.
  if (!w.excludeFromCapture) return;
  const at = w.frameGeometry;
  tell("Hides", Math.round(at.width), Math.round(at.height));
}};
if (workspace.stackingOrder.some(w => "excludeFromCapture" in w)) {{
  tell("Can");
  workspace.windowAdded.connect(hide);
  workspace.stackingOrder.forEach(hide);
}} else tell("Cannot");
"#,
        name.unwrap_or_default(),
        std::process::id(),
    );
    // One from a Snipbara that has crashed would go on without an answer, so
    // this replaces it.
    let _file = run(&conn, SCRIPT, &js)?;
    line.fill(conn);
    next().or_note("A window stays hidden from recordings");
    // KWin still has to read the file.
    std::thread::sleep(std::time::Duration::from_secs(3));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_an_answer_about_the_windows_is_no_window() {
        let all = places("{a} 0 24.5 800 600;{b} 10 20 30;;{c} x 1 2 3;{d} -40 0 99 50");
        let places: Vec<_> = all.iter().map(|(_, r)| *r).collect();
        assert_eq!(
            places,
            [rect(0., 24.5, 800., 600.), rect(-40., 0., 99., 50.)]
        );
        assert_eq!(names("{a-1};\"];evil();{b}"), ["{a-1}", "{b}"]);
        assert_eq!(super::places(""), []);
    }

    /// The bar was in a recording, because KWin had said that it can hide
    /// things and nobody asked whether it had hidden this one.
    #[test]
    fn only_an_answer_about_this_surface_counts() {
        let veil = Veil {
            said: Arc::default(),
            line: Arc::default(),
            turn: Arc::default(),
            list: PathBuf::new(),
        };
        let ear = Ear {
            said: veil.said.clone(),
            wake: Arc::new(|| {}),
        };
        let (bar, card) = (rect(320., 616., 640., 156.), rect(900., 500., 300., 200.));
        let covers = |r: Rect| veil.covers((r.w, r.h)).is_some();
        ear.hides(300, 200);
        assert!(!covers(bar) && covers(card));
        ear.hides(640, 156);
        assert!(covers(bar));
        // Beside the recorded area nobody has to ask.
        let zone = |y: f32| Some(rect(0., 0., 1280., y));
        assert!(Unseen::beside(bar, zone(616.)).is_some());
        assert!(Unseen::beside(bar, zone(617.)).is_none());
        assert!(Unseen::beside(bar, None).is_some());
        // The next one has to be hidden again.
        veil.expect(bar.w);
        assert!(!covers(bar) && covers(card));
    }
}
