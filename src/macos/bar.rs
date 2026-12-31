//! One bar carries someone through a capture: choosing, counting down,
//! recording and "done". It changes its shape and never its identity. It
//! never activates Snipbara, and captures leave it out.
mod capy;
mod crew;
mod film;
mod find;
mod note;
mod part;
mod toast;
use super::{
    glide::{Feel, Glide},
    look::{self, Floor, Shade, calm, glass, rect},
    text::{Label, Weight, font},
};
use crate::bar::{Face, Inbox, Item, Mood, Name, Press, Reel, Tap, Turn, View};
use crate::reel;
use crate::{
    icons::Icon,
    media::Wake,
    parcel::{Outcome, Parcel},
    plan::Extra,
    spring::{COMES, ROOM},
};
use block2::RcBlock;
use capy::Capy;
pub use capy::{ghost, greeter, quietly};
use crew::Crew;
use film::Film;
use find::Find;
pub use note::Note;
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send, rc::Retained,
};
use objc2_app_kit::*;
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{NSNumber, NSObjectProtocol, NSString};
use objc2_quartz_core::{
    CABasicAnimation, CACurrentMediaTime, CALayer, CAMediaTiming, CAMediaTimingFunction,
    kCAFillModeBackwards,
};
pub use part::Part;
use snipbara_engine::AudioLevels;
use std::{
    cell::{Cell, RefCell},
    ptr::NonNull,
    rc::Rc,
    sync::Arc,
    time::Duration,
};
pub use toast::Toast;

const TALL: f64 = 60.;
const TAB: u16 = 48;
/// The most that is ever in the bar beside each other, at the usual size: a
/// recording of an area after a delay.
const WIDEST: f64 = 930.;

/// The keys that work while choosing.
pub fn letter(code: u16, text: Option<&str>) -> Option<Press> {
    let text = text?;
    if code == TAB {
        return Some(Press::Swap);
    }
    crate::bar::letter(text)
}

struct Keys {
    /// What moves along with it.
    crew: Option<Rc<Crew>>,
    inbox: Rc<Inbox>,
    wanted: Cell<bool>,
    name: Rc<Cell<Option<Name>>>,
    /// Typed before there was a field for it.
    early: RefCell<Vec<Retained<NSEvent>>>,
}

define_class!(
    // SAFETY: AppKit dispatches keys and focus on the main thread.
    #[unsafe(super=NSPanel)]
    #[thread_kind=MainThreadOnly]
    #[name="SnipbaraBarPanel"]
    #[ivars=Keys]
    struct Sill;
    unsafe impl NSObjectProtocol for Sill {}
    impl Sill {
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_key(&self)->bool {self.ivars().wanted.get()}
        // Every step of an animation comes through here.
        #[unsafe(method(setFrame:display:))]
        fn place(&self,frame:CGRect,display:bool) {
            // SAFETY: the same arguments go to the method of the superclass.
            let () = unsafe {msg_send![super(self),setFrame:frame,display:display]};
            if let Some(crew) = &self.ivars().crew {crew.change(|scene| scene.bar = frame);}
        }
        #[unsafe(method(keyDown:))]
        fn key(&self,e:&NSEvent) {self.typed(e);}
        // Before the menus get to see it.
        #[unsafe(method(performKeyEquivalent:))]
        fn command(&self,e:&NSEvent)->bool {
            // SAFETY: the same event goes to the superclass.
            self.commanded(e) || unsafe {msg_send![super(self),performKeyEquivalent:e]}
        }
        #[unsafe(method(resignKeyWindow))]
        fn left(&self) {
            // SAFETY: the superclass does its part first.
            let () = unsafe {msg_send![super(self),resignKeyWindow]};
            if self.ivars().name.get() == Some(Name::Reel) {self.ivars().inbox.send(Press::Left);}
        }
        #[unsafe(method(cancelOperation:))]
        fn cancel(&self,_:Option<&objc2::runtime::AnyObject>) {self.back();}
    }
);

impl Sill {
    fn back(&self) {
        let press = match self.ivars().name.get() {
            Some(Name::Rest) => Press::Away,
            Some(Name::Ask) => Press::Keep,
            Some(_) => Press::Step,
            None => return,
        };
        self.ivars().inbox.send(press);
    }

    /// What the captures from before can do with Command held.
    fn commanded(&self, e: &NSEvent) -> bool {
        let held = e.modifierFlags() & NSEventModifierFlags::DeviceIndependentFlagsMask;
        let held = held - (NSEventModifierFlags::CapsLock | NSEventModifierFlags::NumericPad);
        let held = held - NSEventModifierFlags::Function;
        if self.ivars().name.get() != Some(Name::Reel) || held != NSEventModifierFlags::Command {
            return false;
        }
        let text = e.charactersIgnoringModifiers().map(|t| t.to_string());
        // Someone who types edits the text first.
        if let Some(field) = self.typing() {
            let some = field.selectedRange().length > 0;
            // SAFETY: the sender may be nil.
            unsafe {
                match text.as_deref() {
                    Some("a") => field.selectAll(None),
                    Some("v") => field.paste(None),
                    Some("x") => field.cut(None),
                    Some("c") if some => field.copy(None),
                    _ if matches!(e.keyCode(), 51 | 117) => return false,
                    _ => return self.asked(e.keyCode(), text.as_deref()),
                }
            }
            return true;
        }
        self.asked(e.keyCode(), text.as_deref())
    }

    /// The field that has the keyboard.
    fn typing(&self) -> Option<Retained<NSText>> {
        self.firstResponder()?.downcast::<NSText>().ok()
    }

    fn asked(&self, code: u16, text: Option<&str>) -> bool {
        let press = match (code, text) {
            (51 | 117, _) => Press::Card(Tap::Trash),
            (_, Some("f")) => Press::Find,
            (_, Some("c")) => Press::Card(Tap::Copy),
            (_, Some("s")) => Press::Card(Tap::Save),
            (_, Some("e")) => Press::Card(Tap::Edit),
            (_, Some("w")) => Press::Step,
            _ => return false,
        };
        self.ivars().inbox.send(press);
        true
    }

