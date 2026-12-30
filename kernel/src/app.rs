//! ディスク上のアプリを、高い仮想アドレスへ置いてリング3で実行する。
//!
//! アプリは `0xffff800000000000` にリンクしてある。
//! リング3からは、user ビットの立ったページしか触れない。
//! 引数はカーネルのヒープではなく、アプリから見えるページへ置く。

use crate::fat;
use crate::interrupt;
use crate::paging;
use crate::segment;
use core::arch::naked_asm;

const PT_LOAD: u32 = 1;
const APP_BASE: u64 = 0xffff_8000_0000_0000;
/// アプリのスタック。32KiB。ファイルマップはこの下へ伸びる。
const STACK_PAGE: u64 = 0xffff_ffff_ffff_7000;
const STACK_BYTES: u64 = 8 * 0x1000;
/// 引数のページ。ポインタの並びと文字列を置く。
const ARG_PAGE: u64 = 0xffff_ffff_ffff_f000;
/// スタックの先頭。最初の push で STACK_PAGE の末尾へ書く。
const STACK_TOP: u64 = 0xffff_ffff_ffff_f000 - 8;

const CACHE_MAX: usize = 8;
static mut CACHE_NAME: [[u8; 32]; CACHE_MAX] = [[0; 32]; CACHE_MAX];
static mut CACHE_LEN: [usize; CACHE_MAX] = [0; CACHE_MAX];
static mut CACHE_PML4: [u64; CACHE_MAX] = [0; CACHE_MAX];
static mut CACHE_ENTRY: [u64; CACHE_MAX] = [0; CACHE_MAX];
static mut CACHE_END: [u64; CACHE_MAX] = [0; CACHE_MAX];
static mut CACHE_COUNT: usize = 0;

/// ファイルを探して実行する。見つかれば、終了コード。無ければ `None`。
/// アプリは終了システムコールで、ここへ戻ってくる。
pub fn run(name: &str, args: &[&str]) -> Option<i32> {
    let file = load_app(name)?;
    // メッセージ待ちのあとで割り込みが止まっていると、アプリ中の割り込みも止まる。
    interrupt::enable();
    // ELF 以外はリング0で動いてしまうので、実行しない。
    if file.len() < 4 || file[0] != 0x7f || file[1] != b'E' || file[2] != b'L' || file[3] != b'F' {
        return Some(-1);
    }
    crate::task::open_stdio();
    let ret = run_elf(&file, args);
    crate::task::close_all_files();
    Some(ret)
}

/// 指定のパスを探す。`/` が無い名前は、`/apps` の中も探す。
fn load_app(name: &str) -> Option<alloc::vec::Vec<u8>> {
    if let Some(file) = fat::read_file(name) {
        return Some(file);
    }
    let bytes = name.as_bytes();
    let mut has_slash = false;
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'/' {
            has_slash = true;
            break;
        }
        i += 1;
    }
    if has_slash {
        return None;
    }
    let mut path = [0u8; 32];
    let prefix = b"/apps/";
    if prefix.len() + bytes.len() >= path.len() {
        return None;
    }
    path[..prefix.len()].copy_from_slice(prefix);
    path[prefix.len()..prefix.len() + bytes.len()].copy_from_slice(bytes);
    let text = unsafe { core::str::from_utf8_unchecked(&path[..prefix.len() + bytes.len()]) };
    fat::read_file(text)
}

fn run_elf(file: &[u8], args: &[&str]) -> i32 {
    let Some((entry, vaddr_end, template)) = load_template(file) else {
        return -1;
    };
    let Ok(pml4) = paging::new_task_pml4() else {
        return -1;
    };
    crate::task::set_current_cr3(pml4);
    paging::load_cr3(pml4);
    if paging::copy_app_maps(pml4, template).is_err() {
        paging::unmap_app();
        crate::task::set_current_cr3(paging::os_pml4());
        paging::reset_cr3();
        crate::memory::free(pml4, 1);
        return -1;
    }
    let page_end = (vaddr_end + 4095) & !0xfff;
    crate::task::set_dpaging(page_end, page_end);
    crate::task::reset_file_maps();
    let ret = start_user(entry, args);
    paging::unmap_app();
    crate::task::set_current_cr3(paging::os_pml4());
    paging::reset_cr3();
    crate::memory::free(pml4, 1);
    ret
}

/// 同じアプリの2回目以降は、読み込んだページテーブルを使い回す。
fn load_template(file: &[u8]) -> Option<(u64, u64, u64)> {
    // 呼び出し側はファイルの中身だけを渡す。名前は直前に読んだパスでは無いので、
    // 中身の先頭と長さで見分ける。
    if let Some(found) = cache_find(file) {
        return Some(found);
    }
    let Ok(template) = paging::new_task_pml4() else {
        return None;
    };
    paging::begin_template();
    paging::load_cr3(template);
    let loaded = load_elf_pages(file);
    let _ = paging::end_template();
    paging::reset_cr3();
    let (entry, vaddr_end) = loaded?;
    cache_store(file, template, entry, vaddr_end);
    Some((entry, vaddr_end, template))
}

fn cache_find(file: &[u8]) -> Option<(u64, u64, u64)> {
    unsafe {
        let mut i = 0;
        while i < CACHE_COUNT {
            if cache_matches(i, file) {
                return Some((CACHE_ENTRY[i], CACHE_END[i], CACHE_PML4[i]));
            }
            i += 1;
        }
    }
    None
}

