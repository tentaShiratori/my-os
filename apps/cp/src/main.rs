//! ファイルをコピーする。
//!
//! 例: `cp /memmap /abc`
//! 先のファイルは、無ければ作り、あれば先頭から上書きする。

#![no_std]
#![no_main]

use syscall::printf;

/// アプリの入口。
#[no_mangle]
pub extern "sysv64" fn _start(argc: i32, argv: *const *const u8) -> ! {
    if argc < 3 {
        printf(format_args!("usage: cp <src> <dest>\n"));
        syscall::exit(1);
    }
    let src = unsafe { *argv.add(1) };
    let dest = unsafe { *argv.add(2) };
    let fd_src = match syscall::open(src, syscall::O_RDONLY) {
        Ok(fd) => fd,
        Err(_) => {
            printf(format_args!("cp: cannot open source\n"));
            syscall::exit(1);
        }
    };
    let fd_dest = match syscall::open(dest, syscall::O_WRONLY | syscall::O_CREAT) {
        Ok(fd) => fd,
        Err(_) => {
            printf(format_args!("cp: cannot open dest\n"));
            syscall::exit(1);
        }
    };

    let mut buf = [0u8; 256];
    loop {
        let got = match syscall::read(fd_src, &mut buf) {
            Ok(n) => n as usize,
            Err(_) => {
                printf(format_args!("cp: cannot read\n"));
                syscall::exit(1);
            }
        };
        if got == 0 {
            break;
        }
        match syscall::put_bytes(fd_dest, &buf[..got]) {
            Ok(wrote) if wrote as usize == got => {}
            _ => {
                printf(format_args!("cp: cannot write\n"));
                syscall::exit(1);
            }
        }
    }
    syscall::exit(0);
}
