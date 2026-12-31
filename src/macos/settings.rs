//! The Settings window. AppKit draws its controls, so they follow the
//! system's appearance and VoiceOver can read them.
use super::{
    form::{self, Line, Page, Row},
    keys, look,
    text::Label,
};
use crate::{
    family::{self, App, Site},
    media::Wake,
    pile::{After, Side},
    prefs::{self, AFTERS, Group, Line as Named, SIDES, Switch},
    settings::{Global, SIZES, Settings, label, symbols},
};
use global_hotkey::hotkey::{HotKey, Modifiers};
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{ProtocolObject, Sel},
    sel,
};
use objc2_app_kit::*;
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{NSArray, NSNotification, NSObject, NSObjectProtocol, NSString};
use snipbara_engine::errors::Fill;
use snipbara_engine::{FrameRate, microphone::Microphone};
use std::{
    cell::{Cell, OnceCell, RefCell},
    collections::VecDeque,
    path::{Path, PathBuf},
    rc::Rc,
};

const WIDTH: f64 = 560.;
const ABOVE: f64 = 20.;
const BELOW: f64 = 24.;
/// What most shortcuts fit in, so their buttons line up.
const KEYS: f64 = 120.;

/// A choice that is either on or off.
/// What macOS lets Snipbara do.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Permission {
    Screen,
    Microphone,
    Camera,
    Shortcuts,
    Scroll,
}

impl Permission {
    pub const ALL: [Self; std::mem::variant_count::<Self>()] = [
        Self::Screen,
        Self::Microphone,
        Self::Camera,
        Self::Shortcuts,
        Self::Scroll,
    ];

    /// The same names as in System Settings.
    const fn words(self) -> (&'static str, &'static str) {
        match self {
            Self::Screen => ("Screen recording", "To see what you capture"),
            Self::Microphone => ("Microphone", "For your voice"),
            Self::Camera => ("Camera", "For the camera bubble"),
            Self::Shortcuts => ("Input Monitoring", "To show the shortcuts you press"),
            Self::Scroll => ("Accessibility", "To scroll a page for you"),
        }
    }

    pub fn given(self) -> bool {
        use snipbara_engine::{camera, microphone};
        match self {
            Self::Screen => super::may_capture(),
            Self::Microphone => microphone::access() == microphone::Access::Granted,
            Self::Camera => camera::access() == microphone::Access::Granted,
            Self::Shortcuts => super::typing::allowed(),
            Self::Scroll => super::wheel::allowed(),
        }
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Change {
    /// A field started or stopped waiting for keys. While it waits, the
    /// current shortcuts have to let their keys through.
    Listen,
    Key(Global, Option<HotKey>),
    Restore,
    Flip(Switch, bool),
    /// Show our text and controls at this size, in percent.
    Size(u16),
    Rate(FrameRate),
    Microphone(Option<String>),
    Gif(bool),
    Side(Side),
    After(After),
    Folder(Option<PathBuf>),
    ChooseFolder,
    /// Delete every recent capture.
    Empty,
    /// Show the log in Finder.
    Log,
    Allow(Permission),
    /// Open a page in the browser.
    Browse(Site),
    /// Things outside of Snipbara may have changed.
    Look,
    Closed,
}

/// Where a problem belongs.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Place {
    Key(Global),
    Login,
}

/// What the window shows besides the settings.
pub struct Facts {
    pub microphones: Vec<Microphone>,
    /// Where macOS saves its screenshots, then other usual folders.
    pub folders: Vec<PathBuf>,
    /// How many captures are kept and how much room they take.
    pub kept: (usize, u64),
}

const PANES: [(&str, &str); 6] = [
    ("General", "gearshape"),
    ("Recording", "video"),
    ("Shortcuts", "keyboard"),
    ("Saving", "folder"),
    ("Permissions", "checkmark.shield"),
    ("More Apps", "square.grid.2x2"),
];

struct Post {
    changes: RefCell<VecDeque<Change>>,
    wake: Wake,
}

impl Post {
    fn send(&self, change: Change) {
        self.changes.borrow_mut().push_back(change);
        (self.wake)();
    }
}

struct Field {
    global: Global,
    post: Rc<Post>,
    listening: Cell<bool>,
    shown: RefCell<String>,
    /// It has no keys now.
    off: Cell<bool>,
    /// Turns the shortcut off. It shows while the field waits.
    cross: OnceCell<Retained<NSButton>>,
}

define_class!(
    // SAFETY: AppKit draws the button and sends it keys on the main thread.
    #[unsafe(super=NSButton)]
    #[thread_kind=MainThreadOnly]
    #[name="SnipbaraShortcutField"]
    #[ivars=Field]
    struct Recorder;
    unsafe impl NSObjectProtocol for Recorder {}
    impl Recorder {
        #[unsafe(method(acceptsFirstResponder))]
        fn accepts(&self)->bool {true}
        #[unsafe(method(resignFirstResponder))]
        fn resign(&self)->bool {
            self.listen(false);
            true
        }
        // Menu shortcuts would otherwise take most combinations with Command.
        #[unsafe(method(performKeyEquivalent:))]
        fn equivalent(&self,e:&NSEvent)->bool {
            if !self.ivars().listening.get() || e.r#type() != NSEventType::KeyDown {
                // SAFETY: the same signature as the overridden method.
                return unsafe {msg_send![super(self),performKeyEquivalent:e]};
            }
            self.take(e);
            true
        }
        #[unsafe(method(keyDown:))]
        fn down(&self,e:&NSEvent) {
            if self.ivars().listening.get() {
                self.take(e);
            } else {
                // SAFETY: the same signature as the overridden method.
                let _:() = unsafe {msg_send![super(self),keyDown:e]};
            }
        }
        #[unsafe(method(flagsChanged:))]
        fn flags(&self,e:&NSEvent) {
            if self.ivars().listening.get() {
                self.prompt(keys::modifiers(e.modifierFlags()));
            }
        }
    }
);

