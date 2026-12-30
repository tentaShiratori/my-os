//! ファイルを1画面ずつ表示する。
//!
//! `more [-n] [file]`。`-n` は1画面の行数で、省略時は 10。
//! ファイルが無ければ標準入力を読む。

#![no_std]
#![no_main]

use syscall::{put_bytes, AppEvent};

const LINE_MAX: usize = 120;
const LINE_COUNT: usize = 128;

static mut LINES: [[u8; LINE_MAX]; LINE_COUNT] = [[0; LINE_MAX]; LINE_COUNT];
static mut LENS: [usize; LINE_COUNT] = [0; LINE_COUNT];

#[no_mangle]
pub extern "sysv64" fn _start(argc: i32, argv: *const *const u8) -> ! {
    let mut page = 10usize;
    let mut file: Option<*const u8> = None;
    let mut i = 1i32;
    while i < argc {
        let arg = unsafe { syscall::arg_bytes(*argv.add(i as usize)) };
        if arg.len() >= 2 && arg[0] == b'-' && arg[1] == b'n' {
            let digits = if arg.len() > 2 {
                &arg[2..]
            } else if i + 1 < argc {
                i += 1;
                unsafe { syscall::arg_bytes(*argv.add(i as usize)) }
            } else {
                &[]
            };
            if let Some(value) = parse_usize(digits) {
                if value > 0 {
                    page = value;
                }
            }
        } else {
            file = Some(unsafe { *argv.add(i as usize) });
        }
        i += 1;
    }

    let fd = if let Some(path) = file {
        match syscall::open(path, 0) {
            Ok(fd) => fd,
            Err(_) => {
                let _ = put_bytes(syscall::FD_STDERR, b"more: cannot open\n");
                syscall::exit(1);
            }
        }
    } else {
        syscall::FD_STDIN
    };

    let count = read_lines(fd);
    let mut shown = 0usize;
    while shown < count {
        let line = unsafe { &LINES[shown][..LENS[shown]] };
        let _ = put_bytes(syscall::FD_STDOUT, line);
        let _ = put_bytes(syscall::FD_STDOUT, b"\n");
        shown += 1;
        if shown < count && shown % page == 0 {
            let _ = put_bytes(syscall::FD_STDERR, b"---more---");
            if wait_key() {
                let _ = put_bytes(syscall::FD_STDERR, b"\n");
                syscall::exit(0);
            }
            let _ = put_bytes(syscall::FD_STDERR, b"\n");
        }
    }
    syscall::exit(0);
}

fn read_lines(fd: u64) -> usize {
    let mut count = 0usize;
    let mut len = 0usize;
    let mut buf = [0u8; 64];
    loop {
        let got = match syscall::read(fd, &mut buf) {
            Ok(n) => n as usize,
            Err(_) => return count,
        };
        if got == 0 {
            if len > 0 && count < LINE_COUNT {
                unsafe {
                    LENS[count] = len;
                }
                count += 1;
            }
            return count;
        }
        let mut i = 0;
        while i < got {
            let c = buf[i];
            if c == b'\r' {
                i += 1;
                continue;
            }
            if c == b'\n' {
                if count < LINE_COUNT {
                    unsafe {
                        LENS[count] = len;
                    }
                    count += 1;
                }
                len = 0;
            } else if len < LINE_MAX && count < LINE_COUNT {
                unsafe {
                    LINES[count][len] = c;
                }
                len += 1;
            }
            i += 1;
        }
    }
}

/// キーを待つ。終了なら true。
fn wait_key() -> bool {
    let mut events = [AppEvent::empty(); 1];
    loop {
        if let Ok(count) = syscall::read_event(&mut events) {
            if count == 0 {
                continue;
            }
            if events[0].kind == syscall::EVENT_QUIT {
                return true;
            }
            if events[0].kind == syscall::EVENT_KEY && events[0].arg3 == 1 {
                if events[0].arg2 == b'q' as u64 {
                    return true;
                }
                return false;
            }
        }
    }
}

fn parse_usize(bytes: &[u8]) -> Option<usize> {
    if bytes.is_empty() {
        return None;
    }
    let mut value = 0usize;
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] < b'0' || bytes[i] > b'9' {
            return None;
        }
        value = value * 10 + (bytes[i] - b'0') as usize;
        i += 1;
    }
    Some(value)
}
