//! Shows what is being captured on a Linux screen: corners around the area,
//! and the rest a little darker, like on the Mac. It is below the bar, and
//! clicks go through it.
use super::{
    floating::{Drawn, Panel},
    *,
};
use crate::{
    draw::Rect,
    linux::veil::{Unseen, Veil},
    ui::Around,
};

/// What goes on in the area.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tone {
    /// It counts down.
    Waiting,
    Live,
    Paused,
}

pub(super) struct Brackets {
    panel: Panel,
    zone: Rect,
    tone: Tone,
    unseen: Option<Unseen>,
}

impl App {
    pub(super) fn sync_brackets(&mut self) -> Result<Option<Duration>> {
        let (spot, tone) = match &self.now {
            // They stay for a recording, and are gone before a picture.
            Now::Counting(counting) if counting.runs() || counting.plan.film => {
                (counting.shot.spot, Tone::Waiting)
            }
            Now::Recording(live) => {
                let paused = live.clock.paused();
                (
                    live.shot.spot,
                    if paused { Tone::Paused } else { Tone::Live },
                )
            }
            Now::Scrolling(scroll) => (scroll.shot.spot, Tone::Waiting),
            _ => (None, Tone::Live),
        };
        // A window can move, so it has none.
        let zone = spot.and_then(|spot| spot.at);
        let unwatched = self.unwatched();
        let floating = &mut self.floating;
        floating.brackets.take_if(|b| Some(b.zone) != zone);
        let (Some(Some(floats)), Some(zone)) = (&mut floating.floats, zone) else {
            return Ok(None);
        };
        let brackets = match &mut floating.brackets {
            Some(brackets) => brackets,
            None => {
                let screen = floats.screen(spot.and_then(|spot| spot.screen));
                let float = floats.open_under(screen.context("No screen")?)?;
                floating.brackets.insert(Brackets {
                    panel: Panel::bare(float, floating.veil.as_ref()),
                    zone,
                    tone,
                    unseen: None,
                })
            }
        };
        let heard = brackets.panel.listen(floats);
        anyhow::ensure!(!heard.closed(), "The desktop has closed it");
        brackets.panel.fresh |= std::mem::replace(&mut brackets.tone, tone) != tone;
        if brackets.unseen.is_none() {
            let size = floats.size(&brackets.panel.float);
            let veil: Option<&Veil> = floating.veil.as_ref();
            brackets.unseen = veil.and_then(|veil| veil.covers(size));
            brackets.panel.fresh |= brackets.unseen.is_some();
        }
        if let Some(early) = brackets.panel.early() {
            return Ok(Some(early));
        }
        if brackets.panel.fresh {
            let nobody = unwatched.then(Unseen::unwatched);
            let around = Around {
                zone,
                tone,
                // Without that, only what lies outside of the area is drawn.
                unseen: nobody.as_ref().or(brackets.unseen.as_ref()),
            };
            brackets.panel.draw(&mut self.canvas, floats, |c, ui| {
                ui.around(c, &around);
                Drawn {
                    body: vec![],
                    moves: false,
                }
            })?;
        }
        Ok(None)
    }
}