impl Recorder {
    fn new(mtm: MainThreadMarker, global: Global, post: Rc<Post>, frame: CGRect) -> Retained<Self> {
        let field = Field {
            global,
            post,
            listening: Cell::new(false),
            shown: RefCell::default(),
            off: Cell::new(false),
            cross: OnceCell::new(),
        };
        // SAFETY: NSButton's designated initializer, on the main thread.
        let this: Retained<Self> =
            unsafe { msg_send![super(Self::alloc(mtm).set_ivars(field)), initWithFrame: frame] };
        this.setBezelStyle(NSBezelStyle::Push);
        this
    }

    fn show(&self, key: Option<HotKey>) {
        self.ivars().off.set(key.is_none());
        let text = key.map_or("Off".into(), label);
        // VoiceOver reads the command first, then its keys.
        self.setAccessibilityLabel(Some(&NSString::from_str(&format!(
            "{}, {text}",
            self.ivars().global.title()
        ))));
        *self.ivars().shown.borrow_mut() = text;
        if !self.ivars().listening.get() {
            self.rest();
        }
    }

    /// The keys, in a button with room for them. The page has to settle after
    /// they changed.
    fn rest(&self) {
        self.setTitle(&NSString::from_str(&self.ivars().shown.borrow()));
        let wide = self.sizeThatFits(CGSize::default()).width.ceil().max(KEYS);
        self.setFrameSize(CGSize::new(wide, 28.));
        // SAFETY: the holder is a view of this window, used on the main thread.
        if let Some(holder) = unsafe { self.superview() } {
            holder.setFrameSize(CGSize::new(self.frame().origin.x + wide, 28.));
        }
    }

    /// Show the modifiers that are held so far.
    fn prompt(&self, held: Modifiers) {
        let held = symbols(held);
        self.setTitle(&NSString::from_str(if held.is_empty() {
            "Type Shortcut"
        } else {
            &held
        }));
    }

    fn listen(&self, on: bool) {
        if self.ivars().listening.replace(on) == on {
            return;
        }
        if on {
            self.prompt(Modifiers::empty());
        } else {
            self.rest();
        }
        if let Some(cross) = self.ivars().cross.get() {
            cross.setHidden(!on || self.ivars().off.get());
        }
        self.ivars().post.send(Change::Listen);
    }

    fn take(&self, e: &NSEvent) {
        const DELETE: [u16; 2] = [51, 117];
        let field = self.ivars();
        let plain = keys::modifiers(e.modifierFlags()).is_empty();
        match e.keyCode() {
            53 if plain => self.listen(false),
            code if plain && DELETE.contains(&code) => {
                field.post.send(Change::Key(field.global, None));
            }
            _ => match keys::pressed(e) {
                Some(key) => field.post.send(Change::Key(field.global, Some(key))),
                None => NSBeep(),
            },
        }
    }
}

