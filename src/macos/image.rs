//! Read any picture AppKit understands, including HEIC, JPEG and TIFF.
use crate::{
    capture::{Frame, MOST_PIXELS},
    jobs::Work,
};
use anyhow::{Context, Result, ensure};
use objc2::{AnyThread, rc::autoreleasepool};
use objc2_app_kit::{NSCompositingOperation, NSGraphicsContext, NSImage};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGColorSpace, CGImageAlphaInfo, CGImageByteOrderInfo, kCGColorSpaceSRGB,
};
use objc2_foundation::NSString;
use std::path::Path;

pub fn read(path: &Path, _: &Work) -> Result<Frame> {
    autoreleasepool(|_| {
        let file = NSString::from_str(&path.to_string_lossy());
        let image = NSImage::initWithContentsOfFile(NSImage::alloc(), &file)
            .context("This picture can’t be opened")?;
        let (mut w, mut h) = image
            .representations()
            .iter()
            .map(|r| (r.pixelsWide(), r.pixelsHigh()))
            .max_by_key(|(w, h)| w * h)
            .context("This picture is empty")?;
        let size = image.size();
        if w <= 0 || h <= 0 {
            // A PDF or SVG has no pixels of its own.
            (w, h) = (size.width as isize * 2, size.height as isize * 2);
        }
        if (w > h) != (size.width > size.height) && w != h {
            // The file stores a rotated photo. Its size is already upright.
            std::mem::swap(&mut w, &mut h);
        }
        // Beyond the size of any texture only a long page is shown in parts.
        ensure!(
            w > 0 && h > 0 && (w.max(h) <= 16384 || w.saturating_mul(h) <= MOST_PIXELS as isize),
            "This picture is too large"
        );
        let mut pixels = vec![0; w as usize * h as usize * 4];
        // SAFETY: the context writes into `pixels`, which has exactly this
        // size and outlives it. The graphics state is restored on this thread.
        unsafe {
            let space = CGColorSpace::with_name(Some(kCGColorSpaceSRGB));
            let context = CGBitmapContextCreate(
                pixels.as_mut_ptr().cast(),
                w as usize,
                h as usize,
                8,
                w as usize * 4,
                space.as_deref(),
                CGImageAlphaInfo::PremultipliedFirst.0 | CGImageByteOrderInfo::Order32Little.0,
            )
            .context("This picture is too large")?;
            let graphics = NSGraphicsContext::graphicsContextWithCGContext_flipped(&context, false);
            NSGraphicsContext::saveGraphicsState_class();
            NSGraphicsContext::setCurrentContext(Some(&graphics));
            let all = CGRect::new(CGPoint::default(), CGSize::new(w as f64, h as f64));
            image.drawInRect_fromRect_operation_fraction(
                all,
                CGRect::default(),
                NSCompositingOperation::Copy,
                1.,
            );
            NSGraphicsContext::restoreGraphicsState_class();
        }
        Ok(Frame::from_bgra(w as u32, h as u32, pixels)?.with_alpha())
    })
}
