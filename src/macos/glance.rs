//! A bigger look at a capture without opening it. The picture grows out of
//! where it is and goes back into it. Recordings play. `src/app/glance.rs` does
//! the same on Linux.
use super::{
    bar::quietly,
    button,
    look::{calm, rect},
    vision,
};
use crate::bar::{Inbox, Press, Tap, Turn};
use crate::{capture::Frame, media::Wake};
use anyhow::{Context, Result};
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, rc::Retained,
    runtime::AnyObject,
};
use objc2_app_kit::*;
use objc2_av_foundation::{AVPlayerItem, AVPlayerLayer, AVPlayerLooper, AVQueuePlayer};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{NSNumber, NSObjectProtocol, NSString, NSURL, NSValue};
use objc2_quartz_core::{
    CABasicAnimation, CALayer, CAMediaTiming, CAMediaTimingFunction, kCAFillModeForwards,
    kCAGravityResizeAspectFill,
};
use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    rc::Rc,
    time::{Duration, Instant},
};

const GROW: Duration = Duration::from_millis(320);
const SHRINK: Duration = Duration::from_millis(200);

struct Keys {
    inbox: Rc<Inbox>,
}

define_class!(
    // SAFETY: AppKit sends keys and the mouse on the main thread.
    #[unsafe(super=NSPanel)]
    #[thread_kind=MainThreadOnly]
    #[name="SnipbaraGlance"]
    #[ivars=Keys]
    struct Stage;
    unsafe impl NSObjectProtocol for Stage {}
    impl Stage {
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_key(&self)->bool {true}
        #[unsafe(method(mouseDown:))]
        fn down(&self,_e:&NSEvent) {self.send(Tap::Close);}
        #[unsafe(method(rightMouseDown:))]
        fn other(&self,_e:&NSEvent) {self.send(Tap::Close);}
        #[unsafe(method(cancelOperation:))]
        fn cancel(&self,_:Option<&AnyObject>) {self.send(Tap::Close);}
        #[unsafe(method(keyDown:))]
        fn key(&self,e:&NSEvent) {
            match e.keyCode() {
                _ if e.isARepeat() => {}
                49 | 53 => self.send(Tap::Close),
                36 | 76 => self.send(Tap::Edit),
                123 => self.turn(Turn::Back),
                124 => self.turn(Turn::On),
                115 => self.turn(Turn::First),
                119 => self.turn(Turn::Last),
                _ => {}
            }
        }
        #[unsafe(method(performKeyEquivalent:))]
        fn command(&self,e:&NSEvent)->bool {
            let held = e.modifierFlags().contains(NSEventModifierFlags::Command);
            let text = e.charactersIgnoringModifiers().map(|t| t.to_string());
            match text.as_deref().filter(|_| held) {
                Some("c") => self.send(Tap::Copy),
                Some("s") => self.send(Tap::Save),
                Some("e") => self.send(Tap::Edit),
                Some("w") => self.send(Tap::Close),
                _ => {}
            }
            // Nothing else should happen behind it.
            held
        }
    }
);

impl Stage {
    fn send(&self, tap: Tap) {
        self.ivars().inbox.send(Press::Card(tap));
    }

    /// The one beside it in the strip.
    fn turn(&self, turn: Turn) {
        self.ivars().inbox.send(Press::Turn(turn));
    }
}

/// All are kept until the picture is gone.
struct Movie {
    player: Retained<AVQueuePlayer>,
    layer: Retained<AVPlayerLayer>,
    _loop: Retained<AVPlayerLooper>,
}

pub struct Glance {
    panel: Retained<Stage>,
    dim: Retained<CALayer>,
    page: Retained<CALayer>,
    at: Cell<CGRect>,
    /// How large our own corners are.
    k: f64,
    /// Pixels in a point of the screen.
    sharp: f64,
    /// When it begins to play.
    plays: Cell<Instant>,
    path: RefCell<Option<PathBuf>>,
    movie: RefCell<Option<Movie>>,
    inbox: Rc<Inbox>,
    left: Cell<bool>,
}

