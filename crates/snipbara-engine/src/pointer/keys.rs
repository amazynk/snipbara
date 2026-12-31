//! Shortcuts that were pressed during a recording, shown as a caption.
use super::Track;
use anyhow::{Context, Result, ensure};
use std::sync::Arc;

/// Longer than any combination on a keyboard.
const LONGEST: usize = 64;

pub(super) struct Press {
    pub from: u64,
    until: u64,
    text: Arc<str>,
}

impl Track {
    pub fn has_keys(&self) -> bool {
        !self.presses.is_empty()
    }

    pub(super) fn press(&mut self, from: u64, label: &[u8]) -> Result<()> {
        let label = std::str::from_utf8(label).context("Invalid key")?;
        ensure!(
            !label.is_empty() && label.len() <= LONGEST && !label.contains(char::is_control),
            "Invalid key"
        );
        let stays = self.fps * 3 / 2;
        let (last, again) = &self.last;
        let mut count = 1;
        // One that comes late must not cost the rest.
        let from = self.presses.last().map_or(from, |p| p.from.max(from));
        if let Some(before) = self.presses.last_mut() {
            // Pressing it again counts up instead of blinking.
            if **last == *label && before.until >= from {
                count = again + 1;
            }
            before.until = before.until.min(from);
        }
        let text = if count > 1 {
            format!("{label}  ×{count}").into()
        } else {
            label.into()
        };
        self.last = (label.into(), count);
        self.presses.push(Press {
            from,
            until: from + stays,
            text,
        });
        Ok(())
    }

    /// The caption at a moment.
    pub(crate) fn caption(&self, tick: u64) -> Option<&str> {
        let next = self.presses.partition_point(|p| p.from <= tick);
        let press = self.presses.get(next.checked_sub(1)?)?;
        (tick < press.until).then_some(&*press.text)
    }

    /// The first tick after this one with another caption.
    pub(crate) fn caption_after(&self, tick: u64) -> u64 {
        let next = self.presses.partition_point(|p| p.from <= tick);
        let end = next
            .checked_sub(1)
            .map(|i| self.presses[i].until)
            .filter(|&end| end > tick);
        let start = self.presses.get(next).map(|p| p.from);
        end.into_iter().chain(start).min().unwrap_or(u64::MAX)
    }
}