    fn typed(&self, e: &NSEvent) {
        if self.ivars().name.get() == Some(Name::Reel) {
            let press = match e.keyCode() {
                123 => Press::Turn(Turn::Back),
                124 => Press::Turn(Turn::On),
                115 => Press::Turn(Turn::First),
                119 => Press::Turn(Turn::Last),
                _ if e.isARepeat() => return,
                53 => Press::Step,
                36 | 76 => Press::Card(Tap::Edit),
                49 => Press::Card(Tap::Look),
                51 | 117 => Press::Card(Tap::Trash),
                // Typing looks for something, like in Finder.
                _ if writes(e) => {
                    self.ivars().early.borrow_mut().push(e.retain());
                    Press::Find
                }
                _ => return,
            };
            return self.ivars().inbox.send(press);
        }
        let held = NSEventModifierFlags::Command | NSEventModifierFlags::Control;
        if e.modifierFlags().intersects(held) || e.isARepeat() {
            return;
        }
        let text = e.charactersIgnoringModifiers();
        let text = text.map(|t| t.to_string().to_lowercase());
        let press = match (e.keyCode(), self.ivars().name.get()) {
            (53, _) => return self.back(),
            (36 | 76, Some(Name::Ask)) => Press::Keep,
            (36 | 76, Some(Name::Count)) => Press::Now,
            (code, Some(Name::Rest)) => match letter(code, text.as_deref()) {
                Some(press) => press,
                None => return,
            },
            _ => return,
        };
        self.ivars().inbox.send(press);
    }
}

/// Whether a key adds to a text. An accent waits for its letter and has no
/// characters yet, and keys without a letter have one that nobody can read.
fn writes(e: &NSEvent) -> bool {
    let held = NSEventModifierFlags::Command | NSEventModifierFlags::Control;
    let text = e.characters().map(|t| t.to_string()).unwrap_or_default();
    let odd = |c: char| c.is_control() || ('\u{f700}'..='\u{f8ff}').contains(&c);
    !e.modifierFlags().intersects(held) && !text.contains(odd)
}

/// Something drawn that nobody presses.
enum Mark {
    /// Only holds other views.
    Blank,
    Rule,
    Well,
    Icon(Icon, Shade),
    /// What the captures from before lie on.
    Shelf,
}

pub struct Plain {
    mark: Mark,
    size: f64,
}

define_class!(
    // SAFETY: AppKit draws the view on the main thread.
    #[unsafe(super=NSView)]
    #[thread_kind=MainThreadOnly]
    #[name="SnipbaraBarMark"]
    #[ivars=Plain]
    pub struct Plate;
    unsafe impl NSObjectProtocol for Plate {}
    impl Plate {
        #[unsafe(method(isFlipped))]
        fn flipped(&self)->bool {true}
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self,_dirty:CGRect) {self.draw();}
        #[unsafe(method(viewDidChangeEffectiveAppearance))]
        fn changed(&self) {self.setNeedsDisplay(true);}
    }
);

impl Plate {
    fn new(mtm: MainThreadMarker, mark: Mark, size: f64) -> Retained<Self> {
        let plain = Plain { mark, size };
        let frame = CGRect::default();
        // SAFETY: NSView's designated initializer, on the main thread.
        unsafe { msg_send![super(Self::alloc(mtm).set_ivars(plain)), initWithFrame: frame] }
    }

    fn draw(&self) {
        let all = self.bounds();
        let k = self.ivars().size;
        match &self.ivars().mark {
            Mark::Blank => {}
            Mark::Rule => {
                Shade::Line.on(self).setFill();
                NSBezierPath::fillRect(all);
            }
            Mark::Well => {
                Shade::Fill.on(self).setFill();
                look::round(all, all.size.height / 2.).fill();
            }
            Mark::Shelf => {
                Shade::Fill.on(self).setFill();
                NSBezierPath::fillRect(all);
                Shade::Line.on(self).setFill();
                NSBezierPath::fillRect(rect(0., all.size.height - 0.5, all.size.width, 0.5));
            }
            Mark::Icon(icon, shade) => {
                let icon = look::icon(*icon, 18. * k, shade.now(self));
                if let Some(icon) = icon {
                    look::put(&icon, all);
                }
            }
        }
    }
}

enum Kept {
    Part(Retained<Part>),
    Rule(Retained<Plate>),
    Words(Label),
    Time(Label),
    Size(Label),
    Lamp(Lamp),
    Icon(Retained<Plate>, Icon),
    Quote(Label),
    Name(Retained<NSView>, [Label; 2]),
    Find(Find),
    Spring(Retained<Plate>),
}

struct Lamp {
    view: Retained<NSView>,
    dot: Retained<CALayer>,
    glow: Retained<CALayer>,
    /// Paused, and on a dark bar.
    drawn: Cell<Option<(bool, bool)>>,
}

impl Lamp {
    fn new(mtm: MainThreadMarker, k: f64) -> Self {
        let view = NSView::initWithFrame(NSView::alloc(mtm), rect(0., 0., 20. * k, 22. * k));
        let host = CALayer::layer();
        view.setLayer(Some(&host));
        view.setWantsLayer(true);
        let circle = |side: f64| {
            let layer = CALayer::layer();
            layer.setBounds(rect(0., 0., side * k, side * k));
            layer.setCornerRadius(side * k / 2.);
            layer.setPosition(CGPoint::new(5.5 * k, 11. * k));
            host.addSublayer(&layer);
            layer
        };
        let (glow, dot) = (circle(20.), circle(11.));
        Self {
            view,
            dot,
            glow,
            drawn: Cell::new(None),
        }
    }

    fn set(&self, paused: bool) {
        let now = Some((paused, look::dark(&self.view)));
        if self.drawn.replace(now) == now {
            return;
        }
        capy::quietly(|| {
            let shade = if paused { Shade::Faint } else { Shade::Light };
            let color = shade.on(&self.view).CGColor();
            self.dot.setBackgroundColor(Some(&color));
            self.glow.setBackgroundColor(Some(&color));
            self.glow.setOpacity(0.);
        });
        self.glow
            .removeAnimationForKey(&NSString::from_str("pulse"));
        if !paused {
            capy::pulse(&self.glow, "opacity", 0., 0.26);
        }
    }
}

