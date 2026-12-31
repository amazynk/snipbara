//! Surfaces that float over every app, without a place in the taskbar. KDE and
//! most other desktops have the layer shell for that, GNOME doesn't. Only the
//! choice on the screen, the strip and a menu take the keyboard. A file can be
//! dragged from here into any app.
use super::letters::Letters;
use crate::{
    capture::Frame,
    draw::{Rect, rect},
    editor::Point,
    jobs,
    media::Wake,
    note,
    parcel::{Outcome, Parcel},
    pile::Side,
};
use anyhow::{Context, Result};
use raw_window_handle::{
    RawDisplayHandle, RawWindowHandle, WaylandDisplayHandle, WaylandWindowHandle,
};
use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState, Region},
    delegate_compositor, delegate_layer, delegate_output, delegate_pointer, delegate_registry,
    delegate_seat, delegate_shm, delegate_xdg_popup, delegate_xdg_shell,
    output::{OutputHandler, OutputState},
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::{
        Capability, SeatHandler, SeatState,
        pointer::{
            CursorIcon, PointerEvent, PointerEventKind, PointerHandler, ThemeSpec, ThemedPointer,
        },
    },
    shell::{
        WaylandSurface,
        wlr_layer::*,
        xdg::{
            XdgPositioner, XdgShell,
            popup::{Popup, PopupConfigure, PopupHandler},
            window::{Window, WindowConfigure, WindowHandler},
        },
    },
    shm::{Shm, ShmHandler, slot::SlotPool},
};
use snipbara_engine::errors::Note;
use std::{
    cell::RefCell, collections::HashMap, io::Write, os::fd::OwnedFd, ptr::NonNull, rc::Rc,
    sync::Arc,
};
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum,
    backend::ObjectId,
    delegate_noop, event_created_child,
    globals::registry_queue_init,
    protocol::{
        wl_data_device::{self, WlDataDevice},
        wl_data_device_manager::{DndAction, WlDataDeviceManager},
        wl_data_offer::WlDataOffer,
        wl_data_source::{self, WlDataSource},
        wl_keyboard::{self, WlKeyboard},
        wl_output, wl_pointer, wl_seat, wl_shm, wl_surface,
    },
};
use wayland_protocols::ext::background_effect::v1::client::{
    ext_background_effect_manager_v1::{self, Capability as Can, ExtBackgroundEffectManagerV1},
    ext_background_effect_surface_v1::ExtBackgroundEffectSurfaceV1,
};
use wayland_protocols::wp::{
    fractional_scale::v1::client::{
        wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1,
        wp_fractional_scale_v1::{self, WpFractionalScaleV1},
    },
    pointer_warp::v1::client::wp_pointer_warp_v1::WpPointerWarpV1,
    viewporter::client::{wp_viewport::WpViewport, wp_viewporter::WpViewporter},
};
use wayland_protocols::xdg::shell::client::xdg_positioner::{
    Anchor as Corner, ConstraintAdjustment, Gravity,
};
use winit::keyboard::ModifiersState;

/// Some desktops have rules for surfaces with a certain name.
/// KWin takes the name for the kind of a surface. Nothing of this kind zooms
/// in and out like a window does.
const NAME: &str = "utility";

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Felt {
    /// It can be drawn now, or has to be at another scale.
    Draw,
    /// The next picture of something that moves is due.
    Next,
    At(Point),
    Left,
    Pressed(bool),
    /// The other button, for a menu.
    Asked,
    /// Further down or to the right.
    Turned(Turn),
    /// It has the keyboard now, or something else does.
    Keyed(bool),
    Key(Stroke),
    /// This key is up again.
    Up(u32),
    Held(Held),
    /// The desktop has taken it away.
    Closed,
}

/// What a menu opens from.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Beside {
    /// A button. The menu goes up from it and ends where it ends.
    Part(Rect),
    /// The other button of the mouse, pressed here. Like in every app, the
    /// menu begins there.
    Pointer((f32, f32)),
}

/// How far someone scrolls.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Turn {
    /// Notches of a wheel.
    Wheel(f32),
    /// Fingers, in points.
    Slide(f32),
}

/// A key, by its number on every keyboard, and what it writes on this one.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Stroke {
    pub key: u32,
    pub letter: Option<char>,
    pub held: Held,
}

impl Stroke {
    /// It would add a letter to a text.
    pub fn writes(self) -> bool {
        let held = self.held.state();
        self.letter
            .is_some_and(|c| !c.is_control() && !c.is_whitespace())
            && !held.control_key()
            && !held.alt_key()
    }
}

/// Keys that change what others do.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Held {
    shift: bool,
    control: bool,
    alt: bool,
}

impl Held {
    #[cfg(test)]
    pub const fn with(shift: bool, control: bool) -> Self {
        Self {
            shift,
            control,
            alt: false,
        }
    }

    pub fn state(self) -> ModifiersState {
        let mut state = ModifiersState::empty();
        state.set(ModifiersState::SHIFT, self.shift);
        state.set(ModifiersState::CONTROL, self.control);
        state.set(ModifiersState::ALT, self.alt);
        state
    }
}

/// The ones that a menu answers to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Key {
    Away,
    Up,
    Down,
    Go,
}

impl Held {
    /// Only the one for shortcuts.
    pub const fn command(self) -> bool {
        self.control && !self.shift && !self.alt
    }

    pub const fn none(self) -> bool {
        !self.control && !self.shift && !self.alt
    }
}

impl Stroke {
    pub const fn menu(self) -> Option<Key> {
        Some(match self.key {
            1 => Key::Away,
            103 => Key::Up,
            108 => Key::Down,
            28 | 57 | 96 => Key::Go,
            _ => return None,
        })
    }
}

