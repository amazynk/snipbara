use super::*;
use crate::audio::{
    Input,
    macos::{default_device, system_packet},
};
use crate::errors::{Fill, Note, told};
use crate::pointer::{Taps, View};

pub(super) struct AudioRequest {
    input: Input,
    ready: std::sync::mpsc::Sender<Result<()>>,
}

impl Session {
    pub(crate) fn enable_system_audio(
        &self,
        input: Input,
        ready: std::sync::mpsc::Sender<Result<()>>,
    ) -> Result<()> {
        self.feed
            .system_audio
            .set(AudioRequest { input, ready })
            .map_err(|_| anyhow::anyhow!("System audio already enabled"))
    }

    /// Compare the screen with and without the pointer while recording.
    pub(crate) fn watch_pointer(&self, taps: Arc<Taps>) {
        self.feed.pointer.fill(taps);
    }
}
use anyhow::{Context, ensure};
use block2::RcBlock;
use dispatch2::DispatchQueue;
use objc2::{
    AnyThread, DefinedClass, define_class, msg_send,
    rc::{Retained, autoreleasepool},
    runtime::{AnyClass, ProtocolObject},
    sel,
};
use objc2_core_foundation::{CFDictionary, CFNumber, CFRetained, CFString, CFType, CGRect, CGSize};
use objc2_core_media::{CMSampleBuffer, CMTime};
use objc2_core_video::*;
use objc2_foundation::{NSArray, NSError, NSObject, NSObjectProtocol};
use objc2_screen_capture_kit::*;

const FINDER: &str = "com.apple.finder";
const NOTIFICATIONS: &str = "com.apple.notificationcenterui";

/// A retained, immutable ScreenCaptureKit surface. ScreenCaptureKit may
/// recycle its storage only after all references have been released.
#[derive(Clone)]
pub(crate) struct Surface {
    pub(crate) pixel: CFRetained<CVPixelBuffer>,
    /// When the display showed it, in system clock ticks.
    pub(crate) time: u64,
    pub(crate) area: Area,
    pub(crate) full: Area,
}
// SAFETY: the serial stream callback never writes a delivered pixel buffer.
// Workers only map its bytes under a read-only Core Video lock.
unsafe impl Send for Surface {}