fn slide(layer: &CALayer, path: &str, from: &AnyObject, to: &AnyObject, time: Duration) {
    let name = NSString::from_str(path);
    let slide = CABasicAnimation::animationWithKeyPath(Some(&name));
    // SAFETY: the callers pass values of the type that the path has.
    unsafe {
        slide.setFromValue(Some(from));
        slide.setToValue(Some(to));
    }
    slide.setDuration(time.as_secs_f64());
    let curve = CAMediaTimingFunction::functionWithControlPoints(0.2, 0.9, 0.3, 1.);
    slide.setTimingFunction(Some(&curve));
    slide.setRemovedOnCompletion(false);
    // SAFETY: an immutable Core Animation constant.
    slide.setFillMode(unsafe { kCAFillModeForwards });
    layer.addAnimation_forKey(&slide, Some(&name));
}

fn travel(layer: &CALayer, from: CGRect, to: CGRect, time: Duration) {
    let middle = |r: CGRect| {
        NSValue::new(CGPoint::new(
            r.origin.x + r.size.width / 2.,
            r.origin.y + r.size.height / 2.,
        ))
    };
    slide(layer, "position", &middle(from), &middle(to), time);
    let size = |r: CGRect| NSValue::new(r.size);
    slide(layer, "bounds.size", &size(from), &size(to), time);
}

impl Glance {
    /// `from` is where the small picture is on the screen.
    pub fn show(
        title: &str,
        picture: &Frame,
        movie: Option<PathBuf>,
        from: Option<CGRect>,
        k: f64,
        wake: Wake,
    ) -> Result<Self> {
        let mtm = MainThreadMarker::new().context("A look requires the main thread")?;
        let near = from.map_or_else(NSEvent::mouseLocation, |r| r.origin);
        let screen = super::card::home(mtm, near).context("No display available")?;
        let all = screen.frame();
        let inbox = Inbox::new(wake);
        let keys = Keys {
            inbox: inbox.clone(),
        };
        // SAFETY: NSPanel's designated initializer, on the main thread.
        let panel: Retained<Stage> = unsafe {
            msg_send![super(Stage::alloc(mtm).set_ivars(keys)),
            initWithContentRect:all,styleMask:NSWindowStyleMask::NonactivatingPanel,backing:NSBackingStoreType::Buffered,defer:false]
        };
        panel.setTitle(&NSString::from_str(&format!("Quick Look, {title}")));
        panel.setHidesOnDeactivate(false);
        panel.setCanHide(false);
        panel.setOpaque(false);
        panel.setHasShadow(false);
        panel.setBackgroundColor(Some(&NSColor::clearColor()));
        panel.setAnimationBehavior(NSWindowAnimationBehavior::None);
        panel.setLevel(NSMainMenuWindowLevel + 5);
        panel.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary
                | NSWindowCollectionBehavior::Stationary,
        );
        let view = NSView::initWithFrame(
            NSView::alloc(mtm),
            CGRect::new(CGPoint::default(), all.size),
        );
        let root = CALayer::layer();
        view.setLayer(Some(&root));
        view.setWantsLayer(true);
        panel.setContentView(Some(&view));

