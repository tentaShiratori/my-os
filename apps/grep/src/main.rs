//! ファイルを1行ずつ読み、パターンに合う行だけを出す。
//!
//! 例: `grep 3FE.D000 /memmap`
//! ファイル名が無ければ、標準入力を読む。Ctrl-D で終わる。
//! `.` はどの1文字にも当たる。ほかの文字はそのまま比べる。

#![no_std]
#![no_main]

use syscall::printf;

const LINE_MAX: usize = 128;

/// アプリの入口。
#[no_mangle]
pub extern "sysv64" fn _start(argc: i32, argv: *const *const u8) -> ! {
    if argc < 2 {
        printf(format_args!("usage: grep <pattern> [file]\n"));
        syscall::exit(1);
    }
    let pattern = unsafe { syscall::arg_bytes(*argv.add(1)) };
    let fd = if argc >= 3 {
        let path = unsafe { *argv.add(2) };
        match syscall::open(path, 0) {
            Ok(fd) => fd,
            Err(_) => {
                printf(format_args!("grep: cannot open\n"));
                syscall::exit(1);
            }
        }
    } else {
        syscall::FD_STDIN
    };

    let mut line = [0u8; LINE_MAX];
    let mut line_len = 0usize;
    let mut buf = [0u8; 64];
    loop {
        let got = match syscall::read(fd, &mut buf) {
            Ok(n) => n as usize,
            Err(_) => {
                printf(format_args!("grep: cannot read\n"));
                syscall::exit(1);
            }
        };
        if got == 0 {
            if line_len > 0 && matches(&line[..line_len], pattern) {
                print_line(&line[..line_len]);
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
                if matches(&line[..line_len], pattern) {
                    print_line(&line[..line_len]);
                }
                line_len = 0;
            } else if line_len < LINE_MAX {
                line[line_len] = c;
                line_len += 1;
            }
            i += 1;
        }
    }
    syscall::exit(0);
}

fn print_line(line: &[u8]) {
    let mut i = 0;
    while i < line.len() {
        let c = line[i];
        if c >= 0x20 && c <= 0x7e {
            printf(format_args!("{}", c as char));
        }
        i += 1;
    }
    printf(format_args!("\n"));
}

/// 行のどこかにパターンがあれば true。
fn matches(line: &[u8], pattern: &[u8]) -> bool {
    if pattern.is_empty() {
        return true;
    }
    let mut start = 0usize;
    while start < line.len() {
        if match_at(line, start, pattern) {
            return true;
        }
        start += 1;
    }
    false
}

fn match_at(line: &[u8], start: usize, pattern: &[u8]) -> bool {
    let mut i = 0usize;
    while i < pattern.len() {
        if start + i >= line.len() {
            return false;
        }
        let want = pattern[i];
        let got = line[start + i];
        if want != b'.' && want != got {
            return false;
        }
        i += 1;
    }
    true
}
