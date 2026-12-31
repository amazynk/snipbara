//! Throw a take away and record the same thing again.
use super::*;
use record::Live;

/// How long the question stays.
#[cfg(not(target_os = "macos"))]
const PATIENCE: Duration = Duration::from_secs(3);

impl Live {
    /// The same part of the source, whose picture has this size now.
    fn area_again(&mut self, full: crate::capture::Area) -> Result<crate::capture::Area> {
        #[cfg_attr(not(target_os = "macos"), expect(unused_mut))]
        let mut area = self.area;
        #[cfg(target_os = "macos")]
        {
            let window = self.shot.is_window();
            if let Some(target) = &mut self.shot.target {
                // A window can have another size by now.
                if window && target.full == area {
                    area = full;
                }
                target.full = full;
            }
        }
        area.checked(full.w, full.h)
    }
}

impl App {
    /// The window's button and its key. Its first press only asks, because the
    /// take is gone afterwards.
    #[cfg(not(target_os = "macos"))]
    pub(super) fn press_over(&mut self) -> Result<()> {
        self.window.request_redraw();
        let Now::Recording(live) = &mut self.now else {
            return Ok(());
        };
        if !live.clock.ready() || live.again.is_some() {
            return Ok(());
        }
        let now = Instant::now();
        if live.over.take().is_none_or(|until| until <= now) {
            live.over = Some(now + PATIENCE);
            return Ok(());
        }
        self.start_over()
    }

    /// Whoever calls this has asked already.
    pub(super) fn start_over(&mut self) -> Result<()> {
        self.window.request_redraw();
        let Now::Recording(live) = &self.now else {
            return Ok(());
        };
        if !live.clock.ready() || live.again.is_some() {
            return Ok(());
        }
        let (source, rate) = (live.shot.source, live.shot.rate);
        let session = cfg_select! {
            target_os = "linux" => {{
                let same = live.same.as_ref();
                let same = same.and_then(|same| Session::again(source, rate, same));
                same.unwrap_or_else(|| self.session(source, rate))?
            }}
            _ => self.session(source, rate)?,
        };
        let wake = self.wake.clone();
        session.on_ready(move || wake());
        if let Now::Recording(live) = &mut self.now {
            live.again = Some(session);
        }
        Ok(())
    }

    /// The old take goes on until the new one has its first picture.
    pub(super) fn poll_again(&mut self) {
        let Now::Recording(live) = &mut self.now else {
            return;
        };
        let first = match live.again.as_ref().map(Session::latest) {
            None | Some(Ok(None)) => return,
            Some(Ok(Some(first))) => live.area_again(first.rect()).map(|area| (first, area)),
            Some(Err(e)) => Err(e),
        };
        let Some(session) = live.again.take() else {
            return;
        };
        #[cfg_attr(windows, expect(unused))]
        let (first, area) = match first {
            Ok(first) => first,
            Err(e) => return self.fail(e),
        };
        let Some(live) = take!(self, Recording) else {
            return;
        };
        let shot = live.forget();
        // Time to get back to the beginning.
        #[cfg(target_os = "macos")]
        let (counts, film, keys) = (shot.spot.is_some(), shot.film, shot.keys);
        #[cfg(target_os = "linux")]
        let (counts, film, keys) = (shot.spot.is_some() && self.waits(), false, false);
        #[cfg(not(windows))]
        if counts {
            let plan = crate::plan::Plan {
                film: true,
                audio: shot.audio,
                camera: film,
                keys,
                delay: 3,
                ..self.settings.plan
            };
            if let Err(e) = self.wait(shot, session, first, area, plan) {
                self.call_off(e);
            }
            return;
        }
        let begin = record::Begin {
            shot,
            session,
            area,
        };
        if let Err(e) = self.record_area(begin) {
            self.call_off(e);
        }
    }

    #[cfg(not(target_os = "macos"))]
    pub(super) fn over_patience(&mut self) -> Option<Duration> {
        let live = self.now.live_mut()?;
        let left = live.over?.saturating_duration_since(Instant::now());
        if left.is_zero() {
            live.over = None;
            self.window.request_redraw();
            return None;
        }
        Some(left)
    }
}
