//! AppKit delivers menu commands synchronously but winit user events wait
//! for a run-loop wake. Drain menu commands before the next input so a fast
//! Redo or Save cannot overtake an Undo that AppKit already accepted.
pub mod bar;
pub mod bubble;
mod button;
pub mod card;
pub mod chrome;
pub mod colors;
pub mod countdown;
pub mod drag;
mod form;
pub mod frame;
pub mod glance;
mod glide;
pub mod grant;
pub mod image;
pub mod ink;
pub mod keys;
pub mod links;
pub mod login;
pub mod look;
pub mod memory;
pub mod menu;
mod target;
pub use target::Target;
pub mod pin;
pub mod select;
pub mod settings;
pub mod share;
pub mod speech;
mod status;
#[cfg(test)]
mod testing;
pub mod text;
pub mod typing;
pub mod vision;
pub mod welcome;
pub mod wheel;
use crate::analysis::{Command, Mode};
use crate::family::Site;
use crate::settings::Global;
use crate::ui::Action::{self, *};
use anyhow::{Result, ensure};
use global_hotkey::hotkey::HotKey;
use objc2::{
    AnyThread, ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class,
    msg_send, rc::Retained, runtime::Sel, sel,
};
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSAlertSecondButtonReturn, NSApplication,
    NSApplicationActivationOptions, NSApplicationDidBecomeActiveNotification,
    NSApplicationDidResignActiveNotification, NSControlStateValueOff, NSControlStateValueOn,
    NSEventModifierFlags, NSImage, NSMenu, NSMenuItem, NSPasteboard, NSPasteboardTypePNG,
    NSRunningApplication, NSScreen, NSWindow, NSWindowDidExitFullScreenNotification, NSWorkspace,
};
use objc2_core_foundation::CGRect;
use objc2_foundation::{
    NSArray, NSData, NSDate, NSDateFormatter, NSFileManager, NSLocale, NSNotification,
    NSNotificationCenter, NSObject, NSObjectProtocol, NSString, NSURL, NSUserDefaults,
};
use std::{cell::RefCell, collections::VecDeque};
use winit::event_loop::EventLoopProxy;

struct MenuEvents {
    /// What each menu item sends. Its tag is the index.
    commands: RefCell<Vec<Action>>,
    pending: RefCell<VecDeque<Action>>,
    proxy: EventLoopProxy<Action>,
}

impl MenuEvents {
    fn post(&self, action: Action) {
        self.pending.borrow_mut().push_back(action);
        crate::ui::send(&self.proxy, Wake);
    }
}

define_class!(
    // SAFETY: Menu callbacks and all AppKit objects are main-thread only.
    #[unsafe(super=NSObject)]
    #[thread_kind=MainThreadOnly]
    #[name="SnipbaraMenuHandler"]
    #[ivars=MenuEvents]
    struct Handler;

    unsafe impl NSObjectProtocol for Handler {}
    impl Handler {
        #[unsafe(method(snipbaraCommand:))]
        fn command(&self,item:&NSMenuItem) {
            if let Some(&action) = self.ivars().commands.borrow().get(item.tag() as usize) {
                self.ivars().post(action);
            }
        }

        // A Dock click or Command-Tab must bring back a closed window.
        #[unsafe(method(snipbaraActivated:))]
        fn activated(&self,_:&NSNotification) {
            self.ivars().post(Reopen);
        }

        #[unsafe(method(snipbaraWindowed:))]
        fn windowed(&self,_:&NSNotification) {
            self.ivars().post(Windowed);
        }
        #[unsafe(method(snipbaraBehind:))]
        fn behind(&self,_:&NSNotification) {
            self.ivars().post(Behind);
        }
    }
);

const COMMAND: NSEventModifierFlags = NSEventModifierFlags::Command;
const SHIFTED: NSEventModifierFlags = COMMAND.union(NSEventModifierFlags::Shift);
const OPTION: NSEventModifierFlags = COMMAND.union(NSEventModifierFlags::Option);

/// A command, its title and its keys.
type Entry = (Action, &'static str, &'static str, NSEventModifierFlags);
const LINE: Entry = (Wake, "", "", COMMAND);

