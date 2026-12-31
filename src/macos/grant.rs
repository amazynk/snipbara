//! Permissions that only System Settings gives. A small panel stays below its
//! window and says what to turn on. Dragging the app into the list would be
//! another way, but macOS 27.3 refuses the drop.
use super::{
    button::{self, Flat},
    text::{Label, Weight, font},
};
use crate::{icons::Icon, media::Wake};
use anyhow::{Context, Result, bail};
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, rc::Retained,
    runtime::AnyObject, sel,
};
use objc2_app_kit::*;
use objc2_core_foundation::{CFDictionary, CFNumber, CFString, CFType, CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
    CGDisplayBounds, CGMainDisplayID, CGRectMakeWithDictionaryRepresentation,
    CGRequestScreenCaptureAccess, CGWindowListCopyWindowInfo, CGWindowListOption, kCGWindowBounds,
    kCGWindowOwnerPID,
};
use objc2_foundation::{NSBundle, NSObjectProtocol, NSString, NSURL};
use objc2_quartz_core::CALayer;
use std::{
    cell::Cell,
    path::PathBuf,
    time::{Duration, Instant},
};

const WIDTH: f64 = 400.;
const HEIGHT: f64 = 112.;
/// The list is to the right of System Settings' own sidebar.
const SIDEBAR: f64 = 225.;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Need {
    Screen,
    /// See shortcuts that are pressed in other apps.
    Shortcuts,
    /// Scroll a page in another app.
    Scroll,
}

impl Need {
    pub const fn pane(self) -> &'static str {
        match self {
            Self::Screen => "Privacy_ScreenCapture",
            Self::Shortcuts => "Privacy_ListenEvent",
            Self::Scroll => "Privacy_Accessibility",
        }
    }

    fn met(self) -> bool {
        match self {
            Self::Screen => super::may_capture(),
            Self::Shortcuts => super::typing::allowed(),
            Self::Scroll => super::wheel::allowed(),
        }
    }

    /// Have macOS put Snipbara on the list. It also shows a question of its
    /// own, but only the first time.
    pub fn ask(self) {
        match self {
            Self::Screen => {
                CGRequestScreenCaptureAccess();
            }
            Self::Shortcuts => super::typing::ask(),
            Self::Scroll => super::wheel::ask(),
        }
    }

    /// macOS applies the others to apps that are already open.
    fn reopens(self) -> bool {
        self != Self::Scroll
    }
}

/// Show a list under Privacy & Security.
pub fn open_settings(pane: &str) {
    let link = format!("x-apple.systempreferences:com.apple.preference.security?{pane}");
    if let Some(url) = NSURL::URLWithString(&NSString::from_str(&link)) {
        NSWorkspace::sharedWorkspace().openURL(&url);
    }
}

/// The packaged app. A plain build has nothing to put on the list.
fn bundle() -> Result<PathBuf> {
    let path = PathBuf::from(NSBundle::mainBundle().bundlePath().to_string());
    if path.extension().is_none_or(|e| e != "app") {
        bail!("Open Snipbara.app to allow this");
    }
    Ok(path)
}

pub fn packaged() -> bool {
    bundle().is_ok()
}

