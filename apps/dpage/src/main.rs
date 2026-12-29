//! デマンドページへファイルを読み、指定したバイトの個数を数える。
//!
//! 例: `dpage /kernel.elf 10`
//! 引数が無ければ `/memmap` の改行を数える。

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
    let want = if argc >= 3 {
        let text = unsafe { syscall::arg_bytes(*argv.add(2)) };
        syscall::parse_i64(text).unwrap_or(b'\n' as i64) as u8
    } else {
        b'\n'
    };

    let fd = match syscall::open(path, 0) {
        Ok(fd) => fd,
        Err(_) => {
            printf(format_args!("dpage: cannot open\n"));
            syscall::exit(1);
        }
    };

    let Ok(start) = syscall::demand_pages(1) else {
        syscall::exit(1);
    };
    let mut buf = start;
    let mut filled = 0usize;
    let mut total = 0usize;
    loop {
        let page = unsafe { core::slice::from_raw_parts_mut((buf as *mut u8).add(filled), 4096 - filled) };
        let got = match syscall::read(fd, page) {
            Ok(n) => n as usize,
            Err(_) => syscall::exit(1),
        };
        if got == 0 {
            break;
        }
        filled += got;
        total += got;
        if filled == 4096 {
            let Ok(next) = syscall::demand_pages(1) else {
                syscall::exit(1);
            };
            buf = next;
            filled = 0;
        }
    }

    let mut count = 0usize;
    let mut i = 0usize;
    while i < total {
        let b = unsafe { *((start as *const u8).add(i)) };
        if b == want {
            count += 1;
        }
        i += 1;
    }
    printf(format_args!("size = {} bytes\n", total));
    printf(format_args!("count = {}\n", count));
    syscall::exit(0);
}
