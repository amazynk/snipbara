mod backdrop;
#[cfg(not(target_os = "macos"))]
mod bar;
mod camera;
#[cfg(target_os = "linux")]
mod card;
mod closeup;
mod dialog;
mod field;
pub mod format;
#[cfg(not(target_os = "macos"))]
mod home;
mod inspector;
mod kit;
mod marks;
mod markup;
mod pointer;
#[cfg(not(target_os = "macos"))]
mod recording;
#[cfg(target_os = "linux")]
mod reel;
mod review;
#[cfg(not(target_os = "macos"))]
pub mod settings;
mod shape;
mod sound;
mod timeline;
#[cfg(not(windows))]
mod tools;
use crate::{
    draw::{Canvas, Rect, Type, bold, medium, rect, regular},
    editor::{Editor, Point, Tool, slider::Slider},
    icons::Icon,
};
#[cfg(not(target_os = "macos"))]
pub use bar::Choice;
#[cfg(target_os = "linux")]
pub use bar::{Around, COUNT, NEWS_ROOM, RESTS, Strip, berth, note_place, rests};
#[cfg(target_os = "linux")]
pub use card::{CardView, MENU_SHADE, PinView};
use field::Inks;
pub use field::Written;
#[cfg(not(target_os = "macos"))]
pub use home::Home;
pub use inspector::Tab;
pub use kit::Controls;
use kit::{Tone, keys};
#[cfg(target_os = "linux")]
pub use reel::{REEL_ROOM, ReelView, reel_place};
use snipbara_engine::{AudioSources, AudioTrack, markup::Kind};

/// Height of the toolbar at the top of the window.
pub const TOP: f32 = 52.;

const TITLE: Type = bold(15.);
const BODY: Type = regular(13.);
const LABEL: Type = medium(13.);
const SMALL: Type = regular(12.);

const WHITE: u32 = 0xffffffff;
/// Lines drawn on a capture have to show on any colors.
const MINT: u32 = 0x5fe8d3ff;
const SHADE: u32 = 0x0a0c0f99;

