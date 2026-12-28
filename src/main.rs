//! OSなしでUEFIから起動し、画面に短いメッセージを出すプログラム。
//!
//! ファームウェアは `/EFI/BOOT/BOOTX64.EFI` を見つけて実行する。
//! このファイルがその実行ファイルになる。

#![no_std]
#![no_main]

use core::panic::PanicInfo;

/// UEFIの各テーブル先頭にある共通ヘッダ。
#[repr(C)]
pub struct EfiTableHeader {
    signature: u64,
    revision: u32,
    header_size: u32,
    crc32: u32,
    reserved: u32,
}

/// 画面へ文字を出すためのプロトコル。
/// 今回使うのは `output_string` だけ。
#[repr(C)]
pub struct SimpleTextOutputProtocol {
    reset: usize,
    output_string:
        extern "efiapi" fn(this: *mut SimpleTextOutputProtocol, string: *const u16) -> usize,
    // 残りの関数と Mode ポインタ。並びを保つために場所だけ確保する。
    _unused: [usize; 8],
}

/// UEFIが起動時に渡してくるシステムテーブル。
/// 画面出力に必要な先頭部分だけを定義している。
#[repr(C)]
pub struct SystemTable {
    header: EfiTableHeader,
    firmware_vendor: *const u16,
    firmware_revision: u32,
    console_in_handle: *mut core::ffi::c_void,
    con_in: *mut core::ffi::c_void,
    console_out_handle: *mut core::ffi::c_void,
    con_out: *mut SimpleTextOutputProtocol,
}

// x86-64 の UEFI では、ConOut はシステムテーブル先頭から 64 バイト目にある。
const _: () = assert!(core::mem::offset_of!(SystemTable, con_out) == 64);
const _: () = assert!(core::mem::offset_of!(SimpleTextOutputProtocol, output_string) == 8);

/// UEFIのコンソールは UTF-16 の文字列を受け取る。
/// Rust の文字列リテラルは UTF-8 なので、ASCII だけを手で並べる。
const MESSAGE: [u16; 16] = [
    b'H' as u16,
    b'e' as u16,
    b'l' as u16,
    b'l' as u16,
    b'o' as u16,
    b',' as u16,
    b' ' as u16,
    b'm' as u16,
    b'y' as u16,
    b'-' as u16,
    b'o' as u16,
    b's' as u16,
    b'!' as u16,
    b'\r' as u16,
    b'\n' as u16,
    0,
];

/// パニックしたら、それ以上進めずに止める。
#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    loop {}
}

/// UEFIアプリケーションの入口。リンカはこの名前を開始位置として使う。
#[no_mangle]
pub extern "efiapi" fn efi_main(
    _image_handle: *mut core::ffi::c_void,
    system_table: *const SystemTable,
) -> usize {
    unsafe {
        let con_out = (*system_table).con_out;
        ((*con_out).output_string)(con_out, MESSAGE.as_ptr());
    }

    // 表示した文字が画面に残るよう、ここで止める。
    loop {}
}
