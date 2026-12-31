//! The buttons on the bar. Each one is a real button for VoiceOver and the
//! keyboard, and draws itself.
use crate::bar::{Face, Inbox, Press, Spec};
use crate::{
    icons::Icon,
    macos::{
        look::{self, Shade, put, rect, round},
        menu,
        text::{Line, Weight},
    },
    plan::Extra,
};
use objc2::{
    AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::Retained, runtime::AnyObject, sel,
};
use objc2_app_kit::*;
use objc2_core_foundation::{CGAffineTransform, CGPoint, CGRect, CGSize};
use objc2_foundation::{NSObjectProtocol, NSString};
use objc2_quartz_core::{CALayer, CATransaction};
use std::{
    cell::{Cell, OnceCell, RefCell},
    rc::Rc,
};

pub struct State {
    spec: RefCell<Spec>,
    size: f64,
    inbox: Rc<Inbox>,
    over: Cell<bool>,
    bars: OnceCell<[Retained<CALayer>; 4]>,
}

define_class!(
    // SAFETY: AppKit draws and sends actions to buttons on the main thread.
    #[unsafe(super=NSButton)]
    #[thread_kind=MainThreadOnly]
    #[name="SnipbaraBarButton"]
    #[ivars=State]
    pub struct Part;
    unsafe impl NSObjectProtocol for Part {}
    impl Part {
        // The first click must work while another app is active.
        #[unsafe(method(acceptsFirstMouse:))]
        fn first(&self,_e:Option<&NSEvent>)->bool {true}
        #[unsafe(method(isFlipped))]
        fn flipped(&self)->bool {true}
        // A press on a button never drags the bar.
        #[unsafe(method(mouseDownCanMoveWindow))]
        fn moves(&self)->bool {false}
        #[unsafe(method(mouseEntered:))]
        fn entered(&self,_e:&NSEvent) {self.ivars().over.set(true);self.redraw();}
        #[unsafe(method(mouseExited:))]
        fn exited(&self,_e:&NSEvent) {self.ivars().over.set(false);self.redraw();}
        #[unsafe(method(snipbaraPress:))]
        fn pressed(&self,_sender:Option<&AnyObject>) {
            let state = self.ivars();
            let (press, entries) = {
                let spec = state.spec.borrow();
                (spec.press, spec.menu.clone())
            };
            if entries.is_empty() {
                return state.inbox.send(press);
            }
            menu::open(self, &entries, &state.inbox);
            self.look_again();
        }
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self,_dirty:CGRect) {self.draw();}
        #[unsafe(method(focusRingMaskBounds))]
        fn ring(&self)->CGRect {self.bounds()}
        #[unsafe(method(drawFocusRingMask))]
        fn mask(&self) {round(self.bounds(), self.radius()).fill();}
        #[unsafe(method(viewDidChangeEffectiveAppearance))]
        fn changed(&self) {self.tint();self.redraw();}
    }
);

/// Width of the four bars and the space between them.
const BARS: f64 = 18.;

impl Part {
    pub fn new(mtm: MainThreadMarker, spec: Spec, size: f64, inbox: Rc<Inbox>) -> Retained<Self> {
        let state = State {
            spec: RefCell::new(spec),
            size,
            inbox,
            over: Cell::new(false),
            bars: OnceCell::new(),
        };
        let frame = CGRect::default();
        // SAFETY: NSButton's designated initializer, on the main thread.
        let this: Retained<Self> =
            unsafe { msg_send![super(Self::alloc(mtm).set_ivars(state)), initWithFrame: frame] };
        this.setBordered(false);
        this.setTitle(&NSString::from_str(""));
        this.setFocusRingType(NSFocusRingType::Exterior);
        this.setWantsLayer(true);
        // SAFETY: the button implements the selector itself.
        unsafe {
            this.setTarget(Some(&this));
            this.setAction(Some(sel!(snipbaraPress:)));
        }
        // SAFETY: the button owns the area. InVisibleRect tracks its size.
        let tracking = unsafe {
            NSTrackingArea::initWithRect_options_owner_userInfo(
                NSTrackingArea::alloc(),
                this.bounds(),
                NSTrackingAreaOptions::MouseEnteredAndExited
                    | NSTrackingAreaOptions::ActiveAlways
                    | NSTrackingAreaOptions::InVisibleRect,
                Some(&this),
                None,
            )
        };
        this.addTrackingArea(&tracking);
        this.tell();
        this
    }