/// The way to the desktop. One for all of them.
pub struct Floats {
    queue: EventQueue<Hall>,
    hall: Hall,
    conn: Connection,
    /// Nobody asks for what happened to these any more.
    gone: Rc<RefCell<Vec<ObjectId>>>,
}

struct Hall {
    registry: RegistryState,
    seats: SeatState,
    outputs: OutputState,
    compositor: CompositorState,
    shell: LayerShell,
    shm: Shm,
    pointer: Option<ThemedPointer>,
    /// What the pointer is on, and the number the desktop gave that.
    under: Option<(wl_surface::WlSurface, u32)>,
    warp: Option<WpPointerWarpV1>,
    /// For screens at 125 or 150 percent.
    finer: Option<(WpFractionalScaleManagerV1, WpViewporter)>,
    felt: Vec<(ObjectId, Felt)>,
    known: HashMap<ObjectId, Known>,
    /// The last press, which menus and drags have to come from.
    press: Option<(wl_seat::WlSeat, u32)>,
    menus: Option<XdgShell>,
    keyboard: Option<WlKeyboard>,
    frost: Option<ExtBackgroundEffectManagerV1>,
    /// Someone can turn it off at any time.
    blurs: bool,
    letters: Option<Letters>,
    held: Held,
    /// What has it.
    keyed: Option<wl_surface::WlSurface>,
    drags: Option<(WlDataDeviceManager, WlDataDevice)>,
    journey: Option<Journey>,
    wake: Wake,
}

/// What the desktop said about one of them.
#[derive(Clone, Copy)]
struct Known {
    /// How many pixels a point has.
    scale: f32,
    shown: bool,
    size: Option<(u32, u32)>,
}

/// A file under the pointer, on its way to another app.
struct Journey {
    source: WlDataSource,
    picture: Option<wl_surface::WlSurface>,
    /// The picture is in there.
    _pool: Option<SlotPool>,
    outcome: Option<Outcome>,
}

impl Drop for Journey {
    fn drop(&mut self) {
        self.source.destroy();
        self.picture.iter().for_each(wl_surface::WlSurface::destroy);
    }
}

/// How the desktop holds it. It goes before its surface does.
enum Hold {
    Layer(LayerSurface),
    /// Never read, but it closes the menu.
    #[expect(dead_code, reason = "It closes when this goes")]
    Menu(Popup),
}

pub struct Float {
    /// Nothing only while it goes.
    hold: Option<Hold>,
    surface: wl_surface::WlSurface,
    finer: Option<(WpFractionalScaleV1, WpViewport)>,
    frost: Option<ExtBackgroundEffectSurfaceV1>,
    conn: Connection,
    gone: Rc<RefCell<Vec<ObjectId>>>,
    /// Where it is among all screens. The height of one along an edge is
    /// known later, see `Floats::size`.
    pub at: Rect,
    /// How far it is above the edge, if it was opened low.
    pub rise: f32,
}

impl Floats {
    /// Nothing if this desktop has no such thing.
    pub fn new(wake: Wake) -> Result<Option<Self>> {
        let conn = Connection::connect_to_env()?;
        let (globals, mut queue) = registry_queue_init(&conn)?;
        let to = queue.handle();
        let Some(shell) = LayerShell::bind(&globals, &to).or_note("Nothing floats here") else {
            return Ok(None);
        };
        let finer = globals.bind(&to, 1..=1, ()).ok();
        let finer = finer.zip(globals.bind(&to, 1..=1, ()).ok());
        let mut hall = Hall {
            registry: RegistryState::new(&globals),
            seats: SeatState::new(&globals, &to),
            outputs: OutputState::new(&globals, &to),
            compositor: CompositorState::bind(&globals, &to)?,
            shell,
            shm: Shm::bind(&globals, &to)?,
            pointer: None,
            under: None,
            warp: globals
                .bind(&to, 1..=1, ())
                .or_note("Keys don't move the pointer"),
            finer,
            felt: vec![],
            known: HashMap::new(),
            press: None,
            menus: XdgShell::bind(&globals, &to).or_note("No menus"),
            keyboard: None,
            frost: globals.bind(&to, 1..=1, ()).or_note("Nothing is blurred"),
            blurs: false,
            letters: None,
            held: Held::default(),
            keyed: None,
            drags: None,
            journey: None,
            wake: wake.clone(),
        };
        let drags: Option<WlDataDeviceManager> = globals.bind(&to, 3..=3, ()).or_note("No drags");
        hall.drags = drags.zip(hall.seats.seats().next()).map(|(all, seat)| {
            let device = all.get_data_device(&seat, &to, ());
            (all, device)
        });
        // It names the screens and the pointer.
        queue.roundtrip(&mut hall)?;
        queue.roundtrip(&mut hall)?;
        let line = conn.clone();
        jobs::run(
            "float",
            move || listen(&line, &wake),
            |result| {
                result.or_note("Floating surfaces have ended");
            },
        )?;
        Ok(Some(Self {
            queue,
            hall,
            conn,
            gone: Rc::default(),
        }))
    }

    /// The screens in points. The first number is where they are.
    pub fn screens(&self) -> Vec<Rect> {
        let known = self.hall.outputs.outputs();
        let place = |output| {
            let info = self.hall.outputs.info(&output)?;
            let ((x, y), (w, h)) = (info.logical_position?, info.logical_size?);
            Some(rect(x as f32, y as f32, w as f32, h as f32))
        };
        known.filter_map(place).collect()
    }

