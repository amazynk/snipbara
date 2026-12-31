pub mod backdrop;
pub mod camera;
pub mod captions;
pub mod closeup;
pub mod format;
pub mod markup;
pub mod pointer;
pub mod shape;
pub mod slider;
pub mod timeline;
use crate::{
    capture::Area,
    draw::{Rect, rect},
    media::Edit,
    ui::TOP,
};
use closeup::Aim;
use markup::{Style, Typing};
use slider::Slider;
use snipbara_engine::{
    AudioSources, AudioTrack,
    backdrop::Wall,
    camera::Face,
    markup::{Kind, Markup},
    media::{Closeup, Position},
};
use timeline::Part;
use winit::window::CursorIcon;

pub type Point = (f32, f32);

/// How wide the panel beside the picture is.
pub const SIDE: f32 = 264.;
/// Points for a pixel of the capture at most.
const LARGEST: f32 = 1.;
/// The room around the picture. The options of a tool float above it.
const BESIDE: f32 = 28.;
const ABOVE: f32 = 58.;
const BELOW: f32 = 24.;

/// Too long to fit in the window at a readable size.
pub fn long(w: u32, h: u32) -> bool {
    w.max(h) > w.min(h).saturating_mul(3)
}

#[derive(Clone, Copy)]
pub struct Layout {
    pub image: Rect,
    pub view: Rect,
    /// Everything that can be scrolled to.
    whole: Rect,
    /// The whole output with its background.
    pub stage: Option<Rect>,
    /// Everything around the picture, without the panel beside it.
    pub canvas: Rect,
    pub timeline: Option<Rect>,
    /// Where the canvas around the picture ends.
    pub bottom: f32,
    /// The crop on screen. A zoomed picture extends beyond it.
    pub crop: Rect,
    pub zoomed: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    /// Nothing in hand. A click selects a mark and a drag moves it.
    Select,
    /// Choosing an area, before there are any tools.
    Crop,
    /// Crop. The whole picture is in view until it is done.
    Shape,
    /// Choose the file type, size and quality.
    Format,
    /// Choose another picture to lay on this one.
    #[cfg(target_os = "macos")]
    Adding,
    /// Place the webcam.
    Camera,
    Mark(Kind),
}

impl Tool {
    /// Whether it stays in hand after a click elsewhere.
    const fn stays(self) -> bool {
        !matches!(self, Self::Select | Self::Crop)
    }
}

#[derive(Clone, Copy)]
enum Gesture {
    Draw,
    /// Cut out what is dragged over.
    Range,
    Move,
    Resize(i8, i8),
    In,
    Out,
    Scrub,
    Scroll {
        grab: f32,
        initial: f32,
    },
    /// Select letters of the label being typed, from this place on.
    Letters(usize),
    /// Push a long page around, from where it was.
    Pan(f32),
    Slide(Slider, Rect),
    /// Start a new mark.
    Fresh(Kind),
    /// Move a mark, or one of its handles.
    Shape {
        index: usize,
        handle: Option<usize>,
        fresh: bool,
    },
    /// Change when something shows: its start, its end or both.
    Time(Part, i8),
    Aim(closeup::Aim),
    /// Move the camera, or resize it by a corner.
    Face(bool),
    /// Select a caption on the picture, or correct it.
    Caption(usize),
}

struct Drag {
    kind: Gesture,
    start: Point,
    /// The same in pixels of the capture.
    source: Point,
    /// Source position under the pointer when the gesture began. The visible
    /// range can move during a drag.
    grabbed: f64,
    before: Edit,
    frame: u64,
    /// The mark as it was when the drag began.
    origin: Option<Markup>,
    /// The close-up as it was then.
    origin_view: Option<Closeup>,
    moved: bool,
    /// The mark was already selected.
    again: bool,
    /// The mark left a copy where it started.
    copied: bool,
}

/// What cropping can take back, along with the steps to undo it.
struct Uncut {
    edit: Edit,
    /// Nothing but the crop and the turn changed since.
    alone: bool,
    shape: Option<(u32, u32)>,
    undo: Vec<Edit>,
    redo: Vec<Edit>,
}

