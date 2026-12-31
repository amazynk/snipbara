//! JPG files, the same on every system. The colors keep their full
//! resolution, because halving it frays red text on a white page. Every row of
//! blocks starts over, so many threads can write at the same time.
//!
//! A JPG knows no transparency, so whatever is see-through turns white.
use super::format::Quality;
use crate::frame::Frame;
use anyhow::{Result, ensure};
use std::{io::Write, thread};

/// Coarseness for brightness and for color, as Annex K of the standard has it.
const LUMA: [u8; 64] = [
    16, 11, 10, 16, 24, 40, 51, 61, 12, 12, 14, 19, 26, 58, 60, 55, 14, 13, 16, 24, 40, 57, 69, 56,
    14, 17, 22, 29, 51, 87, 80, 62, 18, 22, 37, 56, 68, 109, 103, 77, 24, 35, 55, 64, 81, 104, 113,
    92, 49, 64, 78, 87, 103, 121, 120, 101, 72, 92, 95, 98, 112, 100, 103, 99,
];
const CHROMA: [u8; 64] = [
    17, 18, 24, 47, 99, 99, 99, 99, 18, 21, 26, 66, 99, 99, 99, 99, 24, 26, 56, 99, 99, 99, 99, 99,
    47, 66, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99,
    99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99,
];
/// From the slowest change to the fastest.
const ZIGZAG: [u8; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20,
    13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59,
    52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];
/// Zeros up to the end of a block, and sixteen of them with more to come.
const END: u8 = 0;
const SIXTEEN: u8 = 0xf0;

type Block = [[f32; 8]; 8];

/// Eight waves, from none to the fastest.
fn waves() -> Block {
    std::array::from_fn(|u| {
        let scale = if u == 0 { 0.125_f32.sqrt() } else { 0.5 };
        std::array::from_fn(|x| {
            let turn = (2 * x + 1) as f32 * u as f32 * std::f32::consts::PI / 16.;
            scale * turn.cos()
        })
    })
}

fn turned(b: &Block) -> Block {
    std::array::from_fn(|y| std::array::from_fn(|x| b[x][y]))
}

/// Each column as a sum of waves.
fn columns(waves: &Block, b: &Block) -> Block {
    let mut out = [[0.; 8]; 8];
    for (row, wave) in out.iter_mut().zip(waves) {
        for (line, by) in b.iter().zip(wave) {
            for (sum, v) in row.iter_mut().zip(line) {
                *sum += v * by;
            }
        }
    }
    out
}

/// How often each symbol came up, or its code and the length of that.
struct Counts([u32; 256]);

#[derive(Clone, Copy, Default)]
struct Code {
    bits: u16,
    length: u8,
}

struct Table {
    codes: [Code; 256],
    /// How many codes have each length from 1 to 16.
    lengths: [u8; 16],
    symbols: Vec<u8>,
}

impl Counts {
    /// Everything that can come up gets a code, even if this sample of the
    /// picture doesn't have it.
    fn new(symbols: impl Iterator<Item = u8>) -> Self {
        let mut counts = [0; 256];
        symbols.for_each(|s| counts[usize::from(s)] = 1);
        Self(counts)
    }

    /// The shortest codes for these counts, none longer than 16. Annex K.2.
    fn table(&self) -> Table {
        const LAST: usize = 256;
        let mut counts = [0; LAST + 1];
        counts[..LAST].copy_from_slice(&self.0);
        // A code of nothing but ones is not allowed. This takes that place.
        counts[LAST] = 1;
        let mut length = [0_usize; LAST + 1];
        // Symbols in one branch, by their next neighbor.
        let mut next = [None; LAST + 1];
        loop {
            let least = |counts: &[u32; LAST + 1], but: Option<usize>| {
                let open = (0..=LAST).filter(|i| counts[*i] > 0 && Some(*i) != but);
                open.min_by_key(|i| (counts[*i], LAST - i))
            };
            let Some(a) = least(&counts, None) else { break };
            let Some(b) = least(&counts, Some(a)) else {
                break;
            };
            counts[a] += counts[b];
            counts[b] = 0;
            let mut end = a;
            length[a] += 1;
            while let Some(more) = next[end] {
                end = more;
                length[end] += 1;
            }
            next[end] = Some(b);
            let mut at = Some(b);
            while let Some(i) = at {
                length[i] += 1;
                at = next[i];
            }
        }
        let mut lengths = [0_usize; LAST + 2];
        length
            .iter()
            .filter(|l| **l > 0)
            .for_each(|l| lengths[*l] += 1);
        // Move what is too long to a shorter branch.
        for i in (17..lengths.len()).rev() {
            while lengths[i] > 0 {
                let from = (1..i - 1).rev().find(|j| lengths[*j] > 0).unwrap_or(1);
                lengths[i] -= 2;
                lengths[i - 1] += 1;
                lengths[from + 1] += 2;
                lengths[from] -= 1;
            }
        }
        // The one that nobody uses is among the longest.
        if let Some(longest) = lengths.iter().rposition(|n| *n > 0) {
            lengths[longest] -= 1;
        }
        let mut symbols: Vec<u8> = (0..=255).filter(|s| length[usize::from(*s)] > 0).collect();
        symbols.sort_by_key(|s| length[usize::from(*s)]);
        let mut codes = [Code::default(); 256];
        let mut bits = 0_u16;
        let mut left = symbols.iter();
        for (long, count) in (1..=16).zip(&lengths[1..=16]) {
            for symbol in left.by_ref().take(*count) {
                codes[usize::from(*symbol)] = Code { bits, length: long };
                bits += 1;
            }
            bits <<= 1;
        }
        Table {
            codes,
            lengths: std::array::from_fn(|i| lengths[i + 1] as u8),
            symbols,
        }
    }
}

