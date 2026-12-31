//! Text in the panels, and the boxes around it. A box gets its size from what
//! is in it and in the same step, so it can't be left over from other words
//! and nobody has to count points twice.
use super::look::{self, Shade, rect, round};
use crate::icons::Icon;
use block2::RcBlock;
use objc2::{
    AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, Bool},
};
use objc2_app_kit::*;
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{NSAttributedString, NSDictionary, NSObjectProtocol, NSString};
use std::cell::RefCell;

#[derive(Clone, Copy, PartialEq)]
pub enum Weight {
    Regular,
    Medium,
    Bold,
}

pub fn font(size: f64, weight: Weight) -> Retained<NSFont> {
    // SAFETY: immutable AppKit constants.
    let weight = unsafe {
        match weight {
            Weight::Regular => NSFontWeightRegular,
            Weight::Medium => NSFontWeightMedium,
            Weight::Bold => NSFontWeightSemibold,
        }
    };
    // Digits keep their place while they change.
    NSFont::monospacedDigitSystemFontOfSize_weight(size, weight)
}

/// Text ready to be measured or drawn.
pub fn words(text: &str, font: &NSFont, color: &NSColor) -> Retained<NSAttributedString> {
    // SAFETY: the values have the types these attributes expect.
    unsafe {
        let attributes = NSDictionary::from_slices(
            &[NSFontAttributeName, NSForegroundColorAttributeName],
            &[
                &*std::ptr::from_ref(font).cast::<AnyObject>(),
                &*std::ptr::from_ref(color).cast::<AnyObject>(),
            ],
        );
        NSAttributedString::initWithString_attributes(
            NSAttributedString::alloc(),
            &NSString::from_str(text),
            Some(&attributes),
        )
    }
}

#[derive(Clone, PartialEq)]
enum Bit {
    Gap(f64),
    Icon(Icon, f64, Shade),
    Words(String, f64, Weight, Shade),
    /// A shortcut, on a key of its own. Beside the name without one it reads
    /// like a part of it.
    Key(String, Shade, Shade),
}

/// How high a key on a button is, the room beside what is on it, and how large
/// that is.
const KEY: (f64, f64, f64) = (20., 6., 12.);

/// Things beside each other, in points at the usual size. Whoever draws a line
/// also asks it for its width.
#[derive(Clone, PartialEq, Default)]
pub struct Line(Vec<Bit>);

impl Line {
    pub fn gap(mut self, wide: f64) -> Self {
        self.0.push(Bit::Gap(wide));
        self
    }

    pub fn icon(mut self, icon: Icon, size: f64, shade: Shade) -> Self {
        self.0.push(Bit::Icon(icon, size, shade));
        self
    }

    pub fn words(mut self, text: &str, size: f64, weight: Weight, shade: Shade) -> Self {
        self.0
            .push(Bit::Words(text.to_owned(), size, weight, shade));
        self
    }

    pub fn key(mut self, text: &str, ink: Shade, ground: Shade) -> Self {
        self.0.push(Bit::Key(text.to_owned(), ink, ground));
        self
    }

    /// `k` is the size of the interface.
    pub fn wide(&self, k: f64) -> f64 {
        let long = |text: &str, size: f64, weight: Weight| {
            let font = font(size * k, weight);
            let text = words(text, &font, &NSColor::blackColor());
            text.size().width.ceil()
        };
        let wide = |bit: &Bit| match bit {
            Bit::Gap(wide) | Bit::Icon(_, wide, _) => wide * k,
            Bit::Words(text, size, weight, _) => long(text, *size, *weight),
            // One for a single sign is square.
            Bit::Key(text, ..) => {
                (long(text, KEY.2, Weight::Regular) + 2. * KEY.1 * k).max(KEY.0 * k)
            }
        };
        self.0.iter().map(wide).sum()
    }

    /// Draw it in the middle of a box, counted from the top.
    pub fn draw(&self, all: CGRect, k: f64, dark: bool) {
        let mid = all.origin.y + all.size.height / 2.;
        let mut x = all.origin.x + ((all.size.width - self.wide(k)) / 2.).max(0.).floor();
        for bit in &self.0 {
            x += match bit {
                Bit::Gap(wide) => wide * k,
                Bit::Icon(icon, size, shade) => {
                    let size = size * k;
                    if let Some(image) = look::icon(*icon, size, shade.when(dark)) {
                        look::put(&image, rect(x, mid - size / 2., size, size));
                    }
                    size
                }
                Bit::Words(text, size, weight, shade) => {
                    let text = words(text, &font(size * k, *weight), &shade.color(dark));
                    let CGSize { width, height } = text.size();
                    text.drawAtPoint(CGPoint::new(x, (mid - height / 2.).round()));
                    width.ceil()
                }
                Bit::Key(text, ink, ground) => {
                    let font = font(KEY.2 * k, Weight::Regular);
                    let text = words(text, &font, &ink.color(dark));
                    let CGSize { width, height } = text.size();
                    let high = KEY.0 * k;
                    let wide = (width.ceil() + 2. * KEY.1 * k).max(high);
                    ground.color(dark).setFill();
                    round(rect(x, mid - high / 2., wide, high), 6. * k).fill();
                    let left = x + (wide - width) / 2.;
                    text.drawAtPoint(CGPoint::new(left, (mid - height / 2.).round()));
                    wide
                }
            };
        }
    }

    /// What VoiceOver reads.
    fn text(&self) -> String {
        let words = self.0.iter().filter_map(|bit| match bit {
            Bit::Words(text, ..) | Bit::Key(text, ..) => Some(text.as_str()),
            _ => None,
        });
        words.collect::<Vec<_>>().join(" ")
    }
}

