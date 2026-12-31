//! Tesseract's own interface for C. It has been the same since version 4.
use super::{
    Missing, Row,
    paper::{EDGE, Paper, TIMES, paper},
};
use crate::{
    capture::{Area, Frame},
    jobs::Work,
};
use anyhow::{Context, Result, anyhow, ensure};
use std::{
    ffi::{CStr, CString, c_char, c_int, c_void},
    ptr,
    sync::OnceLock,
    thread,
};

/// It finds text wherever it is, in no order. A screen isn't a page.
const SPARSE: c_int = 11;
const LINE: c_int = 2;
const WORD: c_int = 3;
/// Icons and pictures look like some letter too, but not surely.
const SURE: f32 = 30.;
/// Signs without any letter, such as a frame that looks like a bracket.
const SURER: f32 = 60.;
/// More lines than one thread should read, in pixels.
const PART: u32 = 240;
/// Parts share this much, so a line on the edge is whole in one of them.
const SHARED: u32 = 48;

type Api = *mut c_void;

macro_rules! library {
    ($($name:ident = $symbol:literal: fn($($part:ty),*) $(-> $out:ty)?;)*) => {
        struct Library {
            /// Part of OpenMP, which it may have been built with.
            alone: Option<unsafe extern "C" fn(c_int)>,
            $($name: unsafe extern "C" fn($($part),*) $(-> $out)?,)*
        }

        impl Library {
            fn load() -> Option<Self> {
                let handle = handle()?;
                // SAFETY: these are the names and types in `capi.h`.
                Some(unsafe {
                    Self {
                        alone: symbol(handle, c"omp_set_max_active_levels").map(|f| {
                            std::mem::transmute::<ptr::NonNull<c_void>, unsafe extern "C" fn(c_int)>(f)
                        }),
                        $($name: std::mem::transmute::<
                            ptr::NonNull<c_void>,
                            unsafe extern "C" fn($($part),*) $(-> $out)?,
                        >(symbol(handle, $symbol)?),)*
                    }
                })
            }
        }
    };
}

library! {
    create = c"TessBaseAPICreate": fn() -> Api;
    delete = c"TessBaseAPIDelete": fn(Api);
    begin = c"TessBaseAPIInit3": fn(Api, *const c_char, *const c_char) -> c_int;
    end = c"TessBaseAPIEnd": fn(Api);
    languages = c"TessBaseAPIGetAvailableLanguagesAsVector": fn(Api) -> *mut *mut c_char;
    set = c"TessBaseAPISetVariable": fn(Api, *const c_char, *const c_char) -> c_int;
    mode = c"TessBaseAPISetPageSegMode": fn(Api, c_int);
    image = c"TessBaseAPISetImage": fn(Api, *const u8, c_int, c_int, c_int, c_int);
    density = c"TessBaseAPISetSourceResolution": fn(Api, c_int);
    recognize = c"TessBaseAPIRecognize": fn(Api, *mut c_void) -> c_int;
    results = c"TessBaseAPIGetIterator": fn(Api) -> *mut c_void;
    next = c"TessResultIteratorNext": fn(*mut c_void, c_int) -> c_int;
    text = c"TessResultIteratorGetUTF8Text": fn(*const c_void, c_int) -> *mut c_char;
    sure = c"TessResultIteratorConfidence": fn(*const c_void, c_int) -> f32;
    starts = c"TessPageIteratorIsAtBeginningOf": fn(*const c_void, c_int) -> c_int;
    bounds = c"TessPageIteratorBoundingBox":
        fn(*const c_void, c_int, *mut c_int, *mut c_int, *mut c_int, *mut c_int) -> c_int;
    drop_results = c"TessResultIteratorDelete": fn(*mut c_void);
    drop_text = c"TessDeleteText": fn(*const c_char);
    drop_texts = c"TessDeleteTextArray": fn(*mut *mut c_char);
    monitor = c"TessMonitorCreate": fn() -> *mut c_void;
    asks = c"TessMonitorSetCancelFunc":
        fn(*mut c_void, extern "C" fn(*mut c_void, c_int) -> bool);
    asked = c"TessMonitorSetCancelThis": fn(*mut c_void, *mut c_void);
    drop_monitor = c"TessMonitorDelete": fn(*mut c_void);
}