impl Surface {
    pub(crate) fn with_pixels<T>(&self, read: impl FnOnce(&[u8], usize, Area) -> T) -> Result<T> {
        struct ReadLock<'a>(&'a CVPixelBuffer);
        impl Drop for ReadLock<'_> {
            fn drop(&mut self) {
                unsafe {
                    CVPixelBufferUnlockBaseAddress(self.0, CVPixelBufferLockFlags::ReadOnly);
                }
            }
        }
        // SAFETY: the read lock and retained surface outlive the slice.
        unsafe {
            ensure!(
                CVPixelBufferLockBaseAddress(&self.pixel, CVPixelBufferLockFlags::ReadOnly) == 0,
                "Could not read the captured surface"
            );
            let _lock = ReadLock(&self.pixel);
            let base = CVPixelBufferGetBaseAddress(&self.pixel).cast::<u8>();
            let pitch = CVPixelBufferGetBytesPerRow(&self.pixel);
            let size = CVPixelBufferGetDataSize(&self.pixel);
            ensure!(
                !base.is_null()
                    && pitch >= self.full.w as usize * 4
                    && size >= pitch.saturating_mul(self.full.h as usize),
                "Invalid screen buffer"
            );
            Ok(read(
                std::slice::from_raw_parts(base, size),
                pitch,
                self.area,
            ))
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Display {
    pub id: u32,
    pub width: u32,
    pub height: u32,
}

/// Where the pictures of one stream go.
struct Main {
    feed: Arc<Feed>,
    number: u32,
}

define_class!(
    // SAFETY: NSObject has no additional subclassing invariants. State is
    // shared by the delegate and output callbacks on independent queues.
    #[unsafe(super = NSObject)]
    #[name = "SnipbaraScreenOutput"]
    #[ivars = Main]
    struct Output;

    unsafe impl NSObjectProtocol for Output {}
    unsafe impl SCStreamDelegate for Output {
        #[unsafe(method(stream:didStopWithError:))]
        fn ended(&self, _: &SCStream, err: &NSError) {
            let Main { feed, number } = self.ivars();
            if feed.done() || feed.state.lock().stream != *number {
            } else if err.code() == SCStreamErrorCode::UserStopped.0 {
                feed.fail(super::ENDED);
            } else {
                feed.fail(err.localizedDescription());
            }
        }
    }
    unsafe impl SCStreamOutput for Output {
        #[unsafe(method(stream:didOutputSampleBuffer:ofType:))]
        fn receive(&self, _: &SCStream, sample: &CMSampleBuffer, kind: SCStreamOutputType) {
            let Main { feed, number } = self.ivars();
            if kind == SCStreamOutputType::Screen {
                feed.receive_surface(sample, *number);
            } else if kind == SCStreamOutputType::Audio
                && feed.state.lock().stream == *number
                && let Some(request) = feed.system_audio.get()
                && !request.input.stopped()
                && let Err(e) = system_packet(sample, &request.input)
            {
                request.input.fail(e);
            }
        }
    }
);

define_class!(
    // SAFETY: NSObject has no additional subclassing invariants. The taps are
    // shared by callbacks on independent queues.
    #[unsafe(super = NSObject)]
    #[name = "SnipbaraCleanOutput"]
    #[ivars = Arc<Taps>]
    struct CleanOutput;

    unsafe impl NSObjectProtocol for CleanOutput {}
    unsafe impl SCStreamDelegate for CleanOutput {}
    unsafe impl SCStreamOutput for CleanOutput {
        #[unsafe(method(stream:didOutputSampleBuffer:ofType:))]
        fn receive(&self, _: &SCStream, sample: &CMSampleBuffer, _: SCStreamOutputType) {
            // SAFETY: the stream delegate supplies a live sample.
            if let Some(pixel) = unsafe { sample.image_buffer() }
                && CVPixelBufferGetPixelFormatType(&pixel) == kCVPixelFormatType_32BGRA
                && let Some((time, _)) = moment(sample, &pixel)
                && !self.ivars().stopped()
            {
                let full = Area::full(
                    CVPixelBufferGetWidth(&pixel) as u32,
                    CVPixelBufferGetHeight(&pixel) as u32,
                );
                self.ivars().clean(Surface { pixel, time, area: full, full });
            }
        }
    }
);

/// The second stream of a recording, for the pixels under the pointer.
struct Clean {
    stream: Retained<SCStream>,
    _output: Retained<CleanOutput>,
}

impl Clean {
    fn start(
        filter: &SCContentFilter,
        size: (usize, usize),
        fps: u32,
        taps: &Arc<Taps>,
    ) -> Result<Self> {
        // SAFETY: the same calls as for the main stream. This value keeps the
        // output alive for as long as the stream.
        unsafe {
            let config = SCStreamConfiguration::new();
            config.setWidth(size.0);
            config.setHeight(size.1);
            prepare(&config, CMTime::new(2, (3 * fps) as i32));
            config.setQueueDepth(5);
            let output: Retained<CleanOutput> =
                msg_send![super(CleanOutput::alloc().set_ivars(taps.clone())), init];
            let stream = SCStream::initWithFilter_configuration_delegate(
                SCStream::alloc(),
                filter,
                &config,
                Some(ProtocolObject::from_ref(&*output)),
            );
            stream
                .addStreamOutput_type_sampleHandlerQueue_error(
                    ProtocolObject::from_ref(&*output),
                    SCStreamOutputType::Screen,
                    Some(&DispatchQueue::new("com.amazynk.snipbara.clean", None)),
                )
                .map_err(|e| anyhow::anyhow!("{}", e.localizedDescription()))?;
            stream.startCaptureWithCompletionHandler(None);
            Ok(Self {
                stream,
                _output: output,
            })
        }
    }
}

impl Drop for Clean {
    fn drop(&mut self) {
        // SAFETY: stopping twice or before the start only reports an error.
        unsafe { self.stream.stopCaptureWithCompletionHandler(None) };
    }
}

/// Settings that both streams share, so their pixels can be compared.
fn prepare(config: &SCStreamConfiguration, interval: CMTime) {
    // SAFETY: plain setters with documented constants.
    unsafe {
        config.setMinimumFrameInterval(interval);
        // Exported pixels are SDR. Convert wide-gamut displays before the
        // clipboard or file writer sees the untagged byte buffer.
        config.setColorSpaceName(objc2_core_graphics::kCGColorSpaceSRGB);
        config.setPixelFormat(kCVPixelFormatType_32BGRA);
        // A still has no pointer. Recording turns it on later.
        config.setShowsCursor(false);
    }
}

/// When a picture was on the display and where its content is.
fn moment(sample: &CMSampleBuffer, pixel: &CVPixelBuffer) -> Option<(u64, Option<View>)> {
    // SAFETY: as in `geometry`. Missing or unexpected values end the lookup.
    unsafe {
        let items = sample.sample_attachments_array(false)?;
        let info = items
            .cast_unchecked::<CFDictionary<CFString, CFType>>()
            .get(0)?;
        let time = info
            .get_unchecked(SCStreamFrameInfoDisplayTime.as_ref())?
            .downcast_ref::<CFNumber>()?
            .as_i64()?;
        let view = || {
            let bounds = info
                .get(SCStreamFrameInfoScreenRect.as_ref())?
                .downcast::<CFDictionary>()
                .ok()?;
            let mut rect = CGRect::default();
            (objc2_core_graphics::CGRectMakeWithDictionaryRepresentation(Some(&bounds), &mut rect)
                && rect.size.width > 0.)
                .then(|| View {
                    origin: rect.origin,
                    scale: CVPixelBufferGetWidth(pixel) as f64 / rect.size.width,
                })
        };
        Some((time as u64, view()))
    }
}

// ScreenCaptureKit can resize the content inside an unchanged pixel buffer.
// Stop before a selection starts covering a different part of the source.
#[derive(PartialEq, Clone, Copy)]
pub(super) struct Geometry {
    size: CGSize,
    scale: f64,
}
fn geometry(sample: &CMSampleBuffer) -> Option<Geometry> {
    // SAFETY: Core Media attaches an array of per-sample dictionaries.
    // The immutable frame info is borrowed only within the output callback.
    unsafe {
        let items = sample.sample_attachments_array(false)?;
        let info = items
            .cast_unchecked::<CFDictionary<CFString, CFType>>()
            .get(0)?;
        let bounds = info
            .get_unchecked(SCStreamFrameInfoContentRect.as_ref())?
            .downcast_ref::<CFDictionary>()?;
        let mut rect = CGRect::default();
        if !objc2_core_graphics::CGRectMakeWithDictionaryRepresentation(Some(bounds), &mut rect)
            || rect.size.width <= 0.
            || rect.size.height <= 0.
        {
            return None;
        }
        let scale = info
            .get_unchecked(SCStreamFrameInfoContentScale.as_ref())?
            .downcast_ref::<CFNumber>()?
            .as_f64()?;
        Some(Geometry {
            size: rect.size,
            scale,
        })
    }
}

impl Feed {
    fn receive_surface(&self, sample: &CMSampleBuffer, stream: u32) {
        if self.done() {
            return;
        }
        // SAFETY: the stream delegate supplies a live sample. Retain its
        // image independently of the callback.
        let Some(buffer) = (unsafe { sample.image_buffer() }) else {
            return;
        };
        if CVPixelBufferGetPixelFormatType(&buffer) != kCVPixelFormatType_32BGRA {
            self.fail("ScreenCaptureKit returned an unsupported color format");
            return;
        }
        let w = CVPixelBufferGetWidth(&buffer) as u32;
        let h = CVPixelBufferGetHeight(&buffer) as u32;
        let full = Area::full(w, h);
        let shape = geometry(sample);
        let (time, view) = moment(sample, &buffer).unwrap_or_default();
        let (previous, preview, watched) = {
            let mut state = self.state.lock();
            if state.paused || state.stream != stream {
                return;
            }
            if state.size.is_some_and(|size| size != (w, h))
                || shape.is_some_and(|s| *state.geometry.get_or_insert(s) != s)
            {
                drop(state);
                self.fail("Capture dimensions changed. Select the area again.");
                return;
            }
            // Freeze just the selection preview. Keep the most recent
            // surface available even if the source becomes completely idle.
            let surface = Surface {
                pixel: buffer,
                time,
                area: state.crop.unwrap_or(full),
                full,
            };
            if let Some(stream) = self.scrolling.get() {
                drop(state);
                stream.offer(surface);
                return;
            }
            state.stale = false;
            let preview = (state.crop.is_none() && state.last.is_none()).then(|| surface.clone());
            if preview.is_some() {
                state.first.clone_from(&preview);
            }
            let watched =
                (state.crop.is_some() && self.pointer.get().is_some()).then(|| surface.clone());
            (state.surface.replace(surface), preview, watched)
        };
        drop(previous);
        if let (Some(taps), Some(surface)) = (self.pointer.get(), watched) {
            taps.seen(&surface, view);
        }
        let Some(surface) = preview else { return };
        if let Err(e) = surface.with_pixels(|bytes, pitch, _| self.push(w, h, pitch, bytes)) {
            self.fail(e);
        }
    }
}

struct Content(Retained<SCShareableContent>);
// SAFETY: transfer the immutable snapshot once, from the ScreenCaptureKit
// completion queue to the session thread. No main-thread UI objects cross.
unsafe impl Send for Content {}

/// A hidden app is only listed among all windows, on screen or not.
fn content(no_desktop: bool, on_screen: bool) -> Result<Content> {
    // Headless clients may reach ScreenCaptureKit before a window system
    // connection exists. A single-window filter queries display geometry.
    ensure!(
        objc2_core_graphics::CGMainDisplayID() != 0,
        "No active Mac display"
    );
    let (tx, rx) = std::sync::mpsc::channel();
    let callback = RcBlock::new(move |value: *mut SCShareableContent, error: *mut NSError| {
        // SAFETY: both pointers are valid for this callback or null.
        let result = unsafe { Retained::retain(value) }
            .map(Content)
            .ok_or_else(|| {
                let error = unsafe { error.as_ref() };
                let detail = error
                    .map(|e| e.localizedDescription().to_string())
                    .unwrap_or_default();
                let e = anyhow::anyhow!(detail);
                // What macOS says goes to the log.
                if error.is_some_and(|e| e.code() == SCStreamErrorCode::UserDeclined.0) {
                    e.context(Refused)
                } else {
                    e.context("macOS doesn’t say what is on the screen")
                }
            });
        told(tx.send(result));
    });
    unsafe {
        SCShareableContent::getShareableContentExcludingDesktopWindows_onScreenWindowsOnly_completionHandler(
            no_desktop,on_screen,&callback);
    }
    rx.recv_timeout(Duration::from_secs(90))?
}

/// A picker result is valid only for the original owner and window pair.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window {
    id: u32,
    pid: i32,
}
pub struct WindowInfo {
    pub target: Window,
    pub application: String,
    pub title: String,
}