/// The parts of the window that change.
struct Parts {
    pages: Vec<Retained<Page>>,
    fields: Vec<(Retained<Recorder>, Rc<Row>)>,
    restore: Retained<NSButton>,
    switches: Vec<(Switch, Retained<NSSwitch>)>,
    /// What each switch says below its name.
    about: Vec<(Switch, Rc<Row>)>,
    size: Retained<NSPopUpButton>,
    rate: (Retained<NSSegmentedControl>, Rc<Row>),
    microphone: Retained<NSPopUpButton>,
    folder: (Retained<NSPopUpButton>, Rc<Row>),
    format: Retained<NSSegmentedControl>,
    side: Retained<NSSegmentedControl>,
    after: Retained<NSSegmentedControl>,
    empty: (Retained<NSButton>, Rc<Row>),
    /// A button, or a word if there is nothing left to do.
    permissions: Vec<(Permission, Retained<NSButton>, Label)>,
}

struct Desk {
    post: Rc<Post>,
    window: Retained<NSWindow>,
    parts: OnceCell<Parts>,
    pane: Cell<usize>,
    microphones: RefCell<Vec<Option<String>>>,
    folders: RefCell<Vec<Option<PathBuf>>>,
}

define_class!(
    // SAFETY: AppKit sends button actions and window events on the main
    // thread. The window owner keeps this alive.
    #[unsafe(super=NSObject)]
    #[thread_kind=MainThreadOnly]
    #[name="SnipbaraSettings"]
    #[ivars=Desk]
    struct Handler;
    unsafe impl NSObjectProtocol for Handler {}
    unsafe impl NSWindowDelegate for Handler {
        #[unsafe(method(windowDidBecomeKey:))]
        fn became(&self,_:&NSNotification) {self.ivars().post.send(Change::Look);}
        #[unsafe(method(windowDidResignKey:))]
        fn resigned(&self,_:&NSNotification) {self.quiet();}
        #[unsafe(method(windowWillClose:))]
        fn closing(&self,_:&NSNotification) {
            self.quiet();
            self.ivars().post.send(Change::Closed);
        }
    }
    unsafe impl NSToolbarDelegate for Handler {
        #[unsafe(method_id(toolbar:itemForItemIdentifier:willBeInsertedIntoToolbar:))]
        fn item(&self,_:&NSToolbar,name:&NSString,_:bool)->Option<Retained<NSToolbarItem>> {
            self.tab(name)
        }
        #[unsafe(method_id(toolbarDefaultItemIdentifiers:))]
        fn usual(&self,_:&NSToolbar)->Retained<NSArray<NSString>> {names()}
        #[unsafe(method_id(toolbarAllowedItemIdentifiers:))]
        fn allowed(&self,_:&NSToolbar)->Retained<NSArray<NSString>> {names()}
        #[unsafe(method_id(toolbarSelectableItemIdentifiers:))]
        fn selectable(&self,_:&NSToolbar)->Retained<NSArray<NSString>> {names()}
    }
    impl Handler {
        #[unsafe(method(snipbaraPane:))]
        fn pane(&self,sender:&NSToolbarItem) {self.turn(sender.tag() as usize,true);}
        #[unsafe(method(snipbaraListen:))]
        fn listen(&self,sender:&Recorder) {
            let on = !sender.ivars().listening.get();
            if on && let Some(window) = sender.window() {
                // Ends the wait in another field first.
                window.makeFirstResponder(None);
                window.makeFirstResponder(Some(sender));
            }
            sender.listen(on);
        }
        #[unsafe(method(snipbaraTurnOff:))]
        fn turn_off(&self,sender:&NSButton) {
            if let Some(&global) = Global::ALL.get(sender.tag() as usize) {
                self.quiet();
                self.ivars().post.send(Change::Key(global,None));
            }
        }
        #[unsafe(method(snipbaraFlip:))]
        fn flip(&self,sender:&NSSwitch) {
            if let Some(&switch) = Switch::ALL.get(sender.tag() as usize) {
                let on = sender.state() == NSControlStateValueOn;
                self.ivars().post.send(Change::Flip(switch,on));
            }
        }
        #[unsafe(method(snipbaraSize:))]
        fn size(&self,sender:&NSPopUpButton) {
            if let Some(size) = SIZES.get(sender.indexOfSelectedItem() as usize) {
                self.ivars().post.send(Change::Size(size.0));
            }
        }
        #[unsafe(method(snipbaraRate:))]
        fn rate(&self,sender:&NSSegmentedControl) {
            let fast = sender.selectedSegment() == 1;
            let rate = if fast {FrameRate::Fps60} else {FrameRate::Fps30};
            self.ivars().post.send(Change::Rate(rate));
        }
        #[unsafe(method(snipbaraFormat:))]
        fn format(&self,sender:&NSSegmentedControl) {
            self.ivars().post.send(Change::Gif(sender.selectedSegment() == 1));
        }
        #[unsafe(method(snipbaraSide:))]
        fn side(&self,sender:&NSSegmentedControl) {
            if let Some(&(side, _)) = SIDES.get(sender.selectedSegment() as usize) {
                self.ivars().post.send(Change::Side(side));
            }
        }
        #[unsafe(method(snipbaraAfter:))]
        fn after(&self,sender:&NSSegmentedControl) {
            if let Some(&(after, _)) = AFTERS.get(sender.selectedSegment() as usize) {
                self.ivars().post.send(Change::After(after));
            }
        }
        #[unsafe(method(snipbaraMicrophone:))]
        fn microphone(&self,sender:&NSPopUpButton) {
            let list = self.ivars().microphones.borrow();
            if let Some(chosen) = list.get(sender.indexOfSelectedItem() as usize) {
                self.ivars().post.send(Change::Microphone(chosen.clone()));
            }
        }
        #[unsafe(method(snipbaraFolder:))]
        fn folder(&self,sender:&NSPopUpButton) {
            let list = self.ivars().folders.borrow();
            self.ivars().post.send(match list.get(sender.indexOfSelectedItem() as usize) {
                Some(chosen) => Change::Folder(chosen.clone()),
                None => Change::ChooseFolder,
            });
        }
        #[unsafe(method(snipbaraEmpty:))]
        fn empty(&self,_:&NSButton) {self.ivars().post.send(Change::Empty);}
        #[unsafe(method(snipbaraLog:))]
        fn log(&self,_:&NSButton) {self.ivars().post.send(Change::Log);}
        #[unsafe(method(snipbaraBrowse:))]
        fn browse(&self,sender:&NSButton) {
            let site = match usize::try_from(sender.tag() - 1) {
                Ok(i) => App::ALL.get(i).copied().map(Site::App),
                Err(_) => Some(Site::Discord),
            };
            if let Some(site) = site {
                self.ivars().post.send(Change::Browse(site));
            }
        }
        #[unsafe(method(snipbaraAllow:))]
        fn allow(&self,sender:&NSButton) {
            if let Some(&permission) = Permission::ALL.get(sender.tag() as usize) {
                self.ivars().post.send(Change::Allow(permission));
            }
        }
        #[unsafe(method(snipbaraRestore:))]
        fn restore(&self,_:&NSButton) {
            self.quiet();
            self.ivars().post.send(Change::Restore);
        }
    }
);