/// A name for the entries after it.
const fn head(title: &'static str) -> Entry {
    (Wake, title, "", COMMAND)
}

fn header(mtm: MainThreadMarker, title: &str) -> Retained<NSMenuItem> {
    let title = NSString::from_str(title);
    // It takes macOS 14.
    if NSMenuItem::class()
        .class_method(sel!(sectionHeaderWithTitle:))
        .is_some()
    {
        return NSMenuItem::sectionHeaderWithTitle(&title, mtm);
    }
    let item = NSMenuItem::new(mtm);
    item.setTitle(&title);
    item.setEnabled(false);
    item
}

/// How many captures the menu of the icon shows.
pub const RECENTS: usize = 3;

/// One of them.
pub struct Latest {
    pub name: String,
    /// Empty for a picture.
    pub length: String,
    pub picture: Option<Retained<NSImage>>,
}

/// Something that every window of a Mac app can do.
fn native(menu: &NSMenu, label: &str, action: Sel, key: &str, mods: NSEventModifierFlags) {
    let item = NSMenuItem::new(menu.mtm());
    item.setTitle(&NSString::from_str(label));
    item.setKeyEquivalent(&NSString::from_str(key));
    item.setKeyEquivalentModifierMask(mods);
    // SAFETY: a nil target sends these standard NSWindow actions to the key
    // window through the responder chain.
    unsafe { item.setAction(Some(action)) };
    menu.addItem(&item);
}

pub struct Menus {
    handler: Retained<Handler>,
    items: Vec<(Action, Retained<NSMenuItem>)>,
    /// All of them with a shortcut that works in every app.
    global: RefCell<Vec<(Global, Retained<NSMenuItem>)>>,
    status: Option<status::Status>,
}

impl Menus {
    pub fn next_command(&self) -> Option<Action> {
        self.handler.ivars().pending.borrow_mut().pop_front()
    }

    pub fn install(proxy: EventLoopProxy<Action>) -> Self {
        let mtm = MainThreadMarker::new().unwrap();
        let events = MenuEvents {
            commands: RefCell::default(),
            pending: RefCell::default(),
            proxy,
        };
        let handler: Retained<Handler> =
            unsafe { msg_send![super(Handler::alloc(mtm).set_ivars(events)), init] };
        let mut menus = Self {
            handler,
            items: vec![],
            global: RefCell::default(),
            status: None,
        };
        if let Some(main) = NSApplication::sharedApplication(mtm).mainMenu() {
            // The default Quit action terminates AppKit before the encoder flushes.
            if let Some(app) = main.itemAtIndex(0).and_then(|a| a.submenu()) {
                for item in app.itemArray().to_vec() {
                    if item.action() == Some(sel!(terminate:)) {
                        // People close the editor with Command-Q. That should
                        // not cost them the shortcut for the next capture.
                        item.setTitle(&NSString::from_str("Close to the Menu Bar"));
                        menus.connect(&item, Leave);
                    }
                }
                menus.add(&app, Quit, "Quit Snipbara", "q", OPTION);
                let item = menus.add(&app, Settings, "Settings…", ",", COMMAND);
                app.removeItem(&item);
                app.insertItem_atIndex(&item, 1);
                app.insertItem_atIndex(&NSMenuItem::separatorItem(mtm), 1);
            }
            menus.fill(&main);
        }
        let center = NSNotificationCenter::defaultCenter();
        // SAFETY: the handler implements all three selectors with a notification
        // argument. Menus removes the observer before releasing it.
        unsafe {
            center.addObserver_selector_name_object(
                &menus.handler,
                sel!(snipbaraActivated:),
                Some(NSApplicationDidBecomeActiveNotification),
                None,
            );
            center.addObserver_selector_name_object(
                &menus.handler,
                sel!(snipbaraWindowed:),
                Some(NSWindowDidExitFullScreenNotification),
                None,
            );
            center.addObserver_selector_name_object(
                &menus.handler,
                sel!(snipbaraBehind:),
                Some(NSApplicationDidResignActiveNotification),
                None,
            );
        }
        let mut items = vec![];
        menus.status = Some(status::Status::new(mtm, |menu, action, label| {
            let key = match action {
                Captures => "0",
                Settings => ",",
                _ => "",
            };
            let item = menus.add(menu, action, label, key, COMMAND);
            // These are only there while they work.
            let ready = matches!(
                action,
                Pause | Mark | Stop | UnlockPins | RemovePins | Settings | Quit
            );
            if !ready {
                items.push((action, item.clone()));
            }
            item
        }));
        menus.items.append(&mut items);
        menus
    }

