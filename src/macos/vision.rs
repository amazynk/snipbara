//! Vision and Foundation stay on the requesting worker. Only owned Rust values
//! cross back into the editor. Vision's origin is at the bottom left.
use crate::{
    analysis::{Batch, Code, Line, Suggestion, Word},
    capture::{Area, Frame},
    jobs::Work,
};
use anyhow::{Context, Result};
use objc2::{
    AnyThread, msg_send,
    rc::{Retained, autoreleasepool},
};
use objc2_core_foundation::{CFRetained, CGRect};
use objc2_core_graphics::{
    CGBitmapInfo, CGColorRenderingIntent, CGColorSpace, CGDataProvider, CGImage, CGImageAlphaInfo,
    CGImageByteOrderInfo,
};
use objc2_foundation::{
    NSArray, NSDataDetector, NSDictionary, NSError, NSMatchingOptions, NSRange, NSString,
    NSTextCheckingType as Kind,
};
use objc2_vision::{
    VNBarcodeSymbologyMicroQR, VNBarcodeSymbologyQR, VNDetectBarcodesRequest,
    VNDetectFaceRectanglesRequest, VNImageRequestHandler, VNRecognizeTextRequest, VNRecognizedText,
    VNRecognizedTextObservation, VNRectangleObservation, VNRequest,
};
use std::{ffi::c_void, ops::Range, ptr};

pub fn image(frame: Frame) -> Result<CFRetained<CGImage>> {
    unsafe extern "C-unwind" fn release(info: *mut c_void, _: ptr::NonNull<c_void>, _: usize) {
        // SAFETY: the provider calls this once after its last use of the frame.
        drop(unsafe { Box::from_raw(info.cast::<Frame>()) });
    }
    let (w, h) = (frame.width() as usize, frame.height() as usize);
    let alpha = if frame.translucent() {
        CGImageAlphaInfo::PremultipliedFirst
    } else {
        CGImageAlphaInfo::NoneSkipFirst
    };
    let space = CGColorSpace::new_device_rgb().context("No RGB color space")?;
    let data = frame.bgra().as_ptr().cast();
    let info = Box::into_raw(Box::new(frame)).cast();
    // SAFETY: Frame owns immutable tightly packed BGRA. The provider takes
    // ownership on success, so CALayer and Vision can safely retain the image.
    unsafe {
        let Some(provider) = CGDataProvider::with_data(info, data, w * h * 4, Some(release)) else {
            drop(Box::from_raw(info.cast::<Frame>()));
            anyhow::bail!("Cannot read the image")
        };
        CGImage::new(
            w,
            h,
            8,
            32,
            w * 4,
            Some(&space),
            CGBitmapInfo(CGImageByteOrderInfo::Order32Little.0 | alpha.0),
            Some(&provider),
            ptr::null(),
            false,
            CGColorRenderingIntent::RenderingIntentDefault,
        )
        .context("Cannot create the image")
    }
}

fn pixels(r: CGRect, tile: Area) -> Area {
    let (w, h) = (f64::from(tile.w), f64::from(tile.h));
    let x = (r.origin.x * w).floor().clamp(0., w - 1.);
    let y = ((1. - r.origin.y - r.size.height) * h)
        .floor()
        .clamp(0., h - 1.);
    Area {
        x: tile.x + x as u32,
        y: tile.y + y as u32,
        w: (((r.origin.x + r.size.width) * w).ceil().clamp(x + 1., w) - x) as u32,
        h: (((1. - r.origin.y) * h).ceil().clamp(y + 1., h) - y) as u32,
    }
}

fn words(candidate: &VNRecognizedText, text: &str, tile: Area, line: Area, tick: u64) -> Vec<Word> {
    let mut pos = 0;
    let mut offset = 0;
    let mut words = Vec::new();
    for part in text.split_whitespace() {
        let start = pos + text[pos..].find(part).unwrap();
        offset += text[pos..start].encode_utf16().count();
        let n = part.encode_utf16().count();
        // SAFETY: Vision takes an NSRange in its original NSString's UTF-16
        // units. objc2 doesn't expose this nullable result/error combination.
        let r: Option<Retained<VNRectangleObservation>> = unsafe {
            msg_send![
                candidate, boundingBoxForRange:NSRange::new(offset,n), error:ptr::null_mut::<*mut NSError>()
            ]
        };
        let area = r.map_or(line, |r| pixels(unsafe { r.boundingBox() }, tile));
        pos = start + part.len();
        offset += n;
        words.push(Word {
            bytes: start..pos,
            area,
            tick,
        });
    }
    words
}

/// Finds what macOS knows the shape of.
pub struct Detector(Retained<NSDataDetector>);

impl Detector {
    pub fn new() -> Result<Self> {
        let kinds = (Kind::Address | Kind::PhoneNumber | Kind::Link).bits();
        let detector = NSDataDetector::dataDetectorWithTypes_error(kinds);
        Ok(Self(detector.map_err(|e| {
            anyhow::anyhow!("{}", e.localizedDescription())
        })?))
    }

