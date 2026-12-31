//! The window on Windows and Linux. On Linux it can be away while Snipbara
//! waits in the tray. Wayland lets no window hide or come to the front, but a
//! new one is always in front, so there it goes and another one takes its
//! place. Only the event loop can open one, see `App::attend`.
use super::limits::Limits;
use snipbara_engine::errors::Note;
use std::sync::Arc;
use winit::{
    dpi::{LogicalPosition, LogicalSize, PhysicalPosition, PhysicalSize},
    monitor::MonitorHandle,
    window::{CursorIcon, Fullscreen, Theme, Window, WindowLevel},
};

pub struct Pane {
    window: Option<Arc<Window>>,
    minimized: bool,
    /// X11 hides the window and keeps it.
    #[cfg(target_os = "linux")]
    hidden: bool,
    #[cfg(target_os = "linux")]
    wish: Option<Wish>,
    /// The proof for the next one that someone wants it.
    #[cfg(target_os = "linux")]
    token: Option<String>,
}

/// What should become of the window on Wayland.
#[cfg(target_os = "linux")]
pub enum Wish {
    Away,
    /// Another one comes to the front, with the proof that someone wants it.
    Anew(Option<String>),
    /// Another one fills this screen, or the one that the desktop picks.
    Cover(Option<MonitorHandle>),
}

impl Pane {
    pub fn new(window: Arc<Window>) -> Self {
        Self {
            window: Some(window),
            minimized: false,
            #[cfg(target_os = "linux")]
            hidden: false,
            #[cfg(target_os = "linux")]
            wish: None,
            #[cfg(target_os = "linux")]
            token: None,
        }
    }

    pub fn get(&self) -> Option<&Window> {
        self.window.as_deref()
    }

    pub fn request_redraw(&self) {
        self.get().inspect(|w| w.request_redraw());
    }

    pub fn set_cursor(&self, icon: CursorIcon) {
        self.get().inspect(|w| w.set_cursor(icon));
    }

    /// Put the pointer there, in pixels. A window on Wayland can't do that.
    pub fn move_pointer(&self, (x, y): (f64, f64)) {
        if let Some(window) = self.get() {
            window
                .set_cursor_position(PhysicalPosition::new(x, y))
                .or_note("The pointer stays");
        }
    }

    pub fn set_window_level(&self, level: WindowLevel) {
        self.get().inspect(|w| w.set_window_level(level));
    }

    pub fn set_title(&self, title: &str) {
        self.get().inspect(|w| w.set_title(title));
    }

    pub fn set_ime_allowed(&self, allowed: bool) {
        self.get().inspect(|w| w.set_ime_allowed(allowed));
    }

    pub fn set_ime_cursor_area(&self, at: LogicalPosition<f32>, size: LogicalSize<f32>) {
        self.get().inspect(|w| w.set_ime_cursor_area(at, size));
    }

    pub fn set_fullscreen(&self, screen: Option<Fullscreen>) {
        self.get().inspect(|w| w.set_fullscreen(screen));
    }

    pub fn fullscreen(&self) -> Option<Fullscreen> {
        self.get()?.fullscreen()
    }

    pub fn is_maximized(&self) -> bool {
        self.get().is_some_and(Window::is_maximized)
    }

    pub fn current_monitor(&self) -> Option<MonitorHandle> {
        self.get()?.current_monitor()
    }

    #[cfg(target_os = "linux")]
    pub fn set_theme(&self, theme: Theme) {
        self.get().inspect(|w| w.set_theme(Some(theme)));
    }

    pub fn theme(&self) -> Option<Theme> {
        self.get()?.theme()
    }

    /// Nothing while there is no window.
    pub fn inner_size(&self) -> PhysicalSize<u32> {
        self.get().map(Window::inner_size).unwrap_or_default()
    }

    pub fn request_inner_size(&self, size: LogicalSize<f64>) -> Option<PhysicalSize<u32>> {
        self.get()?.request_inner_size(size)
    }

    pub fn scale_factor(&self) -> f64 {
        self.get().map_or(1., Window::scale_factor)
    }

    pub fn set_visible(&self, visible: bool) {
        self.get().inspect(|w| w.set_visible(visible));
    }

    pub fn focus_window(&self) {
        self.get().inspect(|w| w.focus_window());
    }

