//! A bigger look at a capture on a Linux screen, without opening it. The
//! picture grows out of where it is and goes back into it. Recordings play.
//! `src/macos/glance.rs` does the same on the Mac.
use super::{
    floating::{Drawn, Panel},
    past::Id,
    *,
};
use crate::{
    bar::{Press, Tap, Turn},
    draw::{Rect, rect},
    linux::float::{Felt, Floats, Stroke},
    media::{Player, Show},
    spring::{Feel, Spring},
};
use snipbara_engine::errors::Note as _;
use std::ops::Range;

/// The most of the screen that it takes, and the most that it is enlarged.
const MOST: (f64, f64) = (0.74, 0.76);
const LARGER: f64 = 1.4;
const ROUND: f32 = 14.;
/// How dark everything else gets.
const DIM: f64 = 128.;

/// What to look at.
pub(super) struct Sight {
    pub id: Id,
    pub clip: Clip,
    /// The way it is saved.
    pub picture: Frame,
}

pub(super) struct Glance {
    panel: Panel,
    screen: Rect,
    id: Id,
    /// What it shows now, and where that was loaded.
    picture: Frame,
    loaded: Option<[f32; 4]>,
    /// In pixels, whatever a recording shows later.
    size: (u32, u32),
    /// Where it comes from, on this screen.
    from: Option<Rect>,
    /// Nothing until it has its place.
    spring: Option<Spring>,
    /// Another one takes the place of the one before.
    turned: bool,
    movie: Option<Movie>,
    leaving: bool,
}

/// One round after another, with sound.
struct Movie {
    clip: Clip,
    edit: Edit,
    show: Show,
    /// Its moment has not come yet.
    next: Option<(Range<u64>, Frame)>,
    sound: Option<Player>,
    begun: bool,
    longest: u32,
    wake: media::Wake,
}

impl Movie {
    fn new(clip: Clip, longest: u32, wake: media::Wake) -> Result<Self> {
        // The original may show what someone hid.
        let edit = clip.current_edit()?;
        Ok(Self {
            show: Show::new(&clip, &edit, longest, wake.clone())?,
            clip,
            edit,
            next: None,
            sound: None,
            begun: false,
            longest,
            wake,
        })
    }

    /// Returns the picture that is due, and when to ask again. Somebody wakes
    /// us for the first one and once there is sound.
    fn step(&mut self) -> Result<(Option<Frame>, Option<Duration>)> {
        if self.next.is_none() {
            self.next = self.show.take()?;
        }
        if !self.begun {
            if self.next.is_none() {
                return Ok((None, None));
            }
            self.begun = true;
            let (first, wake) = (self.edit.first(), self.wake.clone());
            let sound = self.clip.play_edit(&self.edit, first, wake);
            self.sound = sound.or_note("A look without sound").flatten();
        }
        let started = match &self.sound {
            Some(sound) => sound.started().or_note("The sound of a look has ended"),
            None => None,
        };
        match started {
            Some(None) => return Ok((None, None)),
            Some(Some(epoch)) => self.show.begin(epoch),
            None => {
                self.sound = None;
                self.show.begin(Instant::now());
            }
        }
        let (now, mut picture) = (Instant::now(), None);
        while let Some((at, frame)) = self
            .next
            .take_if(|(at, _)| self.show.due(at.start).is_some_and(|due| due <= now))
        {
            picture = Some(frame);
            self.next = self.show.take()?.filter(|(next, _)| next.start >= at.end);
        }
        let end = self.show.end();
        if end.is_some_and(|end| end <= now) {
            *self = Self::new(self.clip.clone(), self.longest, self.wake.clone())?;
            return Ok((picture, None));
        }
        let due = self
            .next
            .as_ref()
            .and_then(|(at, _)| self.show.due(at.start));
        let wait = due.or(end).map(|due| due.saturating_duration_since(now));
        Ok((picture, wait))
    }
}

impl App {
    /// Someone looks at one capture. Not any more while it goes away.
    pub(super) fn looks(&self) -> bool {
        self.floating.glance.as_ref().is_some_and(|g| !g.leaving)
    }

    /// `from` is where the small picture is, among all screens.
    pub(super) fn look_at(&mut self, sight: Sight, from: Option<Rect>) -> Result<()> {
        let wake = self.wake.clone();
        if let Some(glance) = self.floating.glance.as_mut().filter(|g| !g.leaving) {
            return glance.turn(sight, wake);
        }
        let Some(Some(floats)) = &self.floating.floats else {
            return Ok(());
        };
        let on = |s: &Rect| from.is_some_and(|from| s.contains(from.mid()));
        let screen = floats.screens().into_iter().find(on);
        let screen = screen.or_else(|| floats.screen(None));
        let screen = screen.context("No screen")?;
        self.floating.glance = Some(Glance::new(floats, screen, sight, from, wake)?);
        if let Some(film) = &self.floating.film {
            film.listens(false);
        }
        Ok(())
    }