pub struct Capsule {
    line: RefCell<Line>,
    tall: f64,
    k: f64,
}

define_class!(
    // SAFETY: AppKit draws the view on the main thread.
    #[unsafe(super=NSView)]
    #[thread_kind=MainThreadOnly]
    #[name="SnipbaraPill"]
    #[ivars=Capsule]
    /// A line on a dark capsule that is as large as the line needs.
    pub struct Pill;
    unsafe impl NSObjectProtocol for Pill {}
    impl Pill {
        #[unsafe(method(isFlipped))]
        fn flipped(&self)->bool {true}
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self,_dirty:CGRect) {
            let Capsule {line, k, ..} = self.ivars();
            let all = self.bounds();
            Shade::Dark.on(self).setFill();
            round(all, all.size.height / 2.).fill();
            line.borrow().draw(all, *k, look::dark(self));
        }
    }
);

impl Pill {
    pub fn new(mtm: MainThreadMarker, tall: f64, k: f64) -> Retained<Self> {
        let capsule = Capsule {
            line: RefCell::default(),
            tall,
            k,
        };
        // SAFETY: NSView's designated initializer, on the main thread.
        let this: Retained<Self> = unsafe {
            msg_send![super(Self::alloc(mtm).set_ivars(capsule)), initWithFrame: CGRect::default()]
        };
        this.setAccessibilityElement(true);
        // SAFETY: an immutable AppKit constant.
        this.setAccessibilityRole(Some(unsafe { NSAccessibilityStaticTextRole }));
        this
    }

    /// Say something else, and find a place for the size that takes.
    pub fn say(&self, line: Line, place: impl FnOnce(CGSize) -> CGPoint) {
        let Capsule { line: now, tall, k } = self.ivars();
        if *now.borrow() != line {
            let text = NSString::from_str(&line.text());
            self.setFrameSize(CGSize::new(line.wide(*k).ceil(), (tall * k).ceil()));
            now.replace(line);
            // SAFETY: the value of static text is a string.
            unsafe { self.setAccessibilityValue(Some(&text)) };
            self.setNeedsDisplay(true);
        }
        self.setFrameOrigin(place(self.frame().size));
    }
}

/// Words that AppKit draws and VoiceOver reads. Their box always fits them.
pub struct Label(Retained<NSTextField>);

impl Label {
    pub fn new(mtm: MainThreadMarker, font: &NSFont, color: &NSColor) -> Self {
        let field = NSTextField::labelWithString(&NSString::from_str(""), mtm);
        field.setFont(Some(font));
        field.setTextColor(Some(color));
        if let Some(cell) = field.cell() {
            cell.setWraps(true);
            cell.setTruncatesLastVisibleLine(true);
        }
        Self(field)
    }

    /// For words that take several lines.
    pub fn centered(self) -> Self {
        self.0.setAlignment(NSTextAlignment::Center);
        self
    }

    /// Say something else, in one line that is as long as it needs. After a
    /// line break of its own, nobody would see the rest.
    pub fn say(&self, text: &str) -> CGSize {
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if self.0.stringValue().to_string() != text {
            self.0.setStringValue(&NSString::from_str(&text));
        }
        self.within(f64::MAX, 1)
    }

    /// Make do with this much room. What doesn't fit the last line ends in "…".
    pub fn within(&self, wide: f64, lines: isize) -> CGSize {
        self.0.setMaximumNumberOfLines(lines);
        let CGSize { width, height } = self.0.sizeThatFits(CGSize::new(wide, f64::MAX));
        let size = CGSize::new(width.min(wide).ceil(), height.ceil());
        self.0.setFrameSize(size);
        size
    }

    pub fn put(&self, x: f64, y: f64) {
        self.0.setFrameOrigin(CGPoint::new(x, y));
    }

    pub fn ink(&self, color: &NSColor) {
        self.0.setTextColor(Some(color));
    }

    pub fn view(&self) -> &NSView {
        &self.0
    }
}

/// A field for one line of typing. A longer one moves along instead of going
/// on below, where nobody would see it.
pub fn field(mtm: MainThreadMarker, hint: &str, wide: f64, k: f64) -> Retained<NSTextField> {
    let letters = font(13. * k, Weight::Regular);
    let place = rect(0., 0., wide * k, 18. * k);
    let field = NSTextField::initWithFrame(NSTextField::alloc(mtm), place);
    field.setFont(Some(&letters));
    field.setTextColor(Some(&Shade::Ink.living()));
    // The system's gray is hard to read here.
    let hint = words(hint, &letters, &Shade::Sub.living());
    field.setPlaceholderAttributedString(Some(&hint));
    field.setBordered(false);
    field.setDrawsBackground(false);
    field.setFocusRingType(NSFocusRingType::None);
    field.setUsesSingleLineMode(true);
    if let Some(cell) = field.cell() {
        cell.setScrollable(true);
    }
    field
}

/// How long a recording is, on the corner of its picture.
pub fn tag(text: &str, k: f64) -> Retained<NSImage> {
    let line = Line::default()
        .gap(7.)
        .icon(Icon::Play, 9., Shade::White)
        .gap(4.)
        .words(text, 11., Weight::Medium, Shade::White)
        .gap(7.);
    let size = CGSize::new(line.wide(k).ceil(), 18. * k);
    let draw = RcBlock::new(move |all: CGRect| {
        Shade::Dark.color(false).setFill();
        round(all, all.size.height / 2.).fill();
        line.draw(all, k, false);
        Bool::YES
    });
    NSImage::imageWithSize_flipped_drawingHandler(size, true, &draw)
}