    /// Show something else. Returns whether it needs another size.
    pub fn adopt(&self, spec: &Spec) -> bool {
        if *self.ivars().spec.borrow() == *spec {
            return false;
        }
        let before = self.space();
        self.ivars().spec.replace(spec.clone());
        self.tell();
        self.tint();
        self.redraw();
        self.space() != before
    }

    pub fn is(&self, spec: &Spec) -> bool {
        let now = self.ivars().spec.borrow();
        now.press == spec.press && (now.face == Face::Meter) == (spec.face == Face::Meter)
    }

    fn redraw(&self) {
        let view: &NSView = self;
        view.setNeedsDisplay(true);
    }

    pub fn press(&self) -> Press {
        self.ivars().spec.borrow().press
    }

    /// Check whether the pointer is on it now.
    pub fn look_again(&self) {
        let over = self.window().is_some_and(|w| {
            let p = w.mouseLocationOutsideOfEventStream();
            let p = self.convertPoint_fromView(p, None);
            self.mouse_inRect(p, self.bounds())
        });
        if self.ivars().over.replace(over) != over {
            self.redraw();
        }
    }

    /// Whose level it shows.
    pub fn meter(&self) -> Option<Extra> {
        let spec = self.ivars().spec.borrow();
        match spec.press {
            Press::Flip(extra) if spec.face == Face::Meter => Some(extra),
            _ => None,
        }
    }

    /// Names and state for VoiceOver, and the tip.
    fn tell(&self) {
        let spec = self.ivars().spec.borrow();
        // The wait button shows how long it is.
        let name = match (spec.label.as_str(), spec.about.as_str()) {
            ("", about) => about.to_owned(),
            (label, about) if spec.press == Press::Delay => format!("{about}, {label}"),
            (label, _) => label.to_owned(),
        };
        self.setAccessibilityLabel(Some(&NSString::from_str(&name)));
        if let Some(on) = spec.on {
            self.setButtonType(NSButtonType::PushOnPushOff);
            self.setState(if on {
                NSControlStateValueOn
            } else {
                NSControlStateValueOff
            });
        }
        let tip = match (spec.about.as_str(), spec.keys.as_str()) {
            ("", _) => String::new(),
            (about, "") => about.to_owned(),
            (about, keys) => format!("{about}   {keys}"),
        };
        self.setToolTip(
            (!tip.is_empty())
                .then(|| NSString::from_str(&tip))
                .as_deref(),
        );
        self.setEnabled(spec.able);
    }

    fn radius(&self) -> f64 {
        let k = self.ivars().size;
        match self.ivars().spec.borrow().face {
            Face::Target => 14. * k,
            Face::Shot => 7. * k,
            _ => self.bounds().size.height / 2.,
        }
    }

