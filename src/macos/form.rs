//! Rows of choices in rounded groups, for the Settings window and the first
//! run. The controls are AppKit's own. A page finds the places of everything
//! on it from what is written there, so any text may change or take more lines.
use super::{
    look::{self, Shade},
    text::Label,
};
use objc2::{
    AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send,
    rc::Retained,
};
use objc2_app_kit::*;
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{NSData, NSObjectProtocol, NSString};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

const EDGE: f64 = 24.;
const INSET: f64 = 12.;
const APART: f64 = 16.;
/// How large a picture in front of a title is.
const PICTURE: f64 = 32.;

enum Block {
    Group(Retained<NSBox>, Vec<Rc<Row>>),
    Note(Label),
    /// On the right, below what it is about.
    Corner(Retained<NSButton>),
}

/// What is on a page, from the top.
#[derive(Default)]
pub struct Sheet(RefCell<Vec<Block>>);

define_class!(
    // SAFETY: AppKit uses the view on the main thread.
    #[unsafe(super=NSView)]
    #[thread_kind=MainThreadOnly]
    #[name="SnipbaraPage"]
    #[ivars=Sheet]
    pub struct Page;
    unsafe impl NSObjectProtocol for Page {}
    impl Page {
        // Measured from the top, so a page grows downwards.
        #[unsafe(method(isFlipped))]
        fn flipped(&self)->bool {true}
    }
);

/// One line of a group. The hint under its title can change later.
pub struct Row {
    title: Label,
    /// In front of the title.
    picture: Option<Retained<NSImageView>>,
    hint: Label,
    /// There is one now, or may be one later.
    hinted: (Cell<bool>, bool),
    control: Retained<NSView>,
    /// Between it and the row above.
    rule: Option<Retained<NSBox>>,
}

/// `hint` is None if there will never be one.
pub struct Line<'a> {
    pub title: &'a str,
    pub hint: Option<&'a str>,
    pub control: &'a NSView,
    pub picture: Option<&'static [u8]> = None,
}

impl Row {
    /// The page has to settle after this.
    pub fn say(&self, text: &str, bad: bool) {
        self.hint.say(text);
        self.hint.view().setHidden(text.is_empty());
        self.hinted.0.set(!text.is_empty());
        let shade = if bad { Shade::Red } else { Shade::Sub };
        self.hint.ink(&shade.living());
    }

    /// Returns how tall it is.
    fn settle(&self, y: f64, wide: f64) -> f64 {
        let size = self.control.frame().size;
        let left = wide - EDGE - INSET - size.width;
        let aside = self.picture.as_ref().map_or(0., |_| PICTURE + 10.);
        let room = left - EDGE - 2. * INSET - aside;
        let title = self.title.within(room, 2).height;
        let hint = self.hint.within(room, 6).height + 1.;
        let text = title + if self.hinted.0.get() { hint } else { 0. };
        // The first line of a hint moves nothing when it comes.
        let high = (text + 14.).max(if self.hinted.1 { 45. } else { 42. });
        let x = EDGE + INSET - 2. + aside;
        let top = y + ((high - text) / 2.).floor();
        self.title.put(x, top);
        self.hint.put(x, top + title + 1.);
        if let Some(picture) = &self.picture {
            let top = (y + (high - PICTURE) / 2.).round();
            picture.setFrame(look::rect(EDGE + INSET - 1., top, PICTURE, PICTURE));
        }
        let middle = y + (high - size.height) / 2.;
        self.control
            .setFrameOrigin(CGPoint::new(left, middle.round()));
        if let Some(rule) = &self.rule {
            rule.setFrame(look::rect(EDGE + INSET, y, wide - 2. * (EDGE + INSET), 1.));
        }
        high
    }
}

pub fn label(mtm: MainThreadMarker, text: &str, size: f64) -> Label {
    let label = Label::new(mtm, &NSFont::systemFontOfSize(size), &NSColor::labelColor());
    label.say(text);
    label
}

pub fn switch(mtm: MainThreadMarker) -> Retained<NSSwitch> {
    let switch = NSSwitch::new(mtm);
    switch.setControlSize(NSControlSize::Small);
    switch.sizeToFit();
    switch
}

