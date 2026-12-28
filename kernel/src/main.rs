//! 最初のカーネル。フレームバッファへ、トレイト経由で色を塗る。

#![no_std]
#![no_main]

use common::{FrameBufferConfig, FrameBufferWriter, MemoryMap, PixelColor, PixelWriter};
use core::panic::PanicInfo;

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    loop {}
}

/// カーネルの入口。ブートローダが System V ABI で呼び出す。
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
    let Some(mut writer) = FrameBufferWriter::from_config(config) else {
        loop {}
    };

    // `&mut dyn PixelWriter` にすると、RGB 用か BGR 用かを意識せずに描ける。
    // C++ の仮想関数呼び出しに相当する。
    draw_desktop(&mut writer);

    // メモリマップは受け取ったことの確認用。第5章以降で内容を表示する。
    let _ = memory_map;

    loop {}
}

fn draw_desktop(writer: &mut dyn PixelWriter) {
    let width = writer.width();
    let height = writer.height();

    writer.fill_rect(0, 0, width, height, PixelColor::new(20, 24, 40));

    // 左上から、色の違う矩形を並べる。
    writer.fill_rect(40, 40, 160, 80, PixelColor::new(0, 200, 80));
    writer.fill_rect(220, 40, 160, 80, PixelColor::new(255, 140, 0));
    writer.fill_rect(400, 40, 160, 80, PixelColor::new(70, 130, 220));

    // 画面の下側に、横方向のグラデーションを描く。
    let bar_top = height.saturating_sub(80);
    let mut x = 0;
    while x < width {
        let red = ((x * 255) / width.max(1)) as u8;
        writer.fill_rect(x, bar_top, 1, 40, PixelColor::new(red, 80, 255 - red));
        x += 1;
    }
}
