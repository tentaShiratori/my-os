//! 逆ポーランド記法の計算機。
//!
//! 例: `rpn 2 5 +`。結果は戻り値では返さず、システムコールでログに出す。
//! リング3からはカーネルの関数を直接呼べないので、`syscall` を使う。
//! 終わっても自分では戻れないので、最後は止まる。

#![no_std]
#![no_main]

use core::arch::asm;
use core::panic::PanicInfo;

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    loop {}
}

const STACK_MAX: usize = 16;
const SYS_LOG: u64 = 0x8000_0000;

/// アプリの入口。`argv` は、末尾が 0 の文字列へのポインタの並び。
#[no_mangle]
pub extern "sysv64" fn _start(argc: i32, argv: *const *const u8) -> i32 {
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
                break;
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
                        break;
                    }
                    left / right
                }
            };
            stack[depth] = value;
            depth += 1;
        } else if let Some(value) = parse_i64(text) {
            if depth >= STACK_MAX {
                break;
            }
            stack[depth] = value;
            depth += 1;
        } else {
            break;
        }
        i += 1;
    }

    // 引数をそのままログへ出す。`rpn 2 5 +` なら `rpn` `2` `5` `+` が見える。
    let mut n = 0i32;
    while n < argc {
        let ptr = unsafe { *argv.add(n as usize) };
        if ptr.is_null() {
            break;
        }
        log_string(3, ptr);
        n += 1;
    }
    log_string(3, b"hello, this is rpn\0".as_ptr());
    if depth > 0 {
        // 計算結果も、短い数字の文字列にして出す。
        let mut buf = [0u8; 24];
        let text = format_i64(stack[depth - 1], &mut buf);
        log_string(3, text.as_ptr());
    }

    loop {}
}

fn log_string(level: u64, text: *const u8) {
    unsafe {
        asm!(
            "syscall",
            in("rax") SYS_LOG,
            in("rdi") level,
            in("rsi") text,
            lateout("rcx") _,
            lateout("r11") _,
            lateout("rax") _,
            options(nostack),
        );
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

fn format_i64(mut value: i64, buf: &mut [u8; 24]) -> &[u8] {
    buf[23] = 0;
    if value == 0 {
        buf[22] = b'0';
        return &buf[22..];
    }
    let negative = value < 0;
    if negative {
        value = -value;
    }
    let mut i = 23;
    while value > 0 {
        i -= 1;
        buf[i] = b'0' + (value % 10) as u8;
        value /= 10;
    }
    if negative {
        i -= 1;
        buf[i] = b'-';
    }
    &buf[i..]
}
