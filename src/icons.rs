//! Icons from [Lucide](https://lucide.dev), drawn without an SVG library.
//! Their license is in `packaging/licenses/lucide.txt`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
// Some belong to features that only the Mac has.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub enum Icon {
    Back,
    Copytext,
    Search,
    Shield,
    Undo,
    Redo,
    Reset,
    Share,
    Copy,
    Scissors,
    Play,
    Pause,
    Mic,
    MicOff,
    Sound,
    SoundOff,
    Arrow,
    /// With a head that is wide open.
    Thin,
    /// With a head at each end.
    Span,
    Line,
    Rectangle,
    Ellipse,
    Text,
    Step,
    Highlighter,
    Pencil,
    Spotlight,
    Hidden,
    Bulb,
    Droplet,
    Grid,
    Picture,
    Zoom,
    Pointer,
    Area,
    Window,
    #[cfg(not(target_os = "macos"))]
    Folder,
    Trash,
    Close,
    Flag,
    Camera,
    Scroll,
    Warning,
    Up,
    Down,
    Stop,
    Dot,
    Sun,
    Webcam,
    Timer,
    Crop,
    Lock,
    Screen,
    Keyboard,
    WebcamOff,
    Check,
    Video,
    Download,
    More,
    Inspector,
    Duplicate,
    Gauge,
    Sparkle,
    Repeat,
    Plus,
    Minus,
    Next,
    #[cfg(not(target_os = "macos"))]
    Settings,
    /// A magnifier with corners.
    Enlarge,
    /// Two halves, to compare them.
    Compare,
    /// A quarter to the right.
    Turn,
    /// A clock that goes back.
    Past,
    /// Left and right change places.
    Flip,
}