impl Kept {
    fn view(&self) -> &NSView {
        match self {
            Self::Part(part) => part,
            Self::Rule(plate) | Self::Icon(plate, _) | Self::Spring(plate) => plate,
            Self::Name(view, _) => view,
            Self::Find(find) => &find.view,
            Self::Words(text) | Self::Time(text) | Self::Size(text) | Self::Quote(text) => {
                text.view()
            }
            Self::Lamp(lamp) => &lamp.view,
        }
    }

    fn fits(&self, item: &Item) -> bool {
        match (self, item) {
            (Self::Part(part), Item::Part(spec)) => part.is(spec),
            (Self::Rule(_), Item::Rule)
            | (Self::Words(_), Item::Words(_))
            | (Self::Time(_), Item::Time(_))
            | (Self::Size(_), Item::Size(_))
            | (Self::Quote(_), Item::Quote(_))
            | (Self::Name(..), Item::Name(..))
            | (Self::Find(_), Item::Find)
            | (Self::Spring(_), Item::Spring)
            | (Self::Lamp(_), Item::Lamp { .. }) => true,
            (Self::Icon(_, was), Item::Icon(is, _)) => was == is,
            _ => false,
        }
    }

    fn new(mtm: MainThreadMarker, item: &Item, k: f64, inbox: &Rc<Inbox>) -> Self {
        let text =
            |size, weight, shade: Shade| Label::new(mtm, &font(size * k, weight), &shade.living());
        match item {
            Item::Part(spec) => Self::Part(Part::new(mtm, spec.clone(), k, inbox.clone())),
            Item::Rule => Self::Rule(Plate::new(mtm, Mark::Rule, k)),
            Item::Words(_) => Self::Words(text(13., Weight::Bold, Shade::Ink)),
            Item::Time(_) => Self::Time(text(17., Weight::Bold, Shade::Ink)),
            Item::Size(_) => Self::Size(text(17., Weight::Regular, Shade::Sub)),
            Item::Lamp { .. } => Self::Lamp(Lamp::new(mtm, k)),
            Item::Icon(i, shade) => Self::Icon(Plate::new(mtm, Mark::Icon(*i, *shade), k), *i),
            Item::Quote(_) => Self::Quote(text(13., Weight::Regular, Shade::Sub)),
            Item::Find => Self::Find(Find::new(mtm, k, inbox.clone())),
            Item::Spring => Self::Spring(Plate::new(mtm, Mark::Blank, k)),
            Item::Name(..) => {
                let view = look::leaf(mtm, CGRect::default());
                let lines = [
                    text(13., Weight::Bold, Shade::Ink),
                    text(11., Weight::Regular, Shade::Sub),
                ];
                for line in &lines {
                    view.addSubview(line.view());
                }
                Self::Name(view, lines)
            }
        }
    }

    /// When the glass changes its width, it stays at the right end.
    fn keep_right(&self, right: bool) {
        self.view().setAutoresizingMask(if right {
            NSAutoresizingMaskOptions::ViewMinXMargin
        } else {
            NSAutoresizingMaskOptions::ViewNotSizable
        });
    }

    fn keeps_right(&self) -> bool {
        self.view().autoresizingMask() == NSAutoresizingMaskOptions::ViewMinXMargin
    }

    /// Show the item and return the size it needs.
    fn show(&self, item: &Item, k: f64) -> CGSize {
        // Room for a few more digits, so nothing moves while they change.
        let count = |label: &Label, text: &str, least: f64| {
            let CGSize { width, height } = label.say(text);
            CGSize::new(width.max((least * k).ceil()), height)
        };
        match (self, item) {
            (Self::Part(part), Item::Part(spec)) => {
                part.adopt(spec);
                part.space()
            }
            (Self::Rule(_), _) => CGSize::new(1., 30. * k),
            (Self::Words(label), Item::Words(text)) | (Self::Quote(label), Item::Quote(text)) => {
                label.say(text)
            }
            (Self::Time(label), Item::Time(text)) => count(label, text, 46.),
            (Self::Size(label), Item::Size(text)) => count(label, text, 86.),
            (Self::Lamp(lamp), Item::Lamp { paused }) => {
                lamp.set(*paused);
                lamp.view.frame().size
            }
            (Self::Name(view, lines), Item::Name(name, when)) => {
                Self::stack(view, [lines[0].say(name), lines[1].say(when)], lines)
            }
            (Self::Icon(..), _) => CGSize::new(18. * k, 18. * k),
            (Self::Find(find), _) => find.within(f64::MAX),
            _ => CGSize::default(),
        }
    }

    /// Make do with less room, if that is possible. News may take a few lines.
    fn within(&self, wide: f64) -> Option<CGSize> {
        match self {
            Self::Words(label) => Some(label.within(wide, 4)),
            Self::Quote(label) => Some(label.within(wide, 1)),
            Self::Name(view, lines) => Some(Self::stack(
                view,
                lines.each_ref().map(|l| l.within(wide, 1)),
                lines,
            )),
            Self::Find(find) => Some(find.within(wide)),
            _ => None,
        }
    }

    /// The name, and when that was below it.
    fn stack(view: &NSView, [a, b]: [CGSize; 2], lines: &[Label; 2]) -> CGSize {
        lines[0].put(0., 0.);
        lines[1].put(0., a.height);
        let size = CGSize::new(a.width.max(b.width), a.height + b.height);
        view.setFrameSize(size);
        size
    }
}

struct Row {
    name: Name,
    view: Retained<Plate>,
    kept: Vec<Kept>,
    /// How far each of them is from both ends.
    ends: Vec<(f64, f64)>,
    well: Retained<Plate>,
    size: CGSize,
    tall: f64,
    film: Option<Film>,
}

impl Row {
    fn new(mtm: MainThreadMarker, name: Name, k: f64, tall: f64) -> Self {
        let view = Plate::new(mtm, Mark::Blank, k);
        let well = Plate::new(mtm, Mark::Well, k);
        well.setHidden(true);
        view.addSubview(&well);
        Self {
            name,
            view,
            kept: vec![],
            ends: vec![],
            well,
            size: CGSize::default(),
            tall,
            film: None,
        }
    }