    /// The lowest screen in points, and how many pixels a point has there. The
    /// desktop knows that better than winit, which rounds it up to 2 for 1.5.
    pub fn smallest(&self) -> Option<((f64, f64), f64)> {
        let known = self.hall.outputs.outputs();
        let size = |output| {
            let info = self.hall.outputs.info(&output)?;
            let (w, h) = info.logical_size?;
            let mode = info.modes.iter().find(|mode| mode.current)?;
            // A turned screen has its mode from before.
            let pixels = mode.dimensions.0.max(mode.dimensions.1);
            let size = (f64::from(w), f64::from(h));
            (w > 0 && h > 0).then(|| (size, f64::from(pixels) / size.0.max(size.1)))
        };
        known
            .filter_map(size)
            .min_by(|(a, _), (b, _)| a.1.total_cmp(&b.1))
    }

    /// How many seconds a picture stays on the fastest screen. Slower ones
    /// leave some out.
    pub fn picture(&self) -> f64 {
        let known = self.hall.outputs.outputs();
        let rate = |output| {
            let modes = self.hall.outputs.info(&output)?.modes;
            let now = modes.iter().find(|mode| mode.current)?;
            // In thousandths. Some screens don't say it.
            (now.refresh_rate > 0).then_some(now.refresh_rate)
        };
        1000. / f64::from(known.filter_map(rate).max().unwrap_or(60_000))
    }

    /// The one at this place, or the first one.
    pub fn screen(&self, place: Option<(i32, i32)>) -> Option<Rect> {
        let screens = self.screens();
        let same = |s: &&Rect| place == Some((s.x as i32, s.y as i32));
        screens.iter().find(same).or(screens.first()).copied()
    }

    /// Float something at this place on one of the screens. With `keyed` it
    /// gets the keyboard until someone clicks into another app.
    pub fn open(&self, screen: Rect, at: Rect, keyed: bool) -> Result<Float> {
        self.open_at(Layer::Overlay, screen, at, keyed)
    }

    /// The same, but below everything else of ours that floats.
    pub fn open_beneath(&self, screen: Rect, at: Rect) -> Result<Float> {
        self.open_at(Layer::Top, screen, at, false)
    }

    fn open_at(&self, high: Layer, screen: Rect, at: Rect, keyed: bool) -> Result<Float> {
        let (surface, finer) = self.surface();
        let layer = self.layer_at(high, screen, &surface);
        if keyed {
            layer.set_keyboard_interactivity(KeyboardInteractivity::OnDemand);
        }
        layer.set_anchor(Anchor::TOP | Anchor::LEFT);
        layer.set_margin(at.y as i32, 0, 0, at.x as i32);
        layer.set_size(at.w as u32, at.h as u32);
        // Panels don't push it away.
        layer.set_exclusive_zone(-1);
        layer.commit();
        let at = rect(screen.x + at.x, screen.y + at.y, at.w, at.h);
        self.float(Hold::Layer(layer), surface, finer, at)
    }

    /// Cover a screen, panels as well. Until this goes, everything that someone
    /// types comes here.
    pub fn open_full(&self, screen: Rect) -> Result<Float> {
        let (surface, finer) = self.surface();
        let layer = self.layer(screen, &surface);
        layer.set_anchor(Anchor::all());
        layer.set_size(0, 0);
        layer.set_exclusive_zone(-1);
        layer.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
        layer.commit();
        self.float(Hold::Layer(layer), surface, finer, screen)
    }