unsafe fn symbol(handle: ptr::NonNull<c_void>, name: &CStr) -> Option<ptr::NonNull<c_void>> {
    // SAFETY: the handle is never closed.
    ptr::NonNull::new(unsafe { libc::dlsym(handle.as_ptr(), name.as_ptr()) })
}

fn handle() -> Option<ptr::NonNull<c_void>> {
    // Some systems have the whole version in the name.
    let newer = (0..=9).rev().map(|n| format!("libtesseract.so.5.{n}"));
    let names = ["libtesseract.so.5".to_owned()].into_iter().chain(newer);
    let older = ["libtesseract.so.4".to_owned(), "libtesseract.so".to_owned()];
    names.chain(older).find_map(|name| {
        let name = CString::new(name).ok()?;
        // SAFETY: it only sets itself up when it is loaded.
        ptr::NonNull::new(unsafe { libc::dlopen(name.as_ptr(), libc::RTLD_NOW) })
    })
}

fn library() -> Option<&'static Library> {
    static LIBRARY: OnceLock<Library> = OnceLock::new();
    // Someone can install it while Snipbara runs.
    LIBRARY.get().or_else(|| {
        let library = Library::load()?;
        Some(LIBRARY.get_or_init(|| library))
    })
}

/// If this system can read at all.
pub fn there() -> bool {
    library().is_some_and(|library| language(library).is_ok())
}

struct Reader {
    library: &'static Library,
    api: Api,
}

impl Drop for Reader {
    fn drop(&mut self) {
        // SAFETY: nobody else has it.
        unsafe {
            (self.library.end)(self.api);
            (self.library.delete)(self.api);
        }
    }
}

impl Reader {
    fn new(library: &'static Library, language: &CStr) -> Option<Self> {
        // SAFETY: every string outlives its call.
        unsafe {
            let api = (library.create)();
            if api.is_null() {
                return None;
            }
            let reader = Self { library, api };
            reader.set(c"debug_file", c"/dev/null");
            ((library.begin)(api, ptr::null(), language.as_ptr()) == 0).then_some(reader)
        }
    }

    fn set(&self, name: &CStr, value: &CStr) {
        // SAFETY: it copies both. A version without that setting says no.
        unsafe { (self.library.set)(self.api, name.as_ptr(), value.as_ptr()) };
    }

    fn languages(&self) -> Vec<String> {
        let mut all = vec![];
        // SAFETY: a list that ends with nothing, and it is ours.
        unsafe {
            let list = (self.library.languages)(self.api);
            let mut at = list;
            while !at.is_null() && !(*at).is_null() {
                all.push(CStr::from_ptr(*at).to_string_lossy().into_owned());
                at = at.add(1);
            }
            if !list.is_null() {
                (self.library.drop_texts)(list);
            }
        }
        all
    }