    /// Put pictures above the items. Returns how wide the row has to be.
    fn unroll(
        &mut self,
        mtm: MainThreadMarker,
        reel: &Reel,
        k: f64,
        most: f64,
        inbox: &Rc<Inbox>,
    ) -> f64 {
        // It never shrinks, or a search would pull it from side to side.
        let wide = (reel::all(reel) * k).clamp(reel::LONG.0 * k, reel::LONG.1 * k);
        let wide = wide.max(self.size.width).min(most);
        let film = self.film.get_or_insert_with(|| {
            let film = Film::new(mtm, k, inbox.clone());
            self.view.addSubview(&film.view);
            film
        });
        film.show(mtm, reel, wide);
        wide
    }

    /// Reuse every control that is still there, so nothing blinks. Each keeps
    /// to the end of the glass that it stays closer to. The others come and go
    /// where they are. A row with a spring needs to know how wide it is. No row
    /// gets wider than `most`.
    fn fill(
        &mut self,
        mtm: MainThreadMarker,
        items: &[Item],
        k: f64,
        wide: Option<f64>,
        most: f64,
        inbox: &Rc<Inbox>,
    ) {
        let again = !self.kept.is_empty();
        let ends = std::mem::take(&mut self.ends);
        let mut old: Vec<_> = std::mem::take(&mut self.kept)
            .into_iter()
            .zip(ends)
            .collect();
        let mut before = vec![];
        let (start, end) = match (self.name, items.first()) {
            (Name::Live, _) => (20., 12.),
            (Name::Done, _) => (22., 24.),
            (Name::News, _) => (14., 18.),
            (Name::Reel, Some(Item::Find)) => (12., 12.),
            (Name::Reel, _) => (24., 12.),
            (_, Some(Item::Words(_))) => (24., 12.),
            _ => (12., 12.),
        };
        let (mut own, mut sizes) = ((start + end) * k, vec![]);
        for (i, item) in items.iter().enumerate() {
            let (kept, ends) = match old.iter().position(|(k, _)| k.fits(item)) {
                Some(at) => {
                    let (kept, ends) = old.remove(at);
                    (kept, Some(ends))
                }
                None => {
                    let new = Kept::new(mtm, item, k, inbox);
                    self.view.addSubview(new.view());
                    if again {
                        new.view().setWantsLayer(true);
                        come(new.view(), ROOM);
                    }
                    (new, None)
                }
            };
            before.push(ends);
            let (left, right) = room(i.checked_sub(1).map(|i| &items[i]), item);
            let size = kept.show(item, k);
            own += size.width + (left + right) * k;
            sizes.push(size);
            self.kept.push(kept);
        }
        for (gone, _) in old {
            let gone = gone.view().retain();
            go(&gone.clone(), move || gone.removeFromSuperview());
        }
        // The words at the end make room for everything else.
        let most = wide.unwrap_or(most);
        for (kept, size) in self.kept.iter().zip(&mut sizes).rev() {
            if own <= most {
                break;
            }
            let less = (size.width - (own - most)).max(60. * k);
            if let Some(new) = kept.within(less) {
                own += new.width - size.width;
                *size = new;
            }
        }
        let fits = wide.map_or(most.min(WIDEST * k), |_| most);
        if cfg!(debug_assertions) && own > fits + 0.5 {
            let over = (own - fits) / k;
            snipbara_engine::note!("The bar is {over:.0} points too long for its box");
        }
        let wide = wide.unwrap_or(own).ceil();

        let tallest = sizes.iter().map(|s| s.height).fold(0., f64::max);
        let tall = (self.tall * k).max(tallest + 14. * k).ceil();
        let above = if self.film.is_some() {
            reel::TALL * k
        } else {
            0.
        };
        // Before anything has its place in it, or that would move along.
        self.size = CGSize::new(wide, above + tall);
        self.view.setFrameSize(self.size);
        let mut x = start * k;
        let mut halves: Option<(f64, f64)> = None;
        let mut right_end = false;
        for (i, (kept, size)) in self.kept.iter().zip(sizes).enumerate() {
            let item = &items[i];
            let (left, right) = room(i.checked_sub(1).map(|i| &items[i]), item);
            x += left * k;
            if matches!(item, Item::Spring) {
                x += (wide - own).max(0.);
            }
            let y = above + ((tall - size.height) / 2.).round();
            let place = CGRect::new(CGPoint::new(x.round(), y), size);
            kept.view().setFrame(place);
            let ends = (place.origin.x, wide - place.origin.x - size.width);
            if let Some(before) = before[i] {
                let (left, right) = ((ends.0 - before.0).abs(), (ends.1 - before.1).abs());
                right_end = left > right || left == right && kept.keeps_right();
            }
            kept.keep_right(right_end);
            self.ends.push(ends);
            if matches!(item, Item::Part(s) if s.face == Face::Half) {
                let (from, _) = halves.unwrap_or((x, x));
                halves = Some((from, x + size.width));
            }
            x += size.width + right * k;
        }
        self.well.setHidden(halves.is_none());
        if let Some((from, to)) = halves {
            let top = (tall - 36. * k) / 2.;
            self.well.setFrame(rect(from, top, to - from, 36. * k));
        }
    }

    /// From now on it is as wide as the glass, also while that grows. A new
    /// row stands still in the middle of it, and so do the pictures.
    fn follow(&self) {
        if self.film.is_none() {
            self.view
                .setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
        }
    }

    fn levels(&self, levels: AudioLevels) {
        // A quiet voice still moves the bars.
        let part = |peak: f32| f64::from((1. + peak.max(1e-4).log10() / 3.).clamp(0., 1.));
        for kept in &self.kept {
            match kept {
                Kept::Part(button) if button.meter() == Some(Extra::Microphone) => {
                    button.level(part(levels.microphone));
                }
                Kept::Part(button) if button.meter() == Some(Extra::System) => {
                    button.level(part(levels.system));
                }
                _ => {}
            }
        }
    }
}