    /// What is on it, from its left edge to the right one. It gets its size
    /// from this as well.
    fn line(&self, spec: &Spec, lit: bool) -> Line {
        use Weight::{Medium, Regular};
        let on = spec.on == Some(true);
        let icon = |line: Line, size: f64, shade| match spec.icon {
            Some(icon) => line.icon(icon, size, shade),
            None => line,
        };
        let alone = |edge: f64, size, shade| icon(Line::default().gap(edge), size, shade).gap(edge);
        let line = Line::default();
        let label = spec.label.as_str();
        match spec.face {
            Face::Round if spec.icon == Some(Icon::Close) => alone(10., 16., Shade::Ink),
            Face::Round => alone(9., 18., Shade::Ink),
            // Its icon is above its name.
            Face::Target => {
                let weight = if on { Medium } else { Regular };
                line.gap(7.).words(label, 11., weight, Shade::Ink).gap(7.)
            }
            Face::Half => {
                let record = spec.icon == Some(Icon::Dot);
                let shade = if record { Shade::Red } else { Shade::Ink };
                let line = icon(line.gap(15.), 16., shade).gap(6.);
                line.words(label, 13., Regular, Shade::Ink).gap(15.)
            }
            Face::Switch if label.is_empty() => {
                alone(11., 18., if on { Shade::AccentInk } else { Shade::Sub })
            }
            Face::Switch => {
                let line = icon(line.gap(11.), 18., if on { Shade::Ink } else { Shade::Sub });
                line.gap(5.).words(label, 13., Medium, Shade::Ink).gap(11.)
            }
            Face::Act | Face::Did => {
                let (ink, mark) = if spec.face == Face::Did {
                    (Shade::Ink, Shade::AccentInk)
                } else {
                    (Shade::White, Shade::White)
                };
                let line = icon(line.gap(11.), 14., mark).gap(5.);
                line.words(label, 13., Medium, ink).gap(14.)
            }
            Face::Tool if spec.icon == Some(Icon::Check) => alone(8., 16., Shade::AccentInk),
            Face::Tool => alone(8., 16., Shade::Ink),
            Face::Shut => {
                let shade = if lit { Shade::Paper } else { Shade::Ink };
                line.gap(6.5).icon(Icon::Close, 11., shade).gap(6.5)
            }
            Face::Over => {
                let shade = if lit { Shade::White } else { Shade::Ink };
                let line = icon(line.gap(10.), 14., shade).gap(6.);
                let line = line.words(label, 13., Medium, shade);
                let (ink, ground) = if lit {
                    (Shade::White, Shade::KeyLoud)
                } else {
                    (Shade::Sub, Shade::Key)
                };
                match spec.keys.as_str() {
                    "" => line.gap(13.),
                    keys => line.gap(8.).key(keys, ink, ground).gap(9.),
                }
            }
            Face::Dots => alone(5., 16., if lit { Shade::White } else { Shade::Ink }),
            Face::Arrow => alone(8., 18., if lit { Shade::White } else { Shade::Ink }),
            Face::Shot => line,
            Face::Meter => {
                let shade = if spec.off { Shade::Sub } else { Shade::Ink };
                icon(line.gap(9.), 15., shade).gap(5. + BARS + 9.)
            }
            Face::Small => line
                .gap(11.)
                .words(label, 13., Regular, Shade::Ink)
                .gap(11.),
            Face::Wide => line
                .gap(16.)
                .words(label, 13., Regular, Shade::Ink)
                .gap(16.),
            Face::Main | Face::Record | Face::Done | Face::Plain | Face::Bare | Face::Danger => {
                let loud = matches!(spec.face, Face::Main | Face::Record);
                let ink = match spec.face {
                    Face::Danger => Shade::Red,
                    _ if loud => Shade::White,
                    _ => Shade::Ink,
                };
                let weight = if loud || spec.face == Face::Done {
                    Medium
                } else {
                    Regular
                };
                // The record light is red wherever its ground isn't.
                let mark = match spec.icon {
                    Some(Icon::Dot) if !loud => Shade::Light,
                    _ if spec.face == Face::Done => Shade::AccentInk,
                    _ => ink,
                };
                let (left, right) = if spec.icon.is_some() {
                    (14., 18.)
                } else {
                    (16., 16.)
                };
                let line = icon(line.gap(left), 16., mark);
                let line = line.gap(if spec.icon.is_some() { 7. } else { 0. });
                let line = line.words(label, 13., weight, ink);
                let (hint, ground) = if loud {
                    (ink, Shade::KeyLoud)
                } else {
                    (Shade::Sub, Shade::Key)
                };
                match spec.keys.as_str() {
                    "" => line.gap(right),
                    keys => line.gap(8.).key(keys, hint, ground).gap(9.),
                }
            }
        }
    }