pub struct Editor {
    /// The capture as it was. Its crop is `full` before anyone turned it.
    source: Edit,
    /// Only the editor changes it, so every change can be taken back.
    pub mut(self) edit: Edit,
    pub frame: u64,
    pub fps: u32,
    pub tracks: AudioSources,
    pub tool: Tool,
    /// A long page, shown from side to side. Follows from its size.
    pub mut(self) document: bool,
    pub selected: Option<usize>,
    pub typing: Option<Typing>,
    pub style: Style,
    /// The mark, its color and the steps to undo after the last change from
    /// the colors of the system.
    #[cfg(target_os = "macos")]
    tinted: Option<(Option<usize>, u32, usize)>,
    /// Show close-ups even with a drawing tool in hand.
    pub playing: bool,
    /// Search results need the whole picture.
    pub inspecting: bool,
    /// This is a capture to edit, not an area to choose.
    tools: bool,
    /// Presses in quick succession at the same place, with this one.
    pub clicks: u8,
    /// The panel beside the picture is open.
    pub inspector: bool,
    /// The crop from before it was changed, to go back to with Esc.
    uncut: Option<Uncut>,
    /// Size of the camera pictures, if there are any.
    lens: Option<(u32, u32)>,
    /// The camera before someone hid it.
    hidden: Option<Face>,
    /// The size of the pointer before someone hid it, in percent.
    pointer_size: u16,
    offset: f32,
    /// First visible tick and magnification of the timeline. View state only.
    scroll: f64,
    zoom: f64,
    /// The picture somebody chose for backgrounds, in this capture or before.
    pub wall: Option<Wall>,
    /// What is selected on the timeline, unless it is a mark.
    part: Option<Part>,
    /// When a part was added, so a double click doesn't let go of it.
    made: Option<std::time::Instant>,
    /// How far the rows of the timeline are scrolled.
    rows_at: f32,
    /// Start over at the end.
    pub looping: bool,
    /// How it was when it opened, with the edits from before.
    opened: Edit,
    undo: Vec<Edit>,
    redo: Vec<Edit>,
    drag: Option<Drag>,
    /// The crop keeps this width and height in proportion.
    shape: Option<(u32, u32)>,
}

impl Editor {
    pub fn new(source: Edit, fps: u32, tracks: AudioSources) -> Self {
        Self {
            source: source.clone(),
            opened: source.clone(),
            edit: source,
            tool: Tool::Crop,
            document: false,
            selected: None,
            typing: None,
            style: Style::default(),
            #[cfg(target_os = "macos")]
            tinted: None,
            playing: false,
            inspecting: false,
            tools: false,
            clicks: 1,
            inspector: false,
            uncut: None,
            lens: None,
            hidden: None,
            pointer_size: 100,
            offset: 0.,
            scroll: 0.,
            zoom: 1.,
            wall: None,
            part: None,
            made: None,
            rows_at: 0.,
            looping: false,
            frame: 0,
            fps,
            tracks,
            undo: vec![],
            redo: vec![],
            drag: None,
            shape: None,
        }
    }

    /// The whole picture, the way it is turned now.
    pub fn full(&self) -> Area {
        self.edit.full(self.source.crop)
    }

    /// Where the recording ends.
    pub fn end_of_source(&self) -> u64 {
        self.source.until
    }

    /// The whole picture is on screen, with a frame around what stays.
    pub fn framing(&self) -> bool {
        !self.tools || self.tool == Tool::Shape || self.cropping()
    }

    /// How large the window has to be to show the capture as large as it was
    /// on the screen, with so many pixels in a point.
    pub fn comfortable(&self, density: f32) -> Point {
        let crop = self.edit.crop;
        let place = self.edit.backdrop.map(|b| b.place(crop));
        let (w, h) = place.map_or((crop.w, crop.h), |p| (p.w, p.h));
        let side = if self.inspector { SIDE } else { 0. };
        let deck = if self.fps > 0 { self.deck() } else { 0. };
        (
            w as f32 / density + 2. * BESIDE + side,
            h as f32 / density + TOP + ABOVE + 2. * BELOW + deck,
        )
    }