/// Space before and after an item. The parts of one choice touch.
fn room(before: Option<&Item>, item: &Item) -> (f64, f64) {
    let face = |i: &Item| match i {
        Item::Part(spec) => Some(spec.face),
        _ => None,
    };
    let touching = |f: Option<Face>| matches!(f, Some(Face::Half | Face::Target));
    let (last, this) = (before.and_then(face), face(item));
    let mut left = match before {
        None => 0.,
        Some(_) if touching(this) && last == this => 0.,
        Some(_) => 4.,
    };
    let mut right = 0.;
    match item {
        Item::Rule => (left, right) = (left + 6., 6.),
        Item::Words(_) | Item::Quote(_) => right = 10.,
        Item::Icon(..) => right = 4.,
        Item::Part(spec) => match spec.face {
            Face::Shot => (left, right) = (left + 6., 8.),
            Face::Main | Face::Record => left += 4.,
            _ => {}
        },
        _ => {}
    }
    (left, right)
}

pub struct Bar {
    mtm: MainThreadMarker,
    pub inbox: Rc<Inbox>,
    pub size: f64,
    panel: Retained<Sill>,
    /// Takes the keys while the bar asks something or someone draws. A panel
    /// can only give them back by leaving the screen, and nobody sees this
    /// one go.
    ear: Retained<Sill>,
    floor: Retained<Floor>,
    row: RefCell<Option<Row>>,
    glide: Retained<Glide>,
    crew: Rc<Crew>,
    /// What it shows now.
    view: RefCell<Option<View>>,
    /// Middle of its lower edge, once someone dragged it.
    moved: Cell<Option<CGPoint>>,
}

/// Move with a quick start and a soft end, or at once.
pub fn ease(time: Duration, change: impl Fn(), then: Option<Box<dyn Fn()>>) {
    let time = if calm() { 0. } else { time.as_secs_f64() };
    let block = RcBlock::new(move |context: NonNull<NSAnimationContext>| {
        // SAFETY: AppKit passes the current context.
        let context = unsafe { context.as_ref() };
        context.setDuration(time);
        let curve = CAMediaTimingFunction::functionWithControlPoints(0.2, 0.9, 0.3, 1.);
        context.setTimingFunction(Some(&curve));
        change();
    });
    match then {
        Some(then) => {
            let then = RcBlock::new(then);
            NSAnimationContext::runAnimationGroup_completionHandler(&block, Some(&then));
        }
        None => NSAnimationContext::runAnimationGroup(&block),
    }
}

/// Bring in a small panel of its own from just below its place.
fn arrive(mtm: MainThreadMarker, panel: &NSPanel, end: CGRect) -> Retained<Glide> {
    let own = panel.retain();
    let glide = Glide::new(mtm, panel.frame(), 0., move |frame, seen| {
        own.setFrameOrigin(frame.origin);
        own.setAlphaValue(seen);
    });
    if let Some(view) = panel.contentView() {
        glide.to(&view, end, 1., Feel::SETTLE, None);
    }
    glide
}

/// Fade it where it is.
fn leave(panel: &NSPanel, glide: &Glide) {
    panel.setIgnoresMouseEvents(true);
    let gone = panel.retain();
    if let Some(view) = panel.contentView() {
        let end = Box::new(move || gone.orderOut(None));
        glide.to(&view, glide.now(), 0., Feel::QUICK, Some(end));
    }
}

/// What is new on the glass shows up after some seconds. Core Animation draws
/// it, whatever the app is busy with.
fn come(view: &NSView, after: f64) {
    let Some(layer) = view.layer().filter(|_| !calm()) else {
        return;
    };
    let path = NSString::from_str("opacity");
    let part = CABasicAnimation::animationWithKeyPath(Some(&path));
    // SAFETY: numbers fit an opacity.
    unsafe {
        part.setFromValue(Some(&NSNumber::new_f64(0.)));
        part.setToValue(Some(&NSNumber::new_f64(1.)));
        part.setFillMode(kCAFillModeBackwards);
    }
    part.setDuration(COMES);
    part.setBeginTime(CACurrentMediaTime() + after);
    layer.addAnimation_forKey(&part, Some(&path));
}

/// What was on the glass fades out.
fn go(old: &NSView, then: impl Fn() + 'static) {
    if let Some(layer) = old.layer() {
        // It may not have been all there yet.
        // SAFETY: only read, on the main thread, before anything changes.
        let now = unsafe { layer.presentationLayer() }.map_or(1., |l| l.opacity());
        layer.removeAllAnimations();
        old.setAlphaValue(f64::from(now));
    }
    let view = old.retain();
    ease(
        Duration::from_millis(90),
        move || view.animator().setAlphaValue(0.),
        Some(Box::new(then)),
    );
}

/// The largest size of the interface that fits every display. The editor's
/// window needs less than the bar.
pub fn largest() -> f64 {
    let Some(mtm) = MainThreadMarker::new() else {
        return 1.;
    };
    let wide = NSScreen::screens(mtm)
        .into_iter()
        .map(|s| s.frame().size.width);
    (wide.fold(f64::INFINITY, f64::min) - 40.) / WIDEST
}

/// The display under a point, or the one closest to it.
pub fn screen_at(mtm: MainThreadMarker, p: CGPoint) -> Option<Retained<NSScreen>> {
    let off = |s: &NSScreen| {
        let CGRect { origin, size } = s.frame();
        let x = (origin.x - p.x).max(p.x - origin.x - size.width);
        let y = (origin.y - p.y).max(p.y - origin.y - size.height);
        x.max(0.).hypot(y.max(0.))
    };
    let screens = NSScreen::screens(mtm).into_iter();
    screens.min_by(|a, b| off(a).total_cmp(&off(b)))
}

/// Whether the mouse button is down.
fn held() -> bool {
    NSEvent::pressedMouseButtons() & 1 != 0
}

