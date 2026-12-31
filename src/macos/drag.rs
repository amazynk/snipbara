//! Drag a capture into another app. A finished file travels as a file URL,
//! which most apps accept. An edited clip that is still exporting travels as
//! a promise and is written once the export is done.
use super::vision;
use crate::{
    media::Wake,
    parcel::{Outcome, Parcel},
};
use anyhow::{Context, Result, ensure};
use objc2::{
    AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::Retained, runtime::ProtocolObject,
};
use objc2_app_kit::*;
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::*;
use std::{cell::Cell, sync::Arc};

struct Delivery {
    parcel: Arc<Parcel>,
    queue: Retained<NSOperationQueue>,
    wake: Wake,
}

define_class!(
    // SAFETY: AppKit asks for the name on the main thread and for the file on
    // our queue. Both the parcel and the operation queue are thread safe.
    #[unsafe(super=NSObject)]
    #[name = "SnipbaraFilePromise"]
    #[ivars=Delivery]
    struct Promise;

    unsafe impl NSObjectProtocol for Promise {}
    unsafe impl NSFilePromiseProviderDelegate for Promise {
        #[unsafe(method_id(filePromiseProvider:fileNameForType:))]
        fn name(&self, _provider: &NSFilePromiseProvider, _kind: &NSString) -> Retained<NSString> {
            NSString::from_str(&self.ivars().parcel.name)
        }

        #[unsafe(method(filePromiseProvider:writePromiseToURL:completionHandler:))]
        fn write(
            &self,
            _provider: &NSFilePromiseProvider,
            url: &NSURL,
            done: &block2::DynBlock<dyn Fn(*mut NSError)>,
        ) {
            let Delivery { parcel, wake, .. } = self.ivars();
            let result = parcel.deliver(|file| {
                let path = url.path().ok_or("The destination is not a file")?;
                std::fs::copy(file, path.to_string()).map_err(|e| e.to_string())?;
                Ok(())
            });
            wake();
            match result {
                Ok(()) => done.call((std::ptr::null_mut(),)),
                Err(message) => {
                    snipbara_engine::note!("Could not deliver the dragged file: {message}");
                    // SAFETY: no user info means no values of the wrong type.
                    let error = unsafe {
                        NSError::errorWithDomain_code_userInfo(
                            &NSString::from_str("Snipbara"),
                            1,
                            None,
                        )
                    };
                    done.call((Retained::as_ptr(&error).cast_mut(),));
                }
            }
        }

        #[unsafe(method_id(operationQueueForFilePromiseProvider:))]
        fn queue(&self, _provider: &NSFilePromiseProvider) -> Retained<NSOperationQueue> {
            self.ivars().queue.clone()
        }
    }
);

define_class!(
    // SAFETY: AppKit asks for the data on the main thread, and the parcel is
    // thread safe.
    #[unsafe(super=NSObject)]
    #[name = "SnipbaraCopiedFile"]
    #[ivars=Arc<Parcel>]
    struct Copied;

    unsafe impl NSObjectProtocol for Copied {}
    unsafe impl NSPasteboardItemDataProvider for Copied {
        #[unsafe(method(pasteboard:item:provideDataForType:))]
        fn provide(&self, _board: Option<&NSPasteboard>, item: &NSPasteboardItem, kind: &NSString) {
            // Whoever pastes waits for this answer, and so does the main
            // thread. The parcel is only copied when it is nearly there.
            let result = self.ivars().deliver(|file| {
                let path = NSString::from_str(&file.to_string_lossy());
                let url = NSURL::fileURLWithPath(&path);
                let url = url.absoluteString().ok_or("The file has no address")?;
                let taken = item.setString_forType(&url, kind);
                taken.then_some(()).ok_or("The clipboard didn’t take the file".into())
            });
            if let Err(message) = result {
                snipbara_engine::note!("Could not paste the copied file: {message}");
            }
        }
    }
);