fn names() -> Retained<NSArray<NSString>> {
    let names: Vec<_> = PANES.iter().map(|p| NSString::from_str(p.0)).collect();
    NSArray::from_retained_slice(&names)
}

fn aim(control: &NSControl, handler: &Handler, action: Sel, tag: usize) {
    // SAFETY: the handler implements every selector passed here for this kind
    // of sender and outlives the window's controls.
    unsafe {
        control.setTarget(Some(handler));
        control.setAction(Some(action));
    }
    control.setTag(tag as isize);
}

impl Handler {
    fn parts(&self) -> Option<&Parts> {
        self.ivars().parts.get()
    }

    fn quiet(&self) {
        for (field, _) in self.parts().map_or(&[][..], |p| &p.fields) {
            field.listen(false);
        }
    }

    fn tab(&self, name: &NSString) -> Option<Retained<NSToolbarItem>> {
        let text = name.to_string();
        let index = PANES.iter().position(|p| p.0 == text)?;
        let item = NSToolbarItem::initWithItemIdentifier(self.mtm().alloc(), name);
        item.setLabel(name);
        item.setImage(
            NSImage::imageWithSystemSymbolName_accessibilityDescription(
                &NSString::from_str(PANES[index].1),
                None,
            )
            .as_deref(),
        );
        item.setTag(index as isize);
        // SAFETY: the handler implements the selector for toolbar items.
        unsafe {
            item.setTarget(Some(self));
            item.setAction(Some(sel!(snipbaraPane:)));
        }
        Some(item)
    }

    /// Show a pane. The window fits it and its title stays where it is.
    fn turn(&self, index: usize, animate: bool) {
        self.quiet();
        let desk = self.ivars();
        let Some(parts) = self.parts().filter(|p| index < p.pages.len()) else {
            return;
        };
        desk.pane.set(index);
        for (i, page) in parts.pages.iter().enumerate() {
            page.setHidden(i != index);
        }
        desk.window.setTitle(&NSString::from_str(PANES[index].0));
        if let Some(bar) = desk.window.toolbar() {
            bar.setSelectedItemIdentifier(Some(&NSString::from_str(PANES[index].0)));
        }
        self.fit(animate);
    }

