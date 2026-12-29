//! ディスク上のアプリを読み、実行する。
//!
//! 先頭4バイトが ELF なら、セグメントをバッファへ写して入口を呼ぶ。
//! そうでなければ、読んだ先頭をそのまま呼ぶ。
//! 第18章では、リンク時の番地に読み込み先の先頭を足して呼ぶ。

use crate::fat;
use crate::interrupt;
use alloc::vec;
use alloc::vec::Vec;

const PT_LOAD: u32 = 1;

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
    let mut image = file.to_vec();
    let entry = image.as_mut_ptr();
    let (argc, argv, _keep) = make_args(args);
    let start: extern "sysv64" fn(i32, *const *const u8) -> i32 =
        unsafe { core::mem::transmute(entry) };
    start(argc, argv)
}

fn run_elf(file: &[u8], args: &[&str]) -> i32 {
    if file.len() < 64 {
        return -1;
    }
    let entry = read_u64(file, 24);
    let phoff = read_u64(file, 32) as usize;
    let phentsize = read_u16(file, 54) as usize;
    let phnum = read_u16(file, 56) as usize;

    let mut min_addr = u64::MAX;
    let mut max_addr = 0u64;
    let mut i = 0;
    while i < phnum {
        let ph = phoff + i * phentsize;
        if ph + 56 > file.len() {
            return -1;
        }
        if read_u32(file, ph) == PT_LOAD {
            let vaddr = read_u64(file, ph + 16);
            let memsz = read_u64(file, ph + 40);
            if vaddr < min_addr {
                min_addr = vaddr;
            }
            if vaddr + memsz > max_addr {
                max_addr = vaddr + memsz;
            }
        }
        i += 1;
    }
    if min_addr == u64::MAX || max_addr <= min_addr {
        return -1;
    }

    let size = (max_addr - min_addr) as usize;
    let mut image = vec![0u8; size];
    let base = image.as_mut_ptr() as u64;

    let mut i = 0;
    while i < phnum {
        let ph = phoff + i * phentsize;
        if read_u32(file, ph) == PT_LOAD {
            let offset = read_u64(file, ph + 8) as usize;
            let vaddr = read_u64(file, ph + 16);
            let filesz = read_u64(file, ph + 32) as usize;
            let dest = (vaddr - min_addr) as usize;
            if offset + filesz <= file.len() && dest + filesz <= image.len() {
                image[dest..dest + filesz].copy_from_slice(&file[offset..offset + filesz]);
            }
        }
        i += 1;
    }

    let (argc, argv, _keep) = make_args(args);
    // 入口も、読み込んだ先頭からの差で呼ぶ。
    let start_addr = base + (entry - min_addr);
    let start: extern "sysv64" fn(i32, *const *const u8) -> i32 =
        unsafe { core::mem::transmute(start_addr) };
    start(argc, argv)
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
