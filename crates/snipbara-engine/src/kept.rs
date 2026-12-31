//! Pictures that travel with an edit. The edit is JSON, so they are PNG files
//! in Base64 inside of it.
use crate::errors::Fill;
use crate::{frame::Frame, media::image};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};
use std::{
    fmt,
    sync::{Arc, OnceLock},
};

/// Never larger than `LONGEST`, so every edit stays small enough. `CLEAR` ones
/// can be see-through.
#[derive(Clone)]
pub struct Kept<const LONGEST: u32, const CLEAR: bool> {
    frame: Frame,
    /// Compressing a photo takes a third of a second, so do it once.
    png: Arc<OnceLock<Vec<u8>>>,
}

impl<const LONGEST: u32, const CLEAR: bool> Kept<LONGEST, CLEAR> {
    pub fn new(picture: &Frame) -> Self {
        let scale = f64::from(LONGEST) / f64::from(picture.w.max(picture.h));
        let part = |n: u32| (f64::from(n) * scale).round().max(1.) as u32;
        let mut frame = if scale < 1. {
            picture.resize(part(picture.w), part(picture.h))
        } else {
            picture.clone()
        };
        if !(CLEAR && picture.translucent) {
            for px in Arc::make_mut(&mut frame.pixels).as_chunks_mut::<4>().0 {
                px[3] = 255;
            }
        }
        // From here on the last byte of a pixel always means something.
        frame.translucent = CLEAR;
        Self {
            frame,
            png: Arc::default(),
        }
    }

    pub fn read(bytes: &[u8]) -> Result<Self> {
        let most = u64::from(LONGEST) * u64::from(LONGEST);
        let frame = image::read(std::io::Cursor::new(bytes), most)?;
        ensure!(frame.w.max(frame.h) <= LONGEST, "The picture is too large");
        let kept = Self::new(&frame);
        kept.png.fill(bytes.to_vec());
        Ok(kept)
    }

    /// The picture as a PNG.
    pub fn write(&self) -> Result<&[u8]> {
        if self.png.get().is_none() {
            let mut out = vec![];
            image::write(&self.frame, &mut out)?;
            self.png.fill(out);
        }
        self.png.get().map(Vec::as_slice).context("No picture")
    }

    pub fn frame(&self) -> &Frame {
        &self.frame
    }
}

impl<const LONGEST: u32, const CLEAR: bool> PartialEq for Kept<LONGEST, CLEAR> {
    fn eq(&self, other: &Self) -> bool {
        let (a, b) = (&self.frame, &other.frame);
        Arc::ptr_eq(&a.pixels, &b.pixels) || (a.w, a.h) == (b.w, b.h) && a.pixels == b.pixels
    }
}

impl<const LONGEST: u32, const CLEAR: bool> fmt::Debug for Kept<LONGEST, CLEAR> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.frame.fmt(f)
    }
}

const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for part in bytes.chunks(3) {
        let bits = part
            .iter()
            .enumerate()
            .fold(0, |bits, (i, b)| bits | u32::from(*b) << (16 - 8 * i));
        for i in 0..4 {
            out.push(if i <= part.len() {
                LETTERS[(bits >> (18 - 6 * i) & 63) as usize].into()
            } else {
                '='
            });
        }
    }
    out
}

fn decode(text: &str) -> Option<Vec<u8>> {
    let text = text.trim_end_matches('=').as_bytes();
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    for part in text.chunks(4) {
        let mut bits = 0;
        for (i, letter) in part.iter().enumerate() {
            let value = LETTERS.iter().position(|l| l == letter)?;
            bits |= (value as u32) << (18 - 6 * i);
        }
        out.extend(&bits.to_be_bytes()[1..part.len()]);
    }
    Some(out)
}

impl<const LONGEST: u32, const CLEAR: bool> Serialize for Kept<LONGEST, CLEAR> {
    fn serialize<S: Serializer>(&self, out: S) -> Result<S::Ok, S::Error> {
        let bytes = self.write().map_err(serde::ser::Error::custom)?;
        out.serialize_str(&encode(bytes))
    }
}

impl<'de, const LONGEST: u32, const CLEAR: bool> Deserialize<'de> for Kept<LONGEST, CLEAR> {
    fn deserialize<D: Deserializer<'de>>(input: D) -> Result<Self, D::Error> {
        let text = String::deserialize(input)?;
        decode(&text)
            .context("A picture in this edit is damaged")
            .and_then(|bytes| Self::read(&bytes))
            .map_err(D::Error::custom)
    }
}
