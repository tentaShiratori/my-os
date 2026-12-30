//! ウィンドウ。画面と同じ画素形式の影バッファを持ち、まとめて画面へ写せる。

use crate::font::{self, BitmapFont};
use crate::graphics;
use alloc::vec;
use alloc::vec::Vec;
use common::{PixelColor, PixelWriter, PIXEL_BGR};

/// 24ビットの 0xRRGGBB を、画面用の色に変える。
pub fn rgb(color: u32) -> PixelColor {
    PixelColor::new(
        ((color >> 16) & 0xff) as u8,
        ((color >> 8) & 0xff) as u8,
        (color & 0xff) as u8,
    )
}

/// 1枚のウィンドウ。座標はウィンドウ内の左上を (0, 0) とする。
pub struct Window {
    width: u32,
    height: u32,
    /// 1画素 4 バイト。画面と同じ RGB または BGR の並び。
    shadow: Vec<u8>,
    format: u32,
    transparent: Option<PixelColor>,
}

impl Window {
    pub fn new(width: u32, height: u32, format: u32) -> Self {
        let bytes = (width as usize) * (height as usize) * 4;
        Self {
            width,
            height,
            shadow: vec![0; bytes],
            format,
            transparent: None,
        }
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn set_transparent(&mut self, color: PixelColor) {
        self.transparent = Some(color);
    }

    pub fn fill(&mut self, color: PixelColor) {
        self.fill_rect(0, 0, self.width, self.height, color);
    }

    pub fn fill_rect(&mut self, x: u32, y: u32, width: u32, height: u32, color: PixelColor) {
        PixelWriter::fill_rect(self, x, y, width, height, color);
    }

    /// 矩形の枠線を描く。
    pub fn draw_rect(&mut self, x: u32, y: u32, width: u32, height: u32, color: PixelColor) {
        if width == 0 || height == 0 {
            return;
        }
        self.fill_rect(x, y, width, 1, color);
        self.fill_rect(x, y + height - 1, width, 1, color);
        self.fill_rect(x, y, 1, height, color);
        self.fill_rect(x + width - 1, y, 1, height, color);
    }

    /// 影バッファへ文字列を描く。背景色を渡すと、文字の周りも塗る。
    pub fn write_string(
        &mut self,
        x: u32,
        y: u32,
        text: &str,
        fg: PixelColor,
        bg: Option<PixelColor>,
        font: &BitmapFont,
    ) {
        let mut cursor = x;
        for byte in text.bytes() {
            font.write_char(self, cursor, y, byte, fg, bg);
            cursor = cursor.saturating_add(font::FONT_WIDTH);
        }
    }

    /// 影バッファの1画素を、画面用の4バイトで返す。
    pub fn pixel_bytes(&self, x: u32, y: u32) -> [u8; 4] {
        let offset = self.offset(x, y);
        [
            self.shadow[offset],
            self.shadow[offset + 1],
            self.shadow[offset + 2],
            self.shadow[offset + 3],
        ]
    }

    /// 範囲の外は「透明ではない」として扱う。画面端で反対側を見ないため。
    pub fn is_transparent_at(&self, x: u32, y: u32) -> bool {
        if x >= self.width || y >= self.height {
            return false;
        }
        let Some(color) = self.transparent else {
            return false;
        };
        self.pixel_bytes(x, y) == pack(self.format, color)
    }

    /// 影バッファの矩形を、画面の (dst_x, dst_y) へまとめて写す。透明色は飛ばす。
    /// 描く範囲は、ウィンドウの内側と画面の内側だけにする。
    pub fn blit_rect(&self, src_x: u32, src_y: u32, width: u32, height: u32, dst_x: i32, dst_y: i32) {
        let (screen_w, screen_h) = graphics::screen_size();
        let mut row = 0;
        while row < height {
            let sy = src_y + row;
            let dy = dst_y + row as i32;
            if sy < self.height && dy >= 0 && (dy as u32) < screen_h {
                let mut col = 0;
                while col < width {
                    let sx = src_x + col;
                    let dx = dst_x + col as i32;
                    if sx < self.width
                        && dx >= 0
                        && (dx as u32) < screen_w
                        && !self.is_transparent_at(sx, sy)
                    {
                        graphics::write_raw_pixel(dx as u32, dy as u32, self.pixel_bytes(sx, sy));
                    }
                    col += 1;
                }
            }
            row += 1;
        }
    }

    /// 影バッファの矩形を、同じ窓の別の位置へ写す。ターミナルのスクロールに使う。
    pub fn copy_rect(&mut self, src_x: u32, src_y: u32, dst_x: u32, dst_y: u32, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        let mut row = 0;
        while row < height {
            let sy = src_y + row;
            let dy = dst_y + row;
            if sy < self.height && dy < self.height {
                let mut col = 0;
                while col < width {
                    let sx = src_x + col;
                    let dx = dst_x + col;
                    if sx < self.width && dx < self.width {
                        let bytes = self.pixel_bytes(sx, sy);
                        self.write_bytes(dx, dy, bytes);
                    }
                    col += 1;
                }
            }
            row += 1;
        }
    }

    /// 画素を上へずらす。コンソールの速いスクロールに使う。
    pub fn scroll_up(&mut self, pixels: u32) {
        if pixels == 0 || pixels >= self.height {
            return;
        }
        let row_bytes = (self.width as usize) * 4;
        let src = (pixels as usize) * row_bytes;
        let remain = ((self.height - pixels) as usize) * row_bytes;
        self.shadow.copy_within(src..src + remain, 0);
        let clear_from = remain;
        let mut i = clear_from;
        while i < self.shadow.len() {
            self.shadow[i] = 0;
            i += 1;
        }
    }

    fn offset(&self, x: u32, y: u32) -> usize {
        ((y as usize) * (self.width as usize) + (x as usize)) * 4
    }

    fn write_bytes(&mut self, x: u32, y: u32, bytes: [u8; 4]) {
        if x >= self.width || y >= self.height {
            return;
        }
        let offset = self.offset(x, y);
        self.shadow[offset] = bytes[0];
        self.shadow[offset + 1] = bytes[1];
        self.shadow[offset + 2] = bytes[2];
        self.shadow[offset + 3] = bytes[3];
    }
}

impl PixelWriter for Window {
    fn write_pixel(&mut self, x: u32, y: u32, color: PixelColor) {
        self.write_bytes(x, y, pack(self.format, color));
    }

