//! 逆ポーランド記法の計算機。
//!
//! 例: `rpn 2 3 +` の答えは 5。結果は戻り値としてカーネルへ返す。
//! 標準ライブラリは使わないので、数の読み取りも自分で行う。

#![no_std]
#![no_main]

use core::panic::PanicInfo;

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    loop {}
}

const STACK_MAX: usize = 16;

/// アプリの入口。`argv` は、末尾が 0 の文字列へのポインタの並び。
#[no_mangle]
pub extern "sysv64" fn _start(argc: i32, argv: *const *const u8) -> i32 {
    if argc < 2 || argv.is_null() {
        return 0;
    }
    let mut stack = [0i64; STACK_MAX];
    let mut depth = 0usize;
    let mut i = 1i32;
    while i < argc {
        let ptr = unsafe { *argv.add(i as usize) };
        if ptr.is_null() {
            break;
        }
        let text = unsafe { cstr(ptr) };
        if text == b"+" || text == b"-" || text == b"*" || text == b"/" {
            if depth < 2 {
                return 0;
            }
            let right = stack[depth - 1];
            let left = stack[depth - 2];
            depth -= 2;
            let value = match text[0] {
                b'+' => left + right,
                b'-' => left - right,
                b'*' => left * right,
                _ => {
                    if right == 0 {
                        return 0;
                    }
                    left / right
                }
            };
            stack[depth] = value;
            depth += 1;
        } else if let Some(value) = parse_i64(text) {
            if depth >= STACK_MAX {
                return 0;
            }
            stack[depth] = value;
            depth += 1;
        } else {
            return 0;
        }
        i += 1;
    }
    if depth == 0 {
        0
    } else {
        stack[depth - 1] as i32
    }
}

unsafe fn cstr(ptr: *const u8) -> &'static [u8] {
    let mut len = 0usize;
    while *ptr.add(len) != 0 {
        len += 1;
        if len > 64 {
            break;
        }
    }
    core::slice::from_raw_parts(ptr, len)
}

fn parse_i64(text: &[u8]) -> Option<i64> {
    if text.is_empty() {
        return None;
    }
    let mut i = 0usize;
    let mut sign = 1i64;
    if text[0] == b'-' {
        sign = -1;
        i = 1;
        if text.len() == 1 {
            return None;
        }
    }
    let mut value = 0i64;
    while i < text.len() {
        let c = text[i];
        if c < b'0' || c > b'9' {
            return None;
        }
        value = value * 10 + (c - b'0') as i64;
        i += 1;
    }
    Some(sign * value)
}
