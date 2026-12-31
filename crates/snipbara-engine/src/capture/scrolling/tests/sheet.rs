//! Draw pages and windows without fonts or files.
use std::{ops::Range, sync::LazyLock};

pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        let mut r = Self(seed * 7919 + 13);
        for _ in 0..4 {
            r.next(9);
        }
        r
    }

    pub fn next(&mut self, most: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % most.max(1) as u64) as usize
    }

    /// Some words, as many as fit into this many letters. Like in any
    /// language, the same ones come back again and again.
    pub fn words(&mut self, long: usize) -> String {
        let mut line = String::new();
        loop {
            let mut r = Rng::new(self.next(90) as u64);
            let word = (0..2 + r.next(8)).map(|_| (b'a' + r.next(26) as u8) as char);
            let word: String = word.collect();
            if line.len() + word.len() > long {
                return line.trim_end().into();
            }
            line += &word;
            line.push(' ');
        }
    }
}

/// A number that looks random and is always the same for a place.
pub fn noise(x: usize, y: usize, t: usize) -> usize {
    let mut n = (x as u64) << 40 ^ (y as u64) << 20 ^ t as u64;
    n = (n ^ n >> 31).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    n = (n ^ n >> 27).wrapping_mul(0x94d0_49bb_1331_11eb);
    ((n ^ n >> 31) >> 8) as usize
}

/// Five by seven dots for each character. Digits differ as little as they do
/// anywhere. For letters it is enough that they are different.
static GLYPHS: LazyLock<[[u8; 7]; 128]> = LazyLock::new(|| {
    const DIGITS: [[u8; 7]; 10] = [
        [14, 17, 19, 21, 25, 17, 14],
        [4, 12, 4, 4, 4, 4, 14],
        [14, 17, 1, 2, 4, 8, 31],
        [31, 2, 4, 2, 1, 17, 14],
        [2, 6, 10, 18, 31, 2, 2],
        [31, 16, 30, 1, 1, 17, 14],
        [6, 8, 16, 30, 17, 17, 14],
        [31, 1, 2, 4, 8, 8, 8],
        [14, 17, 17, 14, 17, 17, 14],
        [14, 17, 17, 15, 1, 2, 12],
    ];
    std::array::from_fn(|c| match c as u8 {
        b'0'..=b'9' => DIGITS[c - 48],
        b'a'..=b'z' => std::array::from_fn(|row| match row {
            0 if c % 3 > 0 => 0,
            _ => (noise(c, row, 1) & noise(c, row / 2, 2) & 31) as u8 | 16 >> (c % 2 * 4),
        }),
        b':' | b'.' | b'-' => [0, 4, 0, 0, 0, 4, 0],
        _ => [0; 7],
    })
});

#[derive(Clone)]
pub struct Sheet {
    pub w: usize,
    pub h: usize,
    pub px: Vec<[u8; 4]>,
}

pub fn mix(a: [u8; 4], b: [u8; 4], part: usize, of: usize) -> [u8; 4] {
    let mix = |a: u8, b: u8| (usize::from(a) * (of - part) + usize::from(b) * part) / of;
    std::array::from_fn(|i| mix(a[i], b[i]) as u8)
}

impl Sheet {
    pub fn new(w: usize, h: usize, gray: u8) -> Self {
        Self {
            w,
            h,
            px: vec![[gray, gray, gray, 255]; w * h],
        }
    }

    pub fn row(&self, y: usize) -> &[[u8; 4]] {
        &self.px[y * self.w..][..self.w]
    }

    /// What a view of this height shows. Past the end there is only desk.
    pub fn part(&self, top: usize, height: usize) -> Self {
        let mut out = Self::new(self.w, height, 226);
        let rows = height.min(self.h.saturating_sub(top));
        out.px[..rows * self.w].copy_from_slice(&self.px[top * self.w..][..rows * self.w]);
        out
    }

    pub fn fill(&mut self, x: Range<usize>, y: Range<usize>, [b, g, r]: [u8; 3]) {
        for y in y.start..y.end.min(self.h) {
            self.px[y * self.w + x.start..y * self.w + x.end].fill([b, g, r, 255]);
        }
    }

