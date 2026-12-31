//! Choosing on the frozen screen on Windows and Linux. Our window fills the
//! screen for that, or on Linux a surface of its own where something can float.
//! It shows the picture of the screen and has the bar on it.
use super::*;
#[cfg(target_os = "linux")]
use crate::bar::Unhidden;
use crate::{
    bar::{Around, Item, Phase, Press, choices, hints, letter, sizing},
    capture::Area,
    choose::{Chooser, Held, Key, On},
    plan::{Aim, Plan},
};
use capture::Shot;

pub(super) struct Choosing {
    pub session: Session,
    pub frame: Frame,
    pub shot: Shot,
    pub chooser: Chooser,
    /// Snipbara waited in the tray before, so it goes back there.
    #[cfg(target_os = "linux")]
    pub quiet: bool,
    /// What the desktop calls the windows that can be hidden.
    #[cfg(target_os = "linux")]
    pub names: Vec<String>,
    /// It starts as soon as the desktop has hidden them.
    #[cfg(target_os = "linux")]
    pub going: Option<std::time::Instant>,
    /// Why nothing was hidden, and how long the bar says so.
    #[cfg(target_os = "linux")]
    pub answer: Option<(Unhidden, Instant)>,
}

impl Choosing {
    pub fn area(&self) -> Option<Area> {
        self.chooser.area(self.frame.rect())
    }
}

impl App {
    /// The screen stands still, and someone can choose a part of it.
    pub(super) fn freeze(
        &mut self,
        session: Session,
        shot: Shot,
        frame: Frame,
        #[cfg(target_os = "linux")] quiet: bool,
    ) {
        #[cfg(target_os = "linux")]
        {
            self.clear_news();
        }
        self.canvas.set_picture(&frame);
        #[cfg(target_os = "linux")]
        let over = self.lay_over(session.place());
        #[cfg(not(target_os = "linux"))]
        let over = false;
        let screen = self.screen_of(&session, &frame);
        let mut chooser = Chooser::new();
        chooser.adjust = self.settings.adjust;
        if let Some((id, area)) = self.settings.area
            && id == self.screen_id(&session, &frame)
        {
            chooser.remember(area, frame.rect());
        }
        #[cfg(target_os = "linux")]
        let (names, spans) = if over {
            self.windows(session.place()).into_iter().unzip()
        } else {
            Default::default()
        };
        #[cfg(target_os = "linux")]
        chooser.show_windows(spans);
        // Nobody can point at one here.
        if self.settings.plan.aim == Aim::Window
            && (self.settings.plan.film || !chooser.sees_windows())
        {
            self.plan(|p| p.aim(Aim::Area));
        }
        // The bar would have no place to say how long the page is.
        if self.settings.plan.aim == Aim::Scroll && !over {
            self.plan(|p| p.aim(Aim::Area));
        }
        self.go(Now::Choosing(Box::new(Choosing {
            session,
            frame,
            shot,
            chooser,
            #[cfg(target_os = "linux")]
            quiet,
            #[cfg(target_os = "linux")]
            names,
            #[cfg(target_os = "linux")]
            going: None,
            #[cfg(target_os = "linux")]
            answer: None,
        })));
        if !over {
            self.window.cover(screen);
        }
    }

    /// Which screen the picture is from, so our window covers the same one.
    fn screen_of(&self, _session: &Session, frame: &Frame) -> Option<MonitorHandle> {
        let screens = self.window.screens();
        #[cfg(target_os = "linux")]
        if let Some((x, y)) = _session.place()
            && let Some(at) = screens.iter().position(|m| {
                let at = m.position().to_logical::<i32>(m.scale_factor());
                (at.x, at.y) == (x, y)
            })
        {
            return screens.into_iter().nth(at);
        }
        let full = frame.rect();
        let mut same = screens
            .into_iter()
            .filter(|m| (m.size().width, m.size().height) == (full.w, full.h));
        same.next().filter(|_| same.next().is_none())
    }

    /// Which screen an area is from. Where it is among the others is all that
    /// stays the same.
    fn screen_id(&self, session: &Session, frame: &Frame) -> u32 {
        #[cfg(target_os = "linux")]
        let place = session.place();
        #[cfg(not(target_os = "linux"))]
        let place = None;
        let place = place.or_else(|| {
            let screen = self.screen_of(session, frame)?;
            let at = screen.position().to_logical::<i32>(screen.scale_factor());
            Some((at.x, at.y))
        });
        let (x, y) = place.unwrap_or_default();
        u32::from(x as u16) << 16 | u32::from(y as u16)
    }

