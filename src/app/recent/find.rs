//! A search through the captures from before, in their names and in the words
//! inside. Text recognition only runs while someone looks for something.
use super::*;
use crate::typed::Typed;

/// A search that found nothing to read by then waits for macOS.
#[cfg(target_os = "macos")]
const SLOW: Duration = Duration::from_secs(4);

/// A search through the names and the words inside. What it read goes away
/// together with it.
#[derive(Default)]
pub(super) struct Find {
    pub(super) query: Typed,
    /// In lower case, as far as they were read. None if that didn't work.
    words: Vec<(Version, Option<Typed>)>,
    /// It tried those that failed once more.
    again: bool,
    reading: Option<Job<String, Version>>,
    /// When the first one was asked for.
    began: Option<Instant>,
    /// Nothing here can read, and how to change that.
    unable: Option<String>,
}

/// For comparing. A phrase goes on in the next row of a picture.
fn even(text: &str) -> Typed {
    let words: Vec<_> = text.split_whitespace().collect();
    Typed::new(&words.join(" "))
}

impl Find {
    /// macOS prepares its text recognition the first time an app uses it,
    /// which can take most of a minute. Returns the time until that is likely.
    #[cfg(target_os = "macos")]
    pub(super) fn patience(&self) -> Option<Duration> {
        let none = self.words.iter().all(|(_, words)| words.is_none());
        let began = self.began.filter(|_| none && self.reading.is_some())?;
        Some(SLOW.saturating_sub(began.elapsed()))
    }

    /// Tesseract is ready as soon as it is there.
    #[cfg(target_os = "linux")]
    pub(super) const fn patience(&self) -> Option<Duration> {
        None
    }

    fn read(&self, recent: &Recent) -> Option<Option<&Typed>> {
        let mut known = self.words.iter();
        known
            .find(|(version, _)| recent.is(version))
            .map(|(_, words)| words.as_ref())
    }

    /// One that can't be read is still found by its name.
    fn heard(&mut self, version: Version, words: Result<String>) {
        #[cfg(target_os = "linux")]
        if let Err(e) = &words
            && let Some(e) = e.downcast_ref::<crate::linux::reading::Missing>()
        {
            self.unable = Some(e.lines());
        }
        let words = words.inspect_err(|e| note!("A capture can't be read: {e:#}"));
        let words = words.ok().map(|w| even(&w));
        self.words.push((version, words));
    }

    /// The one to read next.
    fn next<'a>(&mut self, all: &'a [Recent]) -> Option<&'a Recent> {
        if self.unable.is_some() {
            return None;
        }
        let left = |find: &Self| all.iter().find(|r| find.read(r).is_none());
        // macOS may have been busy with getting ready, so those that failed
        // get a second chance.
        if left(self).is_none() && !std::mem::replace(&mut self.again, true) {
            self.words.retain(|(_, words)| words.is_some());
        }
        left(self)
    }

    pub(super) fn fits(&self, recent: &Recent) -> bool {
        let query = &self.query;
        let inside = self.read(recent).flatten();
        Typed::new(&recent.kept.title).contains(query)
            || inside.is_some_and(|words| words.contains(query))
    }

    /// Said while there is nothing to show.
    pub(super) fn news(&self, all: usize) -> String {
        let read = self.words.len();
        if self.patience() == Some(Duration::ZERO) {
            return "Getting ready to read your pictures. The first time can take a minute.".into();
        }
        if self.reading.is_some() {
            return format!(
                "Looking inside the pictures… {} of {all}",
                (read + 1).min(all)
            );
        }
        let query = &self.query;
        if let Some(unable) = &self.unable {
            return format!("No name with “{query}”\n{unable}");
        }
        let failed = self.words.iter().filter(|(_, w)| w.is_none()).count();
        match failed {
            0 => format!("Nothing with “{query}”"),
            _ if failed == read => {
                format!("No name with “{query}”. The pictures can’t be read right now.")
            }
            n => format!("Nothing with “{query}”. {n} of {read} pictures couldn’t be read."),
        }
    }
}

impl App {
    pub(super) fn look_for(&mut self, query: &str) {
        if let Some(find) = self.reel.as_mut().and_then(|s| s.find.as_mut()) {
            find.query = even(query);
            self.pick_found();
        }
    }

    /// Read the words in one capture after another, the newest first, once
    /// someone looks for something.
    pub(super) fn read_words(&mut self) {
        let Some(find) = self.reel.as_mut().and_then(|s| s.find.as_mut()) else {
            return;
        };
        if let Some((result, version)) = jobs::finished_with(&mut find.reading) {
            find.heard(version, result);
        }
        if find.reading.is_none() {
            let next = find.next(&self.past.list);
            find.reading = next.map(|r| {
                let entry = r.kept.entry.clone();
                type Show<'a> = &'a mut dyn FnMut(Frame) -> Result<()>;
                let look = move |work: &Work, show: Show<'_>| match entry {
                    Entry::Image(_) => show(entry.picture(work)?),
                    // Words can come up at any time.
                    Entry::Take(take) => take.look_through(work, show),
                };
                let job = crate::analysis::words(look, self.wake.clone());
                find.began.get_or_insert_with(Instant::now);
                job.with(r.version())
            });
        }
        self.pick_found();
    }

    /// Open the search, or go back to typing.
    pub(super) fn find(&mut self) {
        match &mut self.reel {
            Some(strip) if strip.find.is_none() => strip.find = Some(Find::default()),
            _ => {
                if let Some(bar) = self.film() {
                    bar.seek();
                }
            }
        }
    }

    /// Returns false if nobody was looking for anything.
    pub(super) fn stop_finding(&mut self) -> bool {
        let find = self.reel.as_mut().and_then(|strip| strip.find.take());
        find.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::{super::tests::recent, *};

    /// Pictures that couldn't be read counted as pictures without words, so
    /// a search said that there was nothing.
    #[test]
    fn a_picture_that_failed_is_read_again_and_mentioned() {
        let all = ["Newest", "Oldest"].map(|title| recent(title, Id::Image));
        let mut find = Find {
            query: even("Mention it "),
            ..Find::default()
        };
        let mut asked = vec![];
        while let Some(next) = find.next(&all) {
            asked.push(next.kept.title.clone());
            // The newest one only works the second time, the other one never.
            let works = next.kept.title == "Newest" && asked.len() > 2;
            let words = works.then(|| "Maybe mention\nit".to_owned());
            find.heard(next.version(), words.context("not ready"));
        }
        assert_eq!(asked, ["Newest", "Oldest", "Newest", "Oldest"]);
        assert!(find.fits(&all[0]) && !find.fits(&all[1]));
        assert!(find.news(2).contains("1 of 2 pictures couldn’t be read"));
    }
}
