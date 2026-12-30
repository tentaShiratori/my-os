//! ファイルを開き、中身をターミナルへ出す。
//!
//! 引数が無ければ `/memmap` を読む。`@stdin` なら、キー入力を終わりまで出す。
//! ファイルのときは、これまでどおり先頭の3行だけを出す。

#![no_std]
#![no_main]

use syscall::printf;

/// アプリの入口。
#[no_mangle]
pub extern "sysv64" fn _start(argc: i32, argv: *const *const u8) -> ! {
    let path = if argc >= 2 {
        unsafe { *argv.add(1) }
    } else {
        b"/memmap\0".as_ptr()
    };
    let from_stdin = unsafe { path_is(path, b"@stdin") };
    let fd = match syscall::open(path, 0) {
        Ok(fd) => fd,
        Err(_) => {
            printf(format_args!("readfile: cannot open\n"));
            syscall::exit(1);
        }
    };

    let mut lines = 0usize;
    let mut buf = [0u8; 64];
    loop {
        let got = match syscall::read(fd, &mut buf) {
            Ok(n) => n as usize,
            Err(_) => {
                printf(format_args!("readfile: cannot read\n"));
                syscall::exit(1);
            }
        };
        if got == 0 {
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
                printf(format_args!("\n"));
                lines += 1;
                if !from_stdin && lines >= 3 {
                    syscall::exit(0);
                }
            } else if c >= 0x20 && c <= 0x7e {
                printf(format_args!("{}", c as char));
            }
            i += 1;
        }
    }
    if from_stdin || lines < 3 {
        printf(format_args!("\n"));
    }
    syscall::exit(0);
}

unsafe fn path_is(path: *const u8, want: &[u8]) -> bool {
    let mut i = 0usize;
    while i < want.len() {
        if *path.add(i) != want[i] {
            return false;
        }
        i += 1;
    }
    *path.add(want.len()) == 0
}