        let (dim, page) = (CALayer::layer(), CALayer::layer());
        quietly(|| {
            dim.setFrame(rect(0., 0., all.size.width, all.size.height));
            dim.setBackgroundColor(Some(&button::color(0, 0.5).CGColor()));
            page.setCornerRadius(16. * k);
            page.setMasksToBounds(true);
            page.setBackgroundColor(Some(&button::color(0x1e1e1e, 1.).CGColor()));
            // SAFETY: an immutable constant.
            page.setContentsGravity(unsafe { kCAGravityResizeAspectFill });
            root.addSublayer(&dim);
            root.addSublayer(&page);
        });
        let look = Self {
            panel,
            dim,
            page,
            at: Cell::default(),
            k,
            sharp: screen.backingScaleFactor(),
            plays: Cell::new(Instant::now()),
            path: RefCell::default(),
            movie: RefCell::default(),
            inbox,
            left: Cell::new(false),
        };
        look.put(picture, movie)?;
        look.panel.orderFrontRegardless();
        look.panel.makeKeyWindow();
        if !calm() {
            let at = look.at.get();
            look.plays.set(Instant::now() + GROW);
            let (none, whole) = (NSNumber::new_f64(0.), NSNumber::new_f64(1.));
            slide(&look.dim, "opacity", &none, &whole, SHRINK);
            let from = from.map_or_else(
                || {
                    let (dx, dy) = (at.size.width * 0.03, at.size.height * 0.03);
                    rect(
                        at.origin.x + dx,
                        at.origin.y + dy,
                        at.size.width - 2. * dx,
                        at.size.height - 2. * dy,
                    )
                },
                |r| look.inside(r),
            );
            travel(&look.page, from, at, GROW);
        }
        Ok(look)
    }

    /// Look at another one in the same place.
    pub fn turn(&self, title: &str, picture: &Frame, movie: Option<PathBuf>) -> Result<()> {
        let title = format!("Quick Look, {title}");
        self.panel.setTitle(&NSString::from_str(&title));
        self.stop();
        self.page.removeAllAnimations();
        self.plays.set(Instant::now());
        self.put(picture, movie)
    }

    /// This picture, as large as there is room for it.
    fn put(&self, picture: &Frame, movie: Option<PathBuf>) -> Result<()> {
        let sharp = self.sharp;
        let all = self.panel.frame().size;
        let (w, h) = (
            f64::from(picture.width()) / sharp,
            f64::from(picture.height()) / sharp,
        );
        let scale = (1.4_f64)
            .min(all.width * 0.74 / w)
            .min(all.height * 0.76 / h);
        let size = CGSize::new((w * scale).round(), (h * scale).round());
        let at = CGPoint::new(
            ((all.width - size.width) / 2.).round(),
            ((all.height - size.height) / 2.).round() + 8. * self.k,
        );
        let longest = (size.width.max(size.height) * sharp).ceil();
        let image = vision::image(picture.shrink(longest as u32))?;
        self.at.set(CGRect::new(at, size));
        quietly(|| {
            self.page.setFrame(self.at.get());
            // SAFETY: a layer accepts and retains a CGImage.
            unsafe {
                self.page
                    .setContents(Some(&*std::ptr::from_ref(&*image).cast::<AnyObject>()));
            }
        });
        self.path.replace(movie);
        Ok(())
    }

    /// From the screen to this panel.
    fn inside(&self, r: CGRect) -> CGRect {
        let own = self.panel.frame().origin;
        CGRect::new(CGPoint::new(r.origin.x - own.x, r.origin.y - own.y), r.size)
    }

    pub fn next(&self) -> Option<Press> {
        self.inbox.next()
    }

    /// A recording begins to play once its picture is in place.
    pub fn tick(&self) -> Option<Duration> {
        self.path.borrow().as_ref()?;
        let left = self.plays.get().saturating_duration_since(Instant::now());
        if !left.is_zero() {
            return Some(left);
        }
        let path = self.path.take()?;
        let mtm = MainThreadMarker::from(&*self.panel);
        let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
        // SAFETY: a file of our own, on the main thread. The looper and the
        // player live as long as the layer.
        unsafe {
            let item = AVPlayerItem::playerItemWithURL(&url, mtm);
            let player = AVQueuePlayer::new(mtm);
            let again = AVPlayerLooper::playerLooperWithPlayer_templateItem(&player, &item);
            let layer = AVPlayerLayer::playerLayerWithPlayer(Some(&player));
            quietly(|| {
                layer.setFrame(CGRect::new(CGPoint::default(), self.at.get().size));
                self.page.addSublayer(&layer);
            });
            player.play();
            self.movie.replace(Some(Movie {
                player,
                layer,
                _loop: again,
            }));
        }
        None
    }

    fn stop(&self) {
        if let Some(movie) = self.movie.take() {
            // SAFETY: on the main thread, where it was made.
            unsafe { movie.player.pause() };
            movie.layer.removeFromSuperlayer();
        }
    }

    /// Back into the small picture, or just away.
    pub fn close(self, to: Option<CGRect>) {
        self.stop();
        self.left.set(true);
        self.panel.setIgnoresMouseEvents(true);
        let time = if calm() { Duration::ZERO } else { SHRINK };
        if let Some(to) = to {
            travel(&self.page, self.at.get(), self.inside(to), time);
        }
        let panel = self.panel.clone();
        let gone = self.panel.clone();
        super::bar::ease(
            time,
            move || panel.animator().setAlphaValue(0.),
            Some(Box::new(move || gone.orderOut(None))),
        );
    }
}

impl Drop for Glance {
    fn drop(&mut self) {
        if !self.left.get() {
            self.stop();
            self.panel.orderOut(None);
        }
    }
}
