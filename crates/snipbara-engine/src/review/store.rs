//! A frame is immutable. Only the small index of notes, pen strokes and their
//! order is replaced on edit. Publish it last, so an interrupted write can't
//! make a previously committed mark point at a half-written image.
use super::{Mark, NoteSource};
use crate::errors::swept;
use crate::{
    Original,
    capture::{Area, Frame},
    jobs::Work,
    media::{Recovery, write_png},
};
use anyhow::{Context, Result, ensure};
use std::{fs, io::BufReader, path::PathBuf};

const INDEX: &str = "marks-v1.json";
const LIMIT: u64 = 64 * 1024 * 1024;

fn directory(take: &Recovery) -> Result<PathBuf> {
    let path = take.review_dir();
    if !path.try_exists()? {
        fs::create_dir(&path)?;
    }
    ensure!(path.symlink_metadata()?.is_dir(), "Invalid review folder");
    Ok(path)
}

fn image(take: &Recovery, id: u64) -> PathBuf {
    take.review_dir().join(format!("frame-{id}.png"))
}

/// Pictures that no index names yet. Without one they go away again.
pub(super) struct Pictures<'a> {
    take: &'a Recovery,
    added: Vec<PathBuf>,
}

impl<'a> Pictures<'a> {
    pub fn new(take: &'a Recovery) -> Self {
        let added = vec![];
        Self { take, added }
    }

    pub fn add(&mut self, id: u64, frame: &Original, work: &Work) -> Result<()> {
        let path = image(self.take, id);
        self.added.push(path.clone());
        write_png(frame.uncovered(), &path, work)
    }

    /// The index comes last, so it never names a picture that isn't there.
    pub fn publish(mut self, marks: &[Mark], removed: &[u64]) -> Result<()> {
        index(self.take, marks)?;
        self.added.clear();
        for &id in removed {
            swept(fs::remove_file(image(self.take, id)));
        }
        Ok(())
    }
}

impl Drop for Pictures<'_> {
    fn drop(&mut self) {
        for path in &self.added {
            swept(fs::remove_file(path));
        }
    }
}

/// `restore` takes a picture without an index for a broken review. So several
/// pictures can only follow one that is there, also if it names nothing.
pub(super) fn prepare(take: &Recovery) -> Result<()> {
    if !directory(take)?.join(INDEX).try_exists()? {
        index(take, &[])?;
    }
    Ok(())
}

fn index(take: &Recovery, marks: &[Mark]) -> Result<()> {
    let dir = directory(take)?;
    let data = serde_json::to_vec(marks)?;
    ensure!(data.len() as u64 <= LIMIT, "Review notes are too large");
    let mut file = tempfile::NamedTempFile::new_in(&dir)?;
    std::io::Write::write_all(&mut file, &data)?;
    file.as_file().sync_data()?;
    file.persist(dir.join(INDEX))?;
    Ok(())
}

pub(super) fn restore(take: &Recovery, frames: u64) -> Result<Vec<Mark>> {
    let size = take.area();
    if !take.review_dir().try_exists()? {
        return Ok(vec![]);
    }
    let index = directory(take)?.join(INDEX);
    if !index.try_exists()? {
        // A crash between publishing the first image and its index can
        // leave the only surviving evidence in this folder.
        for entry in fs::read_dir(take.review_dir())? {
            let name = entry?.file_name();
            let name = name.to_string_lossy();
            ensure!(
                !(name.starts_with("frame-") && name.ends_with(".png")),
                "Missing review index"
            );
        }
        return Ok(vec![]);
    }
    let meta = index.symlink_metadata()?;
    ensure!(
        meta.is_file() && meta.len() <= LIMIT,
        "Invalid review index"
    );
    let mut marks: Vec<Mark> = serde_json::from_slice(&fs::read(index)?)?;
    let mut ids = std::collections::HashSet::new();
    for mark in &mut marks {
        ensure!(
            ids.insert(mark.id)
                && mark.note.chars().count() <= 1000
                && !matches!(&mark.source, NoteSource::Microphone(span) if span.is_empty())
                && mark.strokes.iter().all(|stroke| !stroke.is_empty())
                && mark
                    .strokes
                    .iter()
                    .flatten()
                    .all(|&(x, y)| x >= 0. && y >= 0. && x < size.w as f32 && y < size.h as f32),
            "Invalid review mark"
        );
        if mark.source == NoteSource::Legacy {
            // A legacy microphone note could contain speech from anywhere
            // in the take. A later cut, trim or mute must suppress it.
            mark.source = if take.had_microphone() && !mark.note.is_empty() {
                NoteSource::Microphone(0..frames)
            } else {
                NoteSource::Typed
            };
        }
        mark.rebuild_bounds();
    }
    Ok(marks)
}

pub(super) fn read(take: &Recovery, id: u64, size: Area) -> Result<Original> {
    let path = image(take, id);
    ensure!(path.symlink_metadata()?.is_file(), "Missing review image");
    let mut reader = png::Decoder::new(BufReader::new(fs::File::open(path)?)).read_info()?;
    let info = reader.info();
    ensure!(
        info.width == size.w
            && info.height == size.h
            && info.color_type == png::ColorType::Rgba
            && info.bit_depth == png::BitDepth::Eight,
        "Invalid review image"
    );
    let mut pixels = vec![
        0;
        reader
            .output_buffer_size()
            .context("Review frame too large")?
    ];
    reader.next_frame(&mut pixels)?;
    for p in pixels.as_chunks_mut::<4>().0 {
        p.swap(0, 2);
    }
    Frame::from_bgra(size.w, size.h, pixels).map(Original::from)
}