#[derive(PartialEq, Eq, Clone, Copy, Debug)]
pub enum Action {
    #[cfg(not(windows))]
    Inspect(crate::analysis::Command),
    Select,
    #[cfg(target_os = "macos")]
    ChooseWindow,
    /// Scroll the page for the user, or stop doing that.
    #[cfg(target_os = "macos")]
    AutoScroll,
    Demo,
    /// A button of the bar.
    #[cfg(not(target_os = "macos"))]
    Bar(crate::bar::Press),
    Recover,
    #[cfg(not(target_os = "macos"))]
    NextTake,
    #[cfg(not(target_os = "macos"))]
    DiscardTake,
    Mic,
    SystemSound,
    /// Record the camera as well.
    #[cfg(target_os = "macos")]
    Webcam,
    Mute(AudioTrack),
    Slide(Slider),
    ExportTracks,
    Back,
    Record,
    Still,
    Pause,
    StartOver,
    Stop,
    Mark,
    RetryMarks,
    EditMarks(usize),
    /// Add a note at the playhead.
    AddNote,
    /// And one for everything that was clicked.
    NoteClicks,
    /// Capture the last area again.
    #[cfg(not(windows))]
    SameArea,
    /// Turn the last minute into a recording.
    #[cfg(not(windows))]
    KeepLast,
    /// Choose what to capture. A film, a picture or whatever it was last.
    #[cfg(target_os = "macos")]
    Start(Option<bool>, crate::plan::Aim),
    /// Open one of the latest captures.
    #[cfg(target_os = "macos")]
    Recent(usize),
    /// Go to the moment of a note.
    Visit(usize),
    MoveMark(bool),
    RemoveMark,
    #[cfg(target_os = "macos")]
    Transcribe,
    AddMark,
    CancelMark,
    ShareReview,
    CopyReview,
    /// The notes as steps to follow, in a file or as one picture.
    SaveGuide,
    CopyGuide,
    /// Save without asking where.
    #[cfg(target_os = "macos")]
    SaveNow,
    /// Keep the selected mark on the content under it.
    Follow,
    Look(crate::editor::backdrop::Look),
    Format(crate::editor::format::Pick),
    Fit(crate::editor::shape::Fit),
    Pointer(crate::editor::pointer::Show),
    Say(crate::editor::captions::Say),
    Film(crate::editor::camera::Cam),
    /// Take out a part of the recording at the playhead.
    Cut,
    /// Give one another speed.
    Faster,
    /// Play the chosen part at this speed, in percent.
    Pace(u16),
    /// Look closer for a while, or wherever something was clicked.
    ZoomIn,
    ZoomClicks,
    /// Let the chosen zoom follow the pointer, or stay.
    ZoomFollows,
    /// Take out every part in which nothing happens.
    CutPauses,
    /// Take back what is chosen on the timeline, or let go of it.
    TakeBack,
    Done,
    /// Something on the timeline.
    Pick(crate::editor::timeline::Part),
    /// The start or the end of what is chosen there.
    Edge(bool),
    /// The start or the end of the recording.
    Trim(bool),
    /// Start over when the recording ends.
    Loop,
    /// Put every tool away.
    Choose,
    /// Pick a drawing tool, or put it away.
    Draw(Kind),
    Ink(u32),
    /// Open the colors of the system.
    #[cfg(target_os = "macos")]
    AnyInk,
    Weight(usize),
    Fill,
    Erase,
    Duplicate,
    /// In front of the other marks, or behind them.
    Restack(bool),
    /// Open the panel beside the picture at a part of it, or close it.
    Inspector(Option<Tab>),
    Undo,
    Redo,
    Play,
    Copy,
    /// Opens the share menu. Dragging the button takes the file along.
    #[cfg(target_os = "macos")]
    Share,
    Save,
    /// Open a picture or an editable copy.
    Open,
    Paste,
    SaveProject,
    /// Put another picture next to a still.
    AddPicture,
    /// Rather a file than one of the latest captures.
    #[cfg(target_os = "macos")]
    ChoosePicture,
    /// Lay one of the latest captures on this one.
    #[cfg(target_os = "macos")]
    Lay(usize),
    /// Put the picture that is selected next to the capture instead.
    Beside,
    Discard,
    Keep,
    Quit,
    /// The file with what went wrong, in its folder.
    ShowLog,
    /// Open a page in the browser.
    Browse(crate::family::Site),
    #[cfg(target_os = "macos")]
    Show,
    /// The first steps.
    #[cfg(target_os = "macos")]
    Welcome,
    #[cfg(target_os = "macos")]
    Reopen,
    #[cfg(target_os = "macos")]
    CloseWindow,
    /// Close every window and stay in the menu bar.
    #[cfg(target_os = "macos")]
    Leave,
    /// The ones from before.
    #[cfg(not(windows))]
    Captures,
    #[cfg(target_os = "macos")]
    ShowFile,
    /// Keep the edited screenshot above other windows.
    #[cfg(target_os = "macos")]
    PinPicture,
    #[cfg(target_os = "macos")]
    UnlockPins,
    #[cfg(target_os = "macos")]
    RemovePins,
    /// A global shortcut went down, or up again.
    Global(u32, bool),
    Settings,
    /// Someone changed one of them.
    #[cfg(not(target_os = "macos"))]
    Change(settings::Change),
    Wake,
    /// macOS has finished leaving full screen.
    #[cfg(target_os = "macos")]
    Windowed,
    /// Another app is in front now.
    #[cfg(target_os = "macos")]
    Behind,
}
use Action::*;

/// Wake the event loop with this. After its end nobody needs it.
pub fn send(proxy: &winit::event_loop::EventLoopProxy<Action>, action: Action) {
    let (Ok(()) | Err(_)) = proxy.send_event(action);
}

#[cfg(not(target_os = "macos"))]
pub struct RecordingBar<'a> {
    pub elapsed: Option<f64>,
    pub paused: bool,
    /// Asking whether to start over.
    pub over: bool,
    /// Keys that work right now.
    pub shortcut: Option<&'a str>,
    pub mark_shortcut: Option<&'a str>,
    pub audio: AudioSources,
    pub offline: AudioSources,
    pub levels: snipbara_engine::AudioLevels,
    pub sample: bool,
    pub mark_count: usize,
    pub can_mark: bool,
    pub retry_mark: bool,
}

