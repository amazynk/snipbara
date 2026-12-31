//! What the sentence on the first page means, as a small film: someone selects
//! a part of a page, records it, cuts off its end and drops it into a chat.
use crate::macos::{
    form,
    look::{Shade, calm, rect},
    text::{Label, Weight, font},
};
use objc2::{
    MainThreadMarker, MainThreadOnly, define_class, msg_send, rc::Retained,
    runtime::NSObjectProtocol,
};
use objc2_app_kit::*;
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{NSArray, NSNumber, NSString};
use objc2_quartz_core::{
    CAKeyframeAnimation, CALayer, CAMediaTiming, CAMediaTimingFunction,
    kCAMediaTimingFunctionEaseInEaseOut,
};

const WIDE: f64 = 372.;
/// The desktop, and all of it with the names of the steps.
const DESK: f64 = 178.;
const TALL: f64 = 206.;
/// How far the capybara looks over its edge.
const HEAD: f64 = 41.;
/// Seconds until it starts over.
const LASTS: f64 = 9.4;

/// What gets selected, as the left and top edge, width and height.
const PART: [f64; 4] = [30., 78., 172., 74.];
/// The recording as a strip of pictures, and how much of its end goes.
const STRIP: [f64; 4] = [30., 98., 172., 36.];
const CUT: f64 = 56.;
/// The recording in the chat.
const SENT: [f64; 4] = [262., 72., 80., 50.];

/// When something happens.
const REACH: f64 = 0.9;
const PRESS: f64 = 1.6;
const LET_GO: f64 = 2.4;
const STOP: f64 = 4.4;
const TRIM: f64 = 5.5;
const TRIMMED: f64 = 6.2;
const SEND: f64 = 6.6;
const THERE: f64 = 7.2;
const FADE: f64 = LASTS - 0.4;

/// The names of the steps, and when each begins.
const STEPS: [(&str, f64); 4] = [
    ("Select", REACH),
    ("Record", LET_GO),
    ("Trim", STOP),
    ("Paste", SEND),
];

define_class!(
    // SAFETY: AppKit calls the view on the main thread.
    #[unsafe(super=NSView)]
    #[thread_kind=MainThreadOnly]
    #[name="SnipbaraTour"]
    struct Stage;
    unsafe impl NSObjectProtocol for Stage {}
    impl Stage {
        #[unsafe(method(viewDidMoveToWindow))]
        fn moved(&self) {self.build();}
        #[unsafe(method(viewDidChangeEffectiveAppearance))]
        fn changed(&self) {self.build();}
    }
);

/// The scene with its steps below it. `rise` is for the first time someone
/// sees it.
pub fn view(mtm: MainThreadMarker, rise: bool) -> Retained<NSView> {
    // This counts from the bottom. Only the scene itself counts from the top.
    let holder = form::holder(mtm, WIDE, HEAD + TALL);
    let capybara = crate::macos::bar::greeter(mtm, 58., rise);
    capybara.setFrameOrigin(CGPoint::new(34., TALL - 0.5));
    holder.addSubview(&capybara);
    // SAFETY: NSView's designated initializer.
    let stage: Retained<Stage> = unsafe {
        msg_send![super(Stage::alloc(mtm).set_ivars(())), initWithFrame: rect(0., TALL - DESK, WIDE, DESK)]
    };
    let root = CALayer::layer();
    stage.setLayer(Some(&root));
    stage.setWantsLayer(true);
    stage.setAccessibilityElement(true);
    // SAFETY: an immutable AppKit constant.
    stage.setAccessibilityRole(Some(unsafe { NSAccessibilityImageRole }));
    stage.setAccessibilityLabel(Some(&NSString::from_str(
        "Someone selects a part of a page, records it, cuts off its end and drops it into a chat.",
    )));
    holder.addSubview(&stage);
    let words: Vec<_> = STEPS
        .iter()
        .map(|(name, _)| {
            let label = Label::new(mtm, &font(13., Weight::Bold), &Shade::Ink.living());
            let size = label.say(name);
            (label, size)
        })
        .collect();
    let gap = 26.;
    let all: f64 = words.iter().map(|(_, size)| size.width + gap).sum::<f64>() - gap;
    let mut x = (WIDE - all) / 2.;
    for (i, (label, size)) in words.iter().enumerate() {
        label.put(x, 0.);
        x += size.width + gap;
        let view = label.view();
        // The scene has said it already.
        view.setAccessibilityElement(false);
        view.setWantsLayer(true);
        holder.addSubview(view);
        let Some(layer) = view.layer().filter(|_| !calm()) else {
            continue;
        };
        let from = STEPS[i].1;
        let until = STEPS.get(i + 1).map_or(FADE, |next| next.1);
        let (dim, lit) = (0.42, 1.);
        track(
            &layer,
            "opacity",
            &[
                (0., dim),
                (from, dim),
                (from + 0.2, lit),
                (until, lit),
                (until + 0.2, dim),
            ],
        );
    }
    holder
}