/// Put a file on the clipboard that is about to be finished. Pasting it waits
/// for that.
pub fn copy_soon(board: &NSPasteboard, parcel: &Arc<Parcel>) -> Result<()> {
    // SAFETY: NSObject's init has no further requirements.
    let provider: Retained<Copied> =
        unsafe { msg_send![super(Copied::alloc().set_ivars(parcel.clone())), init] };
    let item = NSPasteboardItem::new();
    // SAFETY: a constant of AppKit.
    let kinds = NSArray::from_slice(&[unsafe { NSPasteboardTypeFileURL }]);
    let promised = item.setDataProvider_forTypes(ProtocolObject::from_ref(&*provider), &kinds);
    board.clearContents();
    let item = ProtocolObject::from_retained(item);
    let taken = promised && board.writeObjects(&NSArray::from_retained_slice(&[item]));
    ensure!(taken, "The clipboard didn’t take the recording");
    Ok(())
}

/// What the receiving app reads from the drag pasteboard.
pub fn writer(
    parcel: &Arc<Parcel>,
    wake: &Wake,
) -> Result<Retained<ProtocolObject<dyn NSPasteboardWriting>>> {
    if let Some(file) = parcel.file() {
        let path = NSString::from_str(&file?.to_string_lossy());
        return Ok(ProtocolObject::from_retained(NSURL::fileURLWithPath(&path)));
    }
    let queue = NSOperationQueue::new();
    queue.setQualityOfService(NSQualityOfService::UserInitiated);
    let delivery = Delivery {
        parcel: parcel.clone(),
        queue,
        wake: wake.clone(),
    };
    // SAFETY: NSObject's init has no further requirements.
    let promise: Retained<Promise> =
        unsafe { msg_send![super(Promise::alloc().set_ivars(delivery)), init] };
    let kind = if parcel.name.ends_with(".png") {
        "public.png"
    } else if parcel.name.ends_with(".jpg") {
        "public.jpeg"
    } else if parcel.name.ends_with(".gif") {
        "com.compuserve.gif"
    } else {
        "public.mpeg-4"
    };
    let provider = NSFilePromiseProvider::initWithFileType_delegate(
        NSFilePromiseProvider::alloc(),
        &NSString::from_str(kind),
        ProtocolObject::from_ref(&*promise),
    );
    // The provider holds its delegate weakly, and the drop can be served
    // after this drag ends. Tie their lifetimes together.
    // SAFETY: nothing else reads the user info.
    unsafe { provider.setUserInfo(Some(&promise)) };
    Ok(ProtocolObject::from_retained(provider))
}

struct Journey {
    outcome: Cell<Option<Outcome>>,
    wake: Wake,
}

define_class!(
    // SAFETY: AppKit sends dragging source messages on the main thread.
    #[unsafe(super=NSObject)]
    #[thread_kind=MainThreadOnly]
    #[name = "SnipbaraDragSource"]
    #[ivars=Journey]
    struct Origin;

    unsafe impl NSObjectProtocol for Origin {}
    unsafe impl NSDraggingSource for Origin {
        // Only offer a copy. A move would take the file away from the editor.
        #[unsafe(method(draggingSession:sourceOperationMaskForDraggingContext:))]
        fn operations(
            &self,
            _session: &NSDraggingSession,
            context: NSDraggingContext,
        ) -> NSDragOperation {
            if context == NSDraggingContext::OutsideApplication {
                NSDragOperation::Copy
            } else {
                NSDragOperation::None
            }
        }

        #[unsafe(method(ignoreModifierKeysForDraggingSession:))]
        fn ignore_modifiers(&self, _session: &NSDraggingSession) -> bool {
            true
        }

        #[unsafe(method(draggingSession:endedAtPoint:operation:))]
        fn ended(&self, _session: &NSDraggingSession, _point: CGPoint, operation: NSDragOperation) {
            self.ivars().outcome.set(Some(if operation.is_empty() {
                Outcome::Returned
            } else {
                Outcome::Dropped
            }));
            (self.ivars().wake)();
        }
    }
);

