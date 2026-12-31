//! Draw on a Linux screen while a recording runs. KWin keeps this surface out
//! of the recording, and without that there is no pen. `src/macos/ink.rs` does
//! the same on the Mac.
use super::{
    floating::{Drawn, Panel},
    *,
};
use crate::{
    bar::Press,
    draw::Rect,
    editor::Point,
    ink::{FADES, STAYS, Stroke},
    linux::{
        float::{Felt, Floats},
        veil::{Unseen, Veil},
    },
};
use snipbara_engine::errors::Note as _;

/// Someone who scrolls means the page below. It gets whatever comes in this
/// time, because nothing tells when they are done.
const THROUGH: Duration = Duration::from_millis(600);

/// How finely the way between two points is bent.
const BENDS: usize = 4;

pub(super) struct Ink {
    /// On its screen, in points.
    pub area: Rect,
    width: f32,
    color: u32,
    wake: media::Wake,
    panel: Option<Panel>,
    /// Until KWin has answered, nothing may be drawn here.
    unseen: Option<Unseen>,
    listens: bool,
    /// What is being drawn, and since when.
    line: Option<(Instant, Vec<Point>)>,
    /// They go by themselves.
    old: Vec<(Instant, Vec<Point>)>,
    done: Vec<Stroke>,
    changed: bool,
    /// Until then the page below gets what is meant for it.
    through: Option<Instant>,
    fresh: bool,
}

impl Ink {
    /// It draws at every step of a line anyway.
    pub fn show(
        area: Rect,
        width: f64,
        color: u32,
        wake: media::Wake,
        _steps: bool,
    ) -> Option<Self> {
        Some(Self {
            area,
            width: width as f32,
            color,
            wake,
            panel: None,
            unseen: None,
            listens: false,
            line: None,
            old: vec![],
            done: vec![],
            changed: false,
            through: None,
            fresh: false,
        })
    }

    /// Clicks go to the apps below again. What was drawn goes by itself.
    pub fn listen(&mut self, on: bool) {
        if !on {
            self.end();
        }
        self.listens = on;
        if let Some(panel) = &mut self.panel {
            panel.fresh = true;
            let float = &panel.float;
            let keys = if on {
                float.take_keys()
            } else {
                float.leave_keys()
            };
            keys.or_note("The pen and the keyboard");
        }
        (self.wake)();
    }

    /// Whether there is something new since the last time.
    pub fn changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }

    /// The line that is being drawn, and since when.
    pub fn drawing(&self) -> Option<(Instant, Vec<(f64, f64)>)> {
        let (from, points) = self.line.as_ref().filter(|(_, points)| points.len() > 1)?;
        Some((*from, self.parts(points)))
    }

    /// As parts of the whole.
    fn parts(&self, points: &[Point]) -> Vec<(f64, f64)> {
        let part = |v: f32, all: f32| f64::from(v) / f64::from(all);
        let points = points.iter();
        points
            .map(|(x, y)| (part(*x, self.area.w), part(*y, self.area.h)))
            .collect()
    }

    pub fn take(&mut self) -> Vec<Stroke> {
        std::mem::take(&mut self.done)
    }

    fn extend(&mut self, (x, y): Point) {
        let p = (x.clamp(0., self.area.w), y.clamp(0., self.area.h));
        if let Some((_, points)) = &mut self.line
            && points
                .last()
                .is_none_or(|l| (l.0 - p.0).hypot(l.1 - p.1) >= 1.)
        {
            points.push(p);
            self.changed = true;
        }
    }

    fn end(&mut self) {
        self.changed = true;
        // A click is no drawing.
        let Some((from, points)) = self.line.take_if(|(_, points)| points.len() > 1) else {
            self.line = None;
            return;
        };
        let now = Instant::now();
        self.done.push(Stroke {
            points: self.parts(&points),
            from,
            until: now,
        });
        self.old.push((now, points));
    }

    /// Returns whether someone is done with the pen.
    fn feel(&mut self, floats: &mut Floats) -> Result<bool> {
        let Some(panel) = &mut self.panel else {
            return Ok(false);
        };
        let heard = panel.listen(floats);
        let mouse = panel.ui.mouse;
        let mut over = false;
        for (felt, _) in heard.felt {
            match felt {
                Felt::Closed => anyhow::bail!("The desktop has closed it"),
                Felt::Pressed(true) if self.listens => {
                    self.line = Some((Instant::now(), vec![]));
                    self.extend(mouse);
                }
                Felt::Pressed(false) => self.end(),
                Felt::At(at) => {
                    floats.point_with(CursorIcon::Crosshair);
                    self.extend(at);
                }
                Felt::Key(stroke) => over |= stroke.key == 1,
                Felt::Turned(_) if self.listens && self.line.is_none() => {
                    self.through = Some(Instant::now() + THROUGH);
                    self.fresh = true;
                }
                Felt::Pressed(true)
                | Felt::Asked
                | Felt::Left
                | Felt::Draw
                | Felt::Next
                | Felt::Up(_)
                | Felt::Held(_)
                | Felt::Turned(_)
                | Felt::Keyed(_) => {}
            }
        }
        Ok(over && self.listens)
    }

    /// Returns when something changes by itself.
    fn draw(&mut self, canvas: &mut Canvas, floats: &Floats) -> Result<Option<Duration>> {
        let gone = STAYS + Duration::from_secs_f64(FADES);
        let before = self.old.len();
        self.old.retain(|(at, _)| at.elapsed() < gone);
        let Some(panel) = &mut self.panel else {
            return Ok(None);
        };
        // Until the oldest one begins to go, nothing moves.
        let first = self.old.first().map(|(at, _)| at.elapsed());
        let moves = first.is_some_and(|age| age >= STAYS);
        panel.fresh |= moves || self.old.len() != before || std::mem::take(&mut self.fresh);
        if self.through.is_some_and(|until| until <= Instant::now()) {
            self.through = None;
            panel.fresh = true;
        }
        let back = self.through.map(|until| until - Instant::now());
        let next = first.map(|age| STAYS.saturating_sub(age));
        let next = next.into_iter().chain(back).min();
        if !panel.fresh {
            return Ok(next);
        }
        if let Some(early) = panel.early() {
            return Ok(Some(early));
        }
        let hears = self.listens && self.through.is_none();
        let body = hears.then_some(rect_of(self.area));
        let (width, color) = (self.width, self.color);
        let (line, old, unseen) = (&self.line, &self.old, &self.unseen);
        panel.draw(canvas, floats, |c, _| {
            if unseen.is_some() {
                for (at, points) in old {
                    let late = at.elapsed().saturating_sub(STAYS).as_secs_f64() / FADES;
                    // Thinner and thinner. Parts of a line that lie on each
                    // other would show if it became transparent.
                    trace(c, points, width * (1. - late.min(1.)) as f32, color);
                }
                if let Some((_, points)) = line {
                    trace(c, points, width, color);
                }
            }
            Drawn {
                body: body.into_iter().collect(),
                moves,
            }
        })?;
        Ok(next.filter(|_| !moves))
    }
}