impl Icon {
    const fn path(self) -> &'static str {
        match self {
            Self::Gauge => "M12 14l4-4M3.34 19a10 10 0 1 1 17.32 0",
            Self::Sparkle => {
                "M12 3l1.9 5.8a2 2 0 0 0 1.3 1.3L21 12l-5.8 1.9a2 2 0 0 0-1.3 1.3L12 21l-1.9-5.8a2 2 0 0 0-1.3-1.3L3 12l5.8-1.9a2 2 0 0 0 1.3-1.3z"
            }
            Self::Repeat => {
                "M17 2l4 4-4 4M3 11v-1a4 4 0 0 1 4-4h14M7 22l-4-4 4-4M21 13v1a4 4 0 0 1-4 4H3"
            }
            Self::Plus => "M12 5v14M5 12h14",
            Self::Minus => "M5 12h14",
            Self::Back => "M15 18l-6-6 6-6",
            Self::Enlarge => {
                "M5 4h12a2 2 0 0 1 2 2v7a2 2 0 0 1 -2 2h-12a2 2 0 0 1 -2 -2v-7a2 2 0 0 1 2 -2zM17.5 15.5L21 20"
            }
            Self::Next => "M9 18l6-6-6-6",
            Self::Past => "M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8M3 3v5h5M12 7v5l4 2",
            Self::Turn => "M21 12a9 9 0 1 1-9-9c2.52 0 4.93 1 6.74 2.74L21 8M21 3v5h-5",
            Self::Flip => {
                "M8 3H5a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h3M16 3h3a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2h-3M12 20v2M12 14v2M12 8v2M12 2v2"
            }
            Self::Compare => {
                "M8 19H5a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2h3M16 5h3a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2h-3M12 3v18"
            }
            #[cfg(not(target_os = "macos"))]
            Self::Settings => {
                "M21 4h-7M10 4H3M21 12h-9M8 12H3M21 20h-5M12 20H3M14 2v4M8 10v4M16 18v4"
            }
            Self::Copytext => {
                "M14 21h1M14 3h1M19 3a2 2 0 0 1 2 2M21 14v1M21 19a2 2 0 0 1-2 2M21 9v1M3 14v1M3 9v1M5 21a2 2 0 0 1-2-2M5 3a2 2 0 0 0-2 2M7 12h10M7 16h6M7 8h8M9 21h1M9 3h1"
            }
            Self::Search => "M21 21l-4.34-4.34M3 11a8 8 0 1 0 16 0a8 8 0 1 0 -16 0",
            Self::Shield => {
                "M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1zM9 12l2 2 4-4"
            }
            Self::Undo => "M9 14 4 9l5-5M4 9h10.5a5.5 5.5 0 0 1 5.5 5.5a5.5 5.5 0 0 1-5.5 5.5H11",
            Self::Redo => "M15 14l5-5-5-5M20 9H9.5A5.5 5.5 0 0 0 4 14.5A5.5 5.5 0 0 0 9.5 20H13",
            Self::Reset => "M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8M3 3v5h5",
            Self::Share => "M12 2v13M16 6l-4-4-4 4M4 12v8a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-8",
            Self::Copy => {
                "M10 8h10a2 2 0 0 1 2 2v10a2 2 0 0 1 -2 2h-10a2 2 0 0 1 -2 -2v-10a2 2 0 0 1 2 -2zM4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2"
            }
            Self::Scissors => {
                "M3 6a3 3 0 1 0 6 0a3 3 0 1 0 -6 0M8.12 8.12 12 12M20 4 8.12 15.88M3 18a3 3 0 1 0 6 0a3 3 0 1 0 -6 0M14.8 14.8 20 20"
            }
            Self::Play => {
                "M5 5a2 2 0 0 1 3.008-1.728l11.997 6.998a2 2 0 0 1 .003 3.458l-12 7A2 2 0 0 1 5 19z"
            }
            Self::Pause => {
                "M15 3h3a1 1 0 0 1 1 1v16a1 1 0 0 1 -1 1h-3a1 1 0 0 1 -1 -1v-16a1 1 0 0 1 1 -1zM6 3h3a1 1 0 0 1 1 1v16a1 1 0 0 1 -1 1h-3a1 1 0 0 1 -1 -1v-16a1 1 0 0 1 1 -1z"
            }
            Self::Mic => {
                "M12 19v3M19 10v2a7 7 0 0 1-14 0v-2M12 2h0a3 3 0 0 1 3 3v7a3 3 0 0 1 -3 3h0a3 3 0 0 1 -3 -3v-7a3 3 0 0 1 3 -3z"
            }
            Self::MicOff => {
                "M12 19v3M15 9.34V5a3 3 0 0 0-5.68-1.33M16.95 16.95A7 7 0 0 1 5 12v-2M18.89 13.23A7 7 0 0 0 19 12v-2M2 2l20 20M9 9v3a3 3 0 0 0 5.12 2.12"
            }
            Self::Sound => {
                "M11 4.702a.705.705 0 0 0-1.203-.498L6.413 7.587A1.4 1.4 0 0 1 5.416 8H3a1 1 0 0 0-1 1v6a1 1 0 0 0 1 1h2.416a1.4 1.4 0 0 1 .997.413l3.383 3.384A.705.705 0 0 0 11 19.298zM16 9a5 5 0 0 1 0 6M19.364 18.364a9 9 0 0 0 0-12.728"
            }
            Self::SoundOff => {
                "M11 4.702a.7.7 0 0 0-1.203-.498L6.413 7.587A1.4 1.4 0 0 1 5.416 8H3a1 1 0 0 0-1 1v6a1 1 0 0 0 1 1h2.416a1.4 1.4 0 0 1 .997.413l3.383 3.384A.7.7 0 0 0 11 19.298zM16.5 14.5l5-5M16.5 9.5l5 5"
            }
            Self::Arrow => "M13 5H19V11M19 5L5 19",
            Self::Thin => "M8 5H19V16M19 5L5 19",
            Self::Span => "M13 5H19V11M19 5L5 19M11 19H5V13",
            Self::Line => "M22 2 2 22",
            Self::Rectangle => {
                "M5 3h14a2 2 0 0 1 2 2v14a2 2 0 0 1 -2 2h-14a2 2 0 0 1 -2 -2v-14a2 2 0 0 1 2 -2z"
            }
            Self::Ellipse => "M2 12a10 10 0 1 0 20 0a10 10 0 1 0 -20 0",
            Self::Text => "M12 4v16M4 7V5a1 1 0 0 1 1-1h14a1 1 0 0 1 1 1v2M9 20h6",
            Self::Step => "M2 12a10 10 0 1 0 20 0a10 10 0 1 0 -20 0M10 9.4L12.4 7.8V16.2",
            Self::Highlighter => {
                "M9 11l-6 6v3h9l3-3M22 12l-4.6 4.6a2 2 0 0 1-2.8 0l-5.2-5.2a2 2 0 0 1 0-2.8L14 4"
            }
            Self::Pencil => {
                "M21.174 6.812a1 1 0 0 0-3.986-3.987L3.842 16.174a2 2 0 0 0-.5.83l-1.321 4.352a.5.5 0 0 0 .623.622l4.353-1.32a2 2 0 0 0 .83-.497zM15 5l4 4"
            }
            Self::Spotlight => {
                "M9 12a3 3 0 1 0 6 0a3 3 0 1 0 -6 0M3 7V5a2 2 0 0 1 2-2h2M17 3h2a2 2 0 0 1 2 2v2M21 17v2a2 2 0 0 1-2 2h-2M7 21H5a2 2 0 0 1-2-2v-2"
            }
            Self::Hidden => {
                "M10.733 5.076a10.744 10.744 0 0 1 11.205 6.575 1 1 0 0 1 0 .696 10.747 10.747 0 0 1-1.444 2.49M14.084 14.158a3 3 0 0 1-4.242-4.242M17.479 17.499a10.75 10.75 0 0 1-15.417-5.151 1 1 0 0 1 0-.696 10.75 10.75 0 0 1 4.446-5.143M2 2l20 20"
            }
            Self::Bulb => {
                "M15 14c.2-1 .7-1.7 1.5-2.5 1-.9 1.5-2.2 1.5-3.5A6 6 0 0 0 6 8c0 1 .2 2.2 1.5 3.5.7.7 1.3 1.5 1.5 2.5M9 18h6M10 22h4"
            }
            Self::Droplet => {
                "M12 22a7 7 0 0 0 7-7c0-2-1-3.9-3-5.5s-3.5-4-4-6.5c-.5 2.5-2 4.9-4 6.5C6 11.1 5 13 5 15a7 7 0 0 0 7 7z"
            }
            Self::Grid => {
                "M5 3h14a2 2 0 0 1 2 2v14a2 2 0 0 1 -2 2h-14a2 2 0 0 1 -2 -2v-14a2 2 0 0 1 2 -2zM3 9h18M3 15h18M9 3v18M15 3v18"
            }
            Self::Picture => {
                "M5 3h14a2 2 0 0 1 2 2v14a2 2 0 0 1 -2 2h-14a2 2 0 0 1 -2 -2v-14a2 2 0 0 1 2 -2zM7 9a2 2 0 1 0 4 0a2 2 0 1 0 -4 0M21 15l-3.086-3.086a2 2 0 0 0-2.828 0L6 21"
            }
            Self::Zoom => {
                "M3 11a8 8 0 1 0 16 0a8 8 0 1 0 -16 0M21 21L16.65 16.65M11 8L11 14M8 11L14 11"
            }
            Self::Pointer => {
                "M4.037 4.688a.495.495 0 0 1 .651-.651l16 6.5a.5.5 0 0 1-.063.947l-6.124 1.58a2 2 0 0 0-1.438 1.435l-1.579 6.126a.5.5 0 0 1-.947.063z"
            }
            Self::Area => {
                "M3 7V5a2 2 0 0 1 2-2h2M17 3h2a2 2 0 0 1 2 2v2M21 17v2a2 2 0 0 1-2 2h-2M7 21H5a2 2 0 0 1-2-2v-2"
            }
            Self::Window => {
                "M4 4h16a2 2 0 0 1 2 2v12a2 2 0 0 1 -2 2h-16a2 2 0 0 1 -2 -2v-12a2 2 0 0 1 2 -2zM10 4v4M2 8h20M6 4v4"
            }
            #[cfg(not(target_os = "macos"))]
            Self::Folder => {
                "M6 14l1.5-2.9A2 2 0 0 1 9.24 10H20a2 2 0 0 1 1.94 2.5l-1.54 6a2 2 0 0 1-1.95 1.5H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h3.9a2 2 0 0 1 1.69.9l.81 1.2a2 2 0 0 0 1.67.9H18a2 2 0 0 1 2 2v2"
            }
            Self::Trash => {
                "M10 11v6M14 11v6M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6M3 6h18M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2"
            }
            Self::Close => "M18 6 6 18M6 6l12 12",
            Self::Flag => {
                "M4 22V4a1 1 0 0 1 .4-.8A6 6 0 0 1 8 2c3 0 5 2 7.333 2q2 0 3.067-.8A1 1 0 0 1 20 4v10a1 1 0 0 1-.4.8A6 6 0 0 1 16 16c-3 0-5-2-8-2a6 6 0 0 0-4 1.528"
            }
            Self::Camera => {
                "M13.997 4a2 2 0 0 1 1.76 1.05l.486.9A2 2 0 0 0 18.003 7H20a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V9a2 2 0 0 1 2-2h1.997a2 2 0 0 0 1.759-1.048l.489-.904A2 2 0 0 1 10.004 4zM9 13a3 3 0 1 0 6 0a3 3 0 1 0 -6 0"
            }
            Self::Scroll => {
                "M3 2h18M5 6h14a2 2 0 0 1 2 2v8a2 2 0 0 1 -2 2h-14a2 2 0 0 1 -2 -2v-8a2 2 0 0 1 2 -2zM3 22h18"
            }
            Self::Warning => {
                "M21.73 18l-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3M12 9v4M12 17h.01"
            }
            Self::Up => "M5 12l7-7 7 7M12 19V5",
            Self::Down => "M12 5v14M19 12l-7 7-7-7",
            Self::Stop => "M7 7h10v10h-10z",
            Self::Lock => {
                "M5 11h14a2 2 0 0 1 2 2v7a2 2 0 0 1 -2 2h-14a2 2 0 0 1 -2 -2v-7a2 2 0 0 1 2 -2zM7 11V7a5 5 0 0 1 10 0v4"
            }
            Self::Crop => "M6 2v14a2 2 0 0 0 2 2h14M18 22V8a2 2 0 0 0-2-2H2",
            Self::Screen => {
                "M4 4h16a2 2 0 0 1 2 2v9a2 2 0 0 1 -2 2h-16a2 2 0 0 1 -2 -2v-9a2 2 0 0 1 2 -2zM8 21h8M12 17v4"
            }
            Self::Keyboard => {
                "M4 5h16a2 2 0 0 1 2 2v10a2 2 0 0 1 -2 2h-16a2 2 0 0 1 -2 -2v-10a2 2 0 0 1 2 -2zM6 9h.01M10 9h.01M14 9h.01M18 9h.01M8 13h.01M12 13h.01M16 13h.01M8 16h8"
            }
            Self::WebcamOff => {
                "M8.3 2.9A8 8 0 0 1 18.9 14.05M5.43 5.43A8 8 0 0 0 16.57 16.57M9.13 9.13A3 3 0 0 0 12.87 12.87M7 22h10M12 22v-4M2 2l20 20"
            }
            Self::Check => "M20 6 9 17l-5-5",
            Self::Download => "M12 15V3M7 10l5 5 5-5M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4",
            Self::More => {
                "M3.6 12a.9 .9 0 1 0 1.8 0a.9 .9 0 1 0 -1.8 0zM11.1 12a.9 .9 0 1 0 1.8 0a.9 .9 0 1 0 -1.8 0zM18.6 12a.9 .9 0 1 0 1.8 0a.9 .9 0 1 0 -1.8 0z"
            }
            Self::Video => {
                "M16 13l5.2 3.5a.5.5 0 0 0 .8-.4V7.9a.5.5 0 0 0-.8-.4L16 10.5M4 6h10a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2z"
            }
            Self::Timer => "M10 2h4M12 14l3-3M4 14a8 8 0 1 0 16 0a8 8 0 1 0 -16 0",
            Self::Webcam => {
                "M4 10a8 8 0 1 0 16 0a8 8 0 1 0 -16 0M9 10a3 3 0 1 0 6 0a3 3 0 1 0 -6 0M7 22h10M12 22v-4"
            }
            Self::Sun => {
                "M8 12a4 4 0 1 0 8 0a4 4 0 1 0 -8 0M12 2v2M12 20v2M4.93 4.93l1.41 1.41M17.66 17.66l1.41 1.41M2 12h2M20 12h2M6.34 17.66l-1.41 1.41M19.07 4.93l-1.41 1.41"
            }
            Self::Inspector => {
                "M5 4h14a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2zM15 4v16M18 8h0.5M18 11.5h0.5M18 15h0.5"
            }
            Self::Duplicate => {
                "M10 8h10a2 2 0 0 1 2 2v10a2 2 0 0 1 -2 2h-10a2 2 0 0 1 -2 -2v-10a2 2 0 0 1 2 -2zM4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2"
            }
            Self::Dot => "M6 12a6 6 0 1 0 12 0a6 6 0 1 0 -12 0",
        }
    }
}

