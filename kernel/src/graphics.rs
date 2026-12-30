//! カーネル側の画面描画。画素形式の判定は初期化時の1回だけ行う。
//!
//! 第10章では、画面と同じ大きさの裏画面へ先に描き、最後にまとめて表へ写す。
//! 途中の絵が直接見えないので、重ね描きのちらつきが減る。

use common::{FrameBufferConfig, FrameBufferWriter, PixelColor, PixelWriter};
use core::ptr::addr_of_mut;

static mut FRAME_WRITER: Option<FrameBufferWriter> = None;
static mut FRAME_CONFIG: Option<FrameBufferConfig> = None;
/// 裏画面。1画素 4 バイト。画面と同じ RGB または BGR の並び。
static mut BACK_BUFFER: Option<BackBuffer> = None;

struct BackBuffer {
    width: u32,
    height: u32,
    pixels: alloc::vec::Vec<u8>,
}

pub fn init(config: FrameBufferConfig) -> bool {
    let Some(writer) = FrameBufferWriter::from_config(config) else {
        return false;
    };
    unsafe {
        *addr_of_mut!(FRAME_WRITER) = Some(writer);
        *addr_of_mut!(FRAME_CONFIG) = Some(config);
    }
    true
}

/// ヒープが使えるようになってから、画面と同じ大きさの裏画面を用意する。
pub fn init_back_buffer() {
    let (width, height) = screen_size();
    let bytes = (width as usize) * (height as usize) * 4;
    unsafe {
        *addr_of_mut!(BACK_BUFFER) = Some(BackBuffer {
            width,
            height,
            pixels: alloc::vec![0; bytes],
        });
    }
}

pub fn pixel_format() -> u32 {
    unsafe {
        match *addr_of_mut!(FRAME_CONFIG) {
            Some(config) => config.pixel_format,
            None => 0,
        }
    }
}

/// 画面と同じ並びの 4 バイトを、そのまま1画素書く。裏画面があればそちらへ書く。
pub fn write_raw_pixel(x: u32, y: u32, bytes: [u8; 4]) {
    unsafe {
        if let Some(back) = (*addr_of_mut!(BACK_BUFFER)).as_mut() {
            if x >= back.width || y >= back.height {
                return;
            }
            let offset = ((y as usize) * (back.width as usize) + (x as usize)) * 4;
            back.pixels[offset] = bytes[0];
            back.pixels[offset + 1] = bytes[1];
            back.pixels[offset + 2] = bytes[2];
            back.pixels[offset + 3] = bytes[3];
            return;
        }
        write_front_pixel(x, y, bytes);
    }
}

/// 裏画面の矩形を、表の画面へ写す。裏画面が無ければ何もしない。
pub fn flush_rect(x: i32, y: i32, width: i32, height: i32) {
    unsafe {
        let Some(back) = (*addr_of_mut!(BACK_BUFFER)).as_ref() else {
            return;
        };
        let Some(config) = *addr_of_mut!(FRAME_CONFIG) else {
            return;
        };

        let left = max_i32(x, 0);
        let top = max_i32(y, 0);
        let right = min_i32(x + width, back.width as i32);
        let bottom = min_i32(y + height, back.height as i32);
        if left >= right || top >= bottom {
            return;
        }

        let mut py = top;
        while py < bottom {
            let mut px = left;
            while px < right {
                let src = ((py as usize) * (back.width as usize) + (px as usize)) * 4;
                let bytes = [
                    back.pixels[src],
                    back.pixels[src + 1],
                    back.pixels[src + 2],
                    back.pixels[src + 3],
                ];
                write_front_pixel_with(config, px as u32, py as u32, bytes);
                px += 1;
            }
            py += 1;
        }
    }
}

pub fn with_writer<F: FnOnce(&mut dyn PixelWriter)>(f: F) {
    unsafe {
        if let Some(writer) = (*addr_of_mut!(FRAME_WRITER)).as_mut() {
            f(writer);
        }
    }
}

pub fn fill_rect(x: u32, y: u32, width: u32, height: u32, color: PixelColor) {
    with_writer(|writer| writer.fill_rect(x, y, width, height, color));
}

/// 矩形の枠線を描く。
pub fn draw_rect(x: u32, y: u32, width: u32, height: u32, color: PixelColor) {
    if width == 0 || height == 0 {
        return;
    }
    fill_rect(x, y, width, 1, color);
    fill_rect(x, y + height - 1, width, 1, color);
    fill_rect(x, y, 1, height, color);
    fill_rect(x + width - 1, y, 1, height, color);
}

pub fn screen_size() -> (u32, u32) {
    let mut size = (0, 0);
    with_writer(|writer| {
        size = (writer.width(), writer.height());
    });
    size
}

pub const DESKTOP: PixelColor = PixelColor::new(0, 80, 140);
pub const TASKBAR: PixelColor = PixelColor::new(40, 40, 40);
pub const TASKBAR_HEIGHT: u32 = 40;

pub fn draw_desktop() {
    let (width, height) = screen_size();
    fill_rect(0, 0, width, height, DESKTOP);
    let bar_top = height.saturating_sub(TASKBAR_HEIGHT);
    fill_rect(0, bar_top, width, TASKBAR_HEIGHT, TASKBAR);
    draw_rect(0, bar_top, width, TASKBAR_HEIGHT, PixelColor::new(80, 80, 80));
    fill_rect(8, bar_top + 8, 80, 24, PixelColor::new(70, 70, 70));
}

unsafe fn write_front_pixel(x: u32, y: u32, bytes: [u8; 4]) {
    let Some(config) = *addr_of_mut!(FRAME_CONFIG) else {
        return;
    };
    write_front_pixel_with(config, x, y, bytes);
}

unsafe fn write_front_pixel_with(config: FrameBufferConfig, x: u32, y: u32, bytes: [u8; 4]) {
    if x >= config.horizontal_resolution || y >= config.vertical_resolution {
        return;
    }
    let offset = ((y as usize) * (config.pixels_per_scan_line as usize) + (x as usize)) * 4;
    let pixel = config.frame_buffer.add(offset);
    *pixel = bytes[0];
    *pixel.add(1) = bytes[1];
    *pixel.add(2) = bytes[2];
    *pixel.add(3) = bytes[3];
}

fn max_i32(a: i32, b: i32) -> i32 {
    if a > b {
        a
    } else {
        b
    }
}

fn min_i32(a: i32, b: i32) -> i32 {
    if a < b {
        a
    } else {
        b
    }
}