    pub fn layout(&self, (w, h): Point) -> Layout {
        let size = self.full();
        // A recording has its timeline below, an area what to do with it.
        let bottom = h - match (self.fps > 0, self.tools) {
            (true, _) => self.deck(),
            (_, true) => 0.,
            _ => 64.,
        };
        let timeline = (self.fps > 0).then(|| Self::strip(w, bottom));
        let right = if self.inspector { w - SIDE } else { w };
        let canvas = rect(0., TOP, right, bottom - TOP);
        // The options of a tool float over the top of it.
        let (above, below) = if self.tools {
            (ABOVE, BELOW)
        } else {
            (22., 22.)
        };
        let mut available = rect(
            BESIDE,
            TOP + above,
            right - 2. * BESIDE,
            (bottom - TOP - above - below).max(1.),
        );
        // The picture stays put while its crop changes, even though that
        // changes the background around it.
        let held = self.drag.as_ref().filter(|_| !self.sliding());
        let edit = held.map_or(&self.edit, |d| &d.before);
        let framing = self.framing();
        let backdrop = edit.backdrop.filter(|_| self.tools && !framing);
        let place = backdrop.map(|b| b.place(edit.crop));
        let shown = if framing { size } else { edit.crop };
        let (w, h) = place.map_or((shown.w, shown.h), |p| (p.w, p.h));
        if self.tools {
            // Small ones don't turn into large blocks of pixels, and a gap
            // that is left lies more below than above.
            let scale = (available.w / w as f32).min(available.h / h as f32);
            let free = available.h - h as f32 * scale.min(LARGEST);
            if scale > LARGEST {
                let (wide, tall) = (w as f32 * LARGEST, h as f32 * LARGEST);
                available = rect(
                    available.mid().0 - wide / 2.,
                    available.y + (free / 2. - 12.).max(0.),
                    wide,
                    tall,
                );
            } else if free > 24. {
                available.h -= BELOW;
            }
        }
        let mut whole = available.fit(w, h);
        if self.document {
            // Keep text readable and a visible slice within the GPU limit.
            let wide = w as f32 * available.h > 2. * h as f32 * available.w;
            let scale = (available.w / w as f32).min(1.).max(available.h / 8192.);
            if wide {
                let scale = (available.h / h as f32).min(1.).max(available.w / 8192.);
                let (width, height) = (w as f32 * scale, h as f32 * scale);
                if width > available.w {
                    whole = rect(
                        available.x - (width - available.w) * self.offset,
                        available.mid().1 - height * 0.5,
                        width,
                        height,
                    );
                }
            } else if h as f32 * scale > available.h {
                let width = w as f32 * scale;
                let height = h as f32 * scale;
                whole = rect(
                    available.mid().0 - width * 0.5,
                    available.y - (height - available.h) * self.offset,
                    width,
                    height,
                );
            }
        }
        let mut view = if whole.h > available.h {
            rect(whole.x, available.y, whole.w, available.h)
        } else if whole.w > available.w {
            rect(available.x, whole.y, available.w, whole.h)
        } else {
            whole
        };
        let mut image = whole;
        if !framing {
            let scale = whole.w / w as f32;
            let at =
                |outer: f32, inner: u32, crop: u32| outer + (inner as f32 - crop as f32) * scale;
            let picture = place.map_or(Area::full(shown.w, shown.h), |p| p.picture);
            image = rect(
                at(whole.x, picture.x, edit.crop.x),
                at(whole.y, picture.y, edit.crop.y),
                size.w as f32 * scale,
                size.h as f32 * scale,
            );
        }
        if self.tools && !self.document {
            // A mark can reach a little beyond the picture.
            view = canvas;
        }
        let crop = self.selection(image);
        let zoomed = self.zoomed();
        if let Some([x, y, w, h]) = zoomed {
            // Enlarge the picture until the view fills the crop.
            let (sx, sy) = (crop.w / w as f32, crop.h / h as f32);
            image = rect(
                crop.x - x as f32 * sx,
                crop.y - y as f32 * sy,
                size.w as f32 * sx,
                size.h as f32 * sy,
            );
        }
        Layout {
            image,
            view,
            whole,
            stage: place.map(|_| whole),
            canvas,
            timeline,
            bottom,
            crop,
            zoomed: zoomed.is_some(),
        }
    }

    /// How far a long page can move, and whether it moves sideways.
    fn travel(layout: Layout) -> (f32, bool) {
        let whole = layout.whole;
        let (x, y) = (whole.w - layout.view.w, whole.h - layout.view.h);
        if x > y { (x, true) } else { (y, false) }
    }

    pub fn scroll_thumb(&self, layout: Layout) -> Option<Rect> {
        let (travel, sideways) = Self::travel(layout);
        if !self.document || travel <= 0. || self.cropping() {
            return None;
        }
        let view = layout.view;
        let room = if sideways { view.w } else { view.h };
        let length = (room * room / (room + travel)).max(24.);
        let start = self.offset * (room - length);
        Some(if sideways {
            rect(view.x + start, view.bottom() + 9., length, 5.)
        } else {
            rect(view.right() + 12., view.y + start, 5., length)
        })
    }

    /// The same distance along the page, whichever way it runs.
    pub fn along(layout: Layout, (x, y): (f32, f32)) -> f32 {
        if Self::travel(layout).1 { x } else { y }
    }