type Point = (f32, f32);

/// Reads the numbers of a path. They may run into each other, as in `0-2.5.5`.
struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn skip(&mut self) {
        while matches!(self.bytes.get(self.at), Some(b' ' | b',' | b'\n')) {
            self.at += 1;
        }
    }

    fn command(&mut self) -> Option<u8> {
        self.skip();
        let next = *self.bytes.get(self.at)?;
        next.is_ascii_alphabetic().then(|| {
            self.at += 1;
            next
        })
    }

    fn flag(&mut self) -> bool {
        self.skip();
        self.at += 1;
        self.bytes[self.at - 1] == b'1'
    }

    fn number(&mut self) -> f32 {
        self.skip();
        let start = self.at;
        let mut dot = false;
        while let Some(&b) = self.bytes.get(self.at) {
            match b {
                b'-' if self.at == start => {}
                b'.' if !dot => dot = true,
                b'0'..=b'9' => {}
                _ => break,
            }
            self.at += 1;
        }
        std::str::from_utf8(&self.bytes[start..self.at])
            .ok()
            .and_then(|s| s.parse().ok())
            .expect("a number in an icon")
    }

    fn done(&mut self) -> bool {
        self.skip();
        self.at >= self.bytes.len()
    }
}

/// Center, start angle and sweep of an SVG arc with equal radii.
fn arc(from: Point, to: Point, radius: f32, large: bool, sweep: bool) -> (Point, f32, f32, f32) {
    let (dx, dy) = ((from.0 - to.0) / 2., (from.1 - to.1) / 2.);
    let half = dx.hypot(dy);
    let r = radius.max(half);
    let offset = ((r * r - half * half).max(0.)).sqrt() / half.max(1e-6);
    let sign = if large == sweep { -1. } else { 1. };
    let center = (
        (from.0 + to.0) / 2. + sign * offset * dy,
        (from.1 + to.1) / 2. - sign * offset * dx,
    );
    let start = (from.1 - center.1).atan2(from.0 - center.0);
    let end = (to.1 - center.1).atan2(to.0 - center.0);
    let turn = std::f32::consts::TAU;
    let mut angle = end - start;
    if sweep && angle < 0. {
        angle += turn;
    } else if !sweep && angle > 0. {
        angle -= turn;
    }
    (center, r, start, angle)
}

