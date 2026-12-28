//! カーネル。フォントで文字を描き、25×80 のコンソールへログを出す。

#![no_std]
#![no_main]

mod console;
mod font;
mod graphics;

use common::{FrameBufferConfig, MemoryMap, PixelColor};
use console::LogLevel;
use core::panic::PanicInfo;
use font::{write_string, FONT_UNSCII_16, FONT_UNSCII_8};

#[panic_handler]
fn panic(info: &PanicInfo) -> ! {
    printk!("PANIC: {}\n", info);
    loop {}
}

/// カーネルの入口。ブートローダが System V AMD64 ABI で呼び出す。
#[no_mangle]
pub extern "sysv64" fn kernel_main(
    config: *const FrameBufferConfig,
    memory_map: *const MemoryMap,
) -> ! {
    if config.is_null() {
        loop {}
    }

    let config = unsafe { *config };
    if !graphics::init(config) {
        loop {}
    }

    let (width, height) = graphics::screen_size();
    graphics::fill_rect(0, 0, width, height, PixelColor::new(0, 0, 0));

    // 複数フォントの見本。コンソール領域の下に描く。
    write_string(
        0,
        420,
        "unscii-16: Hello, world!",
        PixelColor::new(255, 220, 80),
        &FONT_UNSCII_16,
    );
    write_string(
        0,
        440,
        "unscii-8 doubled: second font",
        PixelColor::new(120, 200, 255),
        &FONT_UNSCII_8,
    );

    console::init();
    console::set_log_level(LogLevel::Debug);

    if !memory_map.is_null() {
        let map = unsafe { &*memory_map };
        log!(
            LogLevel::Info,
            "memory map: bytes={} descriptor_size={}\n",
            map.bytes,
            map.descriptor_size
        );
    }

    log!(LogLevel::Debug, "debug messages are visible at this level\n");
    log!(LogLevel::Warn, "printk and log! both write to the console\n");
    log!(LogLevel::Error, "error level is available for later chapters\n");

    // 25行を超える出力で、スクロールを確認する。
    let mut line = 1;
    while line <= 27 {
        printk!("line {:>2} of 27\n", line);
        line += 1;
    }

    printk!("Hello, world!\n");
    printk!("1 + 2 * 3 = {}\n", 1 + 2 * 3);
    printk!("done. console scrolled after 25 rows.\n");
    loop {}
}