/// Values at some moments. It moves gently from one to the next.
fn track(layer: &CALayer, path: &str, moments: &[(f64, f64)]) {
    let last = moments.last().copied();
    let all: Vec<_> = moments
        .iter()
        .copied()
        .chain(last.map(|(_, value)| (LASTS, value)))
        .collect();
    let path = NSString::from_str(path);
    let film = CAKeyframeAnimation::animationWithKeyPath(Some(&path));
    let values: Vec<_> = all.iter().map(|m| NSNumber::new_f64(m.1).into()).collect();
    let times: Vec<_> = all
        .iter()
        .map(|m| NSNumber::new_f64((m.0 / LASTS).min(1.)))
        .collect();
    // SAFETY: numbers fit every path this is used with, and the constant
    // never changes.
    let ease = unsafe {
        film.setValues(Some(&NSArray::from_retained_slice(&values)));
        CAMediaTimingFunction::functionWithName(kCAMediaTimingFunctionEaseInEaseOut)
    };
    film.setKeyTimes(Some(&NSArray::from_retained_slice(&times)));
    film.setTimingFunctions(Some(&NSArray::from_retained_slice(&vec![
        ease;
        all.len() - 1
    ])));
    film.setDuration(LASTS);
    film.setRepeatCount(f32::INFINITY);
    layer.addAnimation_forKey(&film, Some(&path));
}

/// Visible from one moment to another.
fn show(layer: &CALayer, from: f64, until: f64) {
    layer.setOpacity(0.);
    if !calm() {
        let moments = [
            (0., 0.),
            (from, 0.),
            (from + 0.2, 1.),
            (until, 1.),
            (until + 0.2, 0.),
        ];
        track(layer, "opacity", &moments);
    }
}

impl Stage {
    fn sheet(
        &self,
        under: &CALayer,
        [x, y, w, h]: [f64; 4],
        radius: f64,
        shade: Shade,
    ) -> Retained<CALayer> {
        let layer = CALayer::layer();
        // Everything here grows from its left upper corner.
        layer.setAnchorPoint(CGPoint::default());
        layer.setFrame(rect(x, y, w, h));
        layer.setCornerRadius(radius);
        layer.setBackgroundColor(Some(&shade.on(self).CGColor()));
        under.addSublayer(&layer);
        layer
    }

    fn line(&self, layer: &CALayer, wide: f64, shade: Shade) {
        layer.setBorderWidth(wide);
        layer.setBorderColor(Some(&shade.on(self).CGColor()));
    }

    /// The columns of a chart. They go up and down while it is recorded.
    fn chart(&self, under: &CALayer, [w, h]: [f64; 2], moves: bool) {
        let one = w / 13.;
        for (i, part) in [0.45, 0.7, 0.55, 0.9, 0.3, 0.75].into_iter().enumerate() {
            let shade = if i == 4 { Shade::Red } else { Shade::Accent };
            let (x, tall) = (one * (1. + 2. * i as f64), h * part);
            let bar = self.sheet(under, [x, h - tall, one, tall], one / 4., shade);
            if moves && !calm() {
                let other = [0.8, 0.4, 0.85, 0.6, 0.12, 0.5][i] * h;
                let beat = |a: f64, b: f64| {
                    [
                        (0., a),
                        (LET_GO + 0.2, a),
                        (LET_GO + 1., b),
                        (LET_GO + 1.8, a),
                    ]
                };
                track(&bar, "bounds.size.height", &beat(tall, other));
                track(&bar, "position.y", &beat(h - tall, h - other));
            }
        }
    }

