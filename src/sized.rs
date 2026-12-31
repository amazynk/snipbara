//! A size that someone types instead of dragging it. Pixels like "1280x720",
//! a width like "800" or a shape like "16:9".
use crate::capture::Area;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Typed {
    Pixels(f64, Option<f64>),
    Shape(f64),
}

pub fn parse(text: &str) -> Option<Typed> {
    let numbers = text
        .split(|c: char| !c.is_ascii_digit() && c != '.')
        .filter(|s| !s.is_empty())
        .map(|s| s.parse().ok().filter(|n| *n > 0.))
        .collect::<Option<Vec<f64>>>()?;
    match numbers[..] {
        [w, h] if text.contains(':') => Some(Typed::Shape(w / h)),
        [w, h] => Some(Typed::Pixels(w, Some(h))),
        [w] if !text.contains(':') => Some(Typed::Pixels(w, None)),
        _ => None,
    }
}

/// Add what someone typed, if it can be part of a size.
pub fn push(text: &mut String, c: char) {
    let c = match c {
        '×' | '*' | ' ' | ',' => 'x',
        '/' => ':',
        c => c,
    };
    let known = text.contains(['x', ':']);
    let sign = matches!(c, 'x' | ':') && !text.is_empty() && !known;
    if text.len() < 12 && (c.is_ascii_digit() || c == '.' || sign) {
        text.push(c);
    }
}

impl Typed {
    /// That size around the middle of what was there, in pixels from the top
    /// left corner of a screen this large.
    pub fn around(self, [x, y, w, h]: [f64; 4], most: (f64, f64)) -> Area {
        let (mid, middle) = (x + w / 2., y + h / 2.);
        let (w, h) = match self {
            Self::Pixels(w, Some(h)) => (w.min(most.0), h.min(most.1)),
            Self::Pixels(wide, None) => {
                let fit = (wide / w).min(most.0 / w).min(most.1 / h);
                (w * fit, h * fit)
            }
            Self::Shape(ratio) => {
                let w = w.min(most.1 * ratio);
                (w, w / ratio)
            }
        };
        let (w, h) = (w.round().max(4.), h.round().max(4.));
        let start = |mid: f64, len: f64, most: f64| (mid - len / 2.).round().clamp(0., most - len);
        Area {
            x: start(mid, w, most.0) as u32,
            y: start(middle, h, most.1) as u32,
            w: w as u32,
            h: h as u32,
        }
    }
}

#[test]
fn a_typed_size_is_pixels_a_width_or_a_shape() {
    let mut text = "12".to_owned();
    for c in "80 720x".chars() {
        push(&mut text, c);
    }
    assert_eq!(text, "1280x720");
    assert_eq!(parse(&text), Some(Typed::Pixels(1280., Some(720.))));
    assert_eq!(parse("800"), Some(Typed::Pixels(800., None)));
    assert_eq!(parse("16:9"), Some(Typed::Shape(16. / 9.)));
    for wrong in ["", "16:", "0x20", "1.2.3"] {
        assert_eq!(parse(wrong), None, "{wrong}");
    }
    // It keeps the middle, and stays on the screen.
    let most = (2560., 1600.);
    let area = Typed::Pixels(1280., Some(720.)).around([0., 0., 400., 300.], most);
    assert_eq!((area.x, area.y, area.w, area.h), (0, 0, 1280, 720));
    let area = Typed::Shape(16. / 9.).around([1000., 700., 160., 200.], most);
    assert_eq!((area.x, area.y, area.w, area.h), (1000, 755, 160, 90));
}