    fn width(&self) -> u32 {
        self.width
    }

    fn height(&self) -> u32 {
        self.height
    }
}

fn pack(format: u32, color: PixelColor) -> [u8; 4] {
    if format == PIXEL_BGR {
        [color.b, color.g, color.r, 0]
    } else {
        [color.r, color.g, color.b, 0]
    }
}

/// 閉じるボタンの見た目。`.` が明るい灰色、`@` が黒、`$` が暗い灰色。
const CLOSE_BUTTON: [&str; 14] = [
    "...............@",
    ".:::::::::::::$@",
    ".:::::::::::::$@",
    ".:::@@::::@@::$@",
    ".::::@@::@@:::$@",
    ".:::::@@@@::::$@",
    ".::::::@@:::::$@",
    ".:::::@@@@::::$@",
    ".::::@@::@@:::$@",
    ".:::@@::::@@::$@",
    ".:::::::::::::$@",
    ".:::::::::::::$@",
    ".$$$$$$$$$$$$$$@",
    "@@@@@@@@@@@@@@@@",
];

/// 枠とタイトルバー、閉じるボタンを描く。
/// アクティブならタイトルは青、そうでなければ灰色。
pub fn draw_window(window: &mut Window, title: &str, active: bool) {
    let width = window.width();
    let height = window.height();
    let frame = rgb(0xc6c6c6);
    let dark = rgb(0x848484);

    window.fill(frame);
    window.draw_rect(0, 0, width, height, dark);
    window.fill_rect(1, 1, width.saturating_sub(2), 1, rgb(0xffffff));
    window.fill_rect(1, 1, 1, height.saturating_sub(2), rgb(0xffffff));
    if width > 2 && height > 2 {
        window.fill_rect(1, height - 2, width - 2, 1, dark);
        window.fill_rect(width - 2, 1, 1, height - 2, dark);
    }
    draw_title(window, title, active);
}

/// タイトルバーだけを塗り直す。中の絵は消さない。
pub fn draw_title(window: &mut Window, title: &str, active: bool) {
    let width = window.width();
    let height = window.height();
    let title_bg = if active {
        rgb(0x000084)
    } else {
        rgb(0x848484)
    };
    if width > 6 && height > 24 {
        window.fill_rect(3, 3, width - 6, 18, title_bg);
    }
    window.write_string(8, 4, title, rgb(0xffffff), None, &font::FONT_UNSCII_16);
    if width >= 22 {
        draw_close_button(window, width - 21, 5);
    }
}

fn draw_close_button(window: &mut Window, x: u32, y: u32) {
    let mut row = 0;
    while row < 14 {
        let line = CLOSE_BUTTON[row as usize].as_bytes();
        let mut col = 0;
        while col < 16 {
            let color = match line[col as usize] {
                b'@' => rgb(0x000000),
                b'$' => rgb(0x848484),
                b':' => rgb(0xc6c6c6),
                _ => rgb(0xffffff),
            };
            PixelWriter::write_pixel(window, x + col, y + row, color);
            col += 1;
        }
        row += 1;
    }
}