/// The path as polylines in a box of 24 units.
fn trace(path: &str) -> Vec<Vec<Point>> {
    const STEPS: i32 = 12;
    let mut read = Reader {
        bytes: path.as_bytes(),
        at: 0,
    };
    let mut lines: Vec<Vec<Point>> = vec![];
    let mut at = (0., 0.);
    // The last control point, for the smooth curves.
    let mut bend = None;
    let mut command = b'M';
    while !read.done() {
        command = read.command().unwrap_or(match command {
            b'M' => b'L',
            b'm' => b'l',
            c => c,
        });
        let relative = command.is_ascii_lowercase();
        let base = if relative { at } else { (0., 0.) };
        let point = |read: &mut Reader| (base.0 + read.number(), base.1 + read.number());
        let previous = bend.take();
        match command.to_ascii_uppercase() {
            b'M' => {
                at = point(&mut read);
                lines.push(vec![at]);
                continue;
            }
            b'Z' => at = lines.last().unwrap()[0],
            b'H' => at.0 = base.0 + read.number(),
            b'V' => at.1 = base.1 + read.number(),
            b'L' => at = point(&mut read),
            b'C' | b'S' | b'Q' => {
                let start = at;
                let kind = command.to_ascii_uppercase();
                let first = if kind == b'S' {
                    previous.map_or(at, |b: Point| (2. * at.0 - b.0, 2. * at.1 - b.1))
                } else {
                    point(&mut read)
                };
                let second = if kind == b'Q' {
                    first
                } else {
                    point(&mut read)
                };
                let end = point(&mut read);
                let line = lines.last_mut().unwrap();
                for i in 1..STEPS {
                    let t = i as f32 / STEPS as f32;
                    let u = 1. - t;
                    // A quadratic curve has a single control point.
                    let [a, b, c, d] = if kind == b'Q' {
                        [u * u, 2. * u * t, 0., t * t]
                    } else {
                        [u * u * u, 3. * u * u * t, 3. * u * t * t, t * t * t]
                    };
                    line.push((
                        a * start.0 + b * first.0 + c * second.0 + d * end.0,
                        a * start.1 + b * first.1 + c * second.1 + d * end.1,
                    ));
                }
                bend = Some(second);
                at = end;
            }
            b'A' => {
                let radius = read.number();
                read.number();
                read.number();
                let (large, sweep) = (read.flag(), read.flag());
                let end = point(&mut read);
                let (center, r, start, angle) = arc(at, end, radius, large, sweep);
                let steps = ((angle.abs() * 5.).ceil() as i32).max(2);
                let line = lines.last_mut().unwrap();
                for i in 1..steps {
                    let a = start + angle * i as f32 / steps as f32;
                    line.push((center.0 + r * a.cos(), center.1 + r * a.sin()));
                }
                at = end;
            }
            other => unreachable!("icon command {}", other as char),
        }
        lines.last_mut().unwrap().push(at);
    }
    lines
}

