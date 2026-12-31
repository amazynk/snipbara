//! The pictures that Snipbara writes, and reading back its own PNG files.
use super::{Format, clip::Staging};
use crate::{
    frame::{Frame, MOST_PIXELS, straight},
    jobs::Work,
};
use anyhow::{Context, Result, ensure};
use std::{
    fs::File,
    io::{BufRead, BufReader, BufWriter, Seek, Write},
    path::Path,
};

/// Read a PNG that Snipbara wrote.
pub fn read_png(path: &Path, _: &Work) -> Result<Frame> {
    read(BufReader::new(File::open(path)?), MOST_PIXELS)
}

/// A picture in a new file of its own.
pub fn write_png(picture: &Frame, path: &Path, _: &Work) -> Result<()> {
    let stage = Staging::new(path)?;
    write(picture, File::create_new(&stage.path)?)?;
    stage.publish(path)
}

/// `most` limits the pixels before any memory is set aside for them. A file
/// can come from someone else.
pub fn read(file: impl BufRead + Seek, most: u64) -> Result<Frame> {
    let mut decoder = png::Decoder::new(file);
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info()?;
    let (w, h) = reader.info().size();
    ensure!(
        u64::from(w) * u64::from(h) <= most,
        "The image is too large"
    );
    let size = reader
        .output_buffer_size()
        .context("The image is too large")?;
    let mut data = vec![0; size];
    let info = reader.next_frame(&mut data)?;
    ensure!(
        info.color_type == png::ColorType::Rgba,
        "This image was not written by Snipbara"
    );
    data.truncate(info.buffer_size());
    for pixel in data.as_chunks_mut::<4>().0 {
        let [r, g, b, a] = *pixel;
        let [r, g, b] = [r, g, b].map(|c| (u32::from(c) * u32::from(a) + 127) / 255);
        *pixel = [b as u8, g as u8, r as u8, a];
    }
    Ok(Frame::from_bgra(info.width, info.height, data)?.with_alpha())
}

/// Write a finished still the way someone wants to save it.
pub fn save(frame: &Frame, format: Format, out: impl Write) -> Result<()> {
    if format.jpg {
        return super::jpeg::write(frame, format.quality, out);
    }
    write(frame, out)
}

pub fn write(frame: &Frame, out: impl Write) -> Result<()> {
    let mut out = BufWriter::new(out);
    let mut encoder = png::Encoder::new(&mut out, frame.w, frame.h);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let large = frame.bgra().len() > 16 * 1024 * 1024;
    if large {
        encoder.set_compression(png::Compression::Fast);
    }
    let mut writer = encoder.write_header()?;
    if large {
        // Avoid another complete copy of a long capture for channel swizzling.
        let mut stream = writer.stream_writer_with_size(64 * 1024)?;
        let mut row = vec![0; frame.width() as usize * 4];
        for src in frame.bgra().chunks_exact(row.len()) {
            for (dst, &px) in row
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(src.as_chunks::<4>().0)
            {
                *dst = straight(px, frame.translucent);
            }
            stream.write_all(&row)?;
        }
        stream.finish()?;
    } else {
        writer.write_image_data(&frame.rgba())?;
    }
    writer.finish()?;
    out.flush()?;
    Ok(())
}