/// Open Snipbara again once this process has ended.
pub fn reopen() -> Result<()> {
    std::process::Command::new("/bin/sh")
        .arg("-c")
        .arg("while /bin/kill -0 \"$0\" 2>/dev/null; do /bin/sleep 0.1; done; exec /usr/bin/open \"$1\"")
        .arg(std::process::id().to_string())
        .arg(bundle()?)
        .spawn()
        .context("Could not reopen Snipbara")?;
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Step {
    /// Ask again after this long.
    Waiting(Duration),
    Allowed,
    Reopen,
    Closed,
}

struct State {
    wake: Wake,
    /// The button that was pressed.
    chosen: Cell<Option<Step>>,
}

define_class!(
    // SAFETY: AppKit sends input to this view on the main thread.
    #[unsafe(super=NSView)]
    #[thread_kind=MainThreadOnly]
    #[name="SnipbaraGrantView"]
    #[ivars=State]
    struct Board;
    unsafe impl NSObjectProtocol for Board {}
    impl Board {
        #[unsafe(method(snipbaraClose:))]
        fn close(&self,_sender:Option<&AnyObject>) {self.choose(Step::Closed);}
        #[unsafe(method(snipbaraReopen:))]
        fn reopen(&self,_sender:Option<&AnyObject>) {self.choose(Step::Reopen);}
    }
);

impl Board {
    fn choose(&self, step: Step) {
        self.ivars().chosen.set(Some(step));
        (self.ivars().wake)();
    }
}

pub struct Guide {
    need: Need,
    panel: Retained<NSPanel>,
    view: Retained<Board>,
    opened: Instant,
    /// When macOS was last asked about the permission.
    asked: Cell<Instant>,
    /// System Settings was on screen.
    seen: Cell<bool>,
}

impl Guide {
    /// It appears once System Settings does.
    pub fn show(need: Need, enlarged: f64, wake: Wake) -> Result<Self> {
        let mtm = MainThreadMarker::new().context("The panel needs the main thread")?;
        let k = enlarged;
        let size = CGSize::new(WIDTH * k, HEIGHT * k);
        let local = CGRect::new(CGPoint::default(), size);
        let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
            NSPanel::alloc(mtm),
            local,
            NSWindowStyleMask::NonactivatingPanel,
            NSBackingStoreType::Buffered,
            false,
        );
        panel.setTitle(&NSString::from_str("Allow Snipbara"));
        panel.setHidesOnDeactivate(false);
        panel.setBecomesKeyOnlyIfNeeded(true);
        panel.setOpaque(false);
        panel.setBackgroundColor(Some(&NSColor::clearColor()));
        panel.setLevel(NSFloatingWindowLevel);
        panel.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary,
        );
        let state = State {
            wake,
            chosen: Cell::new(None),
        };
        // SAFETY: NSView's designated initializer, on the main thread.
        let view: Retained<Board> =
            unsafe { msg_send![super(Board::alloc(mtm).set_ivars(state)), initWithFrame: local] };
        view.setLayer(Some(&button::surface(14. * k)));
        view.setWantsLayer(true);
        // Measured from the top left corner.
        let place = |x: f64, y: f64, w: f64, h: f64| {
            CGRect::new(
                CGPoint::new(x * k, (HEIGHT - y - h) * k),
                CGSize::new(w * k, h * k),
            )
        };
        // Each line ends where its box does.
        let text = |s: &str, at: CGRect, points: f64, white: f64| {
            let words = font(points * k, Weight::Medium);
            let label = Label::new(mtm, &words, &button::color(0xffffff, white));
            label.say(s);
            let own = label.within(at.size.width, 1);
            label.put(at.origin.x, at.origin.y + at.size.height - own.height);
            view.addSubview(label.view());
        };
        text(
            if need.reopens() {
                "Turn on Snipbara above, then reopen it"
            } else {
                "Turn on Snipbara in the list above"
            },
            place(16., 14., WIDTH - 60., 20.),
            14.,
            0.96,
        );
        let tile = CALayer::layer();
        tile.setFrame(place(12., 44., WIDTH - 24., 56.));
        tile.setCornerRadius(10. * k);
        tile.setBackgroundColor(Some(&button::color(0xffffff, 0.1).CGColor()));
        let icon = CALayer::layer();
        icon.setFrame(CGRect::new(
            CGPoint::new(10. * k, 10. * k),
            CGSize::new(36. * k, 36. * k),
        ));
        if let Some(image) = super::app().applicationIconImage() {
            // SAFETY: a layer accepts and retains an NSImage.
            unsafe { icon.setContents(Some(&image)) };
        }
        tile.addSublayer(&icon);
        if let Some(layer) = view.layer() {
            layer.addSublayer(&tile);
        }
        text("Snipbara", place(68., 53., 170., 20.), 14., 0.96);
        text(
            "Not there? Add it with +",
            place(68., 73., 220., 18.),
            12.,
            0.65,
        );
        let key = |at: CGRect, icon, title: &str, about: &str, action| {
            let key = Flat::new(mtm, at, k, icon, title, about);
            // SAFETY: the view implements both selectors and owns the button.
            unsafe {
                key.setTarget(Some(&view));
                key.setAction(Some(action));
            }
            view.addSubview(&key);
            key
        };
        key(
            place(WIDTH - 40., 8., 28., 28.),
            Some((Icon::Close, 14.)),
            "",
            "Close",
            sel!(snipbaraClose:),
        );
        if need.reopens() {
            let again = key(
                place(WIDTH - 104., 56., 80., 32.),
                None,
                "Reopen",
                "Quit Snipbara and open it again",
                sel!(snipbaraReopen:),
            );
            again.setState(NSControlStateValueOn);
            again.paint();
        }
        panel.setContentView(Some(&view));
        Ok(Self {
            need,
            panel,
            view,
            opened: Instant::now(),
            asked: Cell::new(Instant::now()),
            seen: Cell::new(false),
        })
    }

    pub fn need(&self) -> Need {
        self.need
    }

    /// Follow System Settings and see how far this is.
    pub fn poll(&self) -> Step {
        if let Some(step) = self.view.ivars().chosen.take() {
            return step;
        }
        if self.asked.get().elapsed() > Duration::from_secs(1) {
            self.asked.set(Instant::now());
            if self.need.met() {
                return Step::Allowed;
            }
        }
        let Some(pid) = settings_app() else {
            // The question from macOS may still be open.
            let gone = self.seen.get() || self.opened.elapsed() > Duration::from_secs(120);
            return if gone {
                Step::Closed
            } else {
                Step::Waiting(Duration::from_millis(500))
            };
        };
        match window_of(pid).and_then(|w| self.beside(w)) {
            Some(at) => {
                self.seen.set(true);
                if self.panel.frame().origin != at {
                    self.panel.setFrameOrigin(at);
                }
                if !self.panel.isVisible() {
                    self.panel.orderFrontRegardless();
                }
            }
            // Minimized or on another Space.
            None => self.panel.orderOut(None),
        }
        Step::Waiting(Duration::from_millis(100))
    }

    /// Below the list, or over its last rows if there is no room.
    fn beside(&self, settings: CGRect) -> Option<CGPoint> {
        let size = self.panel.frame().size;
        let CGRect {
            origin: at,
            size: whole,
        } = settings;
        let middle = at.x + (whole.width + SIDEBAR.min(whole.width / 2.)) / 2.;
        let screens = NSScreen::screens(self.panel.mtm());
        let screen = screens.iter().find_map(|s| {
            let f = s.frame();
            let y = at.y + whole.height / 2.;
            ((f.origin.x..f.origin.x + f.size.width).contains(&middle)
                && (f.origin.y..f.origin.y + f.size.height).contains(&y))
            .then(|| s.visibleFrame())
        })?;
        let below = at.y - size.height - 10.;
        let y = if below >= screen.origin.y {
            below
        } else {
            at.y.max(screen.origin.y) + 14.
        };
        let last = screen.origin.x + screen.size.width - size.width - 8.;
        let x = (middle - size.width / 2.)
            .min(last)
            .max(screen.origin.x + 8.);
        Some(CGPoint::new(x.round(), y.round()))
    }
}