/// Only the returned IDs and labels leave this thread.
pub fn windows(_: &Work) -> Result<Vec<WindowInfo>> {
    autoreleasepool(|_| {
        let content = content(true, true)?.0;
        // SAFETY: this snapshot owns the window and application descriptions.
        let mut list: Vec<_> = unsafe {
            content
                .windows()
                .to_vec()
                .into_iter()
                .filter_map(|window| {
                    let app = window.owningApplication()?;
                    let pid = app.processID();
                    let size = window.frame().size;
                    if pid as u32 == std::process::id()
                        || window.windowLayer() != 0
                        || !window.isOnScreen()
                        || size.width < 1.
                        || size.height < 1.
                    {
                        return None;
                    }
                    Some(WindowInfo {
                        target: Window {
                            id: window.windowID(),
                            pid,
                        },
                        application: app.applicationName().to_string(),
                        title: window.title().map_or_else(String::new, |s| s.to_string()),
                    })
                })
                .collect()
        };
        list.sort_by(|a, b| {
            a.application
                .cmp(&b.application)
                .then(a.title.cmp(&b.title))
        });
        ensure!(
            !list.is_empty(),
            "No other windows are available to capture"
        );
        Ok(list)
    })
}

impl Window {
    pub fn window_id(self) -> u32 {
        self.id
    }

