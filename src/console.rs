//! UEFIの画面出力（ConOut）へ、ASCII文字を出すための小さな道具。

use r_efi::efi;
use r_efi::protocols::simple_text_output;

pub struct Console {
    con_out: *mut simple_text_output::Protocol,
}

impl Console {
    /// システムテーブルから ConOut を取り出す。
    ///
    /// # Safety
    ///
    /// `system_table` は UEFI が `efi_main` に渡した有効なポインタであること。
    pub unsafe fn from_system_table(system_table: *mut efi::SystemTable) -> Self {
        Self {
            con_out: (*system_table).con_out,
        }
    }

    /// ASCII 文字列を画面へ出す。UEFI のコンソールは UTF-16 を受け取る。
    pub fn write_ascii(&self, text: &str) {
        // 1回に送る長さ。スタック上の固定バッファで足りるようにする。
        let mut buffer = [0u16; 128];
        let bytes = text.as_bytes();
        let mut offset = 0;

        while offset < bytes.len() {
            let mut length = 0;
            while offset < bytes.len() && length < buffer.len() - 1 {
                buffer[length] = bytes[offset] as u16;
                length += 1;
                offset += 1;
            }
            buffer[length] = 0;

            unsafe {
                ((*self.con_out).output_string)(self.con_out, buffer.as_mut_ptr());
            }
        }
    }

    /// 10進数を画面へ出す。
    pub fn write_usize(&self, mut value: usize) {
        if value == 0 {
            self.write_ascii("0");
            return;
        }

        let mut digits = [0u8; 20];
        let mut count = 0;
        while value > 0 {
            digits[count] = b'0' + (value % 10) as u8;
            value /= 10;
            count += 1;
        }

        let mut text = [0u8; 20];
        for i in 0..count {
            text[i] = digits[count - 1 - i];
        }
        if let Ok(text) = core::str::from_utf8(&text[..count]) {
            self.write_ascii(text);
        }
    }
}
