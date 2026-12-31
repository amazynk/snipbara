//! The first screen: ways to start, and an interrupted recording to recover.
use super::*;
use snipbara_engine::media::Recovery;

const EDGE: f32 = 20.;
const TILE: f32 = 92.;
const GAP: f32 = 10.;

pub struct Home<'a> {
    /// The desktop asks what to capture.
    pub asks: bool,
    pub pending: &'a [Recovery],
    /// There are captures from before.
    #[cfg(target_os = "linux")]
    pub past: bool,
}

impl Home<'_> {
    pub fn size(pending: bool) -> (f64, f64) {
        (640., Self::least(pending).1)
    }

    pub fn least(pending: bool) -> (f64, f64) {
        let rows = f64::from(TOP) + 4. + f64::from(TILE) + f64::from(EDGE);
        (520., rows + if pending { 68. } else { 0. })
    }
}

/// The ways to start fill the window. They share a row while that is low, and
/// the first one gets a row of its own in a higher window.
fn tiles(all: Rect) -> [Rect; 3] {
    let third = (all.w - 2. * GAP) / 3.;
    let high = (all.h - GAP) / 2.;
    if high < 64. || third > 0.9 * all.h {
        return [0., 1., 2.].map(|i| rect(all.x + i * (third + GAP), all.y, third, all.h));
    }
    let half = (all.w - GAP) / 2.;
    let below = all.y + high + GAP;
    [
        rect(all.x, all.y, all.w, high),
        rect(all.x, below, half, high),
        rect(all.x + half + GAP, below, half, high),
    ]
}

impl Controls {
    pub fn home(&mut self, c: &mut Canvas, v: &Home<'_>) {
        let t = c.theme;
        let (w, h) = c.size();
        // Its words start above the edge of the tiles.
        let mut x = EDGE - 12.;
        let mut link = |c: &mut Canvas, action, name| {
            let r = rect(x, TOP / 2. - 15., Self::wide(c, (None, name)), 30.);
            self.button(c, r, action, (None, name), Tone::Bare, true);
            x = r.right();
        };
        #[cfg(target_os = "linux")]
        if v.past {
            link(c, Captures, "Recent Captures");
        }
        link(c, Settings, "Settings");
        let mut y = TOP + 4.;
        if let Some(take) = v.pending.first() {
            self.interrupted(c, rect(EDGE, y, w - 2. * EDGE, 56.), take, v.pending.len());
            y += 68.;
        }
        let new = if v.asks {
            "Choose a Source"
        } else {
            "New Capture"
        };
        let ways = [
            (Select, Icon::Area, new, "Enter"),
            (Open, Icon::Folder, "Open", "Ctrl+O"),
            (Demo, Icon::Play, "Sample Clip", ""),
        ];
        let room = rect(EDGE, y, w - 2. * EDGE, (h - y - EDGE).max(TILE));
        for ((action, icon, label, shortcut), r) in ways.into_iter().zip(tiles(room)) {
            let main = action == Select;
            let over = self.add(r, action, label, shortcut);
            let ground = match (main, over, self.held(action)) {
                (true, true, _) => t.accent_hover,
                (true, ..) => t.accent,
                (_, _, true) => t.press,
                (_, true, _) => t.hover,
                _ => t.control,
            };
            c.fill(r, 12., ground);
            let (ink, quiet) = if main {
                (WHITE, 0xffffffc0)
            } else {
                (t.ink, t.sub)
            };
            c.icon(icon, rect(r.x + 14., r.y + 14., 22., 22.), 22., ink);
            let keys = line((r.x + 44., r.y + 25.), r.w - 58.);
            c.right(shortcut, keys, SMALL, quiet);
            let name = line((r.x + 14., r.bottom() - 20.), r.w - 28.);
            c.text(label, name, bold(14.), ink);
        }
    }

    fn interrupted(&mut self, c: &mut Canvas, r: Rect, take: &Recovery, count: usize) {
        let t = c.theme;
        c.fill(r, 12., t.tint);
        c.icon(Icon::Reset, rect(r.x + 14., r.y, 18., r.h), 18., t.glow);
        let y = r.mid().1 - 15.;
        let mut x = r.right() - 13.;
        for (action, label, tone) in [
            (Recover, "Recover".to_owned(), Tone::Main),
            (DiscardTake, "Discard".into(), Tone::Plain),
            (NextTake, format!("Next of {count}"), Tone::Bare),
        ] {
            if action == NextTake && count < 2 {
                continue;
            }
            let label = (None, label.as_str());
            let wide = Self::wide(c, label);
            x -= wide;
            self.button(c, rect(x, y, wide, 30.), action, label, tone, true);
            x -= 8.;
        }
        let (left, room) = (r.x + 44., x - r.x - 48.);
        let name = line((left, r.y + 20.), room);
        c.text("Interrupted recording", name, bold(13.), t.ink);
        let when = take
            .recorded_at()
            .map_or_else(|| "On this device".into(), age);
        c.text(&when, line((left, r.y + 38.), room), SMALL, t.sub);
    }
}