    pub fn process_id(self) -> u32 {
        self.pid as u32
    }

    fn find(self, content: &SCShareableContent) -> Option<Retained<SCWindow>> {
        // SAFETY: all fields come from this retained shareable-content snapshot.
        unsafe {
            content.windows().to_vec().into_iter().find(|w| {
                w.windowID() == self.id
                    && w.isOnScreen()
                    && w.owningApplication()
                        .is_some_and(|app| app.processID() == self.pid)
            })
        }
    }
}

/// Whether a notification is on any display right now.
pub(super) fn banner() -> bool {
    use objc2_core_graphics::{
        CGWindowListCopyWindowInfo, CGWindowListOption, kCGWindowLayer, kCGWindowOwnerPID,
    };
    let apps = objc2_app_kit::NSRunningApplication::runningApplicationsWithBundleIdentifier(
        &objc2_foundation::NSString::from_str(NOTIFICATIONS),
    );
    let Some(pid) = apps.firstObject().map(|app| app.processIdentifier()) else {
        return false;
    };
    let shown = CGWindowListOption::OptionOnScreenOnly;
    // If macOS doesn't answer, play it safe.
    let Some(list) = CGWindowListCopyWindowInfo(shown, 0) else {
        return true;
    };
    // SAFETY: WindowServer returns immutable dictionaries with these types.
    unsafe {
        let windows = list.cast_unchecked::<CFDictionary<CFString, CFType>>();
        windows.iter().any(|window| {
            let number = |key: &CFString| window.get(key)?.downcast::<CFNumber>().ok()?.as_i64();
            // Widgets on the desktop share the app and lie below zero.
            number(kCGWindowOwnerPID) == Some(i64::from(pid))
                && number(kCGWindowLayer).is_some_and(|layer| layer >= 0)
        })
    }
}