    /// Everything again, in the colors of light or dark.
    fn build(&self) {
        let Some(root) = self.layer() else { return };
        // SAFETY: nobody else holds on to these layers.
        unsafe { root.setSublayers(None) };
        let desk = self.sheet(&root, [0., 0., WIDE, DESK], 12., Shade::Fill);
        desk.setMasksToBounds(true);
        desk.setGeometryFlipped(true);
        self.line(&desk, 1., Shade::Line);

        // A page with a chart.
        let page = self.sheet(&desk, [18., 16., 196., 148.], 8., Shade::Paper);
        self.line(&page, 1., Shade::Line);
        for i in 0..3 {
            self.sheet(
                &page,
                [9. + 9. * f64::from(i), 8., 5., 5.],
                2.5,
                Shade::Press,
            );
        }
        self.sheet(&page, [14., 24., 74., 7.], 3.5, Shade::Faint);
        self.sheet(&page, [14., 38., 160., 5.], 2.5, Shade::Press);
        self.sheet(&page, [14., 48., 128., 5.], 2.5, Shade::Press);
        let [x, y, w, h] = PART;
        let chart = self.sheet(
            &page,
            [x - 18. + 6., y - 16. + 7., w - 12., h - 14.],
            4.,
            Shade::Group,
        );
        self.chart(&chart, [w - 12., h - 14.], true);

        // People who talk.
        let chat = self.sheet(&desk, [230., 16., 124., 148.], 8., Shade::Paper);
        self.line(&chat, 1., Shade::Line);
        for i in 0..3 {
            self.sheet(
                &chat,
                [9. + 9. * f64::from(i), 8., 5., 5.],
                2.5,
                Shade::Press,
            );
        }
        let said = self.sheet(&chat, [10., 24., 70., 22.], 8., Shade::Fill);
        self.sheet(&said, [9., 9., 48., 4.], 2., Shade::Sub);
        let answer = self.sheet(&chat, [10., 114., 56., 22.], 8., Shade::Fill);
        self.sheet(&answer, [9., 9., 34., 4.], 2., Shade::Sub);

        // All but the part that gets selected.
        const FAR: f64 = 500.;
        let around = [x - FAR, y - FAR, w + 2. * FAR, h + 2. * FAR];
        let dim = self.sheet(&desk, around, 0., Shade::Fill);
        dim.setBackgroundColor(None);
        dim.setBorderWidth(FAR);
        let black = NSColor::blackColor().colorWithAlphaComponent(0.3);
        dim.setBorderColor(Some(&black.CGColor()));
        let part = self.sheet(&desk, PART, 0., Shade::Fill);
        part.setBackgroundColor(None);
        self.line(&part, 2., Shade::Accent);
        let live = self.sheet(&desk, [x + w - 40., y - 8., 34., 16.], 8., Shade::Record);
        self.sheet(&live, [7., 5., 6., 6.], 3., Shade::White);
        self.sheet(&live, [17., 6.5, 10., 3.], 1.5, Shade::White);

        // The strip on its card, with an end to drag.
        let [x, y, w, h] = STRIP;
        let card = self.sheet(
            &desk,
            [x - 10., y - 22., w + 20., h + 44.],
            10.,
            Shade::Paper,
        );
        self.line(&card, 1., Shade::Line);
        card.setShadowOpacity(0.24);
        card.setShadowRadius(9.);
        card.setShadowOffset(CGSize::new(0., 3.));
        let strip = self.sheet(&card, [10., 22., w, h], 7., Shade::Paper);
        let films = self.sheet(&strip, [0., 0., w, h], 7., Shade::Under);
        films.setMasksToBounds(true);
        let one = w / 5.;
        for i in 0..5 {
            let picture = [one * f64::from(i) + 4., 6., one - 8., h - 12.];
            let picture = self.sheet(&films, picture, 2., Shade::Group);
            self.chart(&picture, [one - 8., h - 12.], false);
        }
        let gone = self.sheet(&films, [w, 0., w, h], 0., Shade::Under);
        let kept = self.sheet(&strip, [0., 0., w, h], 7., Shade::Fill);
        kept.setBackgroundColor(None);
        self.line(&kept, 2.5, Shade::Accent);
        let grip = self.sheet(&kept, [w - 9., 0., 9., h], 4., Shade::Accent);
        self.sheet(&grip, [3.5, h / 2. - 6., 2., 12.], 1., Shade::White);

        // The same in the chat.
        let sent = self.sheet(&desk, SENT, 9., Shade::Accent);
        let [_, _, wide, high] = SENT;
        let picture = self.sheet(&sent, [4., 4., wide - 8., high - 8.], 6., Shade::Paper);
        self.chart(&picture, [wide - 8., high - 8.], false);

        let arrow = CALayer::layer();
        arrow.setAnchorPoint(CGPoint::new(0.24, 0.18));
        let image = NSCursor::arrowCursor().image();
        arrow.setBounds(CGRect::new(CGPoint::default(), image.size()));
        // SAFETY: a layer can show an image of AppKit.
        unsafe { arrow.setContents(Some(&image)) };
        // The image is upright, and this scene counts from the top.
        arrow.setGeometryFlipped(true);
        desk.addSublayer(&arrow);

        if calm() {
            // The end of it says the most.
            for layer in [&card, &live, &dim] {
                layer.setHidden(true);
            }
            arrow.setHidden(true);
            return;
        }
        let [x, y, w, h] = PART;
        for (layer, more) in [(&part, 0.), (&dim, 2. * FAR)] {
            let grow = |to: f64| [(0., more), (PRESS, more), (LET_GO, to + more)];
            track(layer, "bounds.size.width", &grow(w));
            track(layer, "bounds.size.height", &grow(h));
        }
        show(&part, PRESS - 0.1, STOP);
        show(&dim, PRESS - 0.1, STOP);
        show(&live, LET_GO + 0.1, STOP);
        show(&card, STOP + 0.1, SEND);
        let cut = [(0., 0.), (TRIM, 0.), (TRIMMED, CUT)];
        let less = |from: f64| cut.map(|(t, by)| (t, from - by));
        let [left, top, long, high] = STRIP;
        track(&gone, "position.x", &less(long));
        track(&kept, "bounds.size.width", &less(long));
        track(&grip, "position.x", &less(long - 9.));
        // From the strip into the chat, and gone before it starts over.
        show(&sent, SEND, FADE);
        show(&answer, THERE + 0.4, FADE);
        let fly = |from: f64, to: f64| [(0., from), (SEND, from), (THERE, to)];
        track(&sent, "position.x", &fly(left + 18., SENT[0]));
        track(&sent, "position.y", &fly(top - 7., SENT[1]));
        let hand = [
            (0., (238., 150.)),
            (REACH, (238., 150.)),
            (PRESS - 0.1, (x, y)),
            (PRESS, (x, y)),
            (LET_GO, (x + w, y + h)),
            (LET_GO + 0.4, (x + w, y + h)),
            (LET_GO + 1.1, (222., 158.)),
            (STOP + 0.3, (222., 158.)),
            (TRIM - 0.1, (left + long - 5., top + high / 2.)),
            (TRIM, (left + long - 5., top + high / 2.)),
            (TRIMMED, (left + long - 5. - CUT, top + high / 2.)),
            (SEND, (left + 60., top + high / 2.)),
            (THERE, (SENT[0] + 42., SENT[1] + 25.)),
            (THERE + 0.5, (SENT[0] + 42., SENT[1] + 25.)),
            (FADE, (238., 150.)),
        ];
        track(&arrow, "position.x", &hand.map(|(t, at)| (t, at.0)));
        track(&arrow, "position.y", &hand.map(|(t, at)| (t, at.1)));
    }
}
