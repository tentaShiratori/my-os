//! 行をバイト順に並べて出す。
//!
//! ファイル名があればそのファイル、無ければ標準入力を読む。

#![no_std]
#![no_main]

use syscall::put_bytes;

const LINE_MAX: usize = 120;
const LINE_COUNT: usize = 96;

static mut LINES: [[u8; LINE_MAX]; LINE_COUNT] = [[0; LINE_MAX]; LINE_COUNT];
static mut LENS: [usize; LINE_COUNT] = [0; LINE_COUNT];

/// アプリの入口。
#[no_mangle]
pub extern "sysv64" fn _start(argc: i32, argv: *const *const u8) -> ! {
    let fd = if argc >= 2 {
        match syscall::open(unsafe { *argv.add(1) }, 0) {
            Ok(fd) => fd,
            Err(_) => {
                let _ = put_bytes(syscall::FD_STDERR, b"sort: cannot open\n");
                syscall::exit(1);
            }
        }
    } else {
        syscall::FD_STDIN
    };

    let mut count = 0usize;
    let mut len = 0usize;
    let mut buf = [0u8; 64];
    loop {
        let got = match syscall::read(fd, &mut buf) {
            Ok(n) => n as usize,
            Err(_) => syscall::exit(1),
        };
        if got == 0 {
            if len > 0 && count < LINE_COUNT {
                unsafe {
                    LENS[count] = len;
                }
                count += 1;
            }
            break;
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

    let mut i = 1usize;
    while i < count {
        let mut j = i;
        while j > 0 && greater(j - 1, j) {
            swap(j - 1, j);
            j -= 1;
        }
        i += 1;
    }

    let mut i = 0usize;
    while i < count {
        let line = unsafe { &LINES[i][..LENS[i]] };
        let _ = put_bytes(syscall::FD_STDOUT, line);
        let _ = put_bytes(syscall::FD_STDOUT, b"\n");
        i += 1;
    }
    syscall::exit(0);
}

fn greater(a: usize, b: usize) -> bool {
    let (left, right) = unsafe { (LINES[a], LINES[b]) };
    let (left_len, right_len) = unsafe { (LENS[a], LENS[b]) };
    let mut i = 0usize;
    while i < left_len && i < right_len {
        if left[i] != right[i] {
            return left[i] > right[i];
        }
        i += 1;
    }
    left_len > right_len
}

fn swap(a: usize, b: usize) {
    unsafe {
        let line = LINES[a];
        LINES[a] = LINES[b];
        LINES[b] = line;
        let len = LENS[a];
        LENS[a] = LENS[b];
        LENS[b] = len;
    }
}