    /// Everything that a toolbar has is in here too, always in the same order.
    fn fill(&mut self, main: &NSMenu) {
        use crate::{
            editor::{format::Pick, shape::Fit},
            plan::Aim,
            ui::Tab,
        };
        use snipbara_engine::Turn;
        use snipbara_engine::markup::Kind;
        let review = |mode| Inspect(Command::Open(mode));
        self.group(
            main,
            "File",
            &[
                (Open, "Open…", "o", COMMAND),
                (Paste, "Open from Clipboard", "v", COMMAND),
                (Demo, "Open Sample Clip", "", COMMAND),
                (CloseWindow, "Close Window", "w", COMMAND),
                LINE,
                (SaveNow, "Save", "s", COMMAND),
                (Format(Pick::Open), "Save As…", "s", SHIFTED),
                (SaveProject, "Save Editable Copy…", "s", OPTION),
                (ExportTracks, "Save Only Sound…", "", COMMAND),
                (ShowFile, "Show in Finder", "r", SHIFTED),
                LINE,
                (Share, "Share…", "", COMMAND),
                (PinPicture, "Pin Above Everything", "", COMMAND),
                (CopyReview, "Copy for Agent", "c", SHIFTED),
                (ShareReview, "Save for Agent…", "", COMMAND),
                (CopyGuide, "Copy Notes as a Guide", "", COMMAND),
                (SaveGuide, "Save Notes as a Guide…", "", COMMAND),
            ],
        );
        self.group(
            main,
            "Edit",
            &[
                (Undo, "Undo", "z", COMMAND),
                (Redo, "Redo", "z", SHIFTED),
                LINE,
                (Cut, "Cut", "x", COMMAND),
                (Copy, "Copy", "c", COMMAND),
                (Duplicate, "Duplicate", "d", COMMAND),
                (Erase, "Delete", "", COMMAND),
                (Restack(true), "Bring to Front", "]", COMMAND),
                (Restack(false), "Send to Back", "[", COMMAND),
                LINE,
                (review(Mode::Find), "Find…", "f", COMMAND),
                (review(Mode::Text), "Select Text", "t", COMMAND),
                (review(Mode::Privacy), "Find Private Details", "", COMMAND),
                (review(Mode::Changes), "Show What Changed", "", COMMAND),
            ],
        );
        let view = self.group(
            main,
            "View",
            &[
                (Inspector(None), "Inspector", "i", OPTION),
                (Inspector(Some(Tab::Look)), "Look", "", COMMAND),
                (Inspector(Some(Tab::Sound)), "Sound", "", COMMAND),
                (Inspector(Some(Tab::Review)), "Review", "", COMMAND),
                LINE,
            ],
        );
        // The window changes this to Exit Full Screen when it applies.
        let full = COMMAND | NSEventModifierFlags::Control;
        native(
            &view,
            "Enter Full Screen",
            sel!(toggleFullScreen:),
            "f",
            full,
        );
        self.group(
            main,
            "Tools",
            &[
                (Choose, "Select", "", COMMAND),
                LINE,
                (Draw(Kind::Arrow), "Arrow", "", COMMAND),
                (Draw(Kind::Line), "Line", "", COMMAND),
                (Draw(Kind::Rectangle), "Rectangle", "", COMMAND),
                (Draw(Kind::Ellipse), "Oval", "", COMMAND),
                (Draw(Kind::Pen), "Pen", "", COMMAND),
                (Draw(Kind::Highlight), "Highlighter", "", COMMAND),
                (Draw(Kind::Text), "Text", "", COMMAND),
                (Draw(Kind::Step), "Numbers", "", COMMAND),
                (AddPicture, "Add Picture…", "o", SHIFTED),
                LINE,
                (Draw(Kind::Blur), "Blur", "", COMMAND),
                (Draw(Kind::Pixelate), "Pixelate", "", COMMAND),
                (Draw(Kind::Redact), "Black Out", "", COMMAND),
                (Draw(Kind::Spotlight), "Spotlight", "", COMMAND),
                (Draw(Kind::Magnify), "Round Magnifier", "", COMMAND),
                (Draw(Kind::Enlarge), "Rectangular Magnifier", "", COMMAND),
                LINE,
                (Fit(Fit::Open), "Crop", "", COMMAND),
                (Fit(Fit::Turn(Turn::RIGHT)), "Rotate Right", "r", COMMAND),
                (Fit(Fit::Turn(Turn::LEFT)), "Rotate Left", "l", COMMAND),
                (Fit(Fit::Turn(Turn::ACROSS)), "Flip Horizontal", "", COMMAND),
                (Fit(Fit::Turn(Turn::DOWN)), "Flip Vertical", "", COMMAND),
                LINE,
                (Faster, "Speed", "", COMMAND),
                (ZoomIn, "Zoom In", "", COMMAND),
            ],
        );
        self.group(
            main,
            "Capture",
            &[
                (Select, "Capture…", "", COMMAND),
                (SameArea, "Same Area Again", "", COMMAND),
                (Inspect(Command::Quick), "Copy Text", "", COMMAND),
                (KeepLast, "Keep the Last Minute", "", COMMAND),
                head("Picture"),
                (Start(Some(false), Aim::Area), "Area", "", COMMAND),
                (Start(Some(false), Aim::Window), "Window", "", COMMAND),
                (Start(Some(false), Aim::Screen), "Screen", "", COMMAND),
                (
                    Start(Some(false), Aim::Scroll),
                    "Scrolling Page",
                    "",
                    COMMAND,
                ),
                head("Recording"),
                (Start(Some(true), Aim::Area), "Area", "", COMMAND),
                (Start(Some(true), Aim::Window), "Window", "", COMMAND),
                (Start(Some(true), Aim::Screen), "Screen", "", COMMAND),
                LINE,
                (Captures, "Recent Captures", "0", COMMAND),
            ],
        );
        // AppKit supplies the behavior and adds its own tiling commands.
        let window = self.group(main, "Window", &[]);
        native(&window, "Minimize", sel!(performMiniaturize:), "m", COMMAND);
        native(&window, "Zoom", sel!(performZoom:), "", COMMAND);
        let help = self.group(
            main,
            "Help",
            &[
                (Welcome, "Welcome to Snipbara", "", COMMAND),
                (Browse(Site::Snipbara), "Snipbara Website", "", COMMAND),
                (Browse(Site::Discord), "Snipbara on Discord", "", COMMAND),
                (Browse(Site::Amazynk), "More Apps from Amazynk", "", COMMAND),
                LINE,
                (ShowLog, "Show Log in Finder", "", COMMAND),
            ],
        );
        let app = NSApplication::sharedApplication(MainThreadMarker::from(&*self.handler));
        app.setWindowsMenu(Some(&window));
        app.setHelpMenu(Some(&help));
    }