    /// The area from last time and where that is, if it was on this screen.
    #[cfg(target_os = "linux")]
    pub(super) fn last_area(
        &self,
        session: &Session,
        frame: &Frame,
    ) -> Option<(Area, capture::Spot)> {
        let (id, area) = self.settings.area?;
        let full = frame.rect();
        if id != self.screen_id(session, frame) || area.checked(full.w, full.h).is_err() {
            return None;
        }
        let place = session.place();
        let screen = self.floating.floats.as_ref().and_then(Option::as_ref);
        let screen = screen.and_then(|floats| floats.screen(place));
        let at = screen.map(|screen| {
            let part = |n: u32, long: f32, all: u32| n as f32 * long / all as f32;
            crate::draw::rect(
                part(area.x, screen.w, full.w),
                part(area.y, screen.h, full.h),
                part(area.w, screen.w, full.w),
                part(area.h, screen.h, full.h),
            )
        });
        Some((area, capture::Spot { at, screen: place }))
    }

    pub(super) fn plan(&mut self, change: impl FnOnce(&mut Plan)) {
        let mut plan = self.settings.plan;
        change(&mut plan);
        if plan != self.settings.plan {
            self.remember(|s| s.plan = plan);
        }
    }

    /// What the bar offers now, and what it says above that.
    pub(super) fn choice(&self, choosing: &Choosing) -> (Vec<Item>, Vec<crate::bar::Hint>) {
        let (plan, phase) = (self.settings.plan, choosing.chooser.phase());
        let screens = cfg_select! {
            target_os = "linux" => match &self.floating.floats {
                Some(Some(floats)) => floats.screens().len(),
                _ => self.window.screens().len(),
            },
            _ => self.window.screens().len(),
        };
        let more = wayland() && screens > 1;
        // They open on a surface of their own.
        let past = cfg_select! {
            target_os = "linux" => self.overlaid() && self.has_recents(),
            _ => false,
        };
        let past = past.then_some(None);
        let floats = cfg_select! {
            target_os = "linux" => self.overlaid(),
            _ => false,
        };
        let items = choices(plan, Some(phase), Around { past, more, floats });
        #[cfg(target_os = "linux")]
        if let Some((why, _)) = choosing.answer {
            return (items, why.hint());
        }
        if choosing.chooser.typed().is_some() {
            return (items, sizing());
        }
        (
            items,
            hints(
                plan,
                phase,
                choosing.chooser.sees_windows() && !plan.film,
                choosing.chooser.last(plan.aim).is_some(),
                None,
            ),
        )
    }

    /// Hand a change of the choice on, and start if that finishes it.
    fn choose(&mut self, change: impl FnOnce(&mut Chooser, &mut Plan) -> bool) {
        let mut plan = self.settings.plan;
        let Now::Choosing(choosing) = &mut self.now else {
            return;
        };
        let done = change(&mut choosing.chooser, &mut plan);
        self.plan(|p| *p = plan);
        self.window.request_redraw();
        if done && let Err(e) = self.chosen() {
            self.call_off(e);
        }
    }

    /// The choice is made.
    pub(super) fn chosen(&mut self) -> Result<()> {
        #[cfg_attr(not(target_os = "linux"), expect(unused_mut))]
        let Some(mut choosing) = take!(self, Choosing) else {
            return Ok(());
        };
        // Nothing is recorded that someone has just hidden.
        #[cfg(target_os = "linux")]
        if self.settings.plan.film && !self.floating.concealed() {
            choosing.going.get_or_insert_with(Instant::now);
            self.now = Now::Choosing(choosing);
            return Ok(());
        }
        let Some(area) = choosing.area() else {
            self.now = Now::Choosing(choosing);
            return Ok(());
        };
        if self.settings.plan.aim == Aim::Area {
            let id = self.screen_id(&choosing.session, &choosing.frame);
            #[cfg(target_os = "linux")]
            self.chose(id, area);
            #[cfg(windows)]
            self.remember(|s| s.area = Some((id, area)));
        }
        #[cfg(target_os = "linux")]
        let spot = capture::Spot {
            at: choosing.chooser.lit(self.settings.plan.aim).map(|r| {
                let [x, y, w, h] = r.map(|v| (v * self.enlarged()) as f32);
                crate::draw::rect(x, y, w, h)
            }),
            screen: choosing.session.place(),
        };
        #[cfg(target_os = "linux")]
        let on = choosing.chooser.on_pixel(area, choosing.frame.rect());
        #[cfg_attr(windows, expect(unused_mut))]
        let Choosing {
            session,
            frame,
            mut shot,
            ..
        } = *choosing;
        #[cfg(target_os = "linux")]
        {
            shot.spot = Some(spot);
            // Nothing leads back there any more.
            self.floating.resting = None;
        }
        self.window.uncover();
        #[cfg(target_os = "linux")]
        if self.settings.plan.aim == Aim::Scroll {
            self.canvas.clear_picture();
            let begin = record::Begin {
                shot,
                session,
                area,
            };
            return self.scroll_area(begin, on);
        }
        #[cfg(target_os = "linux")]
        if self.settings.plan.delay != 0 && self.waits() {
            return self.wait(shot, session, frame, area, self.settings.plan);
        }
        self.start(shot, session, frame, area, self.settings.plan)
    }

