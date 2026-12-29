//! `/memmap` をメモリへ貼り、その内容を出す。
//!
//! 例: `mmap`

#![no_std]
#![no_main]

use syscall::printf;

/// アプリの入口。
#[no_mangle]
pub extern "sysv64" fn _start(_argc: i32, _argv: *const *const u8) -> ! {
    let fd = match syscall::open_path("/memmap", 0) {
        Ok(fd) => fd,
        Err(_) => {
            printf(format_args!("mmap: cannot open\n"));
            syscall::exit(1);
        }
    };
    let mut file_size = 0u64;
    let addr = match syscall::map_file(fd, &mut file_size) {
        Ok(addr) => addr,
        Err(_) => {
            printf(format_args!("mmap: cannot map\n"));
            syscall::exit(1);
        }
    };
    let mut i = 0u64;
    while i < file_size {
        let c = unsafe { *((addr as *const u8).add(i as usize)) };
        if c == b'\r' {
            i += 1;
            continue;
        }
        if c == b'\n' {
            printf(format_args!("\n"));
        } else if c >= 0x20 && c <= 0x7e {
            printf(format_args!("{}", c as char));
        }
        i += 1;
    }
    printf(format_args!("\nread from mapped file ({} bytes)\n", file_size));
    syscall::exit(0);
}