    /// Where something private is, in bytes, and what it is.
    pub fn find(&self, text: &str) -> Vec<(Range<usize>, &'static str)> {
        let s = NSString::from_str(text);
        let all = NSRange::new(0, s.length());
        let none = NSMatchingOptions::empty();
        let results = self.0.matchesInString_options_range(&s, none, all);
        // macOS counts in UTF-16.
        let byte = |unit: usize| {
            let mut units = 0;
            let mut chars = text.char_indices();
            chars
                .find(|(_, c)| {
                    let here = units >= unit;
                    units += c.len_utf16();
                    here
                })
                .map_or(text.len(), |(at, _)| at)
        };
        let mut found = vec![];
        for item in results.to_vec() {
            let range = item.range();
            let bytes = byte(range.location)..byte(range.location + range.length);
            found.push(match item.resultType() {
                Kind::Address => {
                    let more = crate::secret::city(&text[bytes.end..]);
                    (bytes.start..bytes.end + more, "Address")
                }
                Kind::PhoneNumber => (bytes, "Phone"),
                Kind::Link if text[bytes.clone()].contains('@') => (bytes, "Email"),
                _ => continue,
            });
        }
        found
    }
}

/// What QR codes and barcodes say.
pub fn codes(frame: Frame, tile: Area, _: &Work) -> Result<Vec<Code>> {
    autoreleasepool(|_| {
        let img = image(frame)?;
        // SAFETY: the request is local, synchronous and uses a valid CGImage.
        unsafe {
            let handler = VNImageRequestHandler::initWithCGImage_options(
                VNImageRequestHandler::alloc(),
                &img,
                &NSDictionary::new(),
            );
            let request = VNDetectBarcodesRequest::new();
            request.setPreferBackgroundProcessing(true);
            handler
                .performRequests_error(&NSArray::from_slice(&[&request as &VNRequest]))
                .map_err(|e| anyhow::anyhow!("{}", e.localizedDescription()))?;
            let found = request.results().map(|r| r.to_vec()).unwrap_or_default();
            Ok(found
                .into_iter()
                .filter_map(|code| {
                    let kind = code.symbology();
                    let square = [VNBarcodeSymbologyQR, VNBarcodeSymbologyMicroQR];
                    Some(Code {
                        text: code.payloadStringValue()?.to_string(),
                        area: pixels(code.boundingBox(), tile),
                        kind: if square.into_iter().flatten().any(|s| *s == *kind) {
                            "QR code"
                        } else {
                            "Barcode"
                        },
                    })
                })
                .filter(|code| !code.text.trim().is_empty())
                .collect())
        }
    })
}

/// The lines of text in a picture, and faces if someone wants those.
pub fn read(frame: Frame, tile: Area, tick: u64, faces: bool, _: &Work) -> Result<Batch> {
    look(frame, tile, tick, faces, |_| true)
}

/// The text in a small part of the screen. Half a line at its edge can make
/// Vision read all of it upside down, and "Pay now" becomes "мои fed".
pub fn upright(frame: Frame, _: &Work) -> Result<Vec<Line>> {
    let tile = frame.rect();
    // SAFETY: both only read the corners of this result.
    let stands =
        |line: &VNRecognizedTextObservation| unsafe { line.topLeft().y > line.bottomLeft().y };
    Ok(look(frame, tile, 0, false, stands)?.lines)
}

fn look(
    frame: Frame,
    tile: Area,
    tick: u64,
    faces: bool,
    wanted: impl Fn(&VNRecognizedTextObservation) -> bool,
) -> Result<Batch> {
    autoreleasepool(|_| {
        let img = image(frame)?;
        // SAFETY: all requests are local, synchronous and use a valid CGImage.
        let handler = unsafe {
            VNImageRequestHandler::initWithCGImage_options(
                VNImageRequestHandler::alloc(),
                &img,
                &NSDictionary::new(),
            )
        };
        let text = VNRecognizeTextRequest::new();
        text.setAutomaticallyDetectsLanguage(true);
        text.setUsesLanguageCorrection(false);
        text.setMinimumTextHeight(6. / tile.h.max(12) as f32);
        let faces = faces.then(|| unsafe { VNDetectFaceRectanglesRequest::new() });
        let mut requests: Vec<&VNRequest> = vec![&text];
        if let Some(faces) = &faces {
            requests.push(faces);
        }
        for r in &requests {
            unsafe { r.setPreferBackgroundProcessing(true) }
        }
        handler
            .performRequests_error(&NSArray::from_slice(&requests))
            .map_err(|e| anyhow::anyhow!("{}", e.localizedDescription()))?;
        let mut batch = Batch::default();
        if let Some(detections) = faces.and_then(|r| unsafe { r.results() }) {
            for face in detections.to_vec() {
                batch.masks.push(Suggestion::new(
                    pixels(unsafe { face.boundingBox() }, tile),
                    "Face",
                    "",
                ));
            }
        }
        if let Some(lines) = text.results() {
            for obs in lines.to_vec().into_iter().filter(|obs| wanted(obs)) {
                let Some(best) = obs.topCandidates(1).firstObject() else {
                    continue;
                };
                let text = best.string().to_string();
                if text.trim().is_empty() {
                    continue;
                }
                let area = pixels(unsafe { obs.boundingBox() }, tile);
                let words = words(&best, &text, tile, area, tick);
                batch.lines.push(Line {
                    text,
                    area,
                    words,
                    until: u64::MAX,
                });
            }
        }
        Ok(batch)
    })
}