    pub fn space(&self) -> CGSize {
        let state = self.ivars();
        let k = state.size;
        // As wide as when it is on, so nothing beside it moves.
        let on = Some(true);
        let spec = Spec {
            on,
            ..state.spec.borrow().clone()
        };
        let (least, high) = match spec.face {
            Face::Target => (62., 46.),
            Face::Shot => (46., 34.),
            Face::Wide => (256., 28.),
            Face::Small => (0., 26.),
            Face::Shut => (0., 24.),
            Face::Dots => (0., 26.),
            Face::Arrow => (0., 34.),
            Face::Meter | Face::Act | Face::Did | Face::Tool | Face::Over => (0., 28.),
            _ => (0., 36.),
        };
        let wide = self.line(&spec, false).wide(k).max(least * k);
        CGSize::new(wide.ceil(), (high * k).ceil())
    }

    fn draw(&self) {
        let state = self.ivars();
        let (spec, k) = (state.spec.borrow(), state.size);
        let all = self.bounds();
        let down = self.isHighlighted();
        let over = state.over.get() && self.isEnabled();
        let on = spec.on == Some(true);
        let fill = |shade: Shade| {
            shade.on(self).setFill();
            round(all, self.radius()).fill();
        };
        match spec.face {
            Face::Round => match (down || on, over) {
                (true, _) => fill(Shade::Press),
                (_, true) => fill(Shade::Hover),
                _ if spec.off => fill(Shade::Fill),
                _ => {}
            },
            Face::Target => {
                if down || on {
                    fill(Shade::Press);
                } else if over {
                    fill(Shade::Hover);
                }
            }
            Face::Half => {
                if on {
                    fill(Shade::Press);
                } else if over {
                    fill(Shade::Hover);
                }
            }
            Face::Switch => {
                if down {
                    fill(Shade::Press);
                } else if on && spec.label.is_empty() {
                    fill(Shade::Fill);
                }
                if over && !down {
                    fill(Shade::Hover);
                }
            }
            Face::Shot => self.draw_shot(&spec, over),
            Face::Act | Face::Did => fill(match (spec.face == Face::Did, over || down) {
                (true, true) => Shade::Press,
                (true, false) => Shade::Fill,
                (false, true) => Shade::AccentOver,
                (false, false) => Shade::Accent,
            }),
            Face::Tool => {
                if down {
                    fill(Shade::Press);
                } else if over {
                    fill(Shade::Hover);
                }
            }
            Face::Shut | Face::Over | Face::Dots | Face::Arrow => {
                fill(match (over || down, spec.face == Face::Shut) {
                    (true, true) => Shade::Solid,
                    (true, false) => Shade::Accent,
                    _ => Shade::Paper,
                });
                super::super::button::color(0, 0.22).setStroke();
                let CGSize { width, height } = all.size;
                let edge = round(rect(0.25, 0.25, width - 0.5, height - 0.5), height / 2.);
                edge.setLineWidth(0.5);
                edge.stroke();
            }
            Face::Meter => match (down || over, spec.off) {
                (true, true) => fill(Shade::Press),
                (true, false) => fill(Shade::Hover),
                (_, true) => fill(Shade::Fill),
                _ => {}
            },
            Face::Wide => {
                if over || down {
                    fill(if down { Shade::Press } else { Shade::Fill });
                }
            }
            Face::Main
            | Face::Record
            | Face::Done
            | Face::Plain
            | Face::Bare
            | Face::Small
            | Face::Danger => {
                let ground = match spec.face {
                    Face::Main if over || down => Some(Shade::AccentOver),
                    Face::Main => Some(Shade::Accent),
                    Face::Record if over || down => Some(Shade::RecordOver),
                    Face::Record => Some(Shade::Record),
                    Face::Bare if down => Some(Shade::Press),
                    Face::Bare if over => Some(Shade::Fill),
                    Face::Bare => None,
                    _ if down => Some(Shade::Press),
                    _ => Some(Shade::Fill),
                };
                if let Some(ground) = ground {
                    fill(ground);
                }
                if over && !down && matches!(spec.face, Face::Plain | Face::Small | Face::Danger) {
                    fill(Shade::Hover);
                }
            }
        }
        let dark = look::dark(self);
        let (CGSize { width, height }, mut below) = (all.size, all);
        if let (Face::Target, Some(icon)) = (spec.face, spec.icon) {
            let icon = Line::default().icon(icon, 20., Shade::Ink);
            icon.draw(rect(0., 0., width, 32. * k), k, dark);
            below = rect(0., 25. * k, width, height - 25. * k);
        }
        self.line(&spec, over || down).draw(below, k, dark);
    }

