//! The picture of a new capture on its way from where it was taken to the
//! corner. It crosses a surface over the whole screen that lets every click
//! through.
use super::{
    super::floating::{Drawn, Panel},
    card::Body,
};
use crate::{
    draw::{Canvas, Rect, rect},
    linux::{float::Floats, veil::Unseen},
    pile::Side,
    ui::Controls,
    way::{FLIGHT, OVER, Way},
};
use anyhow::Result;
use std::{
    rc::Rc,
    time::{Duration, Instant},
};

pub struct Flight {
    panel: Panel,
    pub body: Rc<Body>,
    from: Rect,
    /// How many seconds of the way are over. Nothing before the first picture.
    gone: Option<f64>,
    /// The picture for the way and the one for the card.
    pictures: Option<[[f32; 4]; 2]>,
    /// Its last picture is drawn.
    there: bool,
    done: bool,
}

/// How often it looks whether the card is complete.
const LANDED: Duration = Duration::from_millis(50);

impl Flight {
    pub fn new(floats: &Floats, screen: Rect, body: &Rc<Body>) -> Result<Option<Self>> {
        let Some(from) = body.spot.at else {
            return Ok(None);
        };
        Ok(Some(Self {
            panel: Panel::bare(floats.open_over(screen)?, None),
            body: body.clone(),
            from,
            gone: None,
            pictures: None,
            there: false,
            done: false,
        }))
    }

    pub const fn over(&self) -> bool {
        self.done
    }

    /// `to` counts from the edge of the screen at this side.
    pub fn show(
        &mut self,
        canvas: &mut Canvas,
        floats: &mut Floats,
        side: Side,
        to: Option<Rect>,
        proof: Option<&Unseen>,
    ) -> Result<Option<Duration>> {
        let heard = self.panel.listen(floats);
        // Too late, or someone records now. The card is there without it.
        let late = self.body.flight.get().is_none_or(|at| at.elapsed() >= OVER);
        let Some(proof) = proof.filter(|_| !heard.closed() && !late) else {
            self.done = true;
            self.body.flight.set(None);
            self.body.dirty.set(true);
            return Ok(None);
        };
        let (Some(size), Some(to)) = (self.panel.size(floats), to) else {
            return Ok(None);
        };
        if let Some(wait) = self.panel.early() {
            return Ok(Some(wait));
        }
        let pictures = match self.pictures {
            Some(pictures) => pictures,
            None => {
                let density = self.panel.density(floats).unwrap_or(1.);
                let Some(sheet) = self.panel.sheet(canvas, floats)? else {
                    return Ok(None);
                };
                let own = self.body.picture.borrow();
                let small = own.shrink((to.w.max(to.h) * density).round().max(1.) as u32);
                let large = self.body.large.borrow_mut().take();
                let places = canvas.load(sheet, &[large.as_ref().unwrap_or(&own), &small]);
                let pictures = [places[0], places[1]];
                *self.pictures.insert(pictures)
            }
        };
        let step = self.panel.step(floats);
        if self.gone.is_none() {
            // The card waits for the picture, however long the desktop took.
            self.body.flight.set(Some(Instant::now()));
        }
        let gone = self.gone.map_or(0., |gone| gone + step);
        self.gone = Some(gone);
        let time = (gone / FLIGHT.as_secs_f64()) as f32;
        let end = match side {
            Side::Right => size.0,
            Side::Left => 0.,
        };
        let to = rect(end + to.x, to.y, to.w, to.h);
        let way = Way::at(time, self.from, to, self.body.part as f32);
        if time >= 1. && std::mem::replace(&mut self.there, true) {
            // It lies on its card until all of that shows.
            return Ok(Some(LANDED));
        }
        self.panel.draw(canvas, floats, |c, _| {
            Controls::flight(c, &way, pictures, proof);
            Drawn {
                body: vec![],
                moves: time < 1.,
            }
        })?;
        Ok(Some(LANDED))
    }
}
