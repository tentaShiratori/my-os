//! カーネル側の画面描画。画素形式の判定は初期化時の1回だけ行う。

use common::{FrameBufferConfig, FrameBufferWriter, PixelColor, PixelWriter};
use core::ptr::addr_of_mut;

static mut FRAME_WRITER: Option<FrameBufferWriter> = None;
static mut FRAME_CONFIG: Option<FrameBufferConfig> = None;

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

pub fn pixel_format() -> u32 {
    unsafe {
        match *addr_of_mut!(FRAME_CONFIG) {
            Some(config) => config.pixel_format,
            None => 0,
        }
    }
}

/// 画面と同じ並びの 4 バイトを、そのまま1画素書く。
pub fn write_raw_pixel(x: u32, y: u32, bytes: [u8; 4]) {
    unsafe {
        let Some(config) = *addr_of_mut!(FRAME_CONFIG) else {
            return;
        };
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