/// Keep this until `outcome` reports the end of the drag.
pub struct Drag(Retained<Origin>);

impl Drag {
    /// Call while AppKit is delivering the mouse event that starts the drag.
    pub fn begin(view: &NSView, parcel: &Arc<Parcel>, wake: Wake) -> Result<Self> {
        let mtm = MainThreadMarker::new().context("Dragging requires the main thread")?;
        let event = NSApplication::sharedApplication(mtm)
            .currentEvent()
            .context("No mouse event to drag with")?;
        let item = NSDraggingItem::initWithPasteboardWriter(
            NSDraggingItem::alloc(),
            &*writer(parcel, &wake)?,
        );
        let at = view.convertPoint_fromView(event.locationInWindow(), None);
        let frame = |w: f64, h: f64| {
            CGRect::new(
                CGPoint::new(at.x - w / 2., at.y - h / 2.),
                CGSize::new(w, h),
            )
        };
        match parcel.picture.get().map(|p| (p, vision::image(p.clone()))) {
            Some((picture, Ok(image))) => {
                let (w, h) = (f64::from(picture.width()), f64::from(picture.height()));
                let scale = (200. / w).min(150. / h).min(1.);
                // SAFETY: a dragging item accepts any layer contents,
                // including a CGImage.
                unsafe {
                    item.setDraggingFrame_contents(
                        frame(w * scale, h * scale),
                        Some(&*std::ptr::from_ref(&*image).cast::<objc2::runtime::AnyObject>()),
                    );
                }
            }
            _ => {
                let icon = NSApplication::sharedApplication(mtm).applicationIconImage();
                // SAFETY: NSImage is the usual type for these contents.
                unsafe {
                    item.setDraggingFrame_contents(
                        frame(64., 64.),
                        icon.as_deref().map(|i| i as &objc2::runtime::AnyObject),
                    );
                }
            }
        }
        let journey = Journey {
            outcome: Cell::new(None),
            wake,
        };
        // SAFETY: NSObject's init has no further requirements.
        let origin: Retained<Origin> =
            unsafe { msg_send![super(Origin::alloc(mtm).set_ivars(journey)), init] };
        view.beginDraggingSessionWithItems_event_source(
            &NSArray::from_retained_slice(&[item]),
            &event,
            ProtocolObject::from_ref(&*origin),
        );
        Ok(Self(origin))
    }

    pub fn outcome(&self) -> Option<Outcome> {
        self.0.ivars().outcome.get()
    }
}

/// The AppKit view behind the main window.
pub fn view(window: &winit::window::Window) -> Result<Retained<NSView>> {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let RawWindowHandle::AppKit(handle) = window.window_handle()?.as_raw() else {
        anyhow::bail!("Not an AppKit window")
    };
    // SAFETY: winit owns this NSView for as long as the window exists.
    unsafe { Retained::retain(handle.ns_view.as_ptr().cast()) }.context("The window has no view")
}

/// The card said "Finishing" for 17 seconds after a recording with drawings,
/// and only then could someone paste it.
#[test]
fn a_recording_can_be_pasted_before_it_is_finished() {
    crate::macos::testing::on_main(|_| {
        let board = NSPasteboard::pasteboardWithUniqueName();
        let parcel = Parcel::new("Recording.mp4".into());
        copy_soon(&board, &parcel).unwrap();
        let work = parcel.clone();
        let writes = snipbara_engine::jobs::work(Arc::new(|| {}), move |job| {
            std::thread::sleep(std::time::Duration::from_millis(60));
            let picture = || Err(anyhow::anyhow!("None"));
            work.fill(job, picture, || Ok("/tmp/A Recording.mp4".into()));
            Ok(())
        });
        // SAFETY: a constant of AppKit.
        let seen = board.stringForType(unsafe { NSPasteboardTypeFileURL });
        assert_eq!(seen.unwrap().to_string(), "file:///tmp/A%20Recording.mp4");
        drop(writes);
        board.clearContents();
    });
}