/// Which apps go with everything they have, and which windows go alone. An
/// exception turns around what happens to its app, and macOS tells apps apart
/// by their identifiers. Two that run can share one. The windows come with the
/// identifier of their app and whether someone sees them.
fn leave(
    all: &[(Window, String, bool)],
    hidden: &[Window],
    own: &str,
) -> Result<(Vec<String>, Vec<u32>)> {
    let (mut apps, mut windows) = (vec![], vec![]);
    for (window, app, _) in all.iter().filter(|(w, ..)| hidden.contains(w)) {
        ensure!(app != own, "macOS takes it for a part of Snipbara");
        let others =
            |(w, id, seen): &(Window, String, bool)| *seen && id == app && !hidden.contains(w);
        if all.iter().any(others) {
            windows.push(window.id);
        } else if !apps.contains(app) {
            // Its menus and dialogs have to go as well.
            apps.push(app.clone());
        }
    }
    Ok((apps, windows))
}

#[test]
fn a_hidden_window_goes_alone_or_with_its_whole_app() {
    let window = |id, pid| Window { id, pid };
    let all: Vec<_> = [
        (window(1, 10), "chat", true),
        (window(2, 10), "chat", false),
        (window(3, 20), "browser", true),
        // The same browser again, for another person.
        (window(4, 21), "browser", true),
        (window(5, 30), "snipbara", true),
    ]
    .map(|(w, app, seen)| (w, app.to_owned(), seen))
    .into();
    let leave = |hidden: &[Window]| leave(&all, hidden, "snipbara");
    let both = ["chat".to_owned(), "browser".to_owned()];
    assert_eq!(leave(&[]).unwrap(), (vec![], vec![]));
    assert_eq!(
        leave(&[window(1, 10)]).unwrap(),
        (both[..1].to_vec(), vec![])
    );
    // With one of them left out as an app, macOS would show the other one.
    assert_eq!(leave(&[window(3, 20)]).unwrap(), (vec![], vec![3]));
    let hidden = [window(1, 10), window(3, 20), window(4, 21)];
    assert_eq!(leave(&hidden).unwrap(), (both.to_vec(), vec![]));
    // It would be shown, so there is no recording.
    assert!(leave(&[window(5, 30)]).is_err());
}

/// Everything on the display except Snipbara and what should be left out.
fn display_filter(
    content: &SCShareableContent,
    display: &SCDisplay,
    omit: Omit,
    hidden: &[Window],
) -> Result<Retained<SCContentFilter>> {
    // SAFETY: all objects come from the same snapshot.
    unsafe {
        let (mut apps, mut windows) = (vec![], vec![]);
        let all = content.windows().to_vec();
        let named = |app: &SCRunningApplication| app.bundleIdentifier().to_string();
        let whose = |w: &SCWindow| {
            w.owningApplication()
                .map_or(String::new(), |app| named(&app))
        };
        let places: Vec<_> = all
            .iter()
            .filter_map(|w| {
                let app = w.owningApplication()?;
                let window = Window {
                    id: w.windowID(),
                    pid: app.processID(),
                };
                let seen = w.windowLayer() == 0 && w.isOnScreen();
                Some((window, named(&app), seen))
            })
            .collect();
        for window in hidden {
            let listed = places.iter().any(|(w, ..)| w == window);
            ensure!(listed || !open(*window), "macOS doesn’t list it");
        }
        let applications = content.applications().to_vec();
        let own = |app: &SCRunningApplication| app.processID() as u32 == std::process::id();
        let us = applications.iter().find(|app| own(app));
        let us = us.context("Unable to exclude Snipbara. Reopen the app and try again.")?;
        let (whole, alone) = leave(&places, hidden, &named(us))?;
        apps.push(us.clone());
        for app in &applications {
            let id = named(app);
            if !own(app) && (whole.contains(&id) || omit.notifications && id == NOTIFICATIONS) {
                apps.push(app.clone());
            }
        }
        for window in &all {
            // Below every normal window.
            let desktop = window.windowLayer() < 0;
            let owner = whose(window);
            if alone.contains(&window.windowID()) {
                windows.push(window.clone());
                continue;
            }
            // Exceptions flip what happens to their app. Finder's desktop goes
            // and widgets on the desktop, which share the notification app, stay.
            if match owner.as_str() {
                FINDER => omit.icons && desktop,
                NOTIFICATIONS => omit.notifications && desktop,
                _ => false,
            } {
                windows.push(window.clone());
            }
        }
        Ok(
            SCContentFilter::initWithDisplay_excludingApplications_exceptingWindows(
                SCContentFilter::alloc(),
                display,
                &NSArray::from_retained_slice(&apps),
                &NSArray::from_retained_slice(&windows),
            ),
        )
    }
}