    /// Float something along one side of a screen, as high as panels leave it.
    pub fn open_beside(&self, screen: Rect, side: Side, wide: f32) -> Result<Float> {
        let (surface, finer) = self.surface();
        let layer = self.layer(screen, &surface);
        let (edge, left) = match side {
            Side::Right => (Anchor::RIGHT, screen.right() - wide),
            Side::Left => (Anchor::LEFT, screen.x),
        };
        layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | edge);
        layer.set_size(wide as u32, 0);
        layer.set_exclusive_zone(0);
        layer.commit();
        let at = rect(left, screen.y, wide, screen.h);
        self.float(Hold::Layer(layer), surface, finer, at)
    }

    /// Float something over all that panels leave free of a screen.
    pub fn open_over(&self, screen: Rect) -> Result<Float> {
        let (surface, finer) = self.surface();
        let layer = self.layer(screen, &surface);
        layer.set_anchor(Anchor::all());
        layer.set_size(0, 0);
        layer.set_exclusive_zone(0);
        layer.commit();
        self.float(Hold::Layer(layer), surface, finer, screen)
    }

    /// Lay something over a whole screen, but below everything else of ours.
    pub fn open_under(&self, screen: Rect) -> Result<Float> {
        self.open_across(Layer::Top, screen)
    }

    /// Lay something over a whole screen, above everything that is there.
    pub fn open_cover(&self, screen: Rect) -> Result<Float> {
        self.open_across(Layer::Overlay, screen)
    }

    fn open_across(&self, high: Layer, screen: Rect) -> Result<Float> {
        let (surface, finer) = self.surface();
        let layer = self.layer_at(high, screen, &surface);
        layer.set_anchor(Anchor::all());
        layer.set_size(0, 0);
        layer.set_exclusive_zone(-1);
        layer.commit();
        self.float(Hold::Layer(layer), surface, finer, screen)
    }

    /// Float something in the middle above the lower edge of a screen, or above
    /// the panel that is there. With `keyed` it gets the keyboard until someone
    /// clicks into another app.
    pub fn open_low(
        &self,
        screen: Rect,
        (w, h): (f32, f32),
        rise: f32,
        keyed: bool,
    ) -> Result<Float> {
        let (surface, finer) = self.surface();
        let layer = self.layer(screen, &surface);
        if keyed {
            layer.set_keyboard_interactivity(KeyboardInteractivity::OnDemand);
        }
        layer.set_anchor(Anchor::BOTTOM);
        layer.set_margin(0, 0, rise as i32, 0);
        layer.set_size(w as u32, h as u32);
        layer.set_exclusive_zone(0);
        layer.commit();
        let (x, y) = (screen.mid().0 - w / 2., screen.bottom() - rise - h);
        let mut float = self.float(Hold::Layer(layer), surface, finer, rect(x, y, w, h))?;
        float.rise = rise;
        Ok(float)
    }

    /// Move something that was opened low, so it stays clear of what comes
    /// below it.
    pub fn lift(float: &mut Float, rise: f32) {
        if let Some(Hold::Layer(layer)) = &float.hold {
            layer.set_margin(0, 0, rise as i32, 0);
            layer.commit();
        }
        float.at.y -= rise - float.rise;
        float.rise = rise;
    }

    /// Open a menu beside a part of another one, with the last press. It
    /// closes when someone clicks anywhere else. `shade` is the room around it
    /// for its shadow.
    pub fn menu(
        &self,
        over: &Float,
        beside: Beside,
        shade: f32,
        size: (f32, f32),
    ) -> Result<Float> {
        let hall = &self.hall;
        let menus = hall.menus.as_ref().context("No menus here")?;
        let (seat, press) = hall.press.as_ref().context("Nobody has pressed")?;
        let Some(Hold::Layer(layer)) = &over.hold else {
            anyhow::bail!("Nothing to open a menu from");
        };
        let place = XdgPositioner::new(menus)?;
        place.set_size(size.0 as i32, size.1 as i32);
        let (part, side, way) = match beside {
            // It ends where the part ends and grows up, or down without room.
            // Its shadow reaches over the part, not the menu itself.
            Beside::Part(part) => {
                let near = shade * 0.7;
                let part = rect(part.x + shade, part.y + near, part.w, part.h - 2. * near);
                (part, Corner::TopRight, Gravity::TopLeft)
            }
            Beside::Pointer(at) => {
                let on = (over.at.x + at.0, over.at.y + at.1);
                let screens = self.screens();
                let screen = screens.iter().find(|s| s.contains(on)).copied();
                let (on, side, way) = unfold(on, size, shade, screen.unwrap_or(over.at));
                let (w, h) = self.size(over);
                let x = (on.0 - over.at.x).clamp(0., (w - 1.).max(0.));
                let y = (on.1 - over.at.y).clamp(0., (h - 1.).max(0.));
                (rect(x, y, 1., 1.), side, way)
            }
        };
        let whole = |n: f32| (n as i32).max(1);
        place.set_anchor_rect(part.x as i32, part.y as i32, whole(part.w), whole(part.h));
        place.set_anchor(side);
        place.set_gravity(way);
        place.set_constraint_adjustment(
            ConstraintAdjustment::FlipY
                | ConstraintAdjustment::SlideX
                | ConstraintAdjustment::SlideY,
        );
        let (surface, finer) = self.surface();
        let to = self.queue.handle();
        let popup = Popup::from_surface(None, &place, &to, surface.clone(), menus)?;
        layer.get_popup(popup.xdg_popup());
        popup.xdg_popup().grab(seat, *press);
        surface.commit();
        let at = rect(over.at.x + part.x, over.at.y + part.y, size.0, size.1);
        self.float(Hold::Menu(popup), surface, finer, at)
    }

    fn surface(
        &self,
    ) -> (
        wl_surface::WlSurface,
        Option<(WpFractionalScaleV1, WpViewport)>,
    ) {
        let to = self.queue.handle();
        let surface = self.hall.compositor.create_surface(&to);
        let finer = self.hall.finer.as_ref().map(|(scales, views)| {
            (
                scales.get_fractional_scale(&surface, &to, surface.id()),
                views.get_viewport(&surface, &to, ()),
            )
        });
        (surface, finer)
    }

    fn layer(&self, screen: Rect, surface: &wl_surface::WlSurface) -> LayerSurface {
        self.layer_at(Layer::Overlay, screen, surface)
    }

    fn layer_at(&self, high: Layer, screen: Rect, surface: &wl_surface::WlSurface) -> LayerSurface {
        let hall = &self.hall;
        let output = hall.outputs.outputs().find(|output| {
            let at = hall.outputs.info(output).and_then(|i| i.logical_position);
            at == Some((screen.x as i32, screen.y as i32))
        });
        let (to, surface) = (self.queue.handle(), surface.clone());
        let shell = &hall.shell;
        let layer = shell.create_layer_surface(&to, surface, high, Some(NAME), output.as_ref());
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        layer
    }

    fn float(
        &self,
        hold: Hold,
        surface: wl_surface::WlSurface,
        finer: Option<(WpFractionalScaleV1, WpViewport)>,
        at: Rect,
    ) -> Result<Float> {
        self.conn.flush()?;
        let manager = self.hall.frost.as_ref();
        let frost =
            manager.map(|all| all.get_background_effect(&surface, &self.queue.handle(), ()));
        Ok(Float {
            hold: Some(hold),
            surface,
            finer,
            frost,
            conn: self.conn.clone(),
            gone: self.gone.clone(),
            at,
            rise: 0.,
        })
    }

    /// Carry a file into another app, with the last press. `scale` is how many
    /// pixels a point of the picture has.
    pub fn drag(&mut self, from: &Float, parcel: &Arc<Parcel>, scale: f32) -> Result<()> {
        let to = self.queue.handle();
        let hall = &mut self.hall;
        let (all, device) = hall.drags.as_ref().context("No drags here")?;
        let (_, press) = hall.press.as_ref().context("Nobody has pressed")?;
        let source = all.create_data_source(&to, parcel.clone());
        source.offer(LINKS.into());
        source.set_actions(DndAction::Copy);
        // It is only there to look at.
        let shown = parcel.picture.get().and_then(|picture| {
            let shown = under_pointer(&hall.compositor, &hall.shm, &to, picture, scale);
            shown.or_note("Nothing under the pointer")
        });
        let (picture, pool) = shown.unzip();
        device.start_drag(Some(&source), &from.surface, picture.as_ref(), *press);
        // With a buffer it shows, and before the drag it may not have one.
        picture.iter().for_each(wl_surface::WlSurface::commit);
        hall.journey = Some(Journey {
            source,
            picture,
            _pool: pool,
            outcome: None,
        });
        self.conn.flush()?;
        Ok(())
    }

    /// How the last drag ended, once.
    pub fn arrived(&mut self) -> Option<Outcome> {
        let outcome = self.hall.journey.as_ref()?.outcome?;
        self.hall.journey = None;
        Some(outcome)
    }

    /// Tell when to draw the next picture. Call this before drawing one.
    pub fn go_on(&self, float: &Float) {
        float
            .surface
            .frame(&self.queue.handle(), float.surface.clone());
    }

    /// What happened to this one since the last time.
    pub fn felt(&mut self, float: &Float) -> Vec<Felt> {
        if let Err(e) = self.queue.dispatch_pending(&mut self.hall) {
            note!("The desktop doesn’t answer: {e}");
            return vec![Felt::Closed];
        }
        self.conn.flush().or_note("The desktop doesn’t listen");
        let id = float.id();
        let hall = &mut self.hall;
        for gone in self.gone.borrow_mut().drain(..) {
            hall.known.remove(&gone);
            hall.felt.retain(|(of, _)| *of != gone);
        }
        let (own, rest) = std::mem::take(&mut hall.felt)
            .into_iter()
            .partition::<Vec<_>, _>(|(of, _)| *of == id);
        hall.felt = rest;
        own.into_iter().map(|(_, felt)| felt).collect()
    }

    /// How many pixels a point has there. Nothing until it can be drawn.
    pub fn scale(&self, float: &Float) -> Option<f32> {
        let known = self.hall.known.get(&float.id())?;
        known.shown.then_some(known.scale)
    }

    /// How large it is. Along an edge, the desktop decides that.
    pub fn size(&self, float: &Float) -> (f32, f32) {
        let known = self.hall.known.get(&float.id());
        let (w, h) = known.and_then(|known| known.size).unwrap_or_default();
        let or = |n: u32, own: f32| if n == 0 { own } else { n as f32 };
        (or(w, float.at.w), or(h, float.at.h))
    }

    pub fn point_with(&self, icon: CursorIcon) {
        if let Some(pointer) = &self.hall.pointer {
            pointer.set_cursor(&self.conn, icon).or_note("No pointer");
        }
    }

    /// Move the pointer on the surface that it is on. The desktop says so when
    /// it has, like for any other motion.
    pub fn move_pointer(&self, (x, y): (f64, f64)) {
        let hall = &self.hall;
        if let (Some(warp), Some(pointer)) = (&hall.warp, &hall.pointer)
            && let Some((surface, serial)) = &hall.under
        {
            warp.warp_pointer(surface, pointer.pointer(), x, y, *serial);
            self.conn.flush().or_note("The pointer stays");
        }
    }

    pub const fn blurs(&self) -> bool {
        self.hall.blurs
    }

    /// Blur what is behind these from the next picture on. They are round at
    /// the corners by the second number.
    pub fn frost(&self, float: &Float, parts: &[(Rect, f32)]) {
        let Some(frost) = &float.frost else {
            return;
        };
        let Some(region) = Region::new(&self.hall.compositor).or_note("No region") else {
            return;
        };
        for (part, round) in parts {
            for [x, y, w, h] in rows(*part, *round) {
                region.add(x, y, w, h);
            }
        }
        frost.set_blur_region(Some(region.wl_region()));
    }

    /// Clicks go through everything else to the app below.
    pub fn feel(&self, float: &Float, parts: &[Rect]) {
        let Some(region) = Region::new(&self.hall.compositor).or_note("No region") else {
            return;
        };
        for part in parts {
            region.add(part.x as i32, part.y as i32, part.w as i32, part.h as i32);
        }
        float.surface.set_input_region(Some(region.wl_region()));
        float.surface.commit();
    }
}