/// What a row of blocks turns into: symbols that get a code, each with a few
/// bits that say which value it is. `color` tells the two kinds of tables
/// apart.
trait Sink {
    fn first(&mut self, color: bool, symbol: u8, bits: u16);
    fn other(&mut self, color: bool, symbol: u8, bits: u16);
}

struct Tables<T> {
    first: [T; 2],
    other: [T; 2],
}

impl Sink for Tables<Counts> {
    fn first(&mut self, color: bool, symbol: u8, _: u16) {
        self.first[usize::from(color)].0[usize::from(symbol)] += 1;
    }
    fn other(&mut self, color: bool, symbol: u8, _: u16) {
        self.other[usize::from(color)].0[usize::from(symbol)] += 1;
    }
}

struct Bits<'a> {
    tables: &'a Tables<Table>,
    out: Vec<u8>,
    waiting: u64,
    count: u32,
}

impl Bits<'_> {
    fn put(&mut self, code: Code, symbol: u8, bits: u16) {
        // The low half of a symbol is how many bits follow it.
        let more = u32::from(symbol & 15);
        self.waiting = self.waiting << code.length | u64::from(code.bits);
        self.waiting = self.waiting << more | u64::from(bits);
        self.count += u32::from(code.length) + more;
        while self.count >= 8 {
            self.count -= 8;
            let byte = (self.waiting >> self.count) as u8;
            self.out.push(byte);
            // Otherwise it would start a marker.
            if byte == 0xff {
                self.out.push(0);
            }
        }
    }

    /// Fill the last byte with ones.
    fn end_row(&mut self) {
        let rest = (8 - self.count % 8) % 8;
        let code = Code {
            bits: (1 << rest) - 1,
            length: rest as u8,
        };
        self.put(code, 0, 0);
    }
}

impl Sink for Bits<'_> {
    fn first(&mut self, color: bool, symbol: u8, bits: u16) {
        self.put(
            self.tables.first[usize::from(color)].codes[usize::from(symbol)],
            symbol,
            bits,
        );
    }
    fn other(&mut self, color: bool, symbol: u8, bits: u16) {
        self.put(
            self.tables.other[usize::from(color)].codes[usize::from(symbol)],
            symbol,
            bits,
        );
    }
}

/// How many bits a value takes, and those bits. Negative ones count from the
/// other end.
fn split(v: i32) -> (u8, u16) {
    let size = 32 - v.unsigned_abs().leading_zeros();
    let bits = if v < 0 { v + (1 << size) - 1 } else { v };
    (size as u8, bits as u16)
}

struct Encoder<'a> {
    frame: &'a Frame,
    waves: Block,
    /// Steps for brightness and color.
    steps: [[u8; 64]; 2],
}