    /// Something on the page changed. The window is as tall as that needs.
    fn fit(&self, animate: bool) {
        let desk = self.ivars();
        let (Some(parts), Some(ground)) = (self.parts(), desk.window.contentView()) else {
            return;
        };
        let high = parts.pages[desk.pane.get()].settle() + ABOVE + BELOW;
        let more = high - ground.frame().size.height;
        if more != 0. {
            let mut frame = desk.window.frame();
            frame.size.height += more;
            frame.origin.y -= more;
            let animate = animate && !look::calm();
            desk.window.setFrame_display_animate(frame, true, animate);
        }
    }

    fn switch(&self, switch: Switch) -> Retained<NSSwitch> {
        let control = form::switch(self.mtm());
        let index = Switch::ALL.iter().position(|s| *s == switch).unwrap();
        aim(&control, self, sel!(snipbaraFlip:), index);
        name(&control, switch.words().0, switch.words().1);
        control
    }

    fn segments<'a>(
        &self,
        names: impl ExactSizeIterator<Item = &'a str>,
        action: Sel,
        line: Named,
    ) -> Retained<NSSegmentedControl> {
        let control = NSSegmentedControl::new(self.mtm());
        control.setSegmentCount(names.len() as isize);
        for (i, name) in names.enumerate() {
            control.setLabel_forSegment(&NSString::from_str(name), i as isize);
        }
        control.sizeToFit();
        aim(&control, self, action, 0);
        name(&control, line.words().0, None);
        control
    }

    fn list(&self, wide: f64, action: Sel, title: &str) -> Retained<NSPopUpButton> {
        let control = NSPopUpButton::new(self.mtm());
        control.sizeToFit();
        let mut size = control.frame().size;
        size.width = wide;
        control.setFrameSize(size);
        aim(&control, self, action, 0);
        name(&control, title, None);
        control
    }

    fn build(&self) -> Parts {
        let mtm = self.mtm();
        let mut pages = vec![];
        let page = || Page::new(mtm, WIDTH);
        let mut done = |page: Retained<Page>| {
            page.setFrameOrigin(CGPoint::new(0., ABOVE));
            pages.push(page);
        };
        let (mut switches, mut about) = (vec![], vec![]);
        let mut flips = |page: &Page, group: Group| {
            let list = Switch::ALL.into_iter().filter(|s| s.group() == group);
            let made: Vec<_> = list.map(|s| (s, self.switch(s))).collect();
            let group: Vec<_> = made
                .iter()
                .map(|(s, control)| Line {
                    title: s.words().0,
                    hint: s.words().1,
                    control,
                    ..
                })
                .collect();
            let rows = page.group(&group);
            about.extend(made.iter().map(|(s, _)| *s).zip(rows));
            switches.extend(made);
        };

        let general = page();
        flips(&general, Group::New);
        let sides = SIDES.iter().map(|(_, name)| *name);
        let side = self.segments(sides, sel!(snipbaraSide:), Named::Side);
        let afters = AFTERS.iter().map(|(_, name)| *name);
        let after = self.segments(afters, sel!(snipbaraAfter:), Named::After);
        general.group(&[named(Named::Side, &side), named(Named::After, &after)]);
        flips(&general, Group::Clean);
        let size = self.list(110., sel!(snipbaraSize:), "Text size");
        for (_, name) in SIZES {
            size.addItemWithTitle(&NSString::from_str(name));
        }
        general.group(&[named(Named::Size, &size)]);
        flips(&general, Group::Habits);
        let log = form::button(mtm, "Show in Finder");
        aim(&log, self, sel!(snipbaraLog:), 0);
        name(&log, "Show the log in Finder", None);
        general.group(&[named(Named::Log, &log)]);
        done(general);

        let recording = page();
        let rate = self.segments(
            ["30 fps", "60 fps"].into_iter(),
            sel!(snipbaraRate:),
            Named::Rate,
        );
        let microphone = self.list(230., sel!(snipbaraMicrophone:), "Microphone");
        let mut rows = recording.group(&[
            named(Named::Rate, &rate),
            Line {
                title: "Microphone",
                hint: None,
                control: &microphone,
                ..
            },
        ]);
        let rate = (rate, rows.remove(0));
        flips(&recording, Group::Recording);
        done(recording);

        let shortcuts = page();
        let all = Global::ALL.into_iter().enumerate();
        let made: Vec<_> = all.map(|(i, g)| self.field(i, g)).collect();
        let lines: Vec<_> = Global::ALL
            .into_iter()
            .zip(&made)
            .map(|(g, (_, holder))| Line {
                title: g.title(),
                hint: Some(g.about()),
                control: holder,
                ..
            })
            .collect();
        let rows = shortcuts.group(&lines);
        let fields = made.into_iter().map(|m| m.0).zip(rows).collect();
        let restore = form::button(mtm, "Restore Defaults");
        aim(&restore, self, sel!(snipbaraRestore:), 0);
        shortcuts.corner(&restore);
        shortcuts.note(
            "macOS keeps ⇧⌘3, ⇧⌘4 and ⇧⌘5 for its own screenshots. To use them here, turn them off in System Settings under Keyboard Shortcuts.",
        );
        done(shortcuts);

        let saving = page();
        let folder = self.list(150., sel!(snipbaraFolder:), "Save to");
        let format = self.segments(
            ["MP4", "GIF"].into_iter(),
            sel!(snipbaraFormat:),
            Named::Format,
        );
        let mut rows =
            saving.group(&[named(Named::Folder, &folder), named(Named::Format, &format)]);
        let folder = (folder, rows.remove(0));
        let empty = form::button(mtm, "Delete All…");
        aim(&empty, self, sel!(snipbaraEmpty:), 0);
        name(&empty, "Delete all recent captures", None);
        let mut rows = saving.group(&[named(Named::Kept, &empty)]);
        let empty = (empty, rows.remove(0));
        done(saving);

        let access = page();
        let made: Vec<_> = Permission::ALL
            .into_iter()
            .enumerate()
            .map(|(i, p)| {
                let button = form::button(mtm, "Turn On…");
                aim(&button, self, sel!(snipbaraAllow:), i);
                name(&button, &format!("Turn on {}", p.words().0), None);
                let size = button.frame().size;
                let word = form::label(mtm, "✓ On", 13.);
                word.ink(&NSColor::secondaryLabelColor());
                let holder = form::holder(mtm, size.width, size.height);
                let own = word.view().frame().size;
                let low = ((size.height - own.height) / 2.).round();
                word.put(size.width - 2. - own.width, low);
                holder.addSubview(&button);
                holder.addSubview(word.view());
                ((p, button, word), holder)
            })
            .collect();
        let asks: Vec<_> = made
            .iter()
            .map(|((p, ..), holder)| Line {
                title: p.words().0,
                hint: Some(p.words().1),
                control: holder,
                ..
            })
            .collect();
        access.group(&asks);
        access.note(
            "Everything stays on this Mac. Reading text, finding private details and captions run here too.",
        );
        done(access);

        let more = page();
        let lead = |tag: usize, title: &str, name_: &str| {
            let button = form::button(mtm, title);
            aim(&button, self, sel!(snipbaraBrowse:), tag);
            name(&button, name_, None);
            button
        };
        let (title, hint) = family::DISCORD;
        more.group(&[Line {
            title,
            hint: Some(hint),
            control: &lead(0, "Join", title),
            picture: Some(family::DISCORD_PICTURE),
        }]);
        let gets: Vec<_> = App::ALL
            .into_iter()
            .enumerate()
            .map(|(i, app)| lead(i + 1, "Get", &format!("Get {}", app.words().0)))
            .collect();
        let apps: Vec<_> = App::ALL
            .into_iter()
            .zip(&gets)
            .map(|(app, control)| Line {
                title: app.words().0,
                hint: Some(app.words().1),
                control,
                picture: Some(app.picture()),
            })
            .collect();
        more.group(&apps);
        more.note(family::MAKERS);
        done(more);
        Parts {
            pages,
            fields,
            restore,
            switches,
            about,
            size,
            rate,
            microphone,
            folder,
            format,
            side,
            after,
            empty,
            permissions: made.into_iter().map(|m| m.0).collect(),
        }
    }

    /// The keys of a command, and a way to have none.
    fn field(&self, index: usize, global: Global) -> (Retained<Recorder>, Retained<NSView>) {
        let mtm = self.mtm();
        let frame = look::rect(26., 0., KEYS, 28.);
        let holder = form::holder(mtm, frame.origin.x + KEYS, 28.);
        let field = Recorder::new(mtm, global, self.ivars().post.clone(), frame);
        aim(&field, self, sel!(snipbaraListen:), index);
        holder.addSubview(&field);
        let about = NSString::from_str(&format!("Turn off “{}”", global.title()));
        let cross = NSButton::new(mtm);
        cross.setFrame(look::rect(0., 3., 22., 22.));
        cross.setBordered(false);
        cross.setImagePosition(NSCellImagePosition::ImageOnly);
        cross.setImage(
            NSImage::imageWithSystemSymbolName_accessibilityDescription(
                &NSString::from_str("xmark.circle.fill"),
                Some(&about),
            )
            .as_deref(),
        );
        cross.setContentTintColor(Some(&NSColor::tertiaryLabelColor()));
        cross.setToolTip(Some(&about));
        cross.setHidden(true);
        aim(&cross, self, sel!(snipbaraTurnOff:), index);
        holder.addSubview(&cross);
        field.ivars().cross.fill(cross);
        (field, holder)
    }
}

