//! 8×16 のビットマップフォント。各行のビット7が左端、ビット0が右端。

use crate::graphics;
use common::{PixelColor, PixelWriter};

mod unscii16;
mod unscii8;

pub use unscii16::UNSCII_16;
pub use unscii8::UNSCII_8;

pub const FONT_WIDTH: u32 = 8;
pub const FONT_HEIGHT: u32 = 16;

/// 1文字分の字形。幅は 8 ピクセル固定。
#[derive(Clone, Copy)]
pub struct BitmapFont {
    glyphs: &'static [[u8; 16]; 256],
    height: u32,
    /// 8×8 フォントのとき、各行を縦に2回描いて 8×16 に揃える。
    double_height: bool,
}

pub static FONT_UNSCII_16: BitmapFont = BitmapFont {
    glyphs: &UNSCII_16,
    height: FONT_HEIGHT,
    double_height: false,
};

/// 2つ目のフォント。コンソールの行の高さに合わせて、縦に引き伸ばして描く。
pub static FONT_UNSCII_8: BitmapFont = BitmapFont {
    glyphs: &UNSCII_8_PADDED,
    height: FONT_HEIGHT,
    double_height: true,
};

static UNSCII_8_PADDED: [[u8; 16]; 256] = pad_unscii8();

const fn pad_unscii8() -> [[u8; 16]; 256] {
    let mut out = [[0u8; 16]; 256];
    let mut i = 0;
    while i < 256 {
        let mut row = 0;
        while row < 8 {
            out[i][row] = UNSCII_8[i][row];
            row += 1;
        }
        i += 1;
    }
    out
}

impl BitmapFont {
    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn write_char(
        &self,
        writer: &mut dyn PixelWriter,
        x: u32,
        y: u32,
        c: u8,
        fg: PixelColor,
        bg: Option<PixelColor>,
    ) {
        let glyph = &self.glyphs[c as usize];
        if self.double_height {
            let mut row = 0;
            while row < 8 {
                self.write_row(writer, x, y + row * 2, glyph[row as usize], fg, bg);
                self.write_row(writer, x, y + row * 2 + 1, glyph[row as usize], fg, bg);
                row += 1;
            }
        } else {
            let mut row = 0;
            while row < 16 {
                self.write_row(writer, x, y + row, glyph[row as usize], fg, bg);
                row += 1;
            }
        }
    }

    fn write_row(
        &self,
        writer: &mut dyn PixelWriter,
        x: u32,
        y: u32,
        bits: u8,
        fg: PixelColor,
        bg: Option<PixelColor>,
    ) {
        let mut col = 0;
        while col < 8 {
            let on = bits & (0x80 >> col) != 0;
            if on {
                writer.write_pixel(x + col, y, fg);
            } else if let Some(bg) = bg {
                writer.write_pixel(x + col, y, bg);
            }
            col += 1;
        }
    }
}

/// 文字列を左から順に描く。
pub fn write_string(x: u32, y: u32, text: &str, fg: PixelColor, font: &BitmapFont) {
    graphics::with_writer(|writer| {
        let mut cursor = x;
        for byte in text.bytes() {
            font.write_char(writer, cursor, y, byte, fg, None);
            cursor = cursor.saturating_add(FONT_WIDTH);
        }
    });
}
