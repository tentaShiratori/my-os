//! 逆ポーランド記法の計算機。
//!
//! 例: `rpn 2 3 +`。結果をターミナルへ出し、その値で終了する。

#![no_std]
#![no_main]

use syscall::{self, printf};

const STACK_MAX: usize = 16;

/// アプリの入口。計算してから、終了システムコールで OS へ戻る。
#[no_mangle]
pub extern "sysv64" fn _start(argc: i32, argv: *const *const u8) -> ! {
    let mut stack = [0i64; STACK_MAX];
    let mut depth = 0usize;
    let mut i = 1i32;
    while i < argc {
        let ptr = unsafe { *argv.add(i as usize) };
        if ptr.is_null() {
            break;
        }
        let text = unsafe { syscall::arg_bytes(ptr) };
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
        } else if let Some(value) = syscall::parse_i64(text) {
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

    let result = if depth > 0 { stack[depth - 1] } else { 0 };
    printf!("{}\n", result);
    syscall::exit(result as i32);
}