    /// Take the picture, or begin to record.
    pub(super) fn start(
        &mut self,
        mut shot: Shot,
        session: Session,
        frame: Frame,
        area: Area,
        plan: Plan,
    ) -> Result<()> {
        if !plan.film {
            drop(session);
            #[cfg(target_os = "linux")]
            if plan.aim == Aim::Text {
                self.home();
                self.read_text(crate::analysis::copy_region(frame, area, self.wake.clone()));
                return Ok(());
            }
            self.still(shot, frame, area);
            return Ok(());
        }
        shot.audio = plan.audio;
        self.record_area(record::Begin {
            shot,
            session,
            area,
        })
    }

    /// Someone pressed a button of the bar, or a key that does the same.
    pub(super) fn press_bar(&mut self, press: Press) -> Result<()> {
        match press {
            Press::Film(film) => self.choose_film(film),
            Press::Swap => self.choose_film(!self.settings.plan.film),
            Press::Aim(aim) if !aim.here() => {}
            Press::Aim(Aim::Window) if !self.sees_windows() => {
                return self.elsewhere(Aim::Window);
            }
            Press::Elsewhere => return self.elsewhere(Aim::Screen),
            Press::Size => {
                if let Now::Choosing(choosing) = &mut self.now {
                    choosing.chooser.ask_size();
                }
            }
            #[cfg(target_os = "linux")]
            Press::Hide => self.hide_or_say(),
            #[cfg(windows)]
            Press::Hide => {}
            Press::Color(color) => {
                self.overwrite()?.set_text(format!("#{color:06X}"))?;
                if let Now::Choosing(choosing) = &mut self.now {
                    choosing.chooser.note_color();
                }
            }
            // The bar beside the page has to float.
            #[cfg(target_os = "linux")]
            Press::Aim(Aim::Scroll) if !self.overlaid() => {}
            Press::Aim(aim) => {
                self.plan(|p| p.aim(aim));
                if let Now::Choosing(choosing) = &mut self.now {
                    choosing.chooser.clear();
                }
            }
            Press::Flip(extra) if extra.here() && self.settings.plan.film => {
                self.plan(|p| p.flip(extra));
            }
            #[cfg(target_os = "linux")]
            Press::Delay => return self.choose_delay(),
            #[cfg(windows)]
            Press::Delay => {}
            Press::Go => return self.chosen(),
            Press::Step => {
                let mut left = false;
                self.choose(|chooser, plan| {
                    left = !chooser.step(plan);
                    false
                });
                if left {
                    self.home();
                }
            }
            Press::Away => {
                self.home();
                #[cfg(target_os = "linux")]
                self.leave_bar();
            }
            #[cfg(target_os = "linux")]
            Press::Shots => {
                self.home();
                self.show_past();
            }
            #[cfg(windows)]
            Press::Shots => {}
            // They come with the parts of the bar that show them.
            Press::Flip(_)
            | Press::Wait(_)
            | Press::Closed
            | Press::Now
            | Press::Pause
            | Press::Mark
            | Press::Draw
            | Press::Again
            | Press::Discard
            | Press::Keep
            | Press::Stop
            | Press::Roll
            | Press::Finish
            | Press::News
            | Press::Card(_)
            | Press::On(..)
            | Press::Empty
            | Press::Page(_)
            | Press::Choose(_)
            | Press::Grab(_)
            | Press::Lift(_)
            | Press::Turn(_)
            | Press::Find
            | Press::Typed
            | Press::Left => {}
        }
        self.window.request_redraw();
        Ok(())
    }

    /// A picture of a window is a part of the frozen screen. A recording has to
    /// follow it, and only the desktop can do that.
    fn sees_windows(&self) -> bool {
        let Now::Choosing(choosing) = &self.now else {
            return false;
        };
        choosing.chooser.sees_windows() && !self.settings.plan.film
    }