fn named<'a>(line: Named, control: &'a NSView) -> Line<'a> {
    let (title, hint) = line.words();
    Line {
        title,
        hint,
        control,
        ..
    }
}

/// What VoiceOver says about a control.
fn name(control: &NSView, title: &str, help: Option<&str>) {
    control.setAccessibilityLabel(Some(&NSString::from_str(title)));
    if let Some(help) = help.filter(|h| !h.is_empty()) {
        control.setAccessibilityHelp(Some(&NSString::from_str(help)));
    }
}

fn select(list: &NSPopUpButton, names: &[String], chosen: usize, last: Option<&str>) {
    list.removeAllItems();
    for name in names {
        // Two microphones can have the same name, but a title replaces an
        // earlier item that looks like it.
        let taken = list.itemTitles().iter().any(|t| t.to_string() == *name);
        let again = if taken { " (2)" } else { "" };
        list.addItemWithTitle(&NSString::from_str(&format!("{name}{again}")));
    }
    if let Some(last) = last {
        list.addItemWithTitle(&NSString::from_str(last));
    }
    list.selectItemAtIndex(chosen as isize);
}

pub struct Panel {
    window: Retained<NSWindow>,
    handler: Retained<Handler>,
}

impl Panel {
    pub fn open(settings: &Settings, facts: &Facts, wake: Wake) -> Self {
        let mtm = MainThreadMarker::new().unwrap();
        // SAFETY: the designated initializer. Panel owns the window, so
        // closing must not release it as well.
        let window = unsafe {
            let window = NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                look::rect(0., 0., WIDTH, 300.),
                NSWindowStyleMask::Titled | NSWindowStyleMask::Closable,
                NSBackingStoreType::Buffered,
                false,
            );
            window.setReleasedWhenClosed(false);
            window
        };
        let desk = Desk {
            post: Rc::new(Post {
                changes: RefCell::default(),
                wake,
            }),
            window: window.clone(),
            parts: OnceCell::new(),
            pane: Cell::new(0),
            microphones: RefCell::default(),
            folders: RefCell::default(),
        };
        // SAFETY: NSObject's initializer.
        let handler: Retained<Handler> =
            unsafe { msg_send![super(Handler::alloc(mtm).set_ivars(desk)), init] };
        // Pages hang from the top while the window changes its height.
        let ground = look::leaf(mtm, look::rect(0., 0., WIDTH, 300.));
        window.setContentView(Some(&ground));
        let parts = handler.build();
        for page in &parts.pages {
            ground.addSubview(page);
        }
        handler.ivars().parts.fill(parts);
        let bar = NSToolbar::initWithIdentifier(mtm.alloc(), &NSString::from_str("Settings"));
        bar.setDelegate(Some(ProtocolObject::from_ref(&*handler)));
        bar.setAllowsUserCustomization(false);
        bar.setDisplayMode(NSToolbarDisplayMode::IconAndLabel);
        window.setToolbar(Some(&bar));
        window.setToolbarStyle(NSWindowToolbarStyle::Preference);
        handler.turn(0, false);
        let this = Self { window, handler };
        this.show(settings, facts);
        this.window.center();
        this.window
            .setDelegate(Some(ProtocolObject::from_ref(&*this.handler)));
        this.front();
        this
    }

    pub fn front(&self) {
        let app = super::app();
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
        self.window.makeKeyAndOrderFront(None);
    }

    pub fn focused(&self) -> bool {
        self.window.isKeyWindow()
    }

    pub fn close(&self) {
        self.window.close();
    }

    pub fn next(&self) -> Option<Change> {
        self.handler.ivars().post.changes.borrow_mut().pop_front()
    }

    pub fn listening(&self) -> bool {
        let fields = self.handler.parts().map_or(&[][..], |p| &p.fields);
        fields.iter().any(|(f, _)| f.ivars().listening.get())
    }

    /// The keys were accepted.
    pub fn done(&self) {
        self.handler.quiet();
    }

    pub fn show(&self, settings: &Settings, facts: &Facts) {
        let Some(parts) = self.handler.parts() else {
            return;
        };
        for (field, _) in &parts.fields {
            field.show(settings.key(field.ivars().global));
        }
        parts.restore.setEnabled(!settings.usual_keys());
        for (switch, control) in &parts.switches {
            let on = switch.of(settings);
            let state = if on {
                NSControlStateValueOn
            } else {
                NSControlStateValueOff
            };
            if control.state() != state {
                control.setState(state);
            }
        }
        if let Some(i) = SIZES.iter().position(|s| s.0 == settings.size) {
            parts.size.selectItemAtIndex(i as isize);
        }
        let fast = settings.rate == FrameRate::Fps60;
        parts.rate.0.setSelectedSegment(isize::from(fast));
        parts.rate.1.say(prefs::about_rate(settings.rate), false);
        parts.format.setSelectedSegment(isize::from(settings.gif));
        if let Some(i) = SIDES.iter().position(|s| s.0 == settings.side) {
            parts.side.setSelectedSegment(i as isize);
        }
        if let Some(i) = AFTERS.iter().position(|a| a.0 == settings.after) {
            parts.after.setSelectedSegment(i as isize);
        }

        let mut names = vec!["System Default".to_owned()];
        let mut list = vec![None];
        for m in &facts.microphones {
            names.push(m.name.clone());
            list.push(Some(m.id.clone()));
        }
        let chosen = list.iter().position(|id| *id == settings.microphone);
        // One that is not connected now is used again when it is.
        let chosen = chosen.unwrap_or_else(|| {
            names.push("Not Connected".into());
            list.push(settings.microphone.clone());
            list.len() - 1
        });
        select(&parts.microphone, &names, chosen, None);
        self.handler.ivars().microphones.replace(list);

        // The first one follows macOS.
        let mut list: Vec<_> = facts.folders.iter().cloned().map(Some).collect();
        let mut names: Vec<_> = facts.folders.iter().map(|f| title(f)).collect();
        let chosen = match &settings.folder {
            None => 0,
            Some(folder) => {
                let known = facts.folders.iter().skip(1).position(|f| f == folder);
                known.map(|i| i + 1).unwrap_or_else(|| {
                    names.push(title(folder));
                    list.push(Some(folder.clone()));
                    list.len() - 1
                })
            }
        };
        if let Some(first) = list.first_mut() {
            *first = None;
        }
        select(&parts.folder.0, &names, chosen, Some("Choose…"));
        let hint = if chosen == 0 {
            "Where macOS puts its screenshots"
        } else {
            ""
        };
        parts.folder.1.say(hint, false);
        self.handler.ivars().folders.replace(list);

        parts.empty.0.setEnabled(facts.kept.0 > 0);
        parts.empty.1.say(&prefs::about_kept(facts.kept), false);

        for (permission, button, word) in &parts.permissions {
            let given = permission.given();
            button.setHidden(given);
            word.view().setHidden(!given);
        }
        self.say(None);
    }

    /// A problem takes the place of the explanation beside its control.
    pub fn say(&self, problem: Option<(Place, &str)>) {
        let Some(parts) = self.handler.parts() else {
            return;
        };
        let row = |row: &Row, place, usual: &str| match problem {
            Some((at, text)) if at == place => row.say(text, true),
            _ => row.say(usual, false),
        };
        for (field, line) in &parts.fields {
            let global = field.ivars().global;
            row(line, Place::Key(global), global.about());
        }
        let login = parts.about.iter().find(|(s, _)| *s == Switch::Login);
        if let Some((_, line)) = login {
            row(line, Place::Login, "");
        }
        self.handler.fit(false);
    }
}

/// The name of a folder as Finder shows it.
fn title(folder: &Path) -> String {
    let path = NSString::from_str(&folder.to_string_lossy());
    let files = objc2_foundation::NSFileManager::defaultManager();
    files.displayNameAtPath(&path).to_string()
}

impl Drop for Panel {
    fn drop(&mut self) {
        self.window.setDelegate(None);
        self.window.orderOut(None);
    }
}