    fn connect(&self, item: &NSMenuItem, action: Action) {
        let mut commands = self.handler.ivars().commands.borrow_mut();
        item.setTag(commands.len() as isize);
        commands.push(action);
        if let Some(global) = Global::ALL.into_iter().find(|g| g.command() == action) {
            self.global.borrow_mut().push((global, item.retain()));
        }
        // SAFETY: the target implements this selector with the NSMenuItem
        // signature. Menus keeps it alive while the event loop runs.
        unsafe {
            item.setTarget(Some(&self.handler));
            item.setAction(Some(sel!(snipbaraCommand:)));
        }
    }
    fn add(
        &self,
        menu: &NSMenu,
        a: Action,
        label: &str,
        key: &str,
        mods: NSEventModifierFlags,
    ) -> Retained<NSMenuItem> {
        let item = NSMenuItem::new(MainThreadMarker::from(&*self.handler));
        item.setTitle(&NSString::from_str(label));
        item.setKeyEquivalent(&NSString::from_str(key));
        item.setKeyEquivalentModifierMask(mods);
        self.connect(&item, a);
        menu.addItem(&item);
        item
    }
    fn group(&mut self, main: &NSMenu, title: &str, actions: &[Entry]) -> Retained<NSMenu> {
        let mtm = MainThreadMarker::from(&*self.handler);
        let root = NSMenuItem::new(mtm);
        root.setTitle(&NSString::from_str(title));
        let menu = NSMenu::initWithTitle(mtm.alloc(), &NSString::from_str(title));
        // Standard commands of a window know themselves when they apply.
        menu.setAutoenablesItems(actions.is_empty());
        for &(action, title, key, mods) in actions {
            if title.is_empty() {
                menu.addItem(&NSMenuItem::separatorItem(mtm));
                continue;
            }
            if action == Wake {
                menu.addItem(&NSMenuItem::separatorItem(mtm));
                menu.addItem(&header(mtm, title));
                continue;
            }
            let item = self.add(&menu, action, title, key, mods);
            self.items.push((action, item));
        }
        root.setSubmenu(Some(&menu));
        main.addItem(&root);
        menu
    }
    /// Which commands work, and which are chosen. While someone types, text
    /// has its own meaning for a few keys.
    pub fn update(&self, state: impl Fn(Action) -> (bool, bool), typing: bool) {
        for (action, item) in &self.items {
            let (enabled, on) = state(*action);
            if item.isEnabled() != enabled {
                item.setEnabled(enabled);
            }
            let mark = if on {
                NSControlStateValueOn
            } else {
                NSControlStateValueOff
            };
            if item.state() != mark {
                item.setState(mark);
            }
            // Most people never need this one.
            if *action == Recover && item.isHidden() == enabled {
                item.setHidden(!enabled);
            }
            let key = match action {
                Cut => "x",
                Paste => "v",
                _ => continue,
            };
            let key = if typing || !enabled { "" } else { key };
            if item.keyEquivalent().to_string() != key {
                item.setKeyEquivalent(&NSString::from_str(key));
            }
        }
    }
    /// Show the shortcuts that work in every app beside their commands.
    pub fn shortcuts(&self, key: impl Fn(Global) -> Option<HotKey>) {
        for (global, item) in &*self.global.borrow() {
            let key = key(*global).and_then(keys::menu);
            let (letter, mods) = key.unwrap_or((String::new(), COMMAND));
            item.setKeyEquivalent(&NSString::from_str(&letter));
            item.setKeyEquivalentModifierMask(mods);
        }
    }
    pub fn latest(&self, list: &[Latest]) {
        if let Some(status) = &self.status {
            status.latest(list);
        }
    }
    /// Whether the last minute can be kept.
    pub fn remembers(&mut self, on: bool) {
        if let Some(status) = &mut self.status {
            status.remembers(on);
        }
    }
    pub fn pins(&self, any: bool, locked: bool) {
        if let Some(status) = &self.status {
            status.pins(any, locked);
        }
    }
    pub fn recording(&mut self, time: Option<&str>, paused: bool, offline: bool) {
        if let Some(status) = &mut self.status {
            status.show(time, paused, offline);
        }
    }
}
impl Drop for Menus {
    fn drop(&mut self) {
        // SAFETY: removes only the observer registered by install.
        unsafe { NSNotificationCenter::defaultCenter().removeObserver(&self.handler) };
    }
}

