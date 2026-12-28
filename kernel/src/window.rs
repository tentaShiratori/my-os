//! ウィンドウ。画面と同じ画素形式の影バッファを持ち、まとめて画面へ写せる。

use crate::graphics;
use alloc::vec;
use alloc::vec::Vec;
use common::{PixelColor, PixelWriter, PIXEL_BGR};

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

    pub fn is_transparent_at(&self, x: u32, y: u32) -> bool {
        let Some(color) = self.transparent else {
            return false;
        };
        self.pixel_bytes(x, y) == pack(self.format, color)
    }

    /// 影バッファの矩形を、画面の (dst_x, dst_y) へまとめて写す。透明色は飛ばす。
    pub fn blit_rect(&self, src_x: u32, src_y: u32, width: u32, height: u32, dst_x: i32, dst_y: i32) {
        let mut row = 0;
        while row < height {
            let sy = src_y + row;
            let dy = dst_y + row as i32;
            if sy < self.height && dy >= 0 {
                let mut col = 0;
                while col < width {
                    let sx = src_x + col;
                    let dx = dst_x + col as i32;
                    if sx < self.width && dx >= 0 && !self.is_transparent_at(sx, sy) {
                        graphics::write_raw_pixel(dx as u32, dy as u32, self.pixel_bytes(sx, sy));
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
