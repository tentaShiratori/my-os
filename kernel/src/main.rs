//! 最初のカーネル。画面全体を白で塗り、緑の矩形を描く。

#![no_std]
#![no_main]

use common::{FrameBufferConfig, FrameBufferWriter, MemoryMap, PixelColor, PixelWriter};
use core::panic::PanicInfo;
use core::ptr::addr_of_mut;

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    loop {}
}

/// 画素形式の判定は初期化時の1回だけ。実体はヒープではなく静的領域に置く。
static mut FRAME_WRITER: Option<FrameBufferWriter> = None;

/// カーネルの入口。ブートローダが System V AMD64 ABI で呼び出す。
///
/// 第1引数は画面、第2引数はメモリマップ。どちらもブートローダが用意した番地を指す。
#[no_mangle]
pub extern "sysv64" fn kernel_main(
    config: *const FrameBufferConfig,
    memory_map: *const MemoryMap,
) -> ! {
    if config.is_null() {
        loop {}
    }

    let config = unsafe { *config };
    let Some(writer) = FrameBufferWriter::from_config(config) else {
        loop {}
    };

    unsafe {
        *addr_of_mut!(FRAME_WRITER) = Some(writer);
    }

    // `&mut dyn PixelWriter` にすると、RGB 用か BGR 用かを意識せずに描ける。
    if let Some(writer) = unsafe { (*addr_of_mut!(FRAME_WRITER)).as_mut() } {
        draw_screen(writer);
    }

    // メモリマップは受け取ったことの確認用。第5章以降で内容を表示する。
    let _ = memory_map;

    loop {}
}

fn draw_screen(writer: &mut dyn PixelWriter) {
    writer.fill_rect(
        0,
        0,
        writer.width(),
        writer.height(),
        PixelColor::new(255, 255, 255),
    );
    writer.fill_rect(200, 100, 200, 100, PixelColor::new(0, 255, 0));
}