/// Ask before deleting. Returns true to go ahead.
pub fn confirm(question: &str, detail: &str, action: &str) -> bool {
    let alert = NSAlert::new(MainThreadMarker::new().unwrap());
    alert.setMessageText(&NSString::from_str(question));
    alert.setInformativeText(&NSString::from_str(detail));
    alert.addButtonWithTitle(&NSString::from_str("Cancel"));
    let delete = alert.addButtonWithTitle(&NSString::from_str(action));
    delete.setHasDestructiveAction(true);
    alert.runModal() == NSAlertSecondButtonReturn
}

/// What to do about a permission that was refused.
#[derive(Clone, Copy, PartialEq)]
pub enum Refusal {
    /// Go on without what it protects.
    Without,
    /// System Settings is open now. Try again later.
    Settings,
    Cancel,
}

/// Explain a refused permission. `without` continues in another way.
pub fn refused(question: &str, detail: &str, pane: &str, without: Option<&str>) -> Refusal {
    let mtm = MainThreadMarker::new().unwrap();
    // The question must not open behind the app that is being captured.
    let previous = ReturnFocus::remember();
    step_forward();
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str(question));
    alert.setInformativeText(&NSString::from_str(detail));
    let mut answers = vec![];
    if let Some(label) = without {
        alert.addButtonWithTitle(&NSString::from_str(label));
        answers.push(Refusal::Without);
    }
    alert.addButtonWithTitle(&NSString::from_str("Open System Settings"));
    alert.addButtonWithTitle(&NSString::from_str("Cancel"));
    answers.extend([Refusal::Settings, Refusal::Cancel]);
    let chosen = alert.runModal() - NSAlertFirstButtonReturn;
    let answer = usize::try_from(chosen).ok().and_then(|i| answers.get(i));
    let answer = answer.copied().unwrap_or(Refusal::Cancel);
    if answer == Refusal::Settings {
        grant::open_settings(pane);
    } else if let Some(previous) = previous {
        previous.restore();
    }
    answer
}