impl Encoder<'_> {
    fn rows(&self) -> u32 {
        self.frame.h.div_ceil(8)
    }

    /// Brightness and both colors of eight by eight pixels, around zero. Past
    /// the edges the last pixels go on.
    fn blocks(&self, column: u32, row: u32) -> [Block; 3] {
        let (w, h) = (self.frame.w, self.frame.h);
        let mut out = [[[0.; 8]; 8]; 3];
        let pixels = self.frame.bgra().as_chunks::<4>().0;
        for y in 0..8 {
            let line = (row * 8 + y).min(h - 1) as usize * w as usize;
            for x in 0..8 {
                let px = pixels[line + (column * 8 + x).min(w - 1) as usize];
                let mut color = [px[0], px[1], px[2]];
                if self.frame.translucent {
                    // The colors are premultiplied, so what is missing is white.
                    color = color.map(|c| c.saturating_add(255 - px[3]));
                }
                let [b, g, r] = color.map(f32::from);
                let (x, y) = (x as usize, y as usize);
                out[0][y][x] = 0.299 * r + 0.587 * g + 0.114 * b - 128.;
                out[1][y][x] = 0.5 * b - 0.168_736 * r - 0.331_264 * g;
                out[2][y][x] = 0.5 * r - 0.418_688 * g - 0.081_312 * b;
            }
        }
        out
    }

    fn row(&self, row: u32, sink: &mut impl Sink) {
        let mut before = [0; 3];
        for column in 0..self.frame.w.div_ceil(8) {
            let blocks = self.blocks(column, row);
            for (i, block) in blocks.iter().enumerate() {
                let color = i > 0;
                let across = columns(&self.waves, &turned(&columns(&self.waves, block)));
                let steps = &self.steps[usize::from(color)];
                // Turned around by now, so rows are columns.
                let value = |at: usize| {
                    let at = usize::from(ZIGZAG[at]);
                    (across[at % 8][at / 8] / f32::from(steps[at])).round_ties_even() as i32
                };
                let start = value(0);
                let (size, bits) = split(start - before[i]);
                before[i] = start;
                sink.first(color, size, bits);
                let mut zeros = 0;
                for at in 1..64 {
                    let v = value(at);
                    if v == 0 {
                        zeros += 1;
                        continue;
                    }
                    while zeros > 15 {
                        sink.other(color, SIXTEEN, 0);
                        zeros -= 16;
                    }
                    let (size, bits) = split(v);
                    sink.other(color, zeros << 4 | size, bits);
                    zeros = 0;
                }
                if zeros > 0 {
                    sink.other(color, END, 0);
                }
            }
        }
    }

    /// Codes that suit this picture, from every eighth row of it.
    fn tables(&self) -> Tables<Table> {
        let first = || Counts::new(0..=11);
        let other = || {
            let values = (0..16_u8).flat_map(|zeros| (1..=10).map(move |size| zeros << 4 | size));
            Counts::new(values.chain([END, SIXTEEN]))
        };
        let mut counts = Tables {
            first: [first(), first()],
            other: [other(), other()],
        };
        let step = if self.rows() < 32 { 1 } else { 8 };
        for row in (0..self.rows()).step_by(step) {
            self.row(row, &mut counts);
        }
        Tables {
            first: counts.first.map(|c| c.table()),
            other: counts.other.map(|c| c.table()),
        }
    }

    /// These rows, with a marker behind each except the last one of all.
    fn part(&self, tables: &Tables<Table>, rows: std::ops::Range<u32>) -> Vec<u8> {
        let mut bits = Bits {
            tables,
            out: vec![],
            waiting: 0,
            count: 0,
        };
        for row in rows {
            self.row(row, &mut bits);
            bits.end_row();
            if row + 1 < self.rows() {
                bits.out.extend([0xff, 0xd0 + (row % 8) as u8]);
            }
        }
        bits.out
    }
}

/// A marker, how long its part is, and that part.
fn part(out: &mut Vec<u8>, marker: u8, data: &[u8]) {
    out.extend([0xff, marker]);
    out.extend((data.len() as u16 + 2).to_be_bytes());
    out.extend(data);
}

fn coarseness(quality: Quality) -> [[u8; 64]; 2] {
    let quality = u32::from(quality.percent());
    let scale = if quality < 50 {
        5000 / quality
    } else {
        200 - 2 * quality
    };
    let step = |v: u8| ((u32::from(v) * scale + 50) / 100).clamp(1, 255) as u8;
    [LUMA, CHROMA].map(|table| table.map(step))
}