/// Put the glass there and what is on it in the middle of its lower edge. So
/// the buttons stay where they are while the glass grows above them.
fn put(panel: &NSPanel, floor: &NSView, to: CGRect) {
    let half = |v: f64| (v * 2.).round() / 2.;
    // Both sides move alike, or everything between them would tremble.
    let middle = half(to.origin.x + to.size.width / 2.);
    let wide = half(to.size.width / 2.);
    let (low, tall) = (half(to.origin.y), half(to.size.height));
    let at = rect(middle - wide, low, wide * 2., tall);
    if panel.frame() != at {
        panel.setFrame_display(at, true);
    }
    for row in floor.subviews() {
        let mut size = row.frame().size;
        if row.autoresizingMask() == NSAutoresizingMaskOptions::ViewWidthSizable {
            size.width = wide * 2.;
            row.setFrameSize(size);
        }
        row.setFrameOrigin(CGPoint::new(wide - size.width / 2., tall - size.height));
    }
}

impl Bar {
    pub fn new(size: f64, wake: Wake) -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        let inbox = Inbox::new(wake);
        let crew = Rc::new(Crew::new(mtm, size));
        let name = Rc::new(Cell::new(None));
        let new = |frame: CGRect, crew: Option<Rc<Crew>>, wanted: bool| -> Retained<Sill> {
            let keys = Keys {
                crew,
                inbox: inbox.clone(),
                wanted: Cell::new(wanted),
                name: name.clone(),
                early: RefCell::default(),
            };
            // SAFETY: NSPanel's designated initializer, on the main thread.
            unsafe {
                msg_send![super(Sill::alloc(mtm).set_ivars(keys)),
                initWithContentRect:frame,styleMask:NSWindowStyleMask::NonactivatingPanel,backing:NSBackingStoreType::Buffered,defer:false]
            }
        };
        let frame = rect(0., 0., 200. * size, TALL * size);
        let panel = new(frame, Some(crew.clone()), false);
        let ear = new(rect(0., 0., 1., 1.), None, true);
        ear.setHidesOnDeactivate(false);
        ear.setCanHide(false);
        ear.setOpaque(false);
        ear.setHasShadow(false);
        ear.setBackgroundColor(Some(&NSColor::clearColor()));
        ear.setIgnoresMouseEvents(true);
        ear.setAnimationBehavior(NSWindowAnimationBehavior::None);
        ear.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary,
        );
        panel.setTitle(&NSString::from_str("Snipbara"));
        panel.setHidesOnDeactivate(false);
        panel.setCanHide(false);
        panel.setOpaque(false);
        panel.setHasShadow(true);
        panel.setBackgroundColor(Some(&NSColor::clearColor()));
        panel.setMovableByWindowBackground(true);
        panel.setAllowsToolTipsWhenApplicationIsInactive(true);
        panel.setAnimationBehavior(NSWindowAnimationBehavior::None);
        panel.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary
                | NSWindowCollectionBehavior::Stationary,
        );
        let (outer, floor) = glass(mtm, frame.size, TALL * size / 2.);
        panel.setContentView(Some(&outer));
        let (own, ground, friends) = (panel.clone(), floor.clone(), crew.clone());
        let glide = Glide::new(mtm, frame, 0., move |f, seen| {
            put(&own, &ground, f);
            for panel in [&**own, &friends.capy.panel] {
                if panel.alphaValue() != seen {
                    panel.setAlphaValue(seen);
                }
            }
        });
        Some(Self {
            mtm,
            inbox,
            size,
            panel,
            ear,
            floor,
            row: RefCell::new(None),
            glide,
            crew,
            view: RefCell::new(None),
            moved: Cell::new(None),
        })
    }

    /// Whether anything is on screen.
    pub fn shown(&self) -> Option<Name> {
        self.view.borrow().as_ref().map(|v| v.name)
    }

    /// Where it is, for what has to stay clear of it.
    pub fn frame(&self) -> Option<CGRect> {
        self.shown()?;
        Some(if self.glide.moving() {
            self.glide.end()
        } else {
            self.panel.frame()
        })
    }

    pub fn levels(&self, levels: AudioLevels) {
        if let Some(row) = &*self.row.borrow() {
            row.levels(levels);
        }
    }

    /// The button for this, to open a menu from.
    pub fn button(&self, press: Press) -> Option<Retained<NSView>> {
        let row = self.row.borrow();
        row.as_ref()?.kept.iter().find_map(|kept| match kept {
            Kept::Part(part) if part.press() == press => Some(Retained::into_super(
                Retained::into_super(Retained::into_super(part.clone())),
            )),
            _ => None,
        })
    }

    /// The pictures of the captures from before.
    fn film<T>(&self, ask: impl FnOnce(&Film) -> T) -> Option<T> {
        self.row.borrow().as_ref()?.film.as_ref().map(ask)
    }

    pub fn offer(&self, index: usize, parcel: &Arc<Parcel>) {
        self.film(|f| f.offer(index, parcel));
    }

    pub fn dragging(&self) -> bool {
        self.film(Film::dragging).unwrap_or(false)
    }

    pub fn dropped(&self) -> Option<Outcome> {
        self.film(Film::dropped)?
    }

    /// On to older captures, or back to newer ones.
    pub fn page(&self, on: bool) {
        self.film(|f| f.page(on));
    }

    /// Take the keys again, after a look at a capture.
    pub fn listen(&self) {
        self.panel.makeKeyWindow();
    }

    pub fn has_keys(&self) -> bool {
        self.panel.isKeyWindow()
    }

    fn find<T>(&self, ask: impl FnOnce(&Find) -> T) -> Option<T> {
        let row = self.row.borrow();
        let mut kept = row.as_ref()?.kept.iter();
        kept.find_map(|kept| match kept {
            Kept::Find(find) => Some(find),
            _ => None,
        })
        .map(ask)
    }

    /// What someone looks for.
    pub fn query(&self) -> Option<String> {
        self.find(Find::text)
    }

    /// Type into the field again.
    pub fn seek(&self) {
        self.find(Find::listen);
        // The field gets them as if they were pressed now, so accents and
        // other ways to write work as well.
        let early = self.panel.ivars().early.take();
        early.iter().for_each(|e| self.panel.sendEvent(e));
    }

    pub fn picture(&self, index: usize) -> Option<CGRect> {
        self.film(|f| f.place(index))?
    }

    /// An open menu keeps the pointer to itself, so nobody said where it went.
    pub fn menu_closed(&self) {
        if let Some(row) = &*self.row.borrow() {
            for kept in &row.kept {
                if let Kept::Part(part) = kept {
                    part.look_again();
                }
            }
        }
    }

    /// Show this, or nothing.
    pub fn sync(&self, view: Option<View>) {
        match view {
            None => self.hide(),
            Some(view) if self.view.borrow().as_ref() == Some(&view) => {}
            Some(view) => self.show(view),
        }
    }

    /// The keys came here instead of to the app in front.
    fn listening(&self) -> bool {
        let view = self.view.borrow();
        view.as_ref()
            .is_some_and(|v| v.keyed && !matches!(v.name, Name::Rest | Name::Reel))
    }

    /// Someone dragged it since it came to rest. True while they still do,
    /// and then nothing else may move it.
    fn notice_drag(&self) -> bool {
        let (now, then) = (self.panel.frame(), self.glide.end());
        let off = (now.origin.x - then.origin.x).hypot(now.origin.y - then.origin.y);
        if self.glide.moving() || off <= 2. {
            return false;
        }
        if held() {
            return true;
        }
        let middle = now.origin.x + now.size.width / 2.;
        self.moved.set(Some(CGPoint::new(middle, now.origin.y)));
        self.glide.jump(now, 1.);
        false
    }

    fn show(&self, view: View) {
        let first = self.view.borrow().is_none();
        if first {
            self.moved.set(None);
        }
        let dragged = !first && self.notice_drag();
        let k = self.size;
        let area = view.avoid.map(|r| {
            CGPoint::new(
                r.origin.x + r.size.width / 2.,
                r.origin.y + r.size.height / 2.,
            )
        });
        // It stays on the display that someone dragged it to.
        let moved = self.moved.get();
        let moved = moved.map(|at| CGPoint::new(at.x, at.y + TALL * k / 2.));
        let screen = match moved.or(area) {
            None if !first && !self.crew.scene().screen.is_empty() => None,
            at => screen_at(self.mtm, at.unwrap_or_else(NSEvent::mouseLocation)),
        };
        if let Some(screen) = screen {
            let screen = screen.frame();
            self.crew.change(|scene| scene.screen = screen);
        }

        let same = self
            .row
            .borrow()
            .as_ref()
            .is_some_and(|r| r.name == view.name);
        let mut slot = self.row.borrow_mut();
        let gone = (!same).then(|| slot.take()).flatten();
        let row = slot.get_or_insert_with(|| Row::new(self.mtm, view.name, k, TALL));
        if same && !self.glide.moving() {
            row.follow();
        }
        let most = self.crew.scene().screen.size.width - 40.;
        let wide = view
            .reel
            .as_ref()
            .map(|reel| row.unroll(self.mtm, reel, k, most, &self.inbox));
        row.fill(self.mtm, &view.items, k, wide, most, &self.inbox);
        if !same {
            row.levels(AudioLevels::default());
        }
        let size = row.size;
        let content = row.view.clone();
        drop(slot);
        if !same {
            content.setWantsLayer(true);
            self.floor.addSubview(&content);
        }
        let now = if dragged {
            self.panel.frame()
        } else {
            self.glide.now()
        };
        put(&self.panel, &self.floor, now);

        let keys = self.panel.ivars();
        keys.name.set(Some(view.name));
        // At rest it is a panel like any other, with buttons to tab through.
        let own = view.keyed && matches!(view.name, Name::Rest | Name::Reel);
        keys.wanted.set(own);
        let ear = view.keyed && !own;
        if !ear {
            self.ear.orderOut(None);
        } else if !self.listening() {
            // Only once, or typing in another app would be cut off.
            self.ear.setFrameOrigin(self.glide.end().origin);
            self.ear.orderFrontRegardless();
            self.ear.makeKeyWindow();
        }
        self.crew.capy.feel(view.mood);
        self.crew.change(|scene| scene.avoid = view.avoid);
        self.crew.say(&view.hint);
        self.floor.warn(view.warn);
        let aside = view.aside;
        let mut place = CGRect::new(self.spot(size, view.avoid), size);
        if aside {
            place.origin.y -= 20.;
        }
        let level = if view.above {
            NSMainMenuWindowLevel + 4
        } else {
            NSStatusWindowLevel
        };
        for panel in [&**self.panel, &self.crew.capy.panel, &self.crew.slip] {
            panel.setLevel(level);
        }
        if first {
            self.appear(place);
        }
        let hint = !view.hint.is_empty() && !aside;
        let took_keys = own && self.view.borrow().as_ref().is_none_or(|v| !v.keyed);
        let finding = view.items.contains(&Item::Find);
        let found = self
            .view
            .borrow()
            .as_ref()
            .is_some_and(|v| v.items.contains(&Item::Find));
        self.view.replace(Some(view));

        self.panel.setIgnoresMouseEvents(aside);
        let feel = if first { Feel::SOFT } else { Feel::SETTLE };
        let seen = if aside { 0. } else { 1. };
        if !dragged {
            self.glide.to(&self.floor, place, seen, feel, None);
        }
        let slip = self.crew.slip.clone();
        ease(
            Duration::from_millis(160),
            move || slip.animator().setAlphaValue(if hint { 1. } else { 0. }),
            None,
        );
        if !same && !first {
            come(&content, 0.03);
        }
        if let Some(gone) = gone {
            go(&gone.view.clone(), move || gone.view.removeFromSuperview());
        }
        if took_keys {
            self.panel.makeKeyWindow();
            // Tab goes to the first button. Until then none has a ring.
            self.panel.makeFirstResponder(None);
        }
        if finding && !found {
            self.seek();
        } else if found && !finding && own {
            self.panel.makeFirstResponder(None);
        }
    }

    fn appear(&self, place: CGRect) {
        if self.panel.isVisible() {
            // It was on its way out and turns around.
            return;
        }
        let mut below = place;
        below.origin.y -= 46.;
        self.crew.slip.setAlphaValue(0.);
        self.glide.jump(below, 0.);
        self.panel.orderFrontRegardless();
        for friend in [&self.crew.slip, &self.crew.capy.panel] {
            // SAFETY: the bar and its companions live equally long.
            unsafe {
                self.panel
                    .addChildWindow_ordered(friend, NSWindowOrderingMode::Above);
            }
        }
    }

    fn hide(&self) {
        if self.view.take().is_none() {
            return;
        }
        let keys = self.panel.ivars();
        keys.name.set(None);
        keys.wanted.set(false);
        self.ear.orderOut(None);
        self.crew.capy.feel(Mood::Away);
        self.panel.setIgnoresMouseEvents(true);
        let hint = self.crew.slip.clone();
        ease(
            Duration::from_millis(90),
            move || hint.animator().setAlphaValue(0.),
            None,
        );
        if self.notice_drag() {
            self.glide.jump(self.panel.frame(), 1.);
        }
        let mut below = self.glide.end();
        below.origin.y -= 40.;
        let (end, friends) = (self.panel.clone(), self.crew.clone());
        // Only if nothing brought it back by then.
        let gone = move || {
            for friend in [&friends.capy.panel, &friends.slip] {
                end.removeChildWindow(friend);
                friend.orderOut(None);
            }
            end.orderOut(None);
        };
        self.glide
            .to(&self.floor, below, 0., Feel::QUICK, Some(Box::new(gone)));
    }

    /// Lower edge and left side: in the middle of the bottom, unless that
    /// would be on the chosen area and there is room around it.
    fn spot(&self, size: CGSize, avoid: Option<CGRect>) -> CGPoint {
        let all = self.crew.scene().screen;
        let middle = CGPoint::new(
            all.origin.x + all.size.width / 2.,
            all.origin.y + all.size.height / 2.,
        );
        let clear = screen_at(self.mtm, middle).map_or(all, |s| s.visibleFrame());
        let (w, h) = (size.width, size.height);
        let (left, right) = (all.origin.x + 8., all.origin.x + all.size.width - 8.);
        let inside = |x: f64| x.clamp(left, (right - w).max(left)).round();
        let head = capy::TALL * self.size;
        if let Some(at) = self.moved.get() {
            let top = all.origin.y + all.size.height - h - head;
            let y = at.y.clamp(all.origin.y + 8., top);
            return CGPoint::new(inside(at.x - w / 2.), y.round());
        }
        let low = (all.origin.y + 34.).max(clear.origin.y + 14.);
        let (mut x, mut y) = (middle.x - w / 2., low);
        if let Some(r) = avoid
            && r.origin.x < x + w
            && r.origin.x + r.size.width > x
            && r.origin.y < low + h + 6.
        {
            let (end, top) = (r.origin.x + r.size.width, r.origin.y + r.size.height);
            // Lower, then aside, then above it. An area with no room around
            // it keeps the bar where it was.
            if r.origin.y >= clear.origin.y + h + 16. {
                y = clear.origin.y + 8.;
            } else if r.origin.x - 12. - w >= left {
                x = r.origin.x - 12. - w;
            } else if end + 12. + w <= right {
                x = end + 12.;
            } else if top + 44. + h + head + 50. <= clear.origin.y + clear.size.height {
                y = top + 44.;
            }
        }
        CGPoint::new(inside(x), y.round())
    }
}