    /// Two sheets, so it reads as "and the ones before".
    fn draw_shot(&self, spec: &Spec, over: bool) {
        let k = self.ivars().size;
        let all = self.bounds();
        let sheet = |frame: CGRect| {
            Shade::White.on(self).setFill();
            round(frame, 7. * k).fill();
            super::super::button::color(0, 0.3).setStroke();
            let edge = round(frame, 7. * k);
            edge.setLineWidth(0.5);
            edge.stroke();
        };
        let page = rect(1.5 * k, 2.5 * k, 43. * k, 29. * k);
        NSGraphicsContext::saveGraphicsState_class();
        let (mx, my) = (all.size.width / 2., all.size.height / 2.);
        let turn = if over { -9_f64 } else { -5_f64 };
        let (sin, cos) = turn.to_radians().sin_cos();
        if let Some(context) = NSGraphicsContext::currentContext() {
            let context = context.CGContext();
            objc2_core_graphics::CGContext::concat_ctm(
                Some(&context),
                CGAffineTransform {
                    a: cos,
                    b: sin,
                    c: -sin,
                    d: cos,
                    tx: mx - cos * mx + sin * my,
                    ty: my - sin * mx - cos * my,
                },
            );
        }
        sheet(page);
        NSGraphicsContext::restoreGraphicsState_class();
        sheet(page);
        if let Some(shot) = &spec.shot {
            let inner = rect(3.5 * k, 4.5 * k, 39. * k, 25. * k);
            NSGraphicsContext::saveGraphicsState_class();
            round(inner, 5. * k).addClip();
            put(shot, inner);
            NSGraphicsContext::restoreGraphicsState_class();
        }
    }

    fn tint(&self) {
        let Some(bars) = self.ivars().bars.get() else {
            return;
        };
        let shade = if self.ivars().spec.borrow().off {
            Shade::Faint
        } else {
            Shade::Sub
        };
        let color = shade.on(self).CGColor();
        for bar in bars {
            bar.setBackgroundColor(Some(&color));
        }
    }

    /// How loud it is right now, from 0 to 1. Only layers move, so nothing is
    /// drawn again.
    pub fn level(&self, level: f64) {
        let state = self.ivars();
        let k = state.size;
        let bars = state.bars.get_or_init(|| {
            let layer = self.layer();
            [0., 1., 2., 3.].map(|i| {
                let bar = CALayer::layer();
                bar.setBounds(rect(0., 0., 3. * k, 18. * k));
                bar.setCornerRadius(1.5 * k);
                bar.setPosition(CGPoint::new((29. + 1.5 + 5. * i) * k, 14. * k));
                if let Some(layer) = &layer {
                    layer.addSublayer(&bar);
                }
                bar
            })
        });
        if bars[0].backgroundColor().is_none() {
            self.tint();
        }
        CATransaction::begin();
        CATransaction::setAnimationDuration(if look::calm() { 0. } else { 0.07 });
        for (i, bar) in bars.iter().enumerate() {
            // The middle ones reach higher.
            let part = level * (1.25 - (i as f64 - 1.5).abs() * 0.32);
            let part = part.clamp(0.14, 1.);
            bar.setAffineTransform(CGAffineTransform {
                a: 1.,
                b: 0.,
                c: 0.,
                d: part,
                tx: 0.,
                ty: 0.,
            });
        }
        CATransaction::commit();
    }
}