    /// Keep the window under the pointer out of the recording, or let it in
    /// again. The desktop does that, and only there. Returns why it didn’t.
    #[cfg(target_os = "linux")]
    pub(super) fn hide_window(&mut self) -> Option<Unhidden> {
        let film = self.settings.plan.film;
        let Now::Choosing(choosing) = &mut self.now else {
            return None;
        };
        if self.floating.choice.is_none() || !self.floating.may_hide() {
            return Some(Unhidden::Never);
        }
        if !film {
            return Some(Unhidden::Picture);
        }
        if !choosing.chooser.hide() {
            return Some(Unhidden::Nothing);
        }
        choosing.answer = None;
        let hidden = choosing.chooser.hidden().iter();
        let names = hidden.map(|i| choosing.names[*i].clone()).collect();
        self.floating.conceal(names);
        None
    }

    /// The key for that always does something, or people think that it is
    /// broken.
    #[cfg(target_os = "linux")]
    fn hide_or_say(&mut self) {
        let Some(why) = self.hide_window() else {
            return;
        };
        note!("No window was hidden: {why:?}");
        if let Now::Choosing(choosing) = &mut self.now {
            choosing.answer = Some((why, Instant::now() + Unhidden::SAID));
        }
        self.window.request_redraw();
    }

    /// The bar goes back to its hints. Returns when.
    #[cfg(target_os = "linux")]
    pub(super) fn forget_answer(&mut self) -> Option<Duration> {
        let Now::Choosing(choosing) = &mut self.now else {
            return None;
        };
        let left = choosing.answer?.1.checked_duration_since(Instant::now());
        if left.is_none_or(|left| left.is_zero()) {
            choosing.answer = None;
            self.freshen_choice();
            self.window.request_redraw();
            return None;
        }
        left
    }

    pub(super) fn choose_film(&mut self, film: bool) {
        self.plan(|p| {
            p.film(film);
            if film && p.aim == Aim::Window {
                p.aim(Aim::Area);
            }
        });
    }

    /// Only the desktop can show us a window or another screen.
    fn elsewhere(&mut self, _aim: Aim) -> Result<()> {
        #[cfg(target_os = "linux")]
        if let Some(choosing) = take!(self, Choosing) {
            let ask = match _aim {
                Aim::Window => crate::capture::Ask::Window,
                Aim::Area | Aim::Screen | Aim::Scroll | Aim::Text => crate::capture::Ask::Screen,
            };
            let quiet = choosing.quiet;
            drop(choosing);
            self.window.uncover();
            self.canvas.clear_picture();
            return self.open_source(false, ask, Some(quiet));
        }
        Ok(())
    }

    pub(super) fn choose_moved(&mut self, (x, y): Point) {
        self.controls.mouse = (x, y);
        self.controls.moved();
        let held = Held {
            even: self.modifiers.shift_key(),
            center: self.modifiers.alt_key(),
            free: self.modifiers.control_key(),
        };
        let p = (f64::from(x), f64::from(y));
        self.choose(|chooser, plan| {
            chooser.update(p, held, plan);
            false
        });
        let Now::Choosing(choosing) = &self.now else {
            return;
        };
        let on = choosing.chooser.on(p);
        let icon = if choosing.chooser.dragging() {
            CursorIcon::Crosshair
        } else if self.controls.covered() {
            CursorIcon::Pointer
        } else {
            match on {
                On::Edge(-1, -1) | On::Edge(1, 1) => CursorIcon::NwseResize,
                On::Edge(-1, 1) | On::Edge(1, -1) => CursorIcon::NeswResize,
                On::Edge(0, _) => CursorIcon::NsResize,
                On::Edge(..) => CursorIcon::EwResize,
                On::Inside => CursorIcon::Grab,
                On::Nothing => CursorIcon::Crosshair,
            }
        };
        cfg_select! {
            target_os = "linux" => self.point_with(icon),
            _ => self.window.set_cursor(icon),
        }
    }

    pub(super) fn choose_click(&mut self, pressed: bool) {
        let action = self.controls.hit();
        let (x, y) = self.controls.mouse;
        let p = (f64::from(x), f64::from(y));
        if pressed {
            self.controls.pressed = action;
            if !self.controls.covered() {
                let aim = self.settings.plan.aim;
                self.choose(|chooser, _| {
                    chooser.begin(p, aim);
                    false
                });
            }
        } else if let Some(held) = self.controls.pressed.take() {
            if action == Some(held) {
                self.act(held);
            }
        } else {
            self.choose(Chooser::end);
        }
        self.window.request_redraw();
    }

