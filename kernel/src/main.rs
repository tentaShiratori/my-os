//! 最初のカーネル。ブートローダからフレームバッファ情報を受け取り、矩形を描く。

#![no_std]
#![no_main]

use common::{fill_rect, FrameBufferConfig};
use core::panic::PanicInfo;

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    loop {}
}

/// カーネルの入口。ブートローダが System V ABI で呼び出す。
#[no_mangle]
pub extern "sysv64" fn kernel_main(config: *const FrameBufferConfig) -> ! {
    unsafe {
        if !config.is_null() {
            let config = &*config;
            // ブートローダが描いた緑の矩形の下に、オレンジの矩形を描く。
            fill_rect(config, 40, 140, 280, 120, 255, 140, 0);
        }
    }

    loop {}
}
