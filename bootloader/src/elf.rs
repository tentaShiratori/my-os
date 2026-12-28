//! ごく単純な ELF64 ローダ。PT_LOAD のセグメントだけをメモリへ置く。

use core::ptr;
use r_efi::efi;

const EI_MAG0: u8 = 0x7f;
const ELFCLASS64: u8 = 2;
const ELFDATA2LSB: u8 = 1;
const ET_EXEC: u16 = 2;
const EM_X86_64: u16 = 62;
const PT_LOAD: u32 = 1;
const PAGE_SIZE: u64 = 4096;

#[repr(C)]
struct Elf64Header {
    e_ident: [u8; 16],
    e_type: u16,
    e_machine: u16,
    e_version: u32,
    e_entry: u64,
    e_phoff: u64,
    e_shoff: u64,
    e_flags: u32,
    e_ehsize: u16,
    e_phentsize: u16,
    e_phnum: u16,
    e_shentsize: u16,
    e_shnum: u16,
    e_shstrndx: u16,
}

#[repr(C)]
struct Elf64ProgramHeader {
    p_type: u32,
    p_flags: u32,
    p_offset: u64,
    p_vaddr: u64,
    p_paddr: u64,
    p_filesz: u64,
    p_memsz: u64,
    p_align: u64,
}

/// カーネル ELF を、リンク時に決めた番地へコピーし、入口アドレスを返す。
///
/// # Safety
///
/// `file_bytes` が ELF ファイル全体を指し、`boot_services` が使えること。
pub unsafe fn load_kernel(
    boot_services: *mut efi::BootServices,
    file_bytes: *const u8,
    file_size: usize,
) -> Result<u64, &'static str> {
    if file_size < core::mem::size_of::<Elf64Header>() {
        return Err("kernel.elf is too small");
    }

    let header = &*(file_bytes as *const Elf64Header);
    if header.e_ident[0] != EI_MAG0
        || header.e_ident[1] != b'E'
        || header.e_ident[2] != b'L'
        || header.e_ident[3] != b'F'
    {
        return Err("kernel.elf is not ELF");
    }
    if header.e_ident[4] != ELFCLASS64 || header.e_ident[5] != ELFDATA2LSB {
        return Err("kernel.elf is not 64-bit little endian");
    }
    if header.e_type != ET_EXEC || header.e_machine != EM_X86_64 {
        return Err("kernel.elf is not an x86-64 executable");
    }
    if header.e_phentsize as usize != core::mem::size_of::<Elf64ProgramHeader>() {
        return Err("unexpected program header size");
    }

    let mut min_addr = u64::MAX;
    let mut max_addr = 0u64;
    let mut found_load = false;

    for index in 0..header.e_phnum {
        let ph = program_header(file_bytes, header, index)?;
        if ph.p_type != PT_LOAD || ph.p_memsz == 0 {
            continue;
        }
        found_load = true;
        if ph.p_vaddr < min_addr {
            min_addr = ph.p_vaddr;
        }
        let end = ph.p_vaddr.saturating_add(ph.p_memsz);
        if end > max_addr {
            max_addr = end;
        }
    }

    if !found_load {
        return Err("kernel.elf has no loadable segment");
    }

    let load_start = align_down(min_addr, PAGE_SIZE);
    let load_end = align_up(max_addr, PAGE_SIZE);
    let page_count = ((load_end - load_start) / PAGE_SIZE) as usize;

    let mut allocated = load_start;
    let status = ((*boot_services).allocate_pages)(
        efi::ALLOCATE_ADDRESS,
        efi::LOADER_DATA,
        page_count,
        &mut allocated,
    );
    if status.is_error() {
        return Err("AllocatePages for kernel failed");
    }

    // 先に範囲を 0 で埋めてから、ファイル上の内容をコピーする。
    ptr::write_bytes(load_start as *mut u8, 0, (load_end - load_start) as usize);

    for index in 0..header.e_phnum {
        let ph = program_header(file_bytes, header, index)?;
        if ph.p_type != PT_LOAD || ph.p_filesz == 0 {
            continue;
        }
        if ph.p_offset.saturating_add(ph.p_filesz) > file_size as u64 {
            return Err("kernel.elf segment is out of range");
        }
        ptr::copy_nonoverlapping(
            file_bytes.add(ph.p_offset as usize),
            ph.p_vaddr as *mut u8,
            ph.p_filesz as usize,
        );
    }

    Ok(header.e_entry)
}

unsafe fn program_header(
    file_bytes: *const u8,
    header: &Elf64Header,
    index: u16,
) -> Result<&'static Elf64ProgramHeader, &'static str> {
    let offset = header.e_phoff as usize + (index as usize) * (header.e_phentsize as usize);
    Ok(&*(file_bytes.add(offset) as *const Elf64ProgramHeader))
}

fn align_down(value: u64, align: u64) -> u64 {
    value & !(align - 1)
}

fn align_up(value: u64, align: u64) -> u64 {
    (value + align - 1) & !(align - 1)
}