    pub(super) fn choose_key(&mut self, key: KeyCode, text: Option<&str>) {
        use KeyCode::*;
        let Now::Choosing(choosing) = &mut self.now else {
            return;
        };
        let full = choosing.frame.rect();
        let step = if self.modifiers.shift_key() { 10. } else { 1. };
        let way = match key {
            ArrowLeft => Some((-step, 0.)),
            ArrowRight => Some((step, 0.)),
            ArrowUp => Some((0., -step)),
            ArrowDown => Some((0., step)),
            _ => None,
        };
        let exact = matches!(self.settings.plan.aim, Aim::Area | Aim::Text);
        if let Some(to) = way
            .filter(|_| exact)
            .and_then(|way| choosing.chooser.beside(way, full))
        {
            return self.move_pointer(to);
        }
        if choosing.chooser.dragging() {
            return match key {
                Space => self.choose(|chooser, _| {
                    chooser.carry(true);
                    false
                }),
                Escape => self.act(Action::Bar(Press::Step)),
                _ => {}
            };
        }
        let typed = match key {
            Escape => Some(Key::Escape),
            Enter | NumpadEnter => Some(Key::Enter),
            Backspace => Some(Key::Back),
            _ => text.and_then(|text| text.chars().next()).map(Key::Sign),
        };
        if let Some(typed) = typed.filter(|_| !self.modifiers.control_key()) {
            let mut part = false;
            self.choose(|chooser, plan| {
                part = chooser.type_size(typed, plan.aim, full);
                false
            });
            if part {
                return;
            }
        }
        let Now::Choosing(choosing) = &self.now else {
            return;
        };
        let set = choosing.chooser.phase() == Phase::Set;
        let grows = self.modifiers.control_key();
        if let Some(way) = way {
            return self.choose(|chooser, _| {
                chooser.nudge(way, grows);
                false
            });
        }
        match key {
            Escape => self.act(Action::Bar(Press::Step)),
            Tab => self.act(Action::Bar(Press::Swap)),
            Space if self.sees_windows() => {
                let aim = if self.settings.plan.aim == Aim::Window {
                    Aim::Area
                } else {
                    Aim::Window
                };
                self.act(Action::Bar(Press::Aim(aim)));
            }
            Enter | NumpadEnter if set => self.act(Action::Bar(Press::Go)),
            Enter | NumpadEnter => self.choose(|chooser, plan| chooser.accept(plan)),
            KeyA if grows => self.choose(|chooser, plan| chooser.whole(plan)),
            _ => {
                let text = text.filter(|_| !grows).map(str::to_lowercase);
                if text.as_deref() == Some("c")
                    && let Some(color) = self.color()
                {
                    return self.act(Action::Bar(Press::Color(color)));
                }
                let press = text.as_deref().and_then(letter);
                #[cfg(target_os = "linux")]
                if press == Some(Press::Delay) {
                    return self.next_delay();
                }
                if let Some(press) = press {
                    self.act(Action::Bar(press));
                }
            }
        }
    }

    /// Put the pointer somewhere on what someone chooses on. Whoever moves it
    /// says so, like for any other motion.
    fn move_pointer(&self, (x, y): (f64, f64)) {
        #[cfg(target_os = "linux")]
        if let Some(Some(floats)) = &self.floating.floats
            && let Some(over) = &self.floating.choice
        {
            let k = f64::from(over.panel.k);
            return floats.move_pointer((x * k, y * k));
        }
        let k = self.density();
        self.window.move_pointer((x * k, y * k));
    }

    pub fn key_up(&mut self, key: KeyCode) {
        if matches!(self.now, Now::Choosing(_)) {
            self.choose_key_up(key);
        }
    }

    /// Space only moves what is drawn while it is down.
    pub(super) fn choose_key_up(&mut self, key: KeyCode) {
        if key == KeyCode::Space {
            self.choose(|chooser, _| {
                chooser.carry(false);
                false
            });
        }
    }

    /// The color that the magnifier shows. For a recording the same key turns
    /// the camera on.
    fn color(&self) -> Option<u32> {
        let Now::Choosing(choosing) = &self.now else {
            return None;
        };
        let plan = self.settings.plan;
        let shown = plan.aim == Aim::Area && !plan.film && choosing.chooser.precise();
        let pixel = choosing.chooser.pixel(choosing.frame.rect());
        shown.then(|| choosing.frame.color(pixel))
    }
}
