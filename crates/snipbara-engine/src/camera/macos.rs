//! The default camera through AVFoundation. macOS turns on its light.
use super::Feed;
use crate::errors::told;
use crate::{
    audio::macos::Access,
    capture::{Area, SourceFrame, Surface},
    jobs::Work,
};
use anyhow::{Context, Result, anyhow, ensure};
use block2::RcBlock;
use dispatch2::DispatchQueue;
use objc2::{
    AnyThread, DefinedClass, define_class, msg_send,
    rc::{Retained, autoreleasepool},
    runtime::{AnyObject, Bool, ProtocolObject},
};
use objc2_av_foundation::*;
use objc2_core_media::{CMClock, CMSampleBuffer};
use objc2_core_video::*;
use objc2_foundation::{NSBundle, NSDictionary, NSNumber, NSObject, NSObjectProtocol, NSString};
use std::{
    sync::{Arc, mpsc},
    thread,
    time::{Duration, Instant},
};

/// Look the decision up without asking for it.
pub fn access() -> Access {
    autoreleasepool(|_| unsafe {
        let Some(media) = AVMediaTypeVideo else {
            return Access::Refused;
        };
        match AVCaptureDevice::authorizationStatusForMediaType(media) {
            AVAuthorizationStatus::Authorized => Access::Granted,
            AVAuthorizationStatus::NotDetermined => Access::Open,
            _ => Access::Refused,
        }
    })
}

/// Let macOS ask, and wait for the answer.
pub fn request(_: &Work) -> Result<bool> {
    autoreleasepool(|_| unsafe {
        let media = AVMediaTypeVideo.context("Camera permission is unavailable")?;
        ensure!(
            NSBundle::mainBundle()
                .objectForInfoDictionaryKey(&NSString::from_str("NSCameraUsageDescription"))
                .is_some(),
            "Open Snipbara.app to use the camera"
        );
        let (tx, rx) = mpsc::channel();
        let callback = RcBlock::new(move |ok: Bool| {
            told(tx.send(ok.as_bool()));
        });
        AVCaptureDevice::requestAccessForMediaType_completionHandler(media, &callback);
        Ok(rx.recv_timeout(Duration::from_secs(85))?)
    })
}

define_class!(
    // SAFETY: NSObject has no additional subclassing invariants. The feed is
    // shared by callbacks on one serial queue.
    #[unsafe(super = NSObject)]
    #[name = "SnipbaraCameraOutput"]
    #[ivars = Arc<Feed>]
    struct Output;

    unsafe impl NSObjectProtocol for Output {}
    unsafe impl AVCaptureVideoDataOutputSampleBufferDelegate for Output {
        #[unsafe(method(captureOutput:didOutputSampleBuffer:fromConnection:))]
        fn receive(&self, _: &AVCaptureOutput, sample: &CMSampleBuffer, _: &AVCaptureConnection) {
            // SAFETY: the output supplies a live sample.
            unsafe {
                if self.ivars().done() {
                    return;
                }
                let Some(pixel) = sample.image_buffer() else { return };
                // A camera takes a while to deliver what it saw.
                let now = CMClock::host_time_clock().time().seconds();
                let late = now - sample.presentation_time_stamp().seconds();
                // Anything longer comes from another clock.
                let late = Duration::try_from_secs_f64(late)
                    .ok()
                    .filter(|late| *late < Duration::from_secs(1))
                    .unwrap_or_default();
                let at = Instant::now() - late;
                let full = Area::full(
                    CVPixelBufferGetWidth(&pixel) as u32,
                    CVPixelBufferGetHeight(&pixel) as u32,
                );
                let surface = Surface { pixel, time: 0, area: full, full };
                self.ivars().push(SourceFrame::Surface(surface), at);
            }
        }
    }
);

struct Session(Retained<AVCaptureSession>);
impl Drop for Session {
    fn drop(&mut self) {
        // SAFETY: the session was created and started on this thread.
        unsafe { self.0.stopRunning() };
    }
}

pub(super) fn run(feed: &Arc<Feed>) -> Result<()> {
    ensure!(
        access() == Access::Granted,
        "Allow Snipbara in Privacy & Security → Camera"
    );
    // SAFETY: the session, its input and its output stay on this thread. The
    // delegate only shares the feed.
    let (device, session, _output) = autoreleasepool(|_| unsafe {
        let device = AVMediaTypeVideo
            .and_then(|media| AVCaptureDevice::defaultDeviceWithMediaType(media))
            .context("No camera found")?;
        let input = AVCaptureDeviceInput::deviceInputWithDevice_error(&device)
            .map_err(|e| anyhow!("{}", e.localizedDescription()))?;
        let session = AVCaptureSession::new();
        ensure!(session.canAddInput(&input), "The camera is unavailable");
        session.addInput(&input);
        let preset = AVCaptureSessionPreset1280x720;
        if session.canSetSessionPreset(preset) {
            session.setSessionPreset(preset);
        }
        let output = AVCaptureVideoDataOutput::new();
        let format = NSNumber::numberWithUnsignedInt(kCVPixelFormatType_32BGRA);
        let key: &NSString = kCVPixelBufferPixelFormatTypeKey.as_ref();
        let settings: Retained<NSDictionary<NSString, AnyObject>> =
            NSDictionary::from_slices(&[key], &[format.as_ref()]);
        output.setVideoSettings(Some(&settings));
        ensure!(session.canAddOutput(&output), "The camera is unavailable");
        session.addOutput(&output);
        let delegate = Output::alloc().set_ivars(feed.clone());
        let delegate: Retained<Output> = msg_send![super(delegate), init];
        let queue = DispatchQueue::new("com.amazynk.snipbara.camera", None);
        output.setSampleBufferDelegate_queue(
            Some(ProtocolObject::from_ref(&*delegate)),
            Some(&queue),
        );
        session.startRunning();
        Ok::<_, anyhow::Error>((device, Session(session), delegate))
    })?;
    let start = Instant::now();
    while !feed.done() {
        thread::sleep(Duration::from_millis(50));
        // SAFETY: both live on this thread and can be read at any time.
        let (connected, running) = unsafe { (device.isConnected(), session.0.isRunning()) };
        ensure!(connected, "The camera was disconnected");
        ensure!(running, "The camera stopped");
        ensure!(
            start.elapsed() < Duration::from_secs(8) || feed.latest.lock().count > 0,
            "The camera sends no pictures"
        );
    }
    Ok(())
}
