//! UEFIアプリ。画面にメッセージを出し、メモリマップをファイルへ保存する。
//!
//! ファームウェアは `/EFI/BOOT/BOOTX64.EFI` を見つけて実行する。
//! 型と定数は r-efi クレートから借りる。関数の呼び出しは自分で行う。

#![no_std]
#![no_main]

mod console;
mod memory_map;

use core::panic::PanicInfo;
use r_efi::efi;

use crate::console::Console;

/// パニックしたら、それ以上進めずに止める。
#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    loop {}
}

fn halt() -> ! {
    loop {}
}

/// UEFIアプリケーションの入口。リンカはこの名前を開始位置として使う。
#[no_mangle]
pub extern "efiapi" fn efi_main(image_handle: efi::Handle, system_table: *mut efi::SystemTable) -> efi::Status {
    let console = unsafe { Console::from_system_table(system_table) };

    console.write_ascii("Hello, my-os!\r\n");
    console.write_ascii("Getting memory map...\r\n");

    match unsafe { memory_map::save_to_file(image_handle, system_table) } {
        Ok(count) => {
            console.write_ascii("Saved memory map to \\memmap (");
            console.write_usize(count);
            console.write_ascii(" entries).\r\n");
            console.write_ascii("Halting.\r\n");
        }
        Err(message) => {
            console.write_ascii("ERROR: ");
            console.write_ascii(message);
            console.write_ascii("\r\n");
        }
    }

    // 表示した文字と保存結果が残るよう、ここで止める。
    halt();
}
