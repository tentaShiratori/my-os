//! ブートローダからカーネルへ渡す、画面描画用の情報。
//!
//! UEFI のブートサービスを終了したあとも、フレームバッファの番地はそのまま使える。

#![no_std]

/// GOP から取り出したフレームバッファの設定。
#[repr(C)]
#[derive(Clone, Copy)]
pub struct FrameBufferConfig {
    pub frame_buffer: *mut u8,
    pub pixels_per_scan_line: u32,
    pub horizontal_resolution: u32,
    pub vertical_resolution: u32,
    pub pixel_format: u32,
}

/// UEFI 仕様の PixelRedGreenBlueReserved8BitPerColor。
pub const PIXEL_RGB: u32 = 0;
/// UEFI 仕様の PixelBlueGreenRedReserved8BitPerColor。
pub const PIXEL_BGR: u32 = 1;
/// 直接書き込めない形式。
pub const PIXEL_BLT_ONLY: u32 = 3;

/// 1ピクセルを塗る。画面の外なら何もしない。
///
/// # Safety
///
/// `config.frame_buffer` が書き込み可能なフレームバッファであること。
pub unsafe fn write_pixel(config: &FrameBufferConfig, x: u32, y: u32, r: u8, g: u8, b: u8) {
    if x >= config.horizontal_resolution || y >= config.vertical_resolution {
        return;
    }

    let bytes_per_pixel = 4usize;
    let offset = ((y as usize) * (config.pixels_per_scan_line as usize) + (x as usize)) * bytes_per_pixel;
    let pixel = config.frame_buffer.add(offset);

    match config.pixel_format {
        PIXEL_RGB => {
            *pixel = r;
            *pixel.add(1) = g;
            *pixel.add(2) = b;
        }
        PIXEL_BGR => {
            *pixel = b;
            *pixel.add(1) = g;
            *pixel.add(2) = r;
        }
        _ => {}
    }
}

/// 矩形を塗りつぶす。
///
/// # Safety
///
/// `write_pixel` と同じ。
pub unsafe fn fill_rect(
    config: &FrameBufferConfig,
    left: u32,
    top: u32,
    width: u32,
    height: u32,
    r: u8,
    g: u8,
    b: u8,
) {
    let mut y = top;
    while y < top.saturating_add(height) {
        let mut x = left;
        while x < left.saturating_add(width) {
            write_pixel(config, x, y, r, g, b);
            x += 1;
        }
        y += 1;
    }
}