/// Which way a menu goes from the pointer, and from where. Down to the right
/// like in every app, or wherever the screen has room for it.
fn unfold(
    (x, y): (f32, f32),
    (w, h): (f32, f32),
    shade: f32,
    screen: Rect,
) -> ((f32, f32), Corner, Gravity) {
    let right = x + w - 2. * shade <= screen.right();
    let down = y + h - 2. * shade <= screen.bottom();
    let from = |at: f32, on: bool| if on { at - shade } else { at + shade };
    let (side, way) = match (right, down) {
        (true, true) => (Corner::BottomRight, Gravity::BottomRight),
        (false, true) => (Corner::BottomLeft, Gravity::BottomLeft),
        (true, false) => (Corner::TopRight, Gravity::TopRight),
        (false, false) => (Corner::TopLeft, Gravity::TopLeft),
    };
    ((from(x, right), from(y, down)), side, way)
}

impl Float {
    /// From now on it gets the keyboard, until someone clicks into another app.
    pub fn take_keys(&self) -> Result<()> {
        if let Some(Hold::Layer(layer)) = &self.hold {
            layer.set_keyboard_interactivity(KeyboardInteractivity::OnDemand);
            layer.commit();
            self.conn.flush()?;
        }
        Ok(())
    }

    /// It doesn't need the keyboard any more, so whatever had it before gets
    /// it back.
    pub fn leave_keys(&self) -> Result<()> {
        if let Some(Hold::Layer(layer)) = &self.hold {
            layer.set_keyboard_interactivity(KeyboardInteractivity::None);
            layer.commit();
            self.conn.flush()?;
        }
        Ok(())
    }