pub fn write(frame: &Frame, quality: Quality, mut out: impl Write) -> Result<()> {
    let (w, h) = (frame.w, frame.h);
    ensure!(
        w.max(h) <= 65_535,
        "This picture is too long for a JPG. Save it as a PNG."
    );
    let encoder = Encoder {
        frame,
        waves: waves(),
        steps: coarseness(quality),
    };
    let tables = encoder.tables();

    let mut head = vec![0xff, 0xd8];
    part(&mut head, 0xe0, b"JFIF\0\x01\x01\0\0\x01\0\x01\0\0");
    for (id, steps) in (0..).zip(&encoder.steps) {
        let data: Vec<u8> = [id]
            .into_iter()
            .chain(ZIGZAG.iter().map(|i| steps[usize::from(*i)]))
            .collect();
        part(&mut head, 0xdb, &data);
    }
    let [w1, w2] = (w as u16).to_be_bytes();
    let [h1, h2] = (h as u16).to_be_bytes();
    // Three parts at full resolution. The last two share their tables.
    part(
        &mut head,
        0xc0,
        &[8, h1, h2, w1, w2, 3, 1, 0x11, 0, 2, 0x11, 1, 3, 0x11, 1],
    );
    for (class, pair) in [(0, &tables.first), (0x10, &tables.other)] {
        for (id, table) in (0..).zip(pair) {
            let mut data = vec![class | id];
            data.extend(table.lengths);
            data.extend(&table.symbols);
            part(&mut head, 0xc4, &data);
        }
    }
    // Start over after each row of blocks.
    part(&mut head, 0xdd, &(w.div_ceil(8) as u16).to_be_bytes());
    part(&mut head, 0xda, &[3, 1, 0, 2, 0x11, 3, 0x11, 0, 63, 0]);
    out.write_all(&head)?;

    let rows = encoder.rows();
    let workers = thread::available_parallelism().map_or(1, |n| n.get().min(8)) as u32;
    let each = rows.div_ceil(workers);
    let (encoder, tables) = (&encoder, &tables);
    let parts: Vec<Vec<u8>> = thread::scope(|scope| {
        let work: Vec<_> = (0..rows)
            .step_by(each as usize)
            .map(|from| scope.spawn(move || encoder.part(tables, from..(from + each).min(rows))))
            .collect();
        work.into_iter()
            .map(|w| w.join().unwrap_or_else(|e| std::panic::resume_unwind(e)))
            .collect()
    });
    for bytes in &parts {
        out.write_all(bytes)?;
    }
    out.write_all(&[0xff, 0xd9])?;
    out.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// No code is the beginning of another one, and nothing is too long, even
    /// where a few symbols make up nearly everything.
    #[test]
    fn codes_can_be_told_apart() {
        let mut counts = Counts::new(0..=161);
        let mut last = (1, 1);
        for count in &mut counts.0[..40] {
            *count = last.0;
            last = (last.1, last.0.saturating_add(last.1).min(1 << 22));
        }
        let table = counts.table();
        assert_eq!(table.symbols.len(), 162);
        let codes: Vec<_> = table.codes.iter().filter(|c| c.length > 0).collect();
        assert_eq!(codes.len(), 162);
        for (i, a) in codes.iter().enumerate() {
            assert!(a.length <= 16 && a.bits != ((1_u32 << a.length) - 1) as u16);
            for b in codes.iter().skip(i + 1) {
                let short = a.length.min(b.length);
                assert_ne!(a.bits >> (a.length - short), b.bits >> (b.length - short));
            }
        }
    }

    /// macOS reads back nearly the same picture, for sizes that don't end with
    /// a block and with see-through corners turned white.
    #[cfg(target_os = "macos")]
    #[test]
    fn another_program_reads_the_same_picture() {
        use objc2_app_kit::NSBitmapImageRep;
        use objc2_foundation::NSData;
        let (w, h) = (203_u32, 141_u32);
        let mut data = Vec::new();
        for y in 0..h {
            for x in 0..w {
                // Soft colors with sharp black lines in them.
                let line = x % 23 == 0 || y % 17 == 0;
                let soft = [x + 20, y + 60, 255 - x].map(|v| if line { 0 } else { v as u8 });
                data.extend([soft[0], soft[1], soft[2], 255]);
            }
        }
        data[..4].copy_from_slice(&[0, 0, 0, 0]);
        let frame = Frame::from_bgra(w, h, data).unwrap().with_alpha();
        let mut sizes = vec![];
        for (percent, most) in [(95, 3.), (60, 9.)] {
            let mut file = vec![];
            write(&frame, Quality::new(percent), &mut file).unwrap();
            sizes.push(file.len());
            let rep = NSBitmapImageRep::imageRepWithData(&NSData::with_bytes(&file)).unwrap();
            let read = crate::pointer::draw(&rep).unwrap();
            assert_eq!((read.w, read.h), (w, h));
            let pairs = frame.bgra().as_chunks::<4>().0.iter();
            let mut off = 0.;
            for (px, there) in pairs.zip(read.bgra().as_chunks::<4>().0) {
                let here = [px[0], px[1], px[2]].map(|c| c.saturating_add(255 - px[3]));
                let pairs = here.iter().zip(there);
                off += pairs.map(|(a, b)| f32::from(a.abs_diff(*b))).sum::<f32>();
            }
            let off = off / (w * h * 3) as f32;
            assert!(off < most, "{off} levels off at {percent} %");
        }
        assert!(sizes[1] < sizes[0] * 2 / 3);
    }
}