/// Choosing the part of a picture to capture, before there is anything to
/// edit.
pub struct Selection<'a> {
    pub editor: &'a Editor,
    pub sample: bool,
    pub audio: AudioSources,
    #[cfg(target_os = "linux")]
    pub way_to_stop: &'a str,
    #[cfg(target_os = "macos")]
    pub camera: bool,
}

/// A capture in the editor.
pub struct Review<'a> {
    #[cfg(not(windows))]
    pub panel: Option<&'a crate::analysis::Panel> = None,
    #[cfg(target_os = "macos")]
    pub waiting: bool = false,
    pub editor: &'a Editor,
    pub title: &'a str = "",
    pub tab: Tab = Tab::Look,
    /// Backdrops that someone kept, and the one behind new pictures.
    pub looks: &'a [crate::looks::Saved] = &[],
    pub dress: Option<&'a crate::looks::Saved> = None,
    /// A crop with the same space on every side.
    pub even: Option<snipbara_engine::capture::Area> = None,
    /// The picture was copied just now.
    pub copied: bool = false,
    /// Where a save without a question goes.
    #[cfg(target_os = "macos")]
    pub folder: &'a str = "",
    /// The latest captures by name.
    #[cfg(target_os = "macos")]
    pub latest: &'a [&'a str] = &[],
    pub page: Option<&'a snipbara_engine::Original> = None,
    pub poster: Option<&'a snipbara_engine::Original> = None,
    pub playing: bool = false,
    /// Percent of the search for the content under a mark.
    pub following: Option<u8> = None,
    /// Where the camera goes, ready to draw.
    pub face: Option<Rect> = None,
    /// How much of the sound was heard, in percent.
    pub listening: Option<u8> = None,
    /// How far the search for pauses is.
    pub pausing: Option<u8> = None,
    pub busy: bool = false,
    pub message: &'a str = "",
    pub weight: format::Weight = format::Weight::Unknown,
    #[cfg(target_os = "macos")]
    pub saved_file: bool = false,
    /// The preview is open but the file is still being written.
    #[cfg(target_os = "macos")]
    pub finishing: bool = false,
    /// Why notes are not on the disk yet.
    pub unsaved_notes: Option<&'a str> = None,
    /// This recording has a place to keep notes.
    pub can_note: bool = false,
    pub notes: &'a [crate::feedback::Mark] = &[],
    /// Notes for clicks are on their way, in percent.
    pub noting: Option<u8> = None,
    /// How loud every track is along the recording.
    pub waves: &'a [(AudioTrack, Vec<u8>)] = &[],
}

impl Action {
    /// Something to drag rather than to press.
    pub const fn grips(self) -> bool {
        matches!(self, Pick(_) | Edge(_) | Trim(_))
    }
}

pub fn stamp(seconds: f64) -> String {
    let sec = seconds as u64;
    if sec >= 3600 {
        format!("{}:{:02}:{:02}", sec / 3600, sec / 60 % 60, sec % 60)
    } else {
        format!("{}:{:02}", sec / 60, sec % 60)
    }
}

/// Seconds since the app began, for things that turn.
#[cfg(target_os = "linux")]
pub fn seconds() -> f32 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START
        .get_or_init(std::time::Instant::now)
        .elapsed()
        .as_secs_f32()
}

/// How long ago it was, in words.
pub fn age(at: std::time::SystemTime) -> String {
    match at.elapsed().map_or(0, |d| d.as_secs()) {
        0..60 => "Just now".into(),
        s @ 60..3600 => format!("{} min ago", s / 60),
        s @ 3600..86400 => format!("{} h ago", s / 3600),
        86400..172800 => "Yesterday".into(),
        s => format!("{} days ago", s / 86400),
    }
}

/// The same with tenths of a second, for the timeline.
pub fn clock(seconds: f64) -> String {
    let tenths = (seconds * 10. + 1e-6) as u64;
    format!("{}.{}", stamp((tenths / 10) as f64), tenths % 10)
}

/// The box of a line of text around a height.
const fn line((x, middle): Point, wide: f32) -> Rect {
    rect(x, middle - 10., wide, 20.)
}