fn distance(p: Point, a: Point, b: Point) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let (px, py) = (p.0 - a.0, p.1 - a.1);
    let length = dx * dx + dy * dy;
    let t = if length > 0. {
        ((px * dx + py * dy) / length).clamp(0., 1.)
    } else {
        0.
    };
    (px - t * dx).hypot(py - t * dy)
}

impl Icon {
    /// Solid shapes stay readable when they are small.
    const fn solid(self) -> bool {
        matches!(
            self,
            Self::Play | Self::Pause | Self::Stop | Self::Dot | Self::More
        )
    }

    /// Coverage in a square of `size` pixels. `stroke` is in pixels too.
    pub fn coverage(self, size: u32, stroke: f32) -> Vec<u8> {
        let lines = trace(self.path());
        let scale = size as f32 / 24.;
        let mut out = Vec::with_capacity((size * size) as usize);
        for y in 0..size {
            for x in 0..size {
                let p = ((x as f32 + 0.5) / scale, (y as f32 + 0.5) / scale);
                let mut near = f32::MAX;
                let mut inside = false;
                for line in &lines {
                    if let [only] = line[..] {
                        near = near.min(distance(p, only, only));
                    }
                    for pair in line.windows(2) {
                        let (a, b) = (pair[0], pair[1]);
                        near = near.min(distance(p, a, b));
                        if (a.1 > p.1) != (b.1 > p.1)
                            && p.0 < (b.0 - a.0) * (p.1 - a.1) / (b.1 - a.1) + a.0
                        {
                            inside = !inside;
                        }
                    }
                }
                let edge = if self.solid() && inside {
                    1.
                } else {
                    (stroke / 2. + 0.5 - near * scale).clamp(0., 1.)
                };
                out.push((edge * 255.).round() as u8);
            }
        }
        out
    }
}