    fn id(&self) -> ObjectId {
        self.surface.id()
    }

    /// How large to draw it, for a size in points.
    pub fn pixels(&self, (w, h): (f32, f32), scale: f32) -> (u32, u32) {
        let pixels = |points: f32| (points * scale).round() as u32;
        match &self.finer {
            Some((_, view)) => view.set_destination(w as i32, h as i32),
            None => self.surface.set_buffer_scale(scale as i32),
        }
        (pixels(w), pixels(h))
    }

    /// For the renderer. What it makes of this has to go before the float.
    pub fn target(&self) -> Result<wgpu::SurfaceTargetUnsafe> {
        let display = NonNull::new(self.conn.backend().display_ptr().cast());
        let surface = NonNull::new(self.id().as_ptr().cast());
        let display = WaylandDisplayHandle::new(display.context("No display")?);
        let window = WaylandWindowHandle::new(surface.context("No surface")?);
        Ok(wgpu::SurfaceTargetUnsafe::RawHandle {
            raw_display_handle: Some(RawDisplayHandle::Wayland(display)),
            raw_window_handle: RawWindowHandle::Wayland(window),
        })
    }
}

impl Drop for Float {
    fn drop(&mut self) {
        if let Some((scale, view)) = self.finer.take() {
            scale.destroy();
            view.destroy();
        }
        // It stays on the screen until the desktop hears of this.
        self.hold = None;
        self.frost
            .iter()
            .for_each(ExtBackgroundEffectSurfaceV1::destroy);
        self.gone.borrow_mut().push(self.id());
        self.surface.destroy();
        self.conn.flush().or_note("The desktop doesn’t listen");
    }
}

/// Collect what the desktop says. The main thread looks at it when it wakes.
fn listen(conn: &Connection, wake: &Wake) -> Result<()> {
    loop {
        let Some(guard) = conn.prepare_read() else {
            conn.backend().dispatch_inner_queue()?;
            wake();
            continue;
        };
        let fd = guard.connection_fd().try_clone_to_owned()?;
        let mut polled = [rustix::event::PollFd::new(
            &fd,
            rustix::event::PollFlags::IN,
        )];
        rustix::event::poll(&mut polled, None)?;
        guard.read()?;
        wake();
    }
}

impl Known {
    const NEW: Self = Self {
        scale: 1.,
        shown: false,
        size: None,
    };
}

impl Hall {
    fn shown(&mut self, surface: &wl_surface::WlSurface, size: (u32, u32)) {
        let known = self.known.entry(surface.id()).or_insert(Known::NEW);
        (known.shown, known.size) = (true, Some(size));
        self.feel(surface, Felt::Draw);
    }

    /// For whatever has the keyboard.
    fn typed(&mut self, felt: Felt) {
        if let Some(surface) = self.keyed.clone() {
            self.feel(&surface, felt);
        }
    }

    fn feel(&mut self, surface: &wl_surface::WlSurface, felt: Felt) {
        self.felt.push((surface.id(), felt));
    }

    fn scaled(&mut self, id: ObjectId, scale: f32) {
        self.known.entry(id.clone()).or_insert(Known::NEW).scale = scale;
        self.felt.push((id, Felt::Draw));
    }
}

impl LayerShellHandler for Hall {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface) {
        self.feel(layer.wl_surface(), Felt::Closed);
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        layer: &LayerSurface,
        set: LayerSurfaceConfigure,
        _: u32,
    ) {
        self.shown(layer.wl_surface(), set.new_size);
    }
}

/// The toolkit asks for this together with menus. No window is opened here.
impl WindowHandler for Hall {
    fn request_close(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &Window) {}
    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &Window,
        _: WindowConfigure,
        _: u32,
    ) {
    }
}

impl PopupHandler for Hall {
    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        popup: &Popup,
        set: PopupConfigure,
    ) {
        let size = (set.width.max(0) as u32, set.height.max(0) as u32);
        self.shown(popup.wl_surface(), size);
    }

    fn done(&mut self, _: &Connection, _: &QueueHandle<Self>, popup: &Popup) {
        self.feel(popup.wl_surface(), Felt::Closed);
    }
}

impl CompositorHandler for Hall {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        surface: &wl_surface::WlSurface,
        scale: i32,
    ) {
        if self.finer.is_none() {
            self.scaled(surface.id(), scale as f32);
        }
    }

    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: wl_output::Transform,
    ) {
    }

    fn frame(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        surface: &wl_surface::WlSurface,
        _: u32,
    ) {
        self.feel(surface, Felt::Next);
    }

    fn surface_enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }

    fn surface_leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
}

impl Dispatch<WpFractionalScaleV1, ObjectId> for Hall {
    fn event(
        hall: &mut Self,
        _: &WpFractionalScaleV1,
        event: wp_fractional_scale_v1::Event,
        surface: &ObjectId,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wp_fractional_scale_v1::Event::PreferredScale { scale } = event {
            hall.scaled(surface.clone(), scale as f32 / 120.);
        }
    }
}
delegate_noop!(Hall: WpFractionalScaleManagerV1);
delegate_noop!(Hall: WpViewporter);
delegate_noop!(Hall: WpViewport);
delegate_noop!(Hall: WpPointerWarpV1);
delegate_noop!(Hall: WlDataDeviceManager);
delegate_noop!(Hall: ignore WlDataOffer);

