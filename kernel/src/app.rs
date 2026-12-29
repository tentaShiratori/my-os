//! ディスク上のアプリを、高い仮想アドレスへ置いて実行する。
//!
//! アプリは `0xffff800000000000` にリンクしてある。
//! 低い番地のヒープへそのまま置くと、ファイルに書かれた番地と実行時の番地がずれる。
//! ページングで、リンク時と同じ番地から見えるようにする。

use crate::fat;
use crate::interrupt;
use crate::paging;
use alloc::vec::Vec;

const PT_LOAD: u32 = 1;
const APP_BASE: u64 = 0xffff_8000_0000_0000;

/// ファイルを探して実行する。見つかれば戻り値、無ければ `None`。
pub fn run(name: &str, args: &[&str]) -> Option<i32> {
    let file = fat::read_file(name)?;
    // メッセージ待ちのあとで割り込みが止まっていると、hlt で OS 全体が止まる。
    interrupt::enable();
    if file.len() >= 4 && file[0] == 0x7f && file[1] == b'E' && file[2] == b'L' && file[3] == b'F' {
        Some(run_elf(&file, args))
    } else {
        Some(run_raw(&file, args))
    }
}

fn run_raw(file: &[u8], args: &[&str]) -> i32 {
    if paging::map_app_range(APP_BASE, file.len() as u64).is_err() {
        return -1;
    }
    unsafe {
        core::ptr::copy_nonoverlapping(file.as_ptr(), APP_BASE as *mut u8, file.len());
    }
    let (argc, argv, _keep) = make_args(args);
    let start: extern "sysv64" fn(i32, *const *const u8) -> i32 =
        unsafe { core::mem::transmute(APP_BASE) };
    let ret = start(argc, argv);
    paging::unmap_app();
    ret
}

fn run_elf(file: &[u8], args: &[&str]) -> i32 {
    if file.len() < 64 {
        return -1;
    }
    // ET_EXEC で、最初の LOAD が高い番地にあること。
    if read_u16(file, 16) != 2 {
        return -1;
    }
    let entry = read_u64(file, 24);
    if entry < APP_BASE {
        return -1;
    }
    let phoff = read_u64(file, 32) as usize;
    let phentsize = read_u16(file, 54) as usize;
    let phnum = read_u16(file, 56) as usize;

    let mut i = 0;
    while i < phnum {
        let ph = phoff + i * phentsize;
        if ph + 56 > file.len() {
            paging::unmap_app();
            return -1;
        }
        if read_u32(file, ph) == PT_LOAD {
            let vaddr = read_u64(file, ph + 16);
            let memsz = read_u64(file, ph + 40);
            if vaddr < APP_BASE {
                paging::unmap_app();
                return -1;
            }
            // 写す前に、その番地が見えるようにする。
            if paging::map_app_range(vaddr, memsz).is_err() {
                paging::unmap_app();
                return -1;
            }
            let offset = read_u64(file, ph + 8) as usize;
            let filesz = read_u64(file, ph + 32) as usize;
            if offset + filesz <= file.len() {
                unsafe {
                    core::ptr::copy_nonoverlapping(
                        file.as_ptr().add(offset),
                        vaddr as *mut u8,
                        filesz,
                    );
                    if memsz as usize > filesz {
                        core::ptr::write_bytes(
                            (vaddr as *mut u8).add(filesz),
                            0,
                            memsz as usize - filesz,
                        );
                    }
                }
            }
        }
        i += 1;
    }

    let (argc, argv, _keep) = make_args(args);
    let start: extern "sysv64" fn(i32, *const *const u8) -> i32 =
        unsafe { core::mem::transmute(entry) };
    let ret = start(argc, argv);
    paging::unmap_app();
    ret
}

/// 引数の文字列と、そのポインタの並びを作る。
fn make_args<'a>(args: &[&'a str]) -> (i32, *const *const u8, (Vec<Vec<u8>>, Vec<*const u8>)) {
    let mut strings = Vec::new();
    let mut i = 0;
    while i < args.len() && i < 32 {
        let mut one = Vec::new();
        for byte in args[i].as_bytes() {
            one.push(*byte);
        }
        one.push(0);
        strings.push(one);
        i += 1;
    }
    let mut pointers = Vec::new();
    let mut i = 0;
    while i < strings.len() {
        pointers.push(strings[i].as_ptr());
        i += 1;
    }
    pointers.push(core::ptr::null());
    let argc = strings.len() as i32;
    let argv = pointers.as_ptr();
    (argc, argv, (strings, pointers))
}

fn read_u16(data: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([data[offset], data[offset + 1]])
}

fn read_u32(data: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        data[offset],
        data[offset + 1],
        data[offset + 2],
        data[offset + 3],
    ])
}

fn read_u64(data: &[u8], offset: usize) -> u64 {
    let mut bytes = [0u8; 8];
    let mut i = 0;
    while i < 8 {
        bytes[i] = data[offset + i];
        i += 1;
    }
    u64::from_le_bytes(bytes)
}