    pub fn limit(&self, limits: Limits) {
        self.get().inspect(|w| limits.apply(*w));
    }

    /// Get out of the picture.
    #[expect(clippy::disallowed_methods, reason = "`unminimize` undoes it")]
    pub fn minimize(&mut self) {
        #[cfg(target_os = "linux")]
        {
            // Another one would come up in the middle of the capture.
            self.wish
                .take_if(|wish| matches!(wish, Wish::Anew(_) | Wish::Cover(_)));
            if self.hidden {
                return;
            }
        }
        if let Some(window) = &self.window {
            window.set_minimized(true);
            self.minimized = true;
        }
    }

    /// Be there again after a capture.
    #[expect(clippy::disallowed_methods, reason = "Wayland has its own way here")]
    pub fn unminimize(&mut self) {
        #[cfg(target_os = "linux")]
        if super::wayland() {
            if self.minimized || self.window.is_none() {
                self.wish = Some(Wish::Anew(self.token.take()));
            }
            return;
        }
        #[cfg(target_os = "linux")]
        if self.hidden {
            return self.show(None);
        }
        self.minimized = false;
        self.get().inspect(|w| w.set_minimized(false));
    }

    /// Someone uses it.
    pub fn focused(&mut self) {
        self.minimized = false;
    }

    /// Fill a screen with it, in front of everything else.
    pub fn cover(&mut self, screen: Option<MonitorHandle>) {
        #[cfg(target_os = "linux")]
        if super::wayland() {
            self.wish = Some(Wish::Cover(screen));
            return;
        }
        self.unminimize();
        self.set_fullscreen(Some(Fullscreen::Borderless(screen)));
        self.focus_window();
    }

    /// Give the screen back. The window comes again when there is something to
    /// show in it.
    pub fn uncover(&mut self) {
        #[cfg(target_os = "linux")]
        if super::wayland() {
            (self.wish, self.minimized) = (Some(Wish::Away), true);
            return;
        }
        self.set_fullscreen(None);
        #[cfg(target_os = "linux")]
        self.minimize();
    }

    /// How many seconds a picture stays on its screen.
    #[cfg(not(target_os = "macos"))]
    pub fn picture(&self) -> f64 {
        let screen = self.get().and_then(|w| w.current_monitor());
        // In thousandths.
        let rate = screen.and_then(|screen| screen.refresh_rate_millihertz());
        1000. / f64::from(rate.unwrap_or(60_000).max(1000))
    }

    pub fn screens(&self) -> Vec<MonitorHandle> {
        let mut screens: Vec<_> = self
            .get()
            .map(|w| w.available_monitors().collect())
            .unwrap_or_default();
        // On Wayland winit 0.30 has those from the start twice.
        let mut seen = vec![];
        screens.retain(|screen| {
            let new = !seen.contains(screen);
            seen.push(screen.clone());
            new
        });
        screens
    }
}

#[cfg(target_os = "linux")]
impl Pane {
    /// Whether Snipbara waits without a window.
    pub fn away(&self) -> bool {
        self.window.is_none() || self.hidden || matches!(self.wish, Some(Wish::Away))
    }

    /// Whether it is on the screen, as far as anybody can tell.
    pub fn in_sight(&self) -> bool {
        self.window.is_some() && !self.hidden && !self.minimized
    }

    pub fn go_away(&mut self) {
        if super::wayland() {
            self.wish = Some(Wish::Away);
        } else {
            self.hidden = true;
            self.set_visible(false);
        }
    }

    /// Come to the front.
    #[expect(clippy::disallowed_methods, reason = "This is X11, where it works")]
    pub fn show(&mut self, token: Option<String>) {
        if super::wayland() {
            // It may have been about to go.
            let front = self.get().is_some_and(Window::has_focus);
            self.wish = (!front).then_some(Wish::Anew(token));
            return;
        }
        (self.hidden, self.minimized) = (false, false);
        self.set_visible(true);
        self.get().inspect(|w| w.set_minimized(false));
        self.focus_window();
    }

    /// It comes as soon as there is something to show.
    pub fn keep(&mut self, token: Option<String>) {
        self.token = token;
    }

    pub fn wish(&mut self) -> Option<Wish> {
        self.wish.take()
    }

    pub fn close(&mut self) {
        self.window = None;
        self.minimized = false;
    }
}