pub fn button(mtm: MainThreadMarker, title: &str) -> Retained<NSButton> {
    let button = NSButton::new(mtm);
    button.setTitle(&NSString::from_str(title));
    button.setBezelStyle(NSBezelStyle::Push);
    button.sizeToFit();
    button
}

/// Several controls in the place of one. Only some of them show at a time.
pub fn holder(mtm: MainThreadMarker, w: f64, h: f64) -> Retained<NSView> {
    let size = CGSize::new(w, h);
    NSView::initWithFrame(NSView::alloc(mtm), CGRect::new(CGPoint::default(), size))
}

impl Page {
    pub fn new(mtm: MainThreadMarker, wide: f64) -> Retained<Self> {
        let frame = look::rect(0., 0., wide, 0.);
        // SAFETY: NSView's designated initializer, on the main thread.
        unsafe {
            msg_send![super(Self::alloc(mtm).set_ivars(Sheet::default())), initWithFrame: frame]
        }
    }

    /// Put everything where it goes now. Returns how tall the page is.
    pub fn settle(&self) -> f64 {
        let wide = self.frame().size.width;
        let mut y = 0.;
        for block in self.ivars().0.borrow().iter() {
            y += if y > 0. { APART } else { 0. };
            y += match block {
                Block::Group(back, rows) => {
                    let high = rows
                        .iter()
                        .fold(0., |high, r| high + r.settle(y + high, wide));
                    back.setFrame(look::rect(EDGE, y, wide - 2. * EDGE, high));
                    high
                }
                Block::Note(label) => {
                    label.put(EDGE - 1., y);
                    label.within(wide - 2. * EDGE, 9).height
                }
                Block::Corner(button) => {
                    let size = button.frame().size;
                    button.setFrameOrigin(CGPoint::new(wide - EDGE - size.width, y));
                    size.height
                }
            };
        }
        self.setFrameSize(CGSize::new(wide, y));
        y
    }

    pub fn group(&self, lines: &[Line<'_>]) -> Vec<Rc<Row>> {
        let mtm = self.mtm();
        let back = NSBox::new(mtm);
        back.setBoxType(NSBoxType::Custom);
        back.setTitlePosition(NSTitlePosition::NoTitle);
        back.setCornerRadius(12.);
        back.setBorderWidth(0.);
        back.setFillColor(&Shade::Group.living());
        self.addSubview(&back);
        let mut rows = vec![];
        for line in lines {
            let rule = (!rows.is_empty()).then(|| {
                let rule = NSBox::new(mtm);
                rule.setBoxType(NSBoxType::Separator);
                self.addSubview(&rule);
                rule
            });
            self.addSubview(line.control);
            let picture = line.picture.map(|png| {
                let picture = NSImageView::new(mtm);
                let data = NSData::with_bytes(png);
                picture.setImage(NSImage::initWithData(NSImage::alloc(), &data).as_deref());
                picture.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
                // The title says what it is.
                picture.setAccessibilityElement(false);
                self.addSubview(&picture);
                picture
            });
            let row = Row {
                title: label(mtm, line.title, 13.),
                picture,
                hint: label(mtm, "", 11.),
                hinted: (Cell::new(false), line.hint.is_some()),
                control: line.control.retain(),
                rule,
            };
            for text in [&row.title, &row.hint] {
                self.addSubview(text.view());
            }
            row.say(line.hint.unwrap_or_default(), false);
            rows.push(Rc::new(row));
        }
        let block = Block::Group(back, rows.clone());
        self.ivars().0.borrow_mut().push(block);
        rows
    }

    pub fn note(&self, text: &str) {
        let label = label(self.mtm(), text, 11.);
        label.ink(&NSColor::secondaryLabelColor());
        self.addSubview(label.view());
        self.ivars().0.borrow_mut().push(Block::Note(label));
    }

    pub fn corner(&self, button: &NSButton) {
        self.addSubview(button);
        let block = Block::Corner(button.retain());
        self.ivars().0.borrow_mut().push(block);
    }
}