    pub fn scroll(&mut self, layout: Layout, points: f32) {
        let (travel, _) = Self::travel(layout);
        if travel > 0. && !self.dragging() {
            self.offset = (self.offset + points / travel).clamp(0., 1.);
        }
    }

    /// The crop is changing, so the full picture has to be visible.
    pub fn cropping(&self) -> bool {
        matches!(
            self.drag,
            Some(Drag {
                kind: Gesture::Draw | Gesture::Move | Gesture::Resize(..),
                ..
            })
        )
    }

    pub fn selection(&self, image: Rect) -> Rect {
        self.image_rect(image, self.edit.crop)
    }

    pub fn image_rect(&self, image: Rect, area: Area) -> Rect {
        let sx = image.w / self.full().w as f32;
        let sy = image.h / self.full().h as f32;
        rect(
            image.x + area.x as f32 * sx,
            image.y + area.y as f32 * sy,
            area.w as f32 * sx,
            area.h as f32 * sy,
        )
    }

    /// Can lie outside the bar while the timeline is magnified.
    pub fn time_x(&self, bar: Rect, n: u64) -> f32 {
        bar.x + bar.w * ((n as f64 - self.scroll) / self.visible()) as f32
    }

    fn time_at(&self, bar: Rect, x: f32) -> f64 {
        self.scroll + f64::from((x - bar.x) / bar.w) * self.visible()
    }

    fn visible(&self) -> f64 {
        self.source.until as f64 / self.zoom
    }

    /// Visible source ticks. The end is exclusive.
    pub fn window(&self) -> (f64, f64) {
        (self.scroll, self.scroll + self.visible())
    }

    pub fn magnified(&self) -> bool {
        self.zoom > 1.
    }

    fn scroll_to(&mut self, start: f64) {
        self.scroll = start.clamp(0., self.source.until as f64 - self.visible());
    }

    pub fn pan(&mut self, bar: Rect, points: f32) {
        if !self.dragging() {
            self.scroll_to(self.scroll + f64::from(points / bar.w) * self.visible());
        }
    }

    /// Bring the playhead back into view. Playback turns a whole page so the
    /// filmstrip stays still between turns.
    pub fn follow(&mut self, page: bool) {
        let (start, end) = self.window();
        let at = self.frame as f64;
        if at < start || (page && at + 1. > end) {
            self.scroll_to(at);
        } else if at + 1. > end {
            self.scroll_to(at + 1. - self.visible());
        }
    }

    fn hit(&self, p: Point, layout: Layout) -> Option<Gesture> {
        if let Some(aim) = self.hit_closeup(p, layout) {
            return Some(Gesture::Aim(aim));
        }
        if let Some(touch) = layout.timeline.and_then(|bar| self.touch(p, bar)) {
            return Some(touch);
        }
        if let Some(thumb) = self.scroll_thumb(layout)
            && let view = layout.view
            && let sideways = Self::travel(layout).1
            && let rail = (if sideways {
                rect(view.x, thumb.y - 4., view.w, thumb.h + 8.)
            } else {
                rect(thumb.x - 4., view.y, thumb.w + 8., view.h)
            })
            && rail.contains(p)
        {
            let at = Self::along(layout, (p.0 - thumb.x, p.1 - thumb.y));
            let length = Self::along(layout, (thumb.w, thumb.h));
            let grab = if (0. ..=length).contains(&at) {
                at
            } else {
                length / 2.
            };
            return Some(Gesture::Scroll {
                grab,
                initial: self.offset,
            });
        }
        if self.document && !layout.view.inset(-8.).contains(p) {
            return None;
        }
        if let Some((index, _)) = self.hit_caption(p, layout) {
            return Some(Gesture::Caption(index));
        }
        if let Some(face) = self.hit_face(p, layout) {
            return Some(face);
        }
        // The crop and the marks are partly out of view.
        if layout.zoomed {
            return None;
        }
        if let Some(handle) = self.hit_handle(p, layout) {
            return Some(handle);
        }
        let framing = self.tool == Tool::Shape;
        if let Tool::Mark(kind) = self.tool {
            return self
                .hit_body(p, layout)
                .or_else(|| layout.image.contains(p).then_some(Gesture::Fresh(kind)));
        }
        if !self.framing() {
            let pan = self
                .scroll_thumb(layout)
                .filter(|_| self.tool == Tool::Select);
            return self
                .hit_body(p, layout)
                .or_else(|| pan.map(|_| Gesture::Pan(self.offset)));
        }
        let r = self.selection(layout.image);
        if r.inset(-8.).contains(p) {
            let edge = |v: f32, a: f32, b: f32| {
                if (v - a).abs().min((v - b).abs()) > 8. {
                    0
                } else if v < (a + b) / 2. {
                    -1
                } else {
                    1
                }
            };
            let x = edge(p.0, r.x, r.right());
            let y = edge(p.1, r.y, r.bottom());
            if (x, y) != (0, 0) {
                return Some(Gesture::Resize(x, y));
            }
        }
        if let Some(body) = self.hit_body(p, layout).filter(|_| !framing) {
            return Some(body);
        }
        if r.contains(p) && self.edit.crop != self.full() {
            return Some(Gesture::Move);
        }
        layout.image.contains(p).then_some(Gesture::Draw)
    }