    /// Where the small picture of a capture is, among all screens.
    fn small_place(&self, id: &Id) -> Option<Rect> {
        let on = self.shelf.items.iter().find(|i| i.id == *id);
        match on.and_then(|item| item.card.as_ref()) {
            Some(card) => self.floating.whereabouts(card),
            None => self.reel_place(id),
        }
    }

    pub(super) fn sync_glance(&mut self) -> Result<Option<Duration>> {
        if !matches!(self.now, Now::Home | Now::Review(_)) {
            // Something new begins, and that needs the screen.
            self.floating.glance = None;
        }
        let floating = &mut self.floating;
        let (Some(Some(floats)), Some(glance)) = (&mut floating.floats, &mut floating.glance)
        else {
            return Ok(None);
        };
        let presses = glance.listen(floats)?;
        for press in presses {
            self.glanced(press);
        }
        let unwatched = self.unwatched();
        let floating = &mut self.floating;
        let (Some(Some(floats)), Some(glance)) = (&floating.floats, &mut floating.glance) else {
            return Ok(None);
        };
        if glance.gone() {
            floating.glance = None;
            return Ok(None);
        }
        let wait = glance.play()?;
        let next = glance.show(&mut self.canvas, floats, unwatched)?;
        Ok([wait, next].into_iter().flatten().min())
    }

    /// The bigger look answers to the keys of the capture it shows.
    fn glanced(&mut self, press: Press) {
        let Some(id) = self.floating.glance.as_ref().map(|g| g.id.clone()) else {
            return;
        };
        match press {
            Press::Turn(_) => self.look_beside(&id, press),
            Press::Card(tap) => {
                if matches!(tap, Tap::Close | Tap::Edit) {
                    let to = self.small_place(&id).filter(|_| tap == Tap::Close);
                    if let Some(glance) = &mut self.floating.glance {
                        glance.leave(to);
                    }
                    if let Some(film) = &self.floating.film {
                        film.listens(true);
                    }
                }
                if tap != Tap::Close {
                    self.do_with(&id, tap);
                }
            }
            _ => {}
        }
        (self.wake)();
    }
}

impl Glance {
    fn new(
        floats: &Floats,
        screen: Rect,
        sight: Sight,
        from: Option<Rect>,
        wake: media::Wake,
    ) -> Result<Self> {
        let from = from.map(|r| rect(r.x - screen.x, r.y - screen.y, r.w, r.h));
        let float = floats.open_full(screen)?;
        let mut glance = Self {
            // Nobody records while it shows, so KWin needn't hide it.
            panel: Panel::bare(float, None),
            screen,
            id: sight.id.clone(),
            size: (0, 0),
            picture: sight.picture.clone(),
            loaded: None,
            from,
            spring: None,
            turned: false,
            movie: None,
            leaving: false,
        };
        glance.turn(sight, wake)?;
        Ok(glance)
    }

    /// Look at another one in the same place.
    fn turn(&mut self, sight: Sight, wake: media::Wake) -> Result<()> {
        let Sight { id, clip, picture } = sight;
        let longest = (self.screen.w.max(self.screen.h) * 2.) as u32;
        self.movie = match clip.rate() {
            Some(_) => Some(Movie::new(clip, longest, wake)?),
            None => None,
        };
        self.id = id;
        self.size = (picture.width(), picture.height());
        (self.picture, self.loaded) = (picture, None);
        self.panel.fresh = true;
        self.turned = self.spring.is_some();
        Ok(())
    }

    fn listen(&mut self, floats: &mut Floats) -> Result<Vec<Press>> {
        let mut presses = vec![];
        for (felt, _) in self.panel.listen(floats).felt {
            match felt {
                Felt::Closed => anyhow::bail!("The desktop has closed it"),
                _ if self.leaving => {}
                Felt::Pressed(true) | Felt::Asked => presses.push(Press::Card(Tap::Close)),
                Felt::Key(stroke) => presses.extend(key(stroke)),
                Felt::Pressed(false)
                | Felt::At(_)
                | Felt::Left
                | Felt::Draw
                | Felt::Next
                | Felt::Up(_)
                | Felt::Held(_)
                | Felt::Turned(_)
                | Felt::Keyed(_) => {}
            }
        }
        Ok(presses)
    }

    /// Back into the small picture, or just away.
    fn leave(&mut self, to: Option<Rect>) {
        (self.leaving, self.movie) = (true, None);
        self.panel.float.leave_keys().or_note("It keeps the keys");
        self.panel.fresh = true;
        let Some(spring) = &mut self.spring else {
            return;
        };
        let [x, y, w, h, _] = spring.end();
        let to = to.map_or([x, y, w, h, 0.], |to| {
            [to.x - self.screen.x, to.y - self.screen.y, to.w, to.h, 0.].map(f64::from)
        });
        spring.aim(to, Feel::QUICK);
    }