    /// The lines on this paper, with places on it.
    fn rows(&self, paper: &Paper, work: &Work) -> Result<Vec<Row>> {
        extern "C" fn stop(work: *mut c_void, _: c_int) -> bool {
            // SAFETY: `work` outlives the call that asks.
            !unsafe { &*work.cast::<Work>() }.wanted()
        }
        let l = self.library;
        let (w, h) = (paper.w as c_int, paper.h as c_int);
        let mut rows: Vec<Row> = vec![];
        // SAFETY: it copies the picture, and what it returns ends here.
        unsafe {
            (l.mode)(self.api, SPARSE);
            (l.image)(self.api, paper.gray.as_ptr(), w, h, 1, w);
            (l.density)(self.api, 96 * TIMES as c_int);
            let monitor = (l.monitor)();
            (l.asks)(monitor, stop);
            (l.asked)(monitor, ptr::from_ref(work).cast_mut().cast());
            let failed = (l.recognize)(self.api, monitor) != 0;
            (l.drop_monitor)(monitor);
            work.check()?;
            ensure!(!failed, "The text can’t be read");
            let results = (l.results)(self.api);
            // Nothing there.
            if results.is_null() {
                return Ok(rows);
            }
            let mut fresh = true;
            loop {
                fresh |= (l.starts)(results, LINE) != 0;
                let text = (l.text)(results, WORD);
                if !text.is_null() {
                    let word = CStr::from_ptr(text).to_string_lossy().trim().to_owned();
                    (l.drop_text)(text);
                    let [mut x, mut y, mut right, mut bottom] = [0; 4];
                    let there =
                        (l.bounds)(results, WORD, &mut x, &mut y, &mut right, &mut bottom) != 0;
                    let sure = (l.sure)(results, WORD);
                    if there && says(&word, sure) {
                        let area = Area {
                            x: x.max(0) as u32,
                            y: y.max(0) as u32,
                            w: (right - x).max(1) as u32,
                            h: (bottom - y).max(1) as u32,
                        };
                        match rows.last_mut() {
                            Some(row) if !fresh => row.push(&word, area),
                            _ => rows.push(Row::new(&word, area)),
                        }
                        fresh = false;
                    }
                }
                if (l.next)(results, WORD) == 0 {
                    break;
                }
            }
            (l.drop_results)(results);
        }
        Ok(rows)
    }
}

fn says(word: &str, sure: f32) -> bool {
    let letters = word.chars().any(char::is_alphanumeric);
    !word.is_empty() && sure >= if letters { SURE } else { SURER }
}

impl Row {
    fn new(word: &str, area: Area) -> Self {
        Self {
            text: word.into(),
            area,
            words: vec![(0..word.len(), area)],
        }
    }

    fn push(&mut self, word: &str, area: Area) {
        self.text.push(' ');
        let start = self.text.len();
        self.text.push_str(word);
        self.words.push((start..self.text.len(), area));
        let (x, y) = (self.area.x.min(area.x), self.area.y.min(area.y));
        let right = (self.area.x + self.area.w).max(area.x + area.w);
        let bottom = (self.area.y + self.area.h).max(area.y + area.h);
        self.area = Area {
            x,
            y,
            w: right - x,
            h: bottom - y,
        };
    }
}

/// What the text on this system is likely written in: English, and the
/// language of whoever uses it, as far as Tesseract has learned them.
fn language(library: &'static Library) -> Result<&'static CStr> {
    static LANGUAGE: OnceLock<CString> = OnceLock::new();
    if let Some(known) = LANGUAGE.get() {
        return Ok(known);
    }
    let own = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .filter_map(|name| std::env::var(name).ok())
        .find(|v| !v.is_empty())
        .and_then(|v| spoken(&v));
    let tries = [Some("eng"), own].into_iter().flatten();
    let there = tries
        .filter_map(|code| Reader::new(library, &CString::new(code).ok()?))
        .map(|reader| reader.languages())
        .next()
        .ok_or(Missing)?;
    let wanted: Vec<_> = [Some("eng"), own]
        .into_iter()
        .flatten()
        .filter(|code| there.iter().any(|known| known == code))
        .collect();
    let all = CString::new(wanted.join("+"))?;
    Ok(LANGUAGE.get_or_init(|| all))
}

/// Tesseract's name for the language of a locale, such as `de_DE.UTF-8`.
fn spoken(locale: &str) -> Option<&'static str> {
    let two = locale.get(..2)?;
    Some(match two {
        "zh" if locale.contains("TW") || locale.contains("HK") => "chi_tra",
        "zh" => "chi_sim",
        "ar" => "ara",
        "az" => "aze",
        "be" => "bel",
        "bg" => "bul",
        "bn" => "ben",
        "ca" => "cat",
        "cs" => "ces",
        "da" => "dan",
        "de" => "deu",
        "el" => "ell",
        "es" => "spa",
        "et" => "est",
        "eu" => "eus",
        "fa" => "fas",
        "fi" => "fin",
        "fr" => "fra",
        "ga" => "gle",
        "gl" => "glg",
        "he" => "heb",
        "hi" => "hin",
        "hr" => "hrv",
        "hu" => "hun",
        "hy" => "hye",
        "id" => "ind",
        "is" => "isl",
        "it" => "ita",
        "ja" => "jpn",
        "ka" => "kat",
        "kk" => "kaz",
        "ko" => "kor",
        "lt" => "lit",
        "lv" => "lav",
        "ms" => "msa",
        "nb" | "nn" | "no" => "nor",
        "nl" => "nld",
        "pl" => "pol",
        "pt" => "por",
        "ro" => "ron",
        "ru" => "rus",
        "sk" => "slk",
        "sl" => "slv",
        "sr" => "srp",
        "sv" => "swe",
        "ta" => "tam",
        "te" => "tel",
        "th" => "tha",
        "tr" => "tur",
        "uk" => "ukr",
        "ur" => "urd",
        "uz" => "uzb",
        "vi" => "vie",
        _ => return None,
    })
}

