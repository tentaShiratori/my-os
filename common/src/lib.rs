//! ブートローダからカーネルへ渡す情報と、画面描画の共通部品。
//!
//! UEFI のブートサービスを終了したあとも、フレームバッファの番地はそのまま使える。
//! ピクセルの並び（RGB / BGR）の違いは、トレイトの実装側で吸収する。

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

/// UEFI が残したメモリマップ。
///
/// `buffer` は `descriptor_size` バイトごとの配列として読む。
#[repr(C)]
#[derive(Clone, Copy)]
pub struct MemoryMap {
    pub buffer: *const u8,
    pub bytes: usize,
    pub descriptor_size: usize,
}

/// ブートローダが読んだ、起動ディスクの先頭部分。
///
/// カーネルは、この中の FAT を自分で読む。上限は 16MiB。
/// 第26章以降、カーネルはこのバッファへファイルを書く。ディスクへは戻さない。
#[repr(C)]
#[derive(Clone, Copy)]
pub struct VolumeImage {
    pub data: *const u8,
    pub bytes: usize,
}

/// UEFI 仕様の PixelRedGreenBlueReserved8BitPerColor。
pub const PIXEL_RGB: u32 = 0;
/// UEFI 仕様の PixelBlueGreenRedReserved8BitPerColor。
pub const PIXEL_BGR: u32 = 1;
/// 直接書き込めない形式。
pub const PIXEL_BLT_ONLY: u32 = 3;

/// 画面に塗る色。ハードウェア上の並びとは独立に、RGB で持つ。
#[derive(Clone, Copy)]
pub struct PixelColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl PixelColor {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }
}

/// 1ピクセルを塗れるもの、という約束。
///
/// C++ の仮想関数と同じ役割を、Rust ではトレイトで表す。
/// 呼び出し側は RGB か BGR かを気にせず、`write_pixel` だけを呼べばよい。
///
/// C++ では、オブジェクトの先頭に vtable へのポインタが置かれ、仮想関数呼び出しのたびにそれを辿る。
/// Rust のトレイトオブジェクト（`&mut dyn PixelWriter`）も、データへのポインタと vtable へのポインタの組だが、
/// vtable はオブジェクトの中ではなく、コンパイラが型ごとに用意した静的な表にある。
/// ヒープがまだ無いので、書き込み役の実体は呼び出し側の変数か静的領域に置く。
pub trait PixelWriter {
    fn write_pixel(&mut self, x: u32, y: u32, color: PixelColor);
    fn width(&self) -> u32;
    fn height(&self) -> u32;

    /// 矩形を塗りつぶす。どの実装でも同じ手順なので、トレイトの既定メソッドにする。
    fn fill_rect(&mut self, x: u32, y: u32, width: u32, height: u32, color: PixelColor) {
        let mut py = y;
        while py < y.saturating_add(height) {
            let mut px = x;
            while px < x.saturating_add(width) {
                self.write_pixel(px, py, color);
                px += 1;
            }
            py += 1;
        }
    }
}

/// RGB の並びでフレームバッファへ書く。
pub struct RgbPixelWriter {
    config: FrameBufferConfig,
}

/// BGR の並びでフレームバッファへ書く。
pub struct BgrPixelWriter {
    config: FrameBufferConfig,
}

impl RgbPixelWriter {
    pub fn new(config: FrameBufferConfig) -> Self {
        Self { config }
    }
}

impl BgrPixelWriter {
    pub fn new(config: FrameBufferConfig) -> Self {
        Self { config }
    }
}

impl PixelWriter for RgbPixelWriter {
    fn write_pixel(&mut self, x: u32, y: u32, color: PixelColor) {
        write_pixel_bytes(&self.config, x, y, color.r, color.g, color.b);
    }

    fn width(&self) -> u32 {
        self.config.horizontal_resolution
    }

    fn height(&self) -> u32 {
        self.config.vertical_resolution
    }
}

impl PixelWriter for BgrPixelWriter {
    fn write_pixel(&mut self, x: u32, y: u32, color: PixelColor) {
        write_pixel_bytes(&self.config, x, y, color.b, color.g, color.r);
    }

    fn width(&self) -> u32 {
        self.config.horizontal_resolution
    }

    fn height(&self) -> u32 {
        self.config.vertical_resolution
    }
}

/// ピクセル形式に合わせて、使える書き込み役を選ぶ。
pub enum FrameBufferWriter {
    Rgb(RgbPixelWriter),
    Bgr(BgrPixelWriter),
}

impl FrameBufferWriter {
    pub fn from_config(config: FrameBufferConfig) -> Option<Self> {
        match config.pixel_format {
            PIXEL_RGB => Some(Self::Rgb(RgbPixelWriter::new(config))),
            PIXEL_BGR => Some(Self::Bgr(BgrPixelWriter::new(config))),
            _ => None,
        }
    }
}

impl PixelWriter for FrameBufferWriter {
    fn write_pixel(&mut self, x: u32, y: u32, color: PixelColor) {
        match self {
            Self::Rgb(writer) => writer.write_pixel(x, y, color),
            Self::Bgr(writer) => writer.write_pixel(x, y, color),
        }
    }

    fn width(&self) -> u32 {
        match self {
            Self::Rgb(writer) => writer.width(),
            Self::Bgr(writer) => writer.width(),
        }
    }

    fn height(&self) -> u32 {
        match self {
            Self::Rgb(writer) => writer.height(),
            Self::Bgr(writer) => writer.height(),
        }
    }
}

fn write_pixel_bytes(config: &FrameBufferConfig, x: u32, y: u32, b0: u8, b1: u8, b2: u8) {
    if x >= config.horizontal_resolution || y >= config.vertical_resolution {
        return;
    }

    let bytes_per_pixel = 4usize;
    let offset =
        ((y as usize) * (config.pixels_per_scan_line as usize) + (x as usize)) * bytes_per_pixel;

    unsafe {
        let pixel = config.frame_buffer.add(offset);
        *pixel = b0;
        *pixel.add(1) = b1;
        *pixel.add(2) = b2;
    }
}