fn cache_matches(index: usize, file: &[u8]) -> bool {
    unsafe {
        let n = if file.len() < 32 { file.len() } else { 32 };
        if CACHE_LEN[index] != file.len() {
            return false;
        }
        let mut i = 0;
        while i < n {
            if CACHE_NAME[index][i] != file[i] {
                return false;
            }
            i += 1;
        }
        true
    }
}

fn cache_store(file: &[u8], pml4: u64, entry: u64, vaddr_end: u64) {
    unsafe {
        if CACHE_COUNT >= CACHE_MAX {
            return;
        }
        let slot = CACHE_COUNT;
        let n = if file.len() < 32 { file.len() } else { 32 };
        let mut i = 0;
        while i < n {
            CACHE_NAME[slot][i] = file[i];
            i += 1;
        }
        CACHE_LEN[slot] = file.len();
        CACHE_PML4[slot] = pml4;
        CACHE_ENTRY[slot] = entry;
        CACHE_END[slot] = vaddr_end;
        CACHE_COUNT += 1;
    }
}

fn load_elf_pages(file: &[u8]) -> Option<(u64, u64)> {
    if file.len() < 64 {
        return None;
    }
    // ET_EXEC で、最初の LOAD が高い番地にあること。
    if read_u16(file, 16) != 2 {
        return None;
    }
    let entry = read_u64(file, 24);
    if entry < APP_BASE {
        return None;
    }
    let phoff = read_u64(file, 32) as usize;
    let phentsize = read_u16(file, 54) as usize;
    let phnum = read_u16(file, 56) as usize;
    let mut vaddr_end = APP_BASE;

    let mut i = 0;
    while i < phnum {
        let ph = phoff + i * phentsize;
        if ph + 56 > file.len() {
            return None;
        }
        if read_u32(file, ph) == PT_LOAD {
            let vaddr = read_u64(file, ph + 16);
            let memsz = read_u64(file, ph + 40);
            if vaddr < APP_BASE {
                return None;
            }
            if paging::map_app_range(vaddr, memsz).is_err() {
                return None;
            }
            let end = vaddr.saturating_add(memsz);
            if end > vaddr_end {
                vaddr_end = end;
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

    Some((entry, vaddr_end))
}

/// スタックと引数を用意し、リング3へ移る。
fn start_user(entry: u64, args: &[&str]) -> i32 {
    if paging::map_app_range(STACK_PAGE, STACK_BYTES).is_err()
        || paging::map_app_range(ARG_PAGE, 4096).is_err()
    {
        return -1;
    }
    let argc = write_args(args);
    let mut os_stack = 0u64;
    crate::task::set_os_stack_slot(core::ptr::addr_of_mut!(os_stack) as u64);
    // rdi=argc, rsi=argv。リング3の入口がこの約束で受け取る。
    let ret = call_app(
        argc,
        ARG_PAGE,
        segment::APP_SS as u64,
        segment::APP_CS as u64,
        entry,
        STACK_TOP,
        core::ptr::addr_of_mut!(os_stack),
    );
    crate::task::set_os_stack_slot(0);
    ret
}

/// 引数を、アプリから見えるページへ写す。戻り値は argc。
fn write_args(args: &[&str]) -> i32 {
    unsafe {
        core::ptr::write_bytes(ARG_PAGE as *mut u8, 0, 4096);
    }
    let mut argc = 0usize;
    let mut text_at = ARG_PAGE + 33 * 8;
    let mut i = 0;
    while i < args.len() && argc < 32 {
        let bytes = args[i].as_bytes();
        let need = bytes.len() + 1;
        // ARG_PAGE は番地のいちばん上付近なので、足し算ではなく差で見る。
        if text_at - ARG_PAGE + need as u64 > 4096 {
            break;
        }
        unsafe {
            let slot = (ARG_PAGE as *mut u64).add(argc);
            *slot = text_at;
            core::ptr::copy_nonoverlapping(bytes.as_ptr(), text_at as *mut u8, bytes.len());
            *(text_at as *mut u8).add(bytes.len()) = 0;
        }
        text_at += need as u64;
        argc += 1;
        i += 1;
    }
    unsafe {
        *(ARG_PAGE as *mut u64).add(argc) = 0;
    }
    argc as i32
}

/// スタックに SS, RSP, CS, RIP を積み、far return でリング3へ移る。
/// 第1引数と第2引数は、すでに RDI と RSI に入っている。
/// 終了システムコールは、保存した OS スタックへ戻り、ここから呼び出し元へ返る。
#[unsafe(naked)]
extern "sysv64" fn call_app(
    _argc: i32,
    _argv: u64,
    _ss: u64,
    _cs: u64,
    _rip: u64,
    _rsp: u64,
    _os_stack: *mut u64,
) -> i32 {
    naked_asm!(
        // アプリは呼び出し側が残すレジスタを壊す。戻ったあとに元へ戻す。
        "push rbx",
        "push rbp",
        "push r12",
        "push r13",
        "push r14",
        "push r15",
        // 6 個積んだので、第7引数は戻り先の 48 バイト先にある。
        "mov rax, [rsp+56]",
        "mov [rax], rsp",
        "push rdx", // SS
        "push r9",  // RSP
        "push rcx", // CS
        "push r8",  // RIP
        "retfq",
    );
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