/// The lines of text in a picture, from top to bottom.
pub fn read(frame: &Frame, work: &Work) -> Result<Vec<Row>> {
    let library = library().ok_or(Missing)?;
    let language = language(library)?;
    let (w, h) = (frame.w, frame.h);
    let (pixels, _) = frame.bgra().as_chunks::<4>();
    // Half of the computer stays free for whoever sits at it.
    let threads = thread::available_parallelism().map_or(1, |n| n.get() as u32 / 2);
    let parts = (h / PART).clamp(1, threads.clamp(1, 6));
    let part = |n: u32| {
        let owns = h * n / parts..h * (n + 1) / parts;
        let from = owns.start.saturating_sub(SHARED);
        let to = (owns.end + SHARED).min(h);
        // SAFETY: only this thread takes its time. Without the second one, each
        // of ours gets four more, and they mostly wait for each other.
        unsafe {
            libc::setpriority(libc::PRIO_PROCESS, 0, 10);
            if let Some(alone) = library.alone {
                alone(0);
            }
        }
        let reader = Reader::new(library, language).context("Tesseract doesn’t start")?;
        reader.set(c"tessedit_do_invert", c"0");
        let paper = paper(pixels, w as usize, from as usize..to as usize);
        work.check()?;
        let mut rows = reader.rows(&paper, work)?;
        for row in &mut rows {
            let areas = row.words.iter_mut().map(|(_, area)| area);
            for area in areas.chain([&mut row.area]) {
                *area = back(*area, from, frame.rect());
            }
        }
        rows.retain(|row| owns.contains(&(row.area.y + row.area.h / 2)));
        Ok(rows)
    };
    thread::scope(|scope| {
        let part = &part;
        let threads: Vec<_> = (0..parts).map(|n| scope.spawn(move || part(n))).collect();
        let mut all = vec![];
        for thread in threads {
            let rows: Result<_> = thread
                .join()
                .map_err(|_| anyhow!("Tesseract stopped unexpectedly"))?;
            all.append(&mut rows?);
        }
        Ok(all)
    })
}

/// From a place on the paper to one in the picture.
fn back(area: Area, from: u32, all: Area) -> Area {
    let (edge, times) = (EDGE as u32, TIMES as u32);
    let x = (area.x.saturating_sub(edge) / times).min(all.w - 1);
    let y = (area.y.saturating_sub(edge) / times + from).min(all.h - 1);
    Area {
        x,
        y,
        w: (area.w.div_ceil(times)).clamp(1, all.w - x),
        h: (area.h.div_ceil(times)).clamp(1, all.h - y),
    }
}