    fn gone(&self) -> bool {
        self.leaving && self.spring.is_none_or(|spring| !spring.moving())
    }

    /// A recording begins to play once its picture is in place.
    fn play(&mut self) -> Result<Option<Duration>> {
        let rests = self.spring.is_some_and(|spring| !spring.moving());
        let Some(movie) = self.movie.as_mut().filter(|_| rests) else {
            return Ok(None);
        };
        let (picture, wait) = movie.step()?;
        if let Some(picture) = picture {
            (self.picture, self.loaded) = (picture, None);
            self.panel.fresh = true;
        }
        Ok(wait)
    }

    /// Where it rests, in points.
    fn page(&self, (w, h): (f32, f32), density: f32) -> [f64; 5] {
        let (w, h) = (f64::from(w), f64::from(h));
        let own = |pixels: u32| f64::from(pixels) / f64::from(density);
        let (wide, tall) = (own(self.size.0), own(self.size.1));
        let scale = LARGER.min(w * MOST.0 / wide).min(h * MOST.1 / tall);
        let (wide, tall) = ((wide * scale).round(), (tall * scale).round());
        [
            ((w - wide) / 2.).round(),
            ((h - tall) / 2.).round(),
            wide,
            tall,
            1.,
        ]
    }

    fn show(
        &mut self,
        canvas: &mut Canvas,
        floats: &Floats,
        unwatched: bool,
    ) -> Result<Option<Duration>> {
        let (Some(size), Some(density)) = (self.panel.size(floats), self.panel.density(floats))
        else {
            return Ok(None);
        };
        if !self.panel.fresh {
            return Ok(None);
        }
        if let Some(early) = self.panel.early() {
            return Ok(Some(early));
        }
        let page = self.page(size, density);
        if std::mem::take(&mut self.turned) {
            (self.from, self.spring) = (None, Some(Spring::still(page)));
        }
        let first = self.spring.is_none();
        let spring = self.spring.get_or_insert_with(|| {
            let [x, y, w, h, _] = page;
            let from = self.from.map(|r| [r.x, r.y, r.w, r.h].map(f64::from));
            // Only the first one comes from somewhere.
            let small = [x + w * 0.03, y + h * 0.03, w * 0.94, h * 0.94];
            let [x, y, w, h] = from.unwrap_or(small);
            Spring::still([x, y, w, h, 0.])
        });
        if first {
            spring.aim(page, Feel::SOFT);
        }
        // Before the first step, or that would wait for it.
        let at = match self.loaded {
            Some(at) => at,
            None => {
                let longest = (page[2].max(page[3]) * f64::from(density)).ceil() as u32;
                let still = self.movie.as_ref().is_none_or(|movie| !movie.begun);
                let picture = if still {
                    self.picture.shrink(longest)
                } else {
                    self.picture.clone()
                };
                let Some(sheet) = self.panel.sheet(canvas, floats)? else {
                    return Ok(None);
                };
                *self.loaded.insert(canvas.renew(sheet, &picture))
            }
        };
        let step = self.panel.step(floats);
        let moves = spring.advance(step);
        let [x, y, w, h, shown] = spring.now();
        let whole = self.from.is_some() && !self.leaving;
        let glass = self.picture.translucent();
        self.panel.draw(canvas, floats, |c, _| {
            let all = rect(0., 0., size.0, size.1);
            // It is told to the desktop with every picture of ours.
            if unwatched {
                let shown = shown.clamp(0., 1.);
                c.fill(all, 0., (DIM * shown) as u32);
                c.seen = if whole { 1. } else { shown as f32 };
                let page = rect(x as f32, y as f32, w as f32, h as f32);
                let page = if moves { page } else { c.snapped(page) };
                c.loaded_picture(page, at, ROUND, glass);
                c.seen = 1.;
            }
            Drawn {
                body: vec![all],
                moves,
            }
        })?;
        if !moves {
            // A recording begins to play now, or it is gone.
            let soon = self.leaving || self.starts();
            return Ok(soon.then_some(Duration::ZERO));
        }
        Ok(None)
    }

    fn starts(&self) -> bool {
        self.movie.as_ref().is_some_and(|movie| !movie.begun)
    }
}

/// What the keys do here, by their numbers on every keyboard.
fn key(stroke: Stroke) -> Option<Press> {
    if stroke.held.command() {
        return Some(Press::Card(match stroke.letter?.to_ascii_lowercase() {
            'c' => Tap::Copy,
            's' => Tap::Save,
            'e' => Tap::Edit,
            'w' => Tap::Close,
            _ => return None,
        }));
    }
    if !stroke.held.none() {
        return None;
    }
    Some(match stroke.key {
        1 | 57 => Press::Card(Tap::Close),
        28 | 96 => Press::Card(Tap::Edit),
        105 => Press::Turn(Turn::Back),
        106 => Press::Turn(Turn::On),
        102 => Press::Turn(Turn::First),
        107 => Press::Turn(Turn::Last),
        _ => return None,
    })
}
