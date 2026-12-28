//! カーネル側の画面描画。画素形式の判定は初期化時の1回だけ行う。

use common::{FrameBufferConfig, FrameBufferWriter, PixelColor, PixelWriter};
use core::ptr::addr_of_mut;

static mut FRAME_WRITER: Option<FrameBufferWriter> = None;

pub fn init(config: FrameBufferConfig) -> bool {
    let Some(writer) = FrameBufferWriter::from_config(config) else {
        return false;
    };
    unsafe {
        *addr_of_mut!(FRAME_WRITER) = Some(writer);
    }
    true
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

pub fn screen_size() -> (u32, u32) {
    let mut size = (0, 0);
    with_writer(|writer| {
        size = (writer.width(), writer.height());
    });
    size
}