/// After a crash macOS asks whether to reopen windows and holds the launch
/// until someone answers. Snipbara recovers recordings itself and restores no
/// windows. Call this before AppKit starts.
pub fn skip_window_restoration() {
    // SAFETY: the value is a plain number under a string key, and the
    // registration only lasts as long as this process.
    unsafe {
        let _: () = msg_send![
            &NSUserDefaults::standardUserDefaults(),
            registerDefaults: &*objc2_foundation::NSDictionary::from_slices(
                &[&*NSString::from_str("ApplePersistenceIgnoreState")],
                &[&*objc2_foundation::NSNumber::new_bool(true)],
            )
        ];
    }
}

/// Where macOS puts its own screenshots.
pub fn screenshot_folder() -> Option<std::path::PathBuf> {
    let home = std::path::PathBuf::from(std::env::var_os("HOME")?);
    let chosen = NSUserDefaults::initWithSuiteName(
        NSUserDefaults::alloc(),
        Some(&NSString::from_str("com.apple.screencapture")),
    )
    .and_then(|d| d.stringForKey(&NSString::from_str("location")))
    .map(|s| s.to_string());
    let folder = match chosen.as_deref() {
        Some(path) => match path.strip_prefix("~/") {
            Some(rest) => home.join(rest),
            None => path.into(),
        },
        None => home.join("Desktop"),
    };
    Some(if folder.is_dir() {
        folder
    } else {
        home.join("Desktop")
    })
}

pub fn trash(path: &std::path::Path) -> anyhow::Result<()> {
    let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
    NSFileManager::defaultManager()
        .trashItemAtURL_resultingItemURL_error(&url, None)
        .map_err(|e| anyhow::anyhow!("{}", e.localizedDescription()))
}

fn app() -> Retained<NSApplication> {
    NSApplication::sharedApplication(MainThreadMarker::new().unwrap())
}

pub fn active() -> bool {
    app().isActive()
}

/// Someone asked for something that needs the keyboard, from the menu bar for
/// example.
pub fn step_forward() {
    let app = app();
    if !app.isActive() {
        #[expect(deprecated, reason = "The replacement needs macOS 14")]
        app.activateIgnoringOtherApps(true);
    }
}

/// Nothing here needs the keyboard any more. Give it back to the app from
/// before, unless a window is still in use.
pub fn step_back(window: bool) {
    let app = app();
    let busy = |w: &NSWindow| w.isVisible() && w.alphaValue() > 0. && w.canBecomeMainWindow();
    if app.isActive() && !window && !app.windows().iter().any(|w| busy(&w)) {
        // Panels that float stay where they are.
        app.hide(None);
    }
}