impl Drop for Bar {
    fn drop(&mut self) {
        for panel in [&self.crew.capy.panel, &self.crew.slip, &**self.panel] {
            panel.orderOut(None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{bar::part, icons::Icon, macos::testing::on_main};

    /// On a small display with large text the strip is short. The field to
    /// search in kept its length, and that pushed Copy over the edge.
    #[test]
    fn a_search_leaves_room_for_the_buttons() {
        on_main(|mtm| {
            let inbox = Inbox::new(std::sync::Arc::new(|| {}));
            let mut row = Row::new(mtm, Name::Reel, 1., 60.);
            let button = |tap, face, icon, name, keys| {
                Item::Part(part(Press::Card(tap), face, icon, name, "").keys(keys))
            };
            let items = [
                Item::Find,
                Item::Spring,
                button(Tap::More, Face::Round, Some(Icon::More), "", ""),
                button(Tap::Look, Face::Plain, None, "Quick Look", "Space"),
                button(Tap::Edit, Face::Plain, None, "Edit", "⏎"),
                button(Tap::Copy, Face::Main, Some(Icon::Copy), "Copy", "⌘C"),
            ];
            let mut find = 0.;
            for wide in [620., 900.] {
                row.fill(mtm, &items, 1., Some(wide), 900., &inbox);
                let last = row.kept[5].view().frame();
                assert!(last.origin.x + last.size.width <= wide - 11.5);
                // It takes all of its room back.
                let now = row.kept[0].view().frame().size.width;
                assert!(now > find);
                find = now;
            }
        });
    }

    /// Everything jumped to its new place while the glass was still growing,
    /// so the button at its end was cut off.
    #[test]
    fn the_glass_takes_its_buttons_along() {
        on_main(|mtm| {
            let inbox = Inbox::new(std::sync::Arc::new(|| {}));
            let mut row = Row::new(mtm, Name::Pick, 1., TALL);
            let button = |press| Item::Part(part(press, Face::Round, Some(Icon::More), "", ""));
            let two = [button(Press::Shots), button(Press::Away)];
            row.fill(mtm, &two, 1., None, 900., &inbox);
            let old = row.size;
            row.follow();
            let three = [button(Press::Shots), button(Press::Go), button(Press::Away)];
            row.fill(mtm, &three, 1., None, 900., &inbox);
            assert!(row.size.width > old.width);
            let ends = |row: &Row| {
                let wide = row.view.frame().size.width;
                let (first, last) = (row.kept[0].view().frame(), row.kept[2].view().frame());
                (first.origin.x, wide - last.origin.x - last.size.width)
            };
            let there = ends(&row);
            for wide in [old.width, row.size.width] {
                row.view.setFrameSize(CGSize::new(wide, old.height));
                assert_eq!(ends(&row), there);
            }
        });
    }
}
