//! IPA ゴシックの TTF から、16×16 の日本語字形を作る。
//!
//! C++ の本は FreeType で字形を取り出す。Rust では `no_std` の `ttf-parser` で
//! 輪郭を読み、自前で走査線を塗る。FreeType は C のライブラリで、このカーネルの
//! リンク先には置いていない。

use alloc::vec::Vec;
use common::{PixelColor, PixelWriter};
use ttf_parser::{Face, OutlineBuilder};

const SIZE: usize = 16;
const MAX_POINTS: usize = 768;
const MAX_CONTOURS: usize = 48;
const CURVE_STEPS: usize = 6;

static mut FONT: Option<Vec<u8>> = None;

/// FAT の初期化のあとで、`/resource/nihongo.ttf` を読む。
pub fn init() {
    if let Some(data) = crate::fat::read_file("/resource/nihongo.ttf") {
        unsafe {
            FONT = Some(data);
        }
    }
}

/// 半角なら 8、全角なら 16。
pub fn char_width(c: char) -> u32 {
    if (c as u32) <= 0x7f {
        8
    } else {
        16
    }
}

/// 1文字を描く。戻り値は進める幅。
pub fn write_char(
    writer: &mut dyn PixelWriter,
    x: u32,
    y: u32,
    c: char,
    fg: PixelColor,
    bg: Option<PixelColor>,
) -> u32 {
    if (c as u32) <= 0x7f {
        crate::font::FONT_UNSCII_16.write_char(writer, x, y, c as u8, fg, bg);
        return 8;
    }
    let mut bits = [[false; SIZE]; SIZE];
    if !rasterize(c, &mut bits) {
        // 字形が無いときは、枠だけ描いて位置を残す。
        let mut row = 0;
        while row < SIZE {
            bits[row][0] = true;
            bits[row][SIZE - 1] = true;
            row += 1;
        }
        let mut col = 0;
        while col < SIZE {
            bits[0][col] = true;
            bits[SIZE - 1][col] = true;
            col += 1;
        }
    }
    let mut row = 0;
    while row < SIZE {
        let mut col = 0;
        while col < SIZE {
            if bits[row][col] {
                writer.write_pixel(x + col as u32, y + row as u32, fg);
            } else if let Some(bg) = bg {
                writer.write_pixel(x + col as u32, y + row as u32, bg);
            }
            col += 1;
        }
        row += 1;
    }
    16
}

/// UTF-8 の文字列を描き、進んだ幅を返す。
pub fn write_str(
    writer: &mut dyn PixelWriter,
    x: u32,
    y: u32,
    text: &str,
    fg: PixelColor,
    bg: Option<PixelColor>,
) -> u32 {
    let mut cursor = x;
    for c in text.chars() {
        let width = write_char(writer, cursor, y, c, fg, bg);
        cursor = cursor.saturating_add(width);
    }
    cursor.saturating_sub(x)
}

fn rasterize(c: char, bits: &mut [[bool; SIZE]; SIZE]) -> bool {
    let data = unsafe { (*core::ptr::addr_of!(FONT)).as_ref() };
    let Some(data) = data else {
        return false;
    };
    let Ok(face) = Face::parse(data, 0) else {
        return false;
    };
    let Some(glyph) = face.glyph_index(c) else {
        return false;
    };
    let mut outline = Outline::new();
    if face.outline_glyph(glyph, &mut outline).is_none() {
        return false;
    }
    let units = face.units_per_em() as f32;
    if units <= 0.0 {
        return false;
    }
    let scale = SIZE as f32 / units;
    // 本と同じく、ベースラインは (高さ + ディセンダ) から求める。
    let baseline = (face.height() as f32 + face.descender() as f32) * scale;
    outline.fill(scale, baseline, bits);
    true
}

struct Outline {
    xs: [f32; MAX_POINTS],
    ys: [f32; MAX_POINTS],
    len: usize,
    ends: [usize; MAX_CONTOURS],
    contours: usize,
    start: usize,
}