/// The same place on a surface of its own.
fn rect_of(area: Rect) -> Rect {
    crate::draw::rect(0., 0., area.w, area.h)
}

/// Through the middle between two points, so corners are round.
fn bend(points: &[Point]) -> Vec<Point> {
    let mid = |a: Point, b: Point| ((a.0 + b.0) / 2., (a.1 + b.1) / 2.);
    let (Some(&first), Some(&last)) = (points.first(), points.last()) else {
        return vec![];
    };
    let mut out = vec![first];
    for three in points.windows(3) {
        let (from, over, to) = (mid(three[0], three[1]), three[1], mid(three[1], three[2]));
        out.extend((0..=BENDS).map(|step| {
            let t = step as f32 / BENDS as f32;
            let (a, b, c) = ((1. - t) * (1. - t), 2. * t * (1. - t), t * t);
            (
                a * from.0 + b * over.0 + c * to.0,
                a * from.1 + b * over.1 + c * to.1,
            )
        }));
    }
    out.push(last);
    out
}

fn trace(c: &mut Canvas, points: &[Point], width: f32, color: u32) {
    for pair in bend(points).windows(2) {
        c.line(pair[0], pair[1], width, color);
    }
}

impl App {
    /// Whether someone could draw now. Without KWin's help it would be in the
    /// recording twice, and only an area says where it is.
    pub(super) fn may_draw(&self, live: &record::Live) -> bool {
        let veil = self.floating.veil.as_ref();
        self.floating.floats()
            && veil.is_some_and(|veil| !veil.never())
            && live.shot.spot.is_some_and(|spot| spot.at.is_some())
    }

    pub(super) fn sync_ink(&mut self) -> Result<Option<Duration>> {
        let Now::Recording(live) = &mut self.now else {
            return Ok(None);
        };
        let floating = &mut self.floating;
        let (Some(Some(floats)), Some(ink)) = (&mut floating.floats, &mut live.ink) else {
            return Ok(None);
        };
        if ink.panel.is_none() {
            let screen = floats.screen(live.shot.spot.and_then(|spot| spot.screen));
            let screen = screen.context("No screen")?;
            let float = floats.open_beneath(screen, ink.area)?;
            if ink.listens {
                float.take_keys()?;
            }
            ink.panel = Some(Panel::bare(float, floating.veil.as_ref()));
        }
        if ink.feel(floats)? {
            self.act(Action::Bar(Press::Step));
            return Ok(Some(Duration::ZERO));
        }
        if let Some(panel) = &mut ink.panel
            && ink.unseen.is_none()
        {
            let veil: Option<&Veil> = floating.veil.as_ref();
            ink.unseen = veil.and_then(|veil| veil.covers(floats.size(&panel.float)));
            panel.fresh |= ink.unseen.is_some();
        }
        live.keep_strokes();
        match &mut live.ink {
            Some(ink) => ink.draw(&mut self.canvas, floats),
            None => Ok(None),
        }
    }
}

#[test]
fn a_bent_line_begins_and_ends_where_it_was_drawn() {
    let points = [(0., 0.), (10., 0.), (10., 10.)];
    let line = bend(&points);
    assert_eq!((line[0], line[line.len() - 1]), (points[0], points[2]));
    // It cuts the corner a little and never leaves the way.
    let inside = |p: &Point| (0. ..=10.).contains(&p.0) && (0. ..=10.).contains(&p.1);
    assert!(line.iter().all(inside) && !line.contains(&points[1]));
    assert_eq!(bend(&points[..2]), points[..2]);
    assert!(bend(&[]).is_empty());
}
