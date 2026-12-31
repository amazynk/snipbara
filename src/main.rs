#![cfg_attr(windows, windows_subsystem = "windows")]
#![feature(
    default_field_values,
    mut_restriction,
    nonpoison_mutex,
    sync_nonpoison,
    variant_count
)]
#![cfg_attr(not(windows), feature(nonpoison_condvar))]
#![cfg_attr(
    test,
    allow(clippy::disallowed_methods, reason = "Nothing waits for a test")
)]
mod access;
#[cfg(not(windows))]
mod analysis;
mod app;
#[cfg_attr(
    not(target_os = "macos"),
    expect(dead_code, reason = "Linux and Windows don’t show all of it yet")
)]
mod bar;
mod caret;
#[cfg(not(target_os = "macos"))]
mod choose;
use snipbara_engine::{capture, jobs, media};
mod draw;
mod editor;
mod family;
mod feedback;
mod icons;
#[cfg(not(windows))]
mod ink;
#[cfg(target_os = "linux")]
mod linux;
mod looks;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(not(windows))]
mod parcel;
#[cfg_attr(windows, expect(dead_code, reason = "Its cards come later"))]
mod pile;
mod plan;
mod prefs;
#[cfg(not(windows))]
mod reel;
mod scratch;
#[cfg(any(not(windows), test))]
mod secret;
mod settings;
#[cfg_attr(
    not(target_os = "macos"),
    expect(dead_code, reason = "Linux and Windows don’t show all of it yet")
)]
mod shade;
mod shape;
mod sized;
mod speech;
mod spring;
mod theme;
#[cfg(not(windows))]
mod tips;
#[cfg(not(windows))]
mod typed;
mod ui;
#[cfg(not(windows))]
mod way;

use anyhow::Result;
use app::App;
use global_hotkey::{GlobalHotKeyEvent, HotKeyState};
use snipbara_engine::{
    errors::Note,
    journal::{self, Before},
    note,
};
use std::process::ExitCode;
use winit::{
    application::ApplicationHandler,
    event::{MouseButton, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::PhysicalKey,
    window::WindowId,
};

#[cfg(target_os = "macos")]
#[global_allocator]
static MEMORY: macos::memory::Memory = macos::memory::Memory;

#[derive(Default)]
struct Host {
    app: Option<App>,
    proxy: Option<winit::event_loop::EventLoopProxy<ui::Action>>,
    #[cfg(target_os = "linux")]
    desktop: Option<linux::Desktop>,
    error: Option<anyhow::Error>,
    /// The last time ended in the middle of something.
    #[cfg(not(target_os = "macos"))]
    broken: bool,
}

impl Host {
    fn active(&mut self, events: &ActiveEventLoop) -> Option<&mut App> {
        let app = self.app.as_mut()?;
        #[cfg(target_os = "macos")]
        app.drain_menu();
        // Quit may release the editor before an already queued redraw.
        if app.exiting() {
            events.exit();
            return None;
        }
        Some(app)
    }
}

impl ApplicationHandler<ui::Action> for Host {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.app.is_none() {
            let opened = App::open(
                events,
                self.proxy.take().unwrap(),
                #[cfg(target_os = "linux")]
                self.desktop.take().unwrap(),
            );
            match opened {
                Ok(app) => {
                    let _app = self.app.insert(app);
                    #[cfg(not(target_os = "macos"))]
                    if self.broken {
                        _app.confess();
                    }
                }
                Err(e) => {
                    self.error = Some(e);
                    events.exit();
                }
            }
        }
    }
    fn user_event(&mut self, events: &ActiveEventLoop, action: ui::Action) {
        if let Some(app) = self.active(events) {
            if action != ui::Action::Wake {
                app.act(action);
            }
            if app.exiting() {
                events.exit();
            }
        }
    }
    fn window_event(&mut self, events: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some(app) = self.active(events) else {
            return;
        };
        // The one before may still have something to say.
        if !app.reads(id, &event) {
            return;
        }
        match event {
            WindowEvent::CloseRequested => app.close_window(),
            WindowEvent::RedrawRequested => app.draw(),
            WindowEvent::Resized(size) => app.resized(size),
            WindowEvent::Moved(_) => app.carried(),
            WindowEvent::ScaleFactorChanged { .. } => app.rescaled(),
            WindowEvent::ModifiersChanged(m) => app.modifiers = m.state(),
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } if event.state.is_pressed() => {
                if let PhysicalKey::Code(key) = event.physical_key {
                    app.key(key, event.repeat, event.text.as_deref());
                }
            }
            #[cfg(not(target_os = "macos"))]
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(key) = event.physical_key {
                    app.key_up(key);
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let point = position.to_logical::<f32>(app.density());
                app.cursor((point.x, point.y));
            }
            WindowEvent::CursorLeft { .. } => app.left(),
            WindowEvent::ThemeChanged(_) => app.redraw(),
            WindowEvent::Ime(event) => app.compose(event),
            WindowEvent::MouseWheel { delta, .. } => {
                use winit::event::MouseScrollDelta;
                let (dx, dy) = match delta {
                    MouseScrollDelta::LineDelta(x, y) => (x * 36., y * 36.),
                    MouseScrollDelta::PixelDelta(p) => p.to_logical::<f32>(app.density()).into(),
                };
                app.wheel(dx, dy);
            }
            WindowEvent::DroppedFile(path) => app.drop_file(path),
            WindowEvent::PinchGesture { delta, .. } => app.magnify(1. + delta),
            // A press from outside comes without a position. It would hit
            // whatever the pointer was over last.
            #[cfg(target_os = "macos")]
            WindowEvent::MouseInput { state, .. }
                if state.is_pressed() && !app.pane().is_some_and(macos::chrome::pressed_inside) => {
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => app.click(state.is_pressed()),
            WindowEvent::Focused(true) => {
                app.restored();
                app.redraw();
            }
            WindowEvent::Occluded(hidden) => {
                app.occluded = hidden;
                app.redraw();
            }
            WindowEvent::Focused(false) => app.modifiers = Default::default(),
            _ => {}
        }
        if app.exiting() {
            events.exit();
        }
    }
    fn about_to_wait(&mut self, events: &ActiveEventLoop) {
        let delay = self.active(events).and_then(|app| {
            let delay = app.tick();
            #[cfg(target_os = "linux")]
            app.attend(events);
            // Nothing else may happen after this that would notice.
            if app.exiting() {
                events.exit();
            }
            delay
        });
        events.set_control_flow(delay.map_or(ControlFlow::Wait, ControlFlow::wait_duration));
    }
}