impl Drop for Guide {
    fn drop(&mut self) {
        self.panel.orderOut(None);
    }
}

fn settings_app() -> Option<i32> {
    let name = NSString::from_str("com.apple.systempreferences");
    let apps = NSRunningApplication::runningApplicationsWithBundleIdentifier(&name);
    apps.firstObject().map(|a| a.processIdentifier())
}

/// The largest window an app has on screen, in AppKit's coordinates.
fn window_of(pid: i32) -> Option<CGRect> {
    let list = CGWindowListCopyWindowInfo(
        CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements,
        0,
    )?;
    // SAFETY: WindowServer returns an array of immutable dictionaries with
    // these documented value types.
    let frames = unsafe {
        let list = list.cast_unchecked::<CFDictionary<CFString, CFType>>();
        (0..list.len()).filter_map(move |i| {
            let info = list.get(i)?;
            let owner = info
                .get_unchecked(kCGWindowOwnerPID.as_ref())?
                .downcast_ref::<CFNumber>()?
                .as_i32()?;
            let bounds = info.get_unchecked(kCGWindowBounds.as_ref())?.downcast_ref();
            let mut r = CGRect::default();
            (owner == pid && CGRectMakeWithDictionaryRepresentation(bounds, &mut r)).then_some(r)
        })
    };
    let area = |r: &CGRect| r.size.width * r.size.height;
    let mut frame = frames
        .filter(|r| r.size.width > 400. && r.size.height > 200.)
        .max_by(|a, b| area(a).total_cmp(&area(b)))?;
    let ceiling = CGDisplayBounds(CGMainDisplayID()).size.height;
    frame.origin.y = ceiling - frame.origin.y - frame.size.height;
    Some(frame)
}