fn find_display(content: &SCShareableContent, id: u32) -> Result<Retained<SCDisplay>> {
    // SAFETY: plain getters on a retained snapshot.
    let mut all = unsafe { content.displays() }.to_vec().into_iter();
    all.find(|d| unsafe { d.displayID() } == id)
        .context("Display disconnected")
}

fn configure(
    content: &SCShareableContent,
    target: Source,
    omit: Omit,
    config: &SCStreamConfiguration,
) -> Result<Retained<SCContentFilter>> {
    // SAFETY: take all IDs from the same fresh snapshot. The display is
    // never a fallback if a window disappears between picking and capture.
    unsafe {
        match target {
            Source::Window(window) => {
                let item = window
                    .find(content)
                    .context("Selected window is no longer available")?;
                let filter = SCContentFilter::initWithDesktopIndependentWindow(
                    SCContentFilter::alloc(),
                    &item,
                );
                // pointPixelScale and shadow control were added after macOS 13.
                let scale = if filter.respondsToSelector(sel!(pointPixelScale)) {
                    f64::from(filter.pointPixelScale())
                } else {
                    2.0
                };
                let size = item.frame().size;
                let (w, h) = (
                    (size.width * scale).round() as usize,
                    (size.height * scale).round() as usize,
                );
                ensure!(
                    (1..=16384).contains(&w) && (1..=16384).contains(&h),
                    "Invalid window dimensions"
                );
                config.setWidth(w);
                config.setHeight(h);
                if config.respondsToSelector(sel!(setIgnoreShadowsSingleWindow:)) {
                    config.setIgnoreShadowsSingleWindow(true);
                }
                Ok(filter)
            }
            Source::Display(target) => {
                config.setWidth(target.width as usize);
                config.setHeight(target.height as usize);
                display_filter(content, &*find_display(content, target.id)?, omit, &[])
            }
            Source::Sample => unreachable!(),
        }
    }
}

