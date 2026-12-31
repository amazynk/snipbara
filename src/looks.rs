//! Backdrops that someone keeps to use again. One of them can be behind every
//! new picture.
use crate::{editor::backdrop::DEFAULT, settings};
use anyhow::{Context, Result};
use snipbara_engine::{
    backdrop::{Backdrop, Fill, Wall},
    errors::Note,
    media::Edit,
};
use std::hash::{DefaultHasher, Hash, Hasher};

/// As many as fit in two rows.
pub const MOST: usize = 10;

#[derive(Clone, PartialEq, Debug)]
pub struct Saved {
    pub backdrop: Backdrop,
    /// The file beside the settings with its picture.
    wall: Option<String>,
}

impl Default for Saved {
    fn default() -> Self {
        Self {
            backdrop: DEFAULT,
            wall: None,
        }
    }
}

impl Saved {
    /// What is around this capture. A picture gets a file of its own, because
    /// someone may choose another one later.
    pub fn of(edit: &Edit) -> Result<Option<Self>> {
        let Some(backdrop) = edit.backdrop else {
            return Ok(None);
        };
        let wall = match &edit.wall {
            Some(wall) if backdrop.fill == Fill::Picture => {
                let bytes = wall.write()?;
                let mut hash = DefaultHasher::new();
                bytes.hash(&mut hash);
                let name = format!("backdrop-{:016x}.png", hash.finish());
                let path = settings::beside(&name)?;
                if !path.exists() {
                    std::fs::create_dir_all(path.parent().context("No folder")?)?;
                    std::fs::write(path, bytes)?;
                }
                Some(name)
            }
            _ => None,
        };
        Ok(Some(Self { backdrop, wall }))
    }

    /// The picture behind a capture, if it has one.
    pub fn wall(&self) -> Result<Option<Wall>> {
        let Some(name) = &self.wall else {
            return Ok(None);
        };
        let bytes = std::fs::read(settings::beside(name)?);
        let bytes = bytes.context("The picture of this backdrop is gone")?;
        Wall::read(&bytes).map(Some)
    }

    /// The same capture with this around it.
    pub fn around(&self, mut edit: Edit) -> Result<Edit> {
        edit.wall = self.wall()?;
        edit.backdrop = Some(self.backdrop);
        Ok(edit)
    }

    /// Its picture can go once nobody else needs it.
    pub fn forget<'a>(&self, mut others: impl Iterator<Item = &'a Self>) {
        if let Some(name) = &self.wall
            && !others.any(|other| other.wall == self.wall)
            && let Ok(path) = settings::beside(name)
        {
            std::fs::remove_file(path).or_note("The picture of a backdrop stays");
        }
    }

    pub fn line(&self) -> Result<String> {
        let wall = self.wall.as_deref().unwrap_or("-");
        Ok(format!("{wall} {}", self.backdrop.line()?))
    }

    pub fn read(line: &str) -> Option<Self> {
        let (wall, backdrop) = line.split_once(' ')?;
        // It is a file of ours and nowhere else.
        let ours = |name: &str| {
            let name = name.strip_prefix("backdrop-")?.strip_suffix(".png")?;
            name.chars().all(|c| c.is_ascii_hexdigit()).then_some(())
        };
        let wall = match wall {
            "-" => None,
            name => Some(ours(name).map(|()| name.to_owned())?),
        };
        let backdrop = Backdrop::read(backdrop)?;
        ((backdrop.fill == Fill::Picture) == wall.is_some()).then_some(Self { backdrop, wall })
    }
}

#[test]
fn a_look_only_reads_files_of_our_own() {
    let look = Saved::default().line().unwrap();
    assert_eq!(Saved::read(&look), Some(Saved::default()));
    let picture = look.replacen("- {", r#"backdrop-00ff.png {"fill":"Picture","#, 1);
    assert!(Saved::read(&picture).is_some());
    assert_eq!(Saved::read(&picture.replace("00ff", "../../00ff")), None);
    // A picture that has none, and too much space.
    assert_eq!(
        Saved::read(&picture.replace("backdrop-00ff.png", "-")),
        None
    );
    assert_eq!(Saved::read(&look.replace("8.0", "800.0")), None);
}