    /// Letters of `size` pixels for each dot, 6 dots apart.
    pub fn text(&mut self, x: usize, y: usize, size: usize, ink: u8, text: &str) {
        for (i, c) in text.bytes().enumerate() {
            for row in 0..7 * size {
                let dots = GLYPHS[usize::from(c)][row / size];
                for column in 0..5 * size {
                    let (x, y) = (x + i * 6 * size + column, y + row);
                    if dots >> (4 - column / size) & 1 == 1 && x < self.w && y < self.h {
                        self.px[y * self.w + x] = [ink, ink, ink, 255];
                    }
                }
            }
        }
    }

    /// A photo with a few shapes in it.
    pub fn picture(&mut self, x: Range<usize>, y: Range<usize>, r: &mut Rng) {
        let tone = [r.next(200), r.next(200), r.next(200)];
        for (row, y) in y.clone().enumerate() {
            for (column, x) in x.clone().enumerate() {
                let shade = (row + column) / 8 + noise(column / 24, row / 18, tone[0]) % 40;
                self.px[y * self.w + x] = [
                    (tone[0] + shade).min(255) as u8,
                    (tone[1] + shade / 2).min(255) as u8,
                    (tone[2] + shade / 3).min(255) as u8,
                    255,
                ];
            }
        }
    }

    /// What is there of the picture at that place of the page, at one moment.
    /// Some shapes in it move, others come and go.
    pub fn film(&mut self, x: Range<usize>, (y, top): (usize, usize), tall: usize, t: usize) {
        for row in 0..tall {
            let Some(line) = (y + row).checked_sub(top).filter(|&l| l < self.h) else {
                continue;
            };
            for (column, x) in x.clone().enumerate() {
                let near = (column + t * 9) / 40 + (row + t * 4) / 30;
                let v = 40 + near * 23 % 90 + noise(column / 26, row / 22, t / 3) % 90;
                self.px[line * self.w + x] = [v as u8, (v / 2 + 40) as u8, 220 - v as u8, 255];
            }
        }
    }

    /// Part of a page that comes into place, this many steps out of 7 so far.
    pub fn slide(
        &mut self,
        page: &Self,
        part: (Range<usize>, Range<usize>),
        top: usize,
        age: usize,
    ) {
        let (columns, rows) = part;
        for y in rows.start.max(top)..rows.end.min(top + self.h) {
            let from = y.checked_sub((7 - age) * 5).filter(|&y| y >= rows.start);
            for x in columns.clone() {
                let paper = [246, 246, 246, 255];
                let ink = from.map_or(paper, |y| page.px[y * self.w + x]);
                self.px[(y - top) * self.w + x] = mix(paper, ink, age, 7);
            }
        }
    }

    /// A bar over the first lines, with a name and some links.
    pub fn bar(&mut self, height: usize, seed: u64) {
        self.fill(0..self.w, 0..height, [252; 3]);
        self.text(
            24,
            height / 2 - 7,
            2,
            30,
            &Rng::new(seed).words(self.w / 16),
        );
        self.fill(0..self.w, height - 1..height, [222; 3]);
    }

    /// A bar that lets some of the page shine through.
    pub fn glass(&mut self, height: usize) {
        const BLUR: usize = 5;
        let page = self.clone();
        for y in 0..height {
            for x in 0..self.w {
                let near = |i: usize| {
                    let (a, b) = (x + i % 3 * BLUR, y + i / 3 * BLUR);
                    let a = a.saturating_sub(BLUR).min(self.w - 1);
                    usize::from(page.px[b.saturating_sub(BLUR) * self.w + a][0])
                };
                let v = ((0..9).map(near).sum::<usize>() / 9) as u8;
                self.px[y * self.w + x] = mix([v, v, v, 255], [244, 244, 244, 255], 7, 10);
            }
        }
        self.fill(0..self.w, height - 1..height, [200; 3]);
    }
}
