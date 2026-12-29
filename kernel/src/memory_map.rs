//! UEFI メモリマップをカーネル側へコピーして読む。
//!
//! ブートローダが渡したバッファは、あとで空きメモリとして再利用され得る。
//! 先に自分の配列へ写してから使う。

use common::MemoryMap;
use core::ptr::addr_of_mut;

const MAP_BUF_SIZE: usize = 64 * 1024;

/// UEFI のメモリディスクリプタ。次の件へは `descriptor_size` だけ進む。
#[repr(C)]
#[derive(Clone, Copy)]
pub struct MemoryDescriptor {
    pub type_: u32,
    pub physical_start: u64,
    pub virtual_start: u64,
    pub number_of_pages: u64,
    pub attribute: u64,
}

pub const EFI_BOOT_SERVICES_CODE: u32 = 3;
pub const EFI_BOOT_SERVICES_DATA: u32 = 4;
pub const EFI_CONVENTIONAL_MEMORY: u32 = 7;

static mut MAP_BUF: [u8; MAP_BUF_SIZE] = [0; MAP_BUF_SIZE];
static mut MAP_BYTES: usize = 0;
static mut MAP_DESC_SIZE: usize = 0;

/// ブートローダのメモリマップを、カーネルの静的領域へコピーする。
pub fn copy_from_boot(memory_map: &MemoryMap) -> Result<(), &'static str> {
    if memory_map.buffer.is_null() || memory_map.descriptor_size == 0 {
        return Err("memory map is empty");
    }
    if memory_map.bytes > MAP_BUF_SIZE {
        return Err("memory map is too large");
    }

    unsafe {
        core::ptr::copy_nonoverlapping(
            memory_map.buffer,
            addr_of_mut!(MAP_BUF) as *mut u8,
            memory_map.bytes,
        );
        MAP_BYTES = memory_map.bytes;
        MAP_DESC_SIZE = memory_map.descriptor_size;
    }
    Ok(())
}

pub fn bytes() -> usize {
    unsafe { MAP_BYTES }
}

pub fn descriptor_size() -> usize {
    unsafe { MAP_DESC_SIZE }
}

pub fn buffer_range() -> (u64, u64) {
    let start = addr_of_mut!(MAP_BUF) as u64;
    (start, start + MAP_BUF_SIZE as u64)
}

pub fn descriptor_count() -> usize {
    let size = descriptor_size();
    if size == 0 {
        0
    } else {
        bytes() / size
    }
}

pub fn descriptor(index: usize) -> Option<MemoryDescriptor> {
    if index >= descriptor_count() {
        return None;
    }
    let size = descriptor_size();
    unsafe {
        let ptr = (addr_of_mut!(MAP_BUF) as *const u8).add(index * size);
        Some(core::ptr::read_unaligned(ptr as *const MemoryDescriptor))
    }
}

/// カーネルが空きとして使ってよい種類か。
pub fn is_available(type_: u32) -> bool {
    type_ == EFI_BOOT_SERVICES_CODE
        || type_ == EFI_BOOT_SERVICES_DATA
        || type_ == EFI_CONVENTIONAL_MEMORY
}

pub fn type_name(type_: u32) -> &'static str {
    match type_ {
        0 => "Reserved",
        1 => "LoaderCode",
        2 => "LoaderData",
        3 => "BootServicesCode",
        4 => "BootServicesData",
        5 => "RuntimeServicesCode",
        6 => "RuntimeServicesData",
        7 => "Conventional",
        8 => "Unusable",
        9 => "ACPIReclaim",
        10 => "ACPINVS",
        11 => "MMIO",
        12 => "MMIOPort",
        13 => "PalCode",
        14 => "Persistent",
        _ => "Unknown",
    }
}