impl Dispatch<WlKeyboard, ()> for Hall {
    fn event(
        hall: &mut Self,
        _: &WlKeyboard,
        event: wl_keyboard::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use wl_keyboard::{Event, KeyState, KeymapFormat};
        match event {
            Event::Keymap {
                format: WEnum::Value(KeymapFormat::XkbV1),
                fd,
                size,
            } => hall.letters = Letters::new(fd, size).or_note("No letters"),
            Event::Enter { surface, .. } => {
                hall.keyed = Some(surface);
                hall.typed(Felt::Keyed(true));
            }
            Event::Leave { .. } => {
                hall.typed(Felt::Keyed(false));
                hall.keyed = None;
            }
            Event::Modifiers {
                mods_depressed,
                mods_latched,
                mods_locked,
                group,
                ..
            } => {
                if let Some(letters) = &mut hall.letters {
                    letters.hold(mods_depressed, mods_latched, mods_locked, group);
                }
                // These are at the same place in every layout.
                let on = |bit: u32| mods_depressed & (1 << bit) != 0;
                hall.held = Held {
                    shift: on(0),
                    control: on(2),
                    alt: on(3),
                };
                hall.typed(Felt::Held(hall.held));
            }
            Event::Key {
                key,
                state: WEnum::Value(KeyState::Pressed),
                ..
            } => {
                let letter = hall
                    .letters
                    .as_mut()
                    .and_then(|letters| letters.letter(key));
                hall.typed(Felt::Key(Stroke {
                    key,
                    letter,
                    held: hall.held,
                }));
            }
            Event::Key {
                key,
                state: WEnum::Value(KeyState::Released),
                ..
            } => hall.typed(Felt::Up(key)),
            _ => {}
        }
    }
}

delegate_noop!(Hall: ExtBackgroundEffectSurfaceV1);

impl Dispatch<ExtBackgroundEffectManagerV1, ()> for Hall {
    fn event(
        hall: &mut Self,
        _: &ExtBackgroundEffectManagerV1,
        event: ext_background_effect_manager_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let ext_background_effect_manager_v1::Event::Capabilities {
            flags: WEnum::Value(can),
        } = event
        {
            hall.blurs = can.contains(Can::Blur);
            let all: Vec<_> = hall.known.keys().cloned().collect();
            hall.felt.extend(all.into_iter().map(|id| (id, Felt::Draw)));
        }
    }
}

/// A round shape out of rectangles, because a region has nothing else. Whole
/// points inside of it, so nothing is blurred beside its edge.
fn rows(r: Rect, round: f32) -> Vec<[i32; 4]> {
    let (left, top) = (r.x.ceil(), r.y.ceil());
    let (right, low) = (r.right().floor(), r.bottom().floor());
    let round = round.min(r.w / 2.).min(r.h / 2.).max(0.);
    let corner = round.ceil() as i32;
    let mut rows = vec![[
        left as i32,
        top as i32 + corner,
        (right - left) as i32,
        ((low - top) as i32 - 2 * corner).max(0),
    ]];
    for i in 0..corner {
        // How far the arc is from the side at the outer edge of this row.
        let up = round - i as f32;
        let back = (round - (round * round - up * up).max(0.).sqrt()).ceil();
        let (x, w) = ((left + back) as i32, (right - left - 2. * back) as i32);
        rows.push([x, top as i32 + i, w, 1]);
        rows.push([x, low as i32 - 1 - i, w, 1]);
    }
    rows.retain(|row| row[2] > 0 && row[3] > 0);
    rows
}

/// What other apps drop on us is none of our business here.
impl Dispatch<WlDataDevice, ()> for Hall {
    fn event(
        _: &mut Self,
        _: &WlDataDevice,
        event: wl_data_device::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_data_device::Event::Selection { id: Some(offer) } = event {
            offer.destroy();
        }
    }
    event_created_child!(Hall, WlDataDevice, [
        wl_data_device::EVT_DATA_OFFER_OPCODE => (WlDataOffer, ()),
    ]);
}

/// A list of files, the way every app on Linux takes them.
const LINKS: &str = "text/uri-list";

impl Dispatch<WlDataSource, Arc<Parcel>> for Hall {
    fn event(
        hall: &mut Self,
        source: &WlDataSource,
        event: wl_data_source::Event,
        parcel: &Arc<Parcel>,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let outcome = match event {
            wl_data_source::Event::Send { fd, .. } => return hand_over(fd, parcel, &hall.wake),
            wl_data_source::Event::DndFinished => Outcome::Dropped,
            wl_data_source::Event::Cancelled => Outcome::Returned,
            _ => return,
        };
        let journey = hall.journey.as_mut();
        if let Some(journey) = journey.filter(|journey| journey.source == *source) {
            journey.outcome = Some(outcome);
        }
    }
}

/// The other app reads until the file is ready, so it can be written while
/// someone already drops it.
fn hand_over(to: OwnedFd, parcel: &Arc<Parcel>, wake: &Wake) {
    let (parcel, wake) = (parcel.clone(), wake.clone());
    let task = move || {
        let done = parcel.deliver(|file| {
            let link = format!("{}\r\n", super::address(file));
            let written = std::fs::File::from(to).write_all(link.as_bytes());
            written.map_err(|e| e.to_string())
        });
        done.map_err(anyhow::Error::msg)
    };
    let end = move |result: Result<()>| {
        result.or_note("Could not deliver the dragged file");
        wake();
    };
    drop(jobs::run("drop", task, end).or_note("Could not deliver the dragged file"));
}