    pub fn cursor(&self, p: Point, layout: Layout) -> CursorIcon {
        use CursorIcon::*;
        if self
            .typed()
            .is_some_and(|m| m.hit(self.to_source(layout.image, p), 0.))
        {
            return Text;
        }
        match self
            .drag
            .as_ref()
            .map(|d| d.kind)
            .or_else(|| self.hit(p, layout))
        {
            Some(Gesture::Fresh(Kind::Text)) => Text,
            Some(Gesture::Shape { handle: None, .. }) if self.tool == Tool::Mark(Kind::Text) => {
                Text
            }
            Some(Gesture::Shape { handle: None, .. }) => Move,
            Some(Gesture::Shape { .. } | Gesture::Fresh(_)) => Crosshair,
            Some(Gesture::Time(_, 0)) if self.dragging() => Grabbing,
            Some(Gesture::Time(_, 0)) => Grab,
            Some(Gesture::Time(..) | Gesture::Scrub) => EwResize,
            Some(Gesture::Caption(_)) if self.part == self.under(p, layout) => Text,
            Some(Gesture::Caption(_)) => Pointer,
            Some(Gesture::Aim(Aim::Corner) | Gesture::Face(true)) => Crosshair,
            Some(Gesture::Aim(Aim::Center) | Gesture::Face(false)) => Move,
            Some(Gesture::Draw | Gesture::Range) => Crosshair,
            Some(Gesture::Move) => Move,
            Some(Gesture::In | Gesture::Out | Gesture::Resize(_, 0)) => EwResize,
            Some(Gesture::Resize(0, _)) => NsResize,
            Some(Gesture::Resize(x, y)) if x == y => NwseResize,
            Some(Gesture::Resize(..)) => NeswResize,
            Some(Gesture::Letters(_)) => Text,
            Some(Gesture::Pan(_)) if self.dragging() => Grabbing,
            Some(Gesture::Pan(_)) => Grab,
            Some(Gesture::Slide(..) | Gesture::Scroll { .. }) => Pointer,
            None => Default,
        }
    }
    pub fn dragging_timeline(&self) -> bool {
        self.drag.as_ref().is_some_and(|d| {
            matches!(
                d.kind,
                Gesture::In | Gesture::Out | Gesture::Scrub | Gesture::Range | Gesture::Time(..)
            )
        })
    }

    /// A slider's knob is held.
    pub fn sliding(&self) -> bool {
        matches!(
            &self.drag,
            Some(Drag {
                kind: Gesture::Slide(..),
                ..
            })
        )
    }

