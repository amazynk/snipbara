//! One movie describes its pictures once. The encoder says something else
//! about them when it has to keep up with a screen, although the pictures
//! themselves are of the same kind.
use anyhow::{Context, Result, ensure};
use objc2_core_foundation::{CFMutableDictionary, CFRetained};
use objc2_core_media::*;
use std::ptr::{self, NonNull};

/// Reads the settings at the start of an H.264 movie, bit by bit.
struct Bits {
    all: Vec<bool>,
    at: usize,
}

impl Bits {
    fn take(&mut self, count: usize) -> Option<u32> {
        let bits = self.all.get(self.at..self.at + count)?;
        self.at += count;
        Some(bits.iter().fold(0, |n, &bit| n << 1 | u32::from(bit)))
    }

    /// A number with as many zeros in front as it has digits after the first.
    fn number(&mut self) -> Option<u32> {
        let zeros = self.all.get(self.at..)?.iter().take_while(|bit| !**bit);
        let zeros = zeros.count();
        (zeros < 32)
            .then(|| self.take(2 * zeros + 1))?
            .map(|n| n - 1)
    }
}

/// How many earlier pictures a decoder has to keep, and everything else that
/// the settings say. Nothing if they use what our encoder never does.
fn references(sps: &[u8]) -> Option<(u32, Vec<bool>)> {
    const HIGH: [u8; 4] = [100, 110, 122, 244];
    let mut bytes: Vec<u8> = vec![];
    for &byte in sps {
        // Two zeros in a row are followed by a 3 that means nothing.
        if byte != 3 || !bytes.ends_with(&[0, 0]) {
            bytes.push(byte);
        }
    }
    let profile = *bytes.get(1)?;
    let all = bytes
        .iter()
        .flat_map(|b| (0..8).rev().map(move |i| b >> i & 1 == 1));
    let mut bits = Bits {
        all: all.collect(),
        at: 32,
    };
    bits.number()?;
    if HIGH.contains(&profile) {
        let chroma = bits.number()?;
        if chroma == 3 {
            bits.take(1)?;
        }
        bits.number()?;
        bits.number()?;
        bits.take(1)?;
        if bits.take(1)? == 1 {
            return None;
        }
    }
    bits.number()?;
    match bits.number()? {
        0 => drop(bits.number()?),
        2 => {}
        _ => return None,
    }
    let before = bits.at;
    let count = bits.number()?;
    let end = bits.all.iter().rposition(|bit| *bit)?;
    let after = bits.all.get(bits.at..end)?;
    Some((count, [&bits.all[..before], after].concat()))
}

/// The settings of an H.264 movie for all pictures and for each of them.
fn sets(format: &CMFormatDescription) -> Option<[Vec<u8>; 2]> {
    let set = |index| {
        let (mut bytes, mut len) = (ptr::null(), 0);
        // SAFETY: the bytes belong to the format, which outlives the copy.
        unsafe {
            let status = CMVideoFormatDescriptionGetH264ParameterSetAtIndex(
                format,
                index,
                &mut bytes,
                &mut len,
                ptr::null_mut(),
                ptr::null_mut(),
            );
            (status == 0 && !bytes.is_null())
                .then(|| std::slice::from_raw_parts(bytes, len).to_vec())
        }
    };
    Some([set(0)?, set(1)?])
}

/// The description that is right for pictures of both. A decoder that keeps
/// more earlier pictures than it needs shows the same, so the larger number
/// will do. It has to agree on everything else.
pub(super) fn common<'a>(
    a: &'a CFRetained<CMFormatDescription>,
    b: &'a CFRetained<CMFormatDescription>,
) -> Option<&'a CFRetained<CMFormatDescription>> {
    // SAFETY: both descriptions are immutable and retained.
    if unsafe { CMFormatDescription::equal(Some(a), Some(b)) } {
        return Some(a);
    }
    let ([sps, pps], [other, others]) = (sets(a)?, sets(b)?);
    let ((few, rest), (many, same)) = (references(&sps)?, references(&other)?);
    (pps == others && rest == same).then_some(if few < many { b } else { a })
}

/// What a sample says about its only picture.
fn notes(sample: &CMSampleBuffer, make: bool) -> Option<CFRetained<CFMutableDictionary>> {
    // SAFETY: Core Media documents an array with a mutable dictionary for each
    // picture in the sample. The retained one outlives the array.
    unsafe {
        let all = sample.sample_attachments_array(make)?;
        let first = (all.count() > 0).then(|| all.value_at_index(0))?;
        let first = NonNull::new(first.cast::<CFMutableDictionary>().cast_mut())?;
        Some(CFRetained::retain(first))
    }
}

/// The same compressed picture at another time and with this description.
pub(super) fn moved(
    sample: &CMSampleBuffer,
    format: &CMFormatDescription,
    timing: CMSampleTimingInfo,
) -> Result<CFRetained<CMSampleBuffer>> {
    // SAFETY: every sample here is one complete compressed picture. The new
    // one retains its bytes, and the size and the time are read right away.
    unsafe {
        let bytes = sample.data_buffer().context("Missing video data")?;
        let size = bytes.data_length();
        let mut copy = ptr::null_mut();
        let status = CMSampleBuffer::create_ready(
            None,
            Some(&bytes),
            Some(format),
            1,
            1,
            &timing,
            1,
            &size,
            NonNull::from(&mut copy),
        );
        ensure!(status == 0, "Couldn’t move a picture ({status})");
        let copy = CFRetained::from_raw(NonNull::new(copy).context("Missing video sample")?);
        // Whether other pictures are needed for this one.
        if let Some(from) = notes(sample, false) {
            let to = notes(&copy, true).context("Missing video details")?;
            for key in [
                kCMSampleAttachmentKey_NotSync,
                kCMSampleAttachmentKey_DependsOnOthers,
                kCMSampleAttachmentKey_IsDependedOnByOthers,
            ] {
                let key = ptr::from_ref(key).cast();
                let value = from.value(key);
                if !value.is_null() {
                    CFMutableDictionary::set_value(Some(&to), key, value);
                }
            }
        }
        Ok(copy)
    }
}

/// Drawn pictures went through the slow encoder of a live recording, because
/// the settings of the fast one looked different. These are both of an M3 Max.
#[test]
fn only_the_number_of_kept_pictures_may_differ() {
    let live = b"\x27\x64\x00\x32\xac\x56\x80\x23\xc0\x43\xf9\x27\x40";
    let fast = b"\x27\x64\x00\x32\xac\x56\x60\x08\xf0\x10\xfe\x49\xd0";
    let wider = b"\x27\x64\x00\x32\xac\x56\x60\x08\xf8\x10\xfe\x49\xd0";
    let [(one, live), (five, fast), (_, wider)] =
        [live, fast, wider].map(|sps| references(sps).unwrap());
    assert_eq!((one, five), (1, 5));
    assert!(live == fast && fast != wider);
}