/// A small picture for the pointer to carry, with the pointer in its middle.
fn under_pointer(
    compositor: &CompositorState,
    shm: &Shm,
    to: &QueueHandle<Hall>,
    picture: &Frame,
    scale: f32,
) -> Result<(wl_surface::WlSurface, SlotPool)> {
    // The desktop only takes whole numbers here.
    let whole = scale.ceil().max(1.) as u32;
    let small = picture.shrink(200 * whole);
    // Both sides have to be a multiple of it.
    let (w, h) = (
        (small.width() / whole).max(1) as i32,
        (small.height() / whole).max(1) as i32,
    );
    let (wide, tall) = (w * whole as i32, h * whole as i32);
    let area = crate::capture::Area::full(
        (wide as u32).min(small.width()),
        (tall as u32).min(small.height()),
    );
    let small = small.crop(area)?;
    let mut pool = SlotPool::new((wide * tall * 4) as usize, shm)?;
    let (buffer, canvas) = pool.create_buffer(wide, tall, wide * 4, wl_shm::Format::Argb8888)?;
    // See-through, so the place it goes to shows.
    let faded = |v: u8| (u16::from(v) * 9 / 10) as u8;
    for (to, from) in canvas.iter_mut().zip(small.bgra()) {
        *to = faded(*from);
    }
    let surface = compositor.create_surface(to);
    surface.set_buffer_scale(whole as i32);
    buffer.attach_to(&surface)?;
    if surface.version() >= wl_surface::REQ_OFFSET_SINCE {
        surface.offset(-w / 2, -h / 2);
    }
    surface.damage_buffer(0, 0, wide, tall);
    Ok((surface, pool))
}

impl PointerHandler for Hall {
    fn pointer_frame(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_pointer::WlPointer,
        events: &[PointerEvent],
    ) {
        const LEFT: u32 = 0x110;
        const RIGHT: u32 = 0x111;
        for event in events {
            let at = Felt::At((event.position.0 as f32, event.position.1 as f32));
            if let PointerEventKind::Enter { serial } = event.kind {
                self.under = Some((event.surface.clone(), serial));
            }
            match event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    self.feel(&event.surface, at);
                }
                PointerEventKind::Leave { .. } => {
                    self.under = None;
                    self.feel(&event.surface, Felt::Left);
                }
                PointerEventKind::Press {
                    button: button @ (LEFT | RIGHT),
                    serial,
                    ..
                } => {
                    self.press = self.seats.seats().next().map(|seat| (seat, serial));
                    self.feel(&event.surface, at);
                    self.feel(
                        &event.surface,
                        if button == LEFT {
                            Felt::Pressed(true)
                        } else {
                            Felt::Asked
                        },
                    );
                }
                PointerEventKind::Release { button: LEFT, .. } => {
                    self.feel(&event.surface, Felt::Pressed(false));
                }
                PointerEventKind::Press { .. } | PointerEventKind::Release { .. } => {}
                PointerEventKind::Axis {
                    horizontal,
                    vertical,
                    ..
                } => {
                    let more = vertical.absolute.abs() >= horizontal.absolute.abs();
                    let axis = if more { vertical } else { horizontal };
                    let turn = match axis.discrete {
                        0 if axis.absolute == 0. => continue,
                        0 => Turn::Slide(axis.absolute as f32),
                        notches => Turn::Wheel(notches as f32),
                    };
                    self.feel(&event.surface, Felt::Turned(turn));
                }
            }
        }
    }
}

impl SeatHandler for Hall {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seats
    }

    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}

    fn new_capability(
        &mut self,
        _: &Connection,
        to: &QueueHandle<Self>,
        seat: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Pointer && self.pointer.is_none() {
            let surface = self.compositor.create_surface(to);
            let theme = ThemeSpec::default();
            let pointer =
                self.seats
                    .get_pointer_with_theme(to, &seat, self.shm.wl_shm(), surface, theme);
            self.pointer = pointer.or_note("No pointer");
        }
        if capability == Capability::Keyboard && self.keyboard.is_none() {
            self.keyboard = Some(seat.get_keyboard(to, ()));
        }
    }

    fn remove_capability(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Pointer {
            self.pointer = None;
        }
        if capability == Capability::Keyboard {
            self.keyboard = None;
        }
    }

    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
}

impl OutputHandler for Hall {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }

    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}

    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}

    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
}

impl ShmHandler for Hall {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for Hall {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    registry_handlers![OutputState, SeatState];
}

delegate_compositor!(Hall);
delegate_layer!(Hall);
delegate_output!(Hall);
delegate_pointer!(Hall);
delegate_registry!(Hall);
delegate_seat!(Hall);
delegate_shm!(Hall);
delegate_xdg_shell!(Hall);
delegate_xdg_popup!(Hall);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_menu_begins_at_the_pointer_and_stays_on_the_screen() {
        let screen = rect(0., 0., 1000., 800.);
        let menu = |x, y| unfold((x, y), (240., 200.), 20., screen);
        let first = ((80., 80.), Corner::BottomRight, Gravity::BottomRight);
        assert_eq!(menu(100., 100.), first);
        let last = ((970., 770.), Corner::TopLeft, Gravity::TopLeft);
        assert_eq!(menu(950., 750.), last);
    }

    #[test]
    fn a_blurred_shape_stays_inside_its_round_corners() {
        let r = rect(10.5, 20., 100., 40.);
        let rows = rows(r, 20.);
        assert_eq!(rows.iter().map(|row| row[3]).sum::<i32>(), 40);
        for [x, y, w, h] in rows {
            for (px, py) in [(x, y), (x + w, y), (x, y + h), (x + w, y + h)] {
                let (px, py) = (px as f32, py as f32);
                // To the middle line between both round ends.
                let near = px.clamp(r.x + 20., r.right() - 20.);
                assert!((px - near).hypot(py - 40.) <= 20.01, "{px} {py}");
            }
        }
    }
}
