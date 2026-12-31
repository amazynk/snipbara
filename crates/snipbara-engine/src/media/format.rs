//! How a capture is saved. This belongs to the edit, so copying, dragging and
//! saving agree and undo covers it.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Format {
    /// Save a recording as an animated GIF.
    pub gif: bool,
    /// Save a still as a JPG. Without the field, older versions can still
    /// open the edit.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub jpg: bool,
    #[serde(skip_serializing_if = "Quality::usual")]
    pub quality: Quality,
    pub size: Size,
    /// Trade detail for a smaller recording.
    pub small: bool,
}

/// How closely a JPG follows the picture, in percent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Quality(u8);

impl Default for Quality {
    /// Text stays clean in a file half as large as the best one.
    fn default() -> Self {
        Self(88)
    }
}

impl Quality {
    pub const RANGE: std::ops::RangeInclusive<u8> = 40..=100;

    pub fn new(percent: u8) -> Self {
        Self(percent.clamp(*Self::RANGE.start(), *Self::RANGE.end()))
    }

    pub fn percent(self) -> u8 {
        self.0
    }

    fn usual(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Size {
    #[default]
    Full,
    ThreeQuarters,
    Half,
    /// The longest side at most. Never enlarges.
    Within(u32),
}

impl Format {
    pub(crate) fn valid(&self) -> bool {
        self.size != Size::Within(0) && Quality::RANGE.contains(&self.quality.0)
    }

    pub fn fit(&self, w: u32, h: u32) -> (u32, u32) {
        let longest = u64::from(w.max(h));
        let target = match self.size {
            Size::Full => longest,
            Size::ThreeQuarters => (longest * 3).div_ceil(4),
            Size::Half => longest.div_ceil(2),
            Size::Within(n) => longest.min(u64::from(n)),
        };
        if target == longest {
            return (w, h);
        }
        let side = |n: u32| {
            let scaled = (u64::from(n) * target + longest / 2) / longest;
            // Video needs even sides.
            (scaled as u32).next_multiple_of(2).min(n)
        };
        (side(w), side(h))
    }

    /// How many pictures a second the file has.
    pub fn rate(&self, fps: u32) -> u32 {
        if self.gif {
            fps / self.step(u64::from(fps)) as u32
        } else {
            fps
        }
    }

    /// Ticks between the pictures of a GIF. Whole ticks keep motion even.
    pub(super) fn step(&self, fps: u64) -> u64 {
        (fps / if self.small { 15 } else { 30 }).max(1)
    }
}

/// Saving a recording as a GIF promised 60 pictures a second.
#[test]
fn a_gif_says_how_many_pictures_it_gets() {
    let gif = |small| Format {
        gif: true,
        small,
        ..Format::default()
    };
    assert_eq!(gif(false).rate(60), 30);
    assert_eq!(gif(true).rate(60), 15);
    assert_eq!(gif(false).rate(30), 30);
    assert_eq!(Format::default().rate(60), 60);
}