/// Which macOS this is, down to the build.
pub fn version() -> String {
    let info = objc2_foundation::NSProcessInfo::processInfo();
    info.operatingSystemVersionString().to_string()
}

/// Put a picture on the clipboard. macOS makes a TIFF of it for the apps that
/// ask for one.
pub fn copy_png(png: &[u8]) -> Result<()> {
    let board = NSPasteboard::generalPasteboard();
    board.clearContents();
    // SAFETY: a constant of AppKit.
    let kind = unsafe { NSPasteboardTypePNG };
    let taken = board.setData_forType(Some(&NSData::with_bytes(png)), kind);
    ensure!(taken, "The clipboard didn’t take the picture");
    Ok(())
}

/// How often something has been copied, by any app. Asking for this doesn't
/// look at what it is.
pub fn copies() -> isize {
    NSPasteboard::generalPasteboard().changeCount()
}

/// The system prompt would open behind a full-screen selection.
pub fn may_capture() -> bool {
    objc2_core_graphics::CGPreflightScreenCaptureAccess()
}

/// Everything between the menu bar and the Dock, in AppKit's points.
pub fn main_screen() -> Option<CGRect> {
    let screen = NSScreen::mainScreen(MainThreadMarker::new()?)?;
    Some(screen.visibleFrame())
}

/// Undo Command-H without taking focus from the app in use.
pub fn unhide() {
    if app().isHidden() {
        app().unhideWithoutActivation();
    }
}

/// A name that still means something in a chat or a downloads folder.
pub fn capture_title(still: bool, at: std::time::SystemTime) -> String {
    let seconds = at
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0., |d| d.as_secs_f64());
    let format = NSDateFormatter::new();
    // A fixed locale keeps the digits and order the same everywhere.
    format.setLocale(Some(&NSLocale::localeWithLocaleIdentifier(
        &NSString::from_str("en_US_POSIX"),
    )));
    format.setDateFormat(Some(&NSString::from_str("yyyy-MM-dd 'at' HH.mm.ss")));
    let date = format.stringFromDate(&NSDate::dateWithTimeIntervalSince1970(seconds));
    format!("{} {date}", if still { "Screenshot" } else { "Recording" })
}

/// A short name for one from the last days.
pub fn capture_day(still: bool, at: std::time::SystemTime) -> String {
    let seconds = at
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0., |d| d.as_secs_f64());
    let format = NSDateFormatter::new();
    format.setLocalizedDateFormatFromTemplate(&NSString::from_str("EEEjmm"));
    let date = format.stringFromDate(&NSDate::dateWithTimeIntervalSince1970(seconds));
    format!("{}, {date}", if still { "Picture" } else { "Recording" })
}

pub fn show_in_finder(path: &std::path::Path) {
    let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
    NSWorkspace::sharedWorkspace()
        .activateFileViewerSelectingURLs(&NSArray::from_retained_slice(&[url]));
}

/// Open a page in the browser someone uses.
pub fn browse(address: &str) {
    if let Some(url) = NSURL::URLWithString(&NSString::from_str(address)) {
        NSWorkspace::sharedWorkspace().openURL(&url);
    }
}

/// A question temporarily brings Snipbara to the front. Return to the previous
/// application only if the user has not already switched away.
pub struct ReturnFocus(Retained<NSRunningApplication>);
impl ReturnFocus {
    pub fn remember() -> Option<Self> {
        let previous = NSWorkspace::sharedWorkspace().frontmostApplication()?;
        (previous.processIdentifier() as u32 != std::process::id()).then_some(Self(previous))
    }
    pub fn restore(self) {
        let app = NSApplication::sharedApplication(MainThreadMarker::new().unwrap());
        if !app.isActive() || self.0.isTerminated() {
            return;
        }
        if app.respondsToSelector(sel!(yieldActivationToApplication:)) {
            app.yieldActivationToApplication(&self.0);
        }
        self.0
            .activateWithOptions(NSApplicationActivationOptions::empty());
    }
}