fn main() -> ExitCode {
    let about = format_args!("Snipbara {}", env!("CARGO_PKG_VERSION"));
    let before = app::journal()
        .and_then(|path| Ok(journal::keep(&path, about)?))
        .or_note("There is no log")
        .unwrap_or(Before::Fine);
    // Libraries tell each other's problems this way.
    if log::set_logger(&Others).is_ok() {
        log::set_max_level(log::LevelFilter::Warn);
    }
    note!("{}", system());
    match run(before) {
        Ok(()) => {
            journal::end();
            ExitCode::SUCCESS
        }
        Err(e) => {
            note!("Snipbara ended: {e:#}");
            if logged_out(&e) {
                journal::end();
            }
            ExitCode::FAILURE
        }
    }
}

struct Others;

impl log::Log for Others {
    fn enabled(&self, about: &log::Metadata<'_>) -> bool {
        about.level() <= log::Level::Warn
    }

    fn log(&self, record: &log::Record<'_>) {
        if self.enabled(record.metadata()) {
            note!("{} {}: {}", record.level(), record.target(), record.args());
        }
    }

    fn flush(&self) {}
}

/// Where a bug report comes from.
fn system() -> String {
    let build = if cfg!(debug_assertions) {
        "debug"
    } else {
        "release"
    };
    format!("{}, {}, {build} build", platform(), std::env::consts::ARCH)
}

#[cfg(target_os = "linux")]
fn platform() -> String {
    let release = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
    let name = release
        .lines()
        .find_map(|l| l.strip_prefix("PRETTY_NAME="))
        .unwrap_or("Linux")
        .trim_matches('"');
    let about = |key: &str| std::env::var(key).unwrap_or_default();
    let (desktop, session) = (about("XDG_CURRENT_DESKTOP"), about("XDG_SESSION_TYPE"));
    format!("{name}, {desktop}, {session}")
}

#[cfg(not(target_os = "linux"))]
fn platform() -> &'static str {
    std::env::consts::OS
}

/// The desktop has gone before us. Its last words are errors of the connection.
fn logged_out(e: &anyhow::Error) -> bool {
    const PIPE: i32 = 32;
    const RESET: i32 = 104;
    let ended = e.downcast_ref::<winit::error::EventLoopError>();
    let gone = matches!(
        ended,
        Some(winit::error::EventLoopError::ExitFailure(PIPE | RESET))
    );
    cfg!(target_os = "linux") && gone
}

fn run(_before: Before) -> Result<()> {
    #[cfg(target_os = "macos")]
    macos::skip_window_restoration();
    let mut events = EventLoop::<ui::Action>::with_user_event();
    #[cfg(target_os = "macos")]
    {
        // Opening the app makes it active anyway. At login or from a link the
        // app in use stays in front.
        use winit::platform::macos::EventLoopBuilderExtMacOS;
        events.with_activate_ignoring_other_apps(false);
    }
    let events = events.build()?;
    #[cfg(target_os = "macos")]
    macos::links::listen(events.create_proxy());
    #[cfg(target_os = "linux")]
    let desktop = {
        let proxy = events.create_proxy();
        let wake = std::sync::Arc::new(move || ui::send(&proxy, ui::Action::Wake));
        let Some(desktop) = linux::Desktop::enter(wake) else {
            note!("Another Snipbara takes over");
            return Ok(());
        };
        desktop
    };
    let proxy = events.create_proxy();
    GlobalHotKeyEvent::set_event_handler(Some(move |e: GlobalHotKeyEvent| {
        let pressed = e.state == HotKeyState::Pressed;
        ui::send(&proxy, ui::Action::Global(e.id, pressed));
    }));
    let mut host = Host {
        proxy: Some(events.create_proxy()),
        #[cfg(target_os = "linux")]
        desktop: Some(desktop),
        #[cfg(not(target_os = "macos"))]
        broken: _before == Before::Broken,
        ..Default::default()
    };
    events.run_app(&mut host)?;
    if let Some(e) = host.error {
        return Err(e);
    }
    Ok(())
}