impl Outline {
    fn new() -> Self {
        Self {
            xs: [0.0; MAX_POINTS],
            ys: [0.0; MAX_POINTS],
            len: 0,
            ends: [0; MAX_CONTOURS],
            contours: 0,
            start: 0,
        }
    }

    fn push(&mut self, x: f32, y: f32) {
        if self.len < MAX_POINTS {
            self.xs[self.len] = x;
            self.ys[self.len] = y;
            self.len += 1;
        }
    }

    fn fill(&self, scale: f32, baseline: f32, bits: &mut [[bool; SIZE]; SIZE]) {
        let mut row = 0;
        while row < SIZE {
            // 画素の中心で、輪郭との交わりを数える。
            let y = baseline - (row as f32 + 0.5);
            let mut xs = [0.0f32; 64];
            let mut dirs = [0i8; 64];
            let mut hits = 0usize;
            let mut contour = 0usize;
            let mut begin = 0usize;
            while contour < self.contours {
                let end = self.ends[contour];
                if end > begin + 1 {
                    let mut i = begin;
                    while i < end {
                        let j = if i + 1 < end { i + 1 } else { begin };
                        let y0 = self.ys[i] * scale;
                        let y1 = self.ys[j] * scale;
                        if (y0 <= y && y1 > y) || (y1 <= y && y0 > y) {
                            let t = (y - y0) / (y1 - y0);
                            let x = (self.xs[i] + (self.xs[j] - self.xs[i]) * t) * scale;
                            if hits < xs.len() {
                                xs[hits] = x;
                                dirs[hits] = if y1 > y0 { 1 } else { -1 };
                                hits += 1;
                            }
                        }
                        i += 1;
                    }
                }
                begin = end;
                contour += 1;
            }
            // 交点を左から並べ、非零ワインディングで塗る。
            let mut a = 0;
            while a < hits {
                let mut b = a + 1;
                while b < hits {
                    if xs[b] < xs[a] {
                        let tx = xs[a];
                        xs[a] = xs[b];
                        xs[b] = tx;
                        let td = dirs[a];
                        dirs[a] = dirs[b];
                        dirs[b] = td;
                    }
                    b += 1;
                }
                a += 1;
            }
            let mut wind = 0i32;
            let mut h = 0usize;
            let mut col = 0usize;
            while col < SIZE {
                let x = col as f32 + 0.5;
                while h < hits && xs[h] <= x {
                    wind += dirs[h] as i32;
                    h += 1;
                }
                bits[row][col] = wind != 0;
                col += 1;
            }
            row += 1;
        }
    }
}

impl OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        if self.contours < MAX_CONTOURS {
            self.start = self.len;
            self.push(x, y);
        }
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.push(x, y);
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (x0, y0) = self.last();
        let mut step = 1;
        while step <= CURVE_STEPS {
            let t = step as f32 / CURVE_STEPS as f32;
            let u = 1.0 - t;
            let px = u * u * x0 + 2.0 * u * t * x1 + t * t * x;
            let py = u * u * y0 + 2.0 * u * t * y1 + t * t * y;
            self.push(px, py);
            step += 1;
        }
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (x0, y0) = self.last();
        let mut step = 1;
        while step <= CURVE_STEPS {
            let t = step as f32 / CURVE_STEPS as f32;
            let u = 1.0 - t;
            let px = u * u * u * x0 + 3.0 * u * u * t * x1 + 3.0 * u * t * t * x2 + t * t * t * x;
            let py = u * u * u * y0 + 3.0 * u * u * t * y1 + 3.0 * u * t * t * y2 + t * t * t * y;
            self.push(px, py);
            step += 1;
        }
    }

    fn close(&mut self) {
        if self.contours < MAX_CONTOURS && self.len > self.start {
            self.ends[self.contours] = self.len;
            self.contours += 1;
        }
    }
}

impl Outline {
    fn last(&self) -> (f32, f32) {
        if self.len == 0 {
            (0.0, 0.0)
        } else {
            (self.xs[self.len - 1], self.ys[self.len - 1])
        }
    }
}