/// Returns false before macOS 14, or if it didn't work out.
fn snap(feed: &Arc<Feed>, filter: &SCContentFilter, config: &SCStreamConfiguration) -> bool {
    if AnyClass::get(c"SCScreenshotManager").is_none() {
        return false;
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let output = feed.clone();
    let taken = RcBlock::new(move |sample: *mut CMSampleBuffer, _: *mut NSError| {
        // SAFETY: the sample is valid for this callback or null.
        let sample = unsafe { sample.as_ref() };
        if let Some(sample) = sample {
            output.receive_surface(sample, 0);
        }
        told(tx.send(sample.is_some()));
    });
    // SAFETY: the class exists, and the block matches the handler.
    unsafe {
        SCScreenshotManager::captureSampleBufferWithFilter_configuration_completionHandler(
            filter,
            config,
            Some(&taken),
        );
    }
    rx.recv_timeout(Duration::from_secs(5)).unwrap_or(false)
}

/// The filter for a recording, which shows less than the choice before it.
fn recorded(
    feed: &Feed,
    display: u32,
    before: &SCShareableContent,
) -> Result<Retained<SCContentFilter>> {
    let hidden = feed.hidden();
    let now;
    // One that opened since then isn't in the old list.
    let content = if hidden.is_empty() {
        before
    } else {
        now = content(!feed.omit.any(), false)?.0;
        &now
    };
    display_filter(
        content,
        &*find_display(content, display)?,
        feed.omit,
        hidden,
    )
}

/// Whether that window is still open, on screen or not.
fn open(window: Window) -> bool {
    use objc2_core_graphics::{CGWindowListCopyWindowInfo, CGWindowListOption};
    let only = CGWindowListOption::OptionIncludingWindow;
    // If macOS doesn't answer, play it safe.
    CGWindowListCopyWindowInfo(only, window.id).is_none_or(|list| !list.is_empty())
}

/// The stream that pictures and sound come from.
struct Running {
    stream: Retained<SCStream>,
    output: Retained<Output>,
}

impl Running {
    /// Its pictures count as long as nobody asks for a later one.
    fn start(
        feed: &Arc<Feed>,
        filter: &SCContentFilter,
        config: &SCStreamConfiguration,
        sound: Option<&DispatchQueue>,
    ) -> Result<Self> {
        let main = Main {
            feed: feed.clone(),
            number: feed.state.lock().stream,
        };
        // SAFETY: this value keeps the output, which is the delegate as well,
        // alive for as long as the stream. The block matches the handler.
        unsafe {
            let output: Retained<Output> = msg_send![super(Output::alloc().set_ivars(main)), init];
            let stream = SCStream::initWithFilter_configuration_delegate(
                SCStream::alloc(),
                filter,
                config,
                Some(ProtocolObject::from_ref(&*output)),
            );
            stream
                .addStreamOutput_type_sampleHandlerQueue_error(
                    ProtocolObject::from_ref(&*output),
                    SCStreamOutputType::Screen,
                    Some(&DispatchQueue::new("com.amazynk.snipbara.screen", None)),
                )
                .map_err(|e| anyhow::anyhow!("{}", e.localizedDescription()))?;
            if sound.is_some() {
                stream
                    .addStreamOutput_type_sampleHandlerQueue_error(
                        ProtocolObject::from_ref(&*output),
                        SCStreamOutputType::Audio,
                        sound,
                    )
                    .map_err(|e| anyhow::anyhow!("{}", e.localizedDescription()))?;
            }
            let failed = feed.clone();
            let started = RcBlock::new(move |error: *mut NSError| {
                if let Some(err) = error.as_ref() {
                    failed.fail(err.localizedDescription());
                }
            });
            stream.startCaptureWithCompletionHandler(Some(&started));
            Ok(Self { stream, output })
        }
    }
}

pub(super) fn run(feed: Arc<Feed>, target: Source, fps: u32) -> Result<()> {
    autoreleasepool(|_| {
        // Display capture excludes our own app. Find it even if its windows
        // are closed, because the recording controls can appear later.
        let on_screen = matches!(target, Source::Window(_));
        let content = content(!feed.omit.any(), on_screen)?.0;
        if feed.done() {
            return Ok(());
        }
        const NAP: Duration = Duration::from_millis(80);
        // SAFETY: the objects come from the same snapshot. The queue,
        // delegate and stream remain alive until the end of this session.
        unsafe {
            let config = SCStreamConfiguration::new();
            let still = Omit {
                // Nobody wants one stitched into a long page.
                notifications: feed.omit.notifications && feed.scrolling.get().is_some(),
                ..feed.omit
            };
            let mut filter = configure(&content, target, still, &config)?;
            // Zero requests native refresh, including ProMotion. The
            // SDK and online docs disagree on the default. For video
            // allow delivery jitter above the 30 or 60 Hz recorder clock.
            let interval = if feed.scrolling.get().is_some() {
                CMTime::new(0, 1)
            } else {
                CMTime::new(2, (3 * fps) as i32)
            };
            prepare(&config, interval);
            if feed.once && snap(&feed, &filter, &config) {
                return Ok(());
            }
            config.setQueueDepth(5);
            let Running {
                mut stream,
                mut output,
            } = Running::start(&feed, &filter, &config, None)?;
            // Selection and PNG capture do not activate audio. Reconfigure
            // this authorized stream only on an explicit recording request.
            let mut audio_configured = false;
            let mut pointer = false;
            // Choosing shows everything, a recording doesn't.
            let mut whole = feed.scrolling.get().is_none();
            let mut clean = None;
            let mut asked = None;
            let mut output_device = None;
            let mut next_check = Instant::now();
            let audio_queue = DispatchQueue::new("com.amazynk.snipbara.audio", None);
            let mut check_window = Instant::now() + Duration::from_secs(1);
            let checking = Arc::new(AtomicBool::new(false));
            while !feed.done() {
                // A static window can go quiet without emitting a final
                // video callback. Check its owner without blocking audio.
                if let Source::Window(window) = target
                    && Instant::now() >= check_window
                {
                    check_window = Instant::now() + Duration::from_secs(1);
                    if !checking.swap(true, Ordering::AcqRel) {
                        let pending = checking.clone();
                        let status = Arc::downgrade(&feed);
                        let inspected = RcBlock::new(
                            move |snapshot: *mut SCShareableContent, _: *mut NSError| {
                                if let Some(content) = snapshot.as_ref()
                                    && window.find(content).is_none()
                                    && let Some(feed) = status.upgrade()
                                    && !feed.done()
                                {
                                    feed.fail("The selected window closed or left the screen.");
                                }
                                pending.store(false, Ordering::Release);
                            },
                        );
                        SCShareableContent::getShareableContentExcludingDesktopWindows_onScreenWindowsOnly_completionHandler(true,true,&inspected);
                    }
                }
                if whole && feed.recording() {
                    whole = false;
                    let hidden = feed.hidden();
                    if let Source::Display(target) = target
                        && (feed.omit.notifications || !hidden.is_empty())
                    {
                        match recorded(&feed, target.id, &content) {
                            Ok(next) => filter = next,
                            // Nobody may see those, so better no recording.
                            Err(e) if !hidden.is_empty() => {
                                return Err(e.context("The window can’t be hidden"));
                            }
                            Err(e) => crate::note!("Notifications stay: {e:#}"),
                        }
                        if feed.state.lock().stale {
                            // The sound is connected before the area is known.
                            let sound = audio_configured.then_some(&*audio_queue);
                            let next = Running::start(&feed, &filter, &config, sound)?;
                            stream.stopCaptureWithCompletionHandler(None);
                            Running { stream, output } = next;
                        } else {
                            stream.updateContentFilter_completionHandler(&filter, None);
                        }
                    }
                }
                if !pointer && feed.scrolling.get().is_none() && feed.recording() {
                    // Show the pointer once the clean copy is running, so
                    // it can be separated from the start.
                    let since = *asked.get_or_insert_with(Instant::now);
                    if clean.is_none()
                        && since.elapsed() < Duration::from_millis(100)
                        && let Some(taps) = feed.pointer.get()
                    {
                        let size = (config.width(), config.height());
                        clean = Clean::start(&filter, size, fps, taps)
                            .or_note("No picture without the pointer");
                    }
                    let waiting = clean.is_some()
                        && feed.pointer.get().is_some_and(|taps| !taps.ready())
                        && since.elapsed() < Duration::from_millis(400);
                    if !waiting {
                        pointer = true;
                        if let Some(taps) = feed.pointer.get() {
                            taps.show();
                        }
                        config.setShowsCursor(true);
                        stream.updateConfiguration_completionHandler(&config, None);
                    } else {
                        thread::park_timeout(Duration::from_millis(8));
                        continue;
                    }
                }
                if let Some(request) = feed.system_audio.get()
                    && (!audio_configured || Instant::now() >= next_check)
                {
                    next_check = Instant::now() + Duration::from_millis(500);
                    let ready = request.ready.clone();
                    let input = request.input.clone();
                    let route = default_device(false);
                    if route.is_none() {
                        if !audio_configured {
                            told(
                                ready.send(Err(anyhow::anyhow!(
                                    "No default audio output available"
                                ))),
                            );
                            break;
                        }
                        if !input.failed() {
                            input.fail("Audio output disconnected");
                        }
                        output_device = None;
                        thread::park_timeout(NAP);
                        continue;
                    }
                    if !audio_configured {
                        if let Err(e) = stream.addStreamOutput_type_sampleHandlerQueue_error(
                            ProtocolObject::from_ref(&*output),
                            SCStreamOutputType::Audio,
                            Some(&audio_queue),
                        ) {
                            told(ready.send(Err(anyhow::anyhow!("{}", e.localizedDescription()))));
                            break;
                        }
                        audio_configured = true;
                    } else if !input.failed() && route == output_device {
                        thread::park_timeout(NAP);
                        continue;
                    } else {
                        // Keep the screen stream and its selected area while
                        // rebinding only the system audio configuration.
                        if route != output_device {
                            input.fail("Default output changed");
                        }
                        input.retry();
                    }
                    output_device = route;
                    config.setCapturesAudio(true);
                    config.setSampleRate(crate::audio::RATE as isize);
                    config.setChannelCount(2);
                    config.setExcludesCurrentProcessAudio(true);
                    let updated = RcBlock::new(move |error: *mut NSError| {
                        if let Some(e) = error.as_ref() {
                            let message = e.localizedDescription().to_string();
                            input.fail(&message);
                            told(ready.send(Err(anyhow::anyhow!(message))));
                        } else if !input.stopped() {
                            input.connected(&ready);
                        }
                    });
                    stream.updateConfiguration_completionHandler(&config, Some(&updated));
                }
                thread::park_timeout(NAP);
            }
            drop(clean);
            let (tx, rx) = std::sync::mpsc::channel();
            let stopped = RcBlock::new(move |_: *mut NSError| {
                told(tx.send(()));
            });
            stream.stopCaptureWithCompletionHandler(Some(&stopped));
            told(rx.recv_timeout(Duration::from_secs(2)));
            Ok(())
        }
    })
}