    pub fn mute(&mut self, track: AudioTrack) {
        self.finish_typing();
        let before = self.edit.clone();
        let level = self.edit.audio.level_mut(track);
        level.muted = !level.muted;
        self.remember(before);
    }

    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }
    /// `alternate` is Shift: a range on the timeline or a regular shape.
    pub fn begin(&mut self, p: Point, layout: Layout, alternate: bool) {
        if self.click_text(p, layout) {
            return;
        }
        let typed = self.finish_typing();
        #[cfg(target_os = "macos")]
        let open = matches!(self.tool, Tool::Format | Tool::Adding);
        #[cfg(not(target_os = "macos"))]
        let open = self.tool == Tool::Format;
        if open {
            self.clear_tools();
            return;
        }
        if self.tool == Tool::Camera && self.hit_face(p, layout).is_none() {
            self.clear_tools();
        }
        let Some(mut kind) = self.hit(p, layout) else {
            // Next to everything lets go of what was selected.
            if layout.canvas.contains(p) {
                self.selected = None;
                self.part = None;
            }
            return;
        };
        if alternate && layout.timeline.is_some_and(|bar| bar.contains(p)) {
            kind = Gesture::Range;
        }
        let before = self.edit.clone();
        let frame = self.frame;
        if let Gesture::Aim(aim) = kind {
            self.begin_closeup(aim, p, layout);
        }
        let mut again = false;
        let mut origin = None;
        match kind {
            // The click only finished the previous label.
            Gesture::Fresh(Kind::Text) if typed => {
                self.selected = None;
                return;
            }
            Gesture::Fresh(kind) => {
                self.begin_mark(kind, p, layout);
                return;
            }
            Gesture::Shape { index, .. } => {
                again = self.selected == Some(index);
                self.selected = Some(index);
                self.part = None;
                origin = self.edit.marks().get(index).cloned();
            }
            Gesture::Caption(index) => {
                self.click_caption(index, p, layout);
                return;
            }
            Gesture::Time(part, _) => {
                if self.picked() != Some(part) {
                    self.pick(part);
                }
            }
            Gesture::Pan(_) => self.selected = None,
            Gesture::Range | Gesture::Scroll { .. } | Gesture::Aim(_) => {}
            Gesture::Face(_) => {
                self.clear_tools();
                self.tool = Tool::Camera;
            }
            Gesture::Draw | Gesture::Move | Gesture::Resize(..) if self.tool == Tool::Shape => {}
            Gesture::Scrub | Gesture::In | Gesture::Out => self.part = None,
            _ if self.tools => {}
            _ => self.clear_tools(),
        }
        self.drag = Some(Drag {
            kind,
            start: p,
            source: self.to_source(layout.image, p),
            grabbed: layout.timeline.map_or(0., |bar| self.time_at(bar, p.0)),
            before,
            frame,
            origin,
            origin_view: self.origin_view(kind),
            moved: false,
            again,
            copied: false,
        });
        if matches!(
            kind,
            Gesture::Scrub | Gesture::Range | Gesture::Scroll { .. }
        ) {
            self.update(p, layout, false, false);
        }
    }

    #[cfg(not(windows))]
    pub fn begin_scroll(&mut self, p: Point, layout: Layout) -> bool {
        if !matches!(self.hit(p, layout), Some(Gesture::Scroll { .. })) {
            return false;
        }
        self.begin(p, layout, false);
        true
    }

    /// `regular` keeps a shape and `center` the middle, where that applies.
    pub fn update(&mut self, p: Point, layout: Layout, regular: bool, center: bool) {
        let Some(d) = &self.drag else { return };
        if matches!(d.kind, Gesture::Shape { .. }) {
            self.reshape(p, layout, regular);
            if center {
                self.leave_copy();
            }
            return;
        }
        if let Gesture::Aim(aim) = d.kind {
            self.aim(aim, p, layout);
            return;
        }
        if let Gesture::Face(corner) = d.kind {
            let (before, start) = (d.before.clone(), d.start);
            self.drag_face(&before, start, p, layout, corner);
            return;
        }
        if let Gesture::Scroll { grab, .. } = d.kind {
            if let Some(thumb) = self.scroll_thumb(layout) {
                let view = layout.view;
                let room = Self::along(layout, (view.w - thumb.w, view.h - thumb.h));
                let at = Self::along(layout, (p.0 - view.x, p.1 - view.y));
                self.offset = ((at - grab) / room).clamp(0., 1.);
            }
            return;
        }
        if let Gesture::Letters(from) = d.kind {
            self.select_text(from, p, layout);
            return;
        }
        if let Gesture::Pan(from) = d.kind {
            let by = Self::along(layout, (d.start.0 - p.0, d.start.1 - p.1));
            self.offset = (from + by / Self::travel(layout).0.max(1.)).clamp(0., 1.);
            return;
        }
        if let Gesture::Slide(slider, rail) = d.kind {
            self.slide(slider, rail, p);
            return;
        }
        let image = layout.image;
        let p = if self.document {
            let view = layout.view;
            (
                p.0.clamp(view.x - 8., view.right() + 8.),
                p.1.clamp(view.y, view.bottom()),
            )
        } else {
            p
        };
        let source = self.full();
        let sx = source.w as f32 / image.w;
        let sy = source.h as f32 / image.h;
        let dx = ((p.0 - d.start.0) * sx).round() as i32;
        let dy = ((p.1 - d.start.1) * sy).round() as i32;
        let old = d.before.crop;
        let mut area = old;
        match d.kind {
            Gesture::Draw => {
                let coord = |p: Point| ((p.0 - image.x) * sx, (p.1 - image.y) * sy);
                let ends = (coord(d.start), coord(p));
                area = self.reframe(old, None, ends, regular, center);
                if area.w < 2 || area.h < 2 {
                    return;
                }
            }
            Gesture::Move => area = shift(old, source, dx, dy),
            Gesture::Resize(x, y) => {
                // Follow the pointer from where it took hold.
                let side = |edge: i8, at: u32, len: u32, by: i32| {
                    let at = if edge < 0 { at } else { at + len };
                    at as f32 + by as f32
                };
                let to = (side(x, old.x, old.w, dx), side(y, old.y, old.h, dy));
                area = self.reframe(old, Some((x, y)), (to, to), regular, center);
            }
            kind => {
                let Some(bar) = layout.timeline else {
                    return;
                };
                let n = (self.time_at(bar, p.0) - d.grabbed).round() as i64;
                match kind {
                    Gesture::Time(part, edge) => {
                        self.drag_time(part, edge, n);
                        return;
                    }
                    Gesture::In => {
                        self.edit.from = d
                            .before
                            .from
                            .saturating_add_signed(n)
                            .min(self.edit.until - 1);
                        self.frame = self.edit.from;
                    }
                    Gesture::Out => {
                        self.edit.until = d
                            .before
                            .until
                            .saturating_add_signed(n)
                            .clamp(self.edit.from + 1, self.source.until);
                        self.frame = self.edit.until - 1;
                    }
                    _ => {
                        let frame_at =
                            |at: f64| (at as u64).clamp(self.edit.from, self.edit.until - 1);
                        self.frame = frame_at(self.time_at(bar, p.0));
                        if matches!(kind, Gesture::Range) {
                            let start = frame_at(d.grabbed);
                            let range = start.min(self.frame)..start.max(self.frame) + 1;
                            let before = d.before.clone();
                            self.cut_range(before, range);
                            self.snap();
                            return;
                        }
                    }
                }
            }
        }
        self.edit.crop = area;
        if self.edit.length() == Position::START {
            self.edit = d.before.clone();
            self.frame = d.frame;
        }
        self.snap();
    }

    pub fn clear_tools(&mut self) {
        self.uncut = None;
        self.tool = if self.tools { Tool::Select } else { Tool::Crop };
        self.part = None;
        self.selected = None;
    }

    /// Drop the selection and keep a drawing tool or open options.
    fn rest(&mut self) {
        let (tool, uncut) = (self.tool, self.uncut.take());
        self.clear_tools();
        if tool.stays() {
            (self.tool, self.uncut) = (tool, uncut);
        }
    }

    pub fn step(&mut self, delta: i64) {
        self.advance(delta);
        self.follow(false);
    }

    fn advance(&mut self, delta: i64) {
        let last = self.edit.length().moved(-1);
        let before = self.frame;
        let mut at = self.edit.position(before).moved(delta).min(last);
        self.frame = self.edit.source_frame(at).unwrap_or(self.edit.from);
        // Slow parts show the same picture more than once.
        while delta > 0 && self.frame == before && at < last {
            at = at.moved(1);
            self.frame = self.edit.source_frame(at).unwrap_or(before);
        }
    }

    fn snap(&mut self) {
        let before = self.frame;
        self.advance(0);
        // Cropping must not move a timeline the user has scrolled.
        if self.frame != before || self.dragging_timeline() {
            self.follow(false);
        }
    }

    pub fn end(&mut self, cancel: bool) {
        if let Some(d) = self.drag.take() {
            if let Gesture::Letters(_) = d.kind {
                return;
            }
            if let Gesture::Scroll { initial, .. } | Gesture::Pan(initial) = d.kind {
                if cancel {
                    self.offset = initial;
                }
                return;
            }
            if cancel {
                self.edit = d.before;
                self.rest();
                if !matches!(d.kind, Gesture::Slide(..)) {
                    self.frame = d.frame;
                }
            } else if matches!(d.kind, Gesture::Shape { .. }) {
                self.end_shape(d);
            } else {
                self.remember(d.before);
            }
        }
    }
    #[cfg(not(windows))]
    pub fn cover_selected(
        &mut self,
        masks: impl Iterator<Item = Area>,
        kind: Kind,
    ) -> anyhow::Result<()> {
        self.finish_typing();
        let mut next = self.edit.clone();
        next.cover_many(masks, kind, self.unit() * 1.5)?;
        let known = self.edit.marks().len();
        let mut marks = next.marks().to_vec();
        for index in known..marks.len() {
            snipbara_engine::markup::tie::tie(&mut marks, index, self.frame);
        }
        next.set_marks(marks);
        let before = std::mem::replace(&mut self.edit, next);
        self.remember(before);
        Ok(())
    }

    /// Draw a box around everything that is different from an earlier picture.
    #[cfg(not(windows))]
    pub fn outline(&mut self, before: &snipbara_engine::media::Before) {
        self.finish_typing();
        let (color, size) = self.outlines();
        let mut marks = self.edit.marks().to_vec();
        let new = before.outlines(self.edit.crop, color, size);
        marks.extend(new.into_iter().filter(|m| !self.edit.marks().contains(m)));
        let old = self.edit.clone();
        self.edit.set_marks(marks);
        self.remember(old);
    }

    fn remember(&mut self, before: Edit) {
        if self.edit != before {
            if let Some(was) = &mut self.uncut {
                was.alone &= self.edit.crop != before.crop || self.edit.turn() != before.turn();
            }
            self.undo.push(before);
            self.redo.clear();
        }
    }
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    pub fn undo(&mut self, redo: bool) {
        self.finish_typing();
        let turn = self.edit.turn();
        let (from, to) = if redo {
            (&mut self.redo, &mut self.undo)
        } else {
            (&mut self.undo, &mut self.redo)
        };
        if let Some(edit) = from.pop() {
            to.push(self.edit.clone());
            self.edit = edit;
        }
        if let Some(was) = &mut self.uncut {
            was.alone &= self.undo.len() >= was.undo.len();
        }
        self.rest();
        self.snap();
        if self.edit.turn() != turn {
            self.lie();
        }
    }
    /// Continue an earlier edit. Undo leads back to the original.
    pub fn resume(&mut self, edit: Edit) {
        let source = std::mem::replace(&mut self.edit, edit);
        self.remember(source);
        self.opened = self.edit.clone();
        self.frame = self.edit.first();
        self.lie();
    }

    /// Someone only had a look: it is as it was when it opened, and there is
    /// nothing to redo.
    pub fn untouched(&self) -> bool {
        self.redo.is_empty() && self.edit == self.opened
    }

    /// Move one end of the clip by a number of frames.
    pub fn trim(&mut self, start: bool, by: i64) {
        self.finish_typing();
        self.clear_tools();
        let old = self.edit.clone();
        if start {
            let from = old.from.saturating_add_signed(by);
            self.edit.from = from.min(old.until - 1);
        } else {
            let until = old.until.saturating_add_signed(by);
            self.edit.until = until.clamp(old.from + 1, self.source.until);
        }
        if self.edit.length() == Position::START {
            // Everything left was cut out before.
            self.edit = old;
            return;
        }
        self.frame = if start {
            self.edit.from
        } else {
            self.edit.until - 1
        };
        self.remember(old);
        self.snap();
    }
    pub fn mark(&mut self, start: bool) {
        self.finish_typing();
        self.clear_tools();
        let old = self.edit.clone();
        if start {
            self.edit.from = self.frame;
        } else {
            self.edit.until = self.frame + 1;
        }
        self.remember(old);
    }
    /// Move what is selected, or change its size. While cropping that is the
    /// crop. Returns false if there is nothing to move.
    pub fn nudge(&mut self, dx: i32, dy: i32, size: bool) -> bool {
        self.finish_typing();
        if self.nudge_mark(dx, dy, size) {
            return true;
        }
        if !self.framing() {
            return false;
        }
        let old = self.edit.clone();
        self.edit.crop = if size {
            let c = old.crop;
            let to = (
                (c.x + c.w).saturating_add_signed(dx) as f32,
                (c.y + c.h).saturating_add_signed(dy) as f32,
            );
            let side = (i8::from(dx != 0), i8::from(dy != 0));
            self.reframe(c, Some(side), (to, to), false, false)
        } else {
            shift(old.crop, self.full(), dx, dy)
        };
        self.remember(old);
        true
    }
}

fn shift(mut area: Area, source: Area, dx: i32, dy: i32) -> Area {
    area.x = area.x.saturating_add_signed(dx).min(source.w - area.w);
    area.y = area.y.saturating_add_signed(dy).min(source.h - area.h);
    area
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_look_leaves_it_untouched() {
        let area = Area {
            x: 0,
            y: 0,
            w: 40,
            h: 30,
        };
        let source = Edit::new(area, 100);
        let mut ed = Editor::new(source.clone(), 30, AudioSources::default());
        assert!(ed.untouched());
        // The edits from before are not a change of today.
        let mut before = source;
        before.from = 10;
        ed.resume(before);
        assert!(ed.untouched());
        ed.trim(false, -5);
        assert!(!ed.untouched());
        // There is something to redo, which closing would lose.
        ed.undo(false);
        assert!(!ed.untouched());
    }
}
