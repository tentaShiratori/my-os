//! 4階層のページテーブル。先頭 64GiB を、仮想アドレス = 物理アドレス で対応させる。
//!
//! 4KiB ページで 64GiB を張ると、ページテーブルだけで約 128MiB 必要になる。
//! 本と同じく 2MiB ページを使い、表を小さくする。階層は PML4 → PDPT → PD。

use core::arch::asm;
use core::ptr::{addr_of, addr_of_mut};

const ENTRY_COUNT: usize = 512;
const PAGE_DIR_COUNT: usize = 64;
const PAGE_SIZE_2M: u64 = 2 * 1024 * 1024;

#[repr(C, align(4096))]
struct PageTable {
    entries: [u64; ENTRY_COUNT],
}

impl PageTable {
    const fn new() -> Self {
        Self {
            entries: [0; ENTRY_COUNT],
        }
    }
}

static mut PML4: PageTable = PageTable::new();
static mut PDPT: PageTable = PageTable::new();
static mut PAGE_DIRS: [PageTable; PAGE_DIR_COUNT] = [const { PageTable::new() }; PAGE_DIR_COUNT];

/// 先頭 64GiB を恒等写像し、CR3 にページテーブルの番地を入れる。
pub fn init_identity() {
    unsafe {
        let pml4 = &mut *addr_of_mut!(PML4);
        let pdpt = &mut *addr_of_mut!(PDPT);
        let dirs = &mut *addr_of_mut!(PAGE_DIRS);
        let dirs_base = addr_of!(PAGE_DIRS) as u64;
        let dir_size = core::mem::size_of::<PageTable>() as u64;

        pml4.entries[0] = (addr_of!(PDPT) as u64) | 0x003;

        let mut i_pdpt = 0;
        while i_pdpt < PAGE_DIR_COUNT {
            pdpt.entries[i_pdpt] = (dirs_base + (i_pdpt as u64) * dir_size) | 0x003;
            let mut i_pd = 0;
            while i_pd < ENTRY_COUNT {
                let phys = (i_pdpt as u64) * 512 * PAGE_SIZE_2M + (i_pd as u64) * PAGE_SIZE_2M;
                // present, writable, 2MiB page
                dirs[i_pdpt].entries[i_pd] = phys | 0x083;
                i_pd += 1;
            }
            i_pdpt += 1;
        }

        asm!("mov cr3, {}", in(reg) addr_of!(PML4) as u64, options(nostack, preserves_flags));
    }
}

/// 64GiB より上の MMIO（QEMU の xHCI など）を、2MiB ページで恒等写像する。
pub fn map_2mib_identity(addr: u64) {
    let page = addr & !(PAGE_SIZE_2M - 1);
    let pml4_index = ((page >> 39) & 0x1ff) as usize;
    let pdpt_index = ((page >> 30) & 0x1ff) as usize;
    let pd_index = ((page >> 21) & 0x1ff) as usize;

    unsafe {
        let pml4 = &mut *addr_of_mut!(PML4);
        if pml4_index == 0 && pdpt_index < PAGE_DIR_COUNT {
            let dirs = &mut *addr_of_mut!(PAGE_DIRS);
            dirs[pdpt_index].entries[pd_index] = page | 0x083;
            return;
        }

        let pdpt = extra_pdpt(pml4, pml4_index);
        let pd = extra_pd(pdpt, pdpt_index);
        (*pd).entries[pd_index] = page | 0x083;
        asm!("mov cr3, {}", in(reg) addr_of!(PML4) as u64, options(nostack, preserves_flags));
    }
}

unsafe fn extra_pdpt(pml4: &mut PageTable, pml4_index: usize) -> *mut PageTable {
    let entry = pml4.entries[pml4_index];
    if entry & 1 != 0 {
        return (entry & !0xfff) as *mut PageTable;
    }
    let table = alloc_extra();
    pml4.entries[pml4_index] = (table as u64) | 0x003;
    table
}

unsafe fn extra_pd(pdpt: *mut PageTable, pdpt_index: usize) -> *mut PageTable {
    let entry = (*pdpt).entries[pdpt_index];
    if entry & 1 != 0 {
        return (entry & !0xfff) as *mut PageTable;
    }
    let table = alloc_extra();
    (*pdpt).entries[pdpt_index] = (table as u64) | 0x003;
    table
}

const EXTRA_TABLES: usize = 8;
static mut EXTRA: [PageTable; EXTRA_TABLES] = [const { PageTable::new() }; EXTRA_TABLES];
static mut EXTRA_USED: usize = 0;

unsafe fn alloc_extra() -> *mut PageTable {
    let used = EXTRA_USED;
    if used >= EXTRA_TABLES {
        return addr_of_mut!(EXTRA[0]);
    }
    EXTRA_USED = used + 1;
    let table = addr_of_mut!(EXTRA[used]);
    (*table).entries = [0; ENTRY_COUNT];
    table
}

/// いまのページテーブルの番地。タスク切り替えで保存する。
pub fn current_cr3() -> u64 {
    let value: u64;
    unsafe {
        core::arch::asm!("mov {}, cr3", out(reg) value, options(nomem, nostack, preserves_flags));
    }
    value
}

pub fn table_range() -> (u64, u64) {
    let start = addr_of!(PML4) as u64;
    let end = addr_of!(PAGE_DIRS) as u64 + core::mem::size_of::<[PageTable; PAGE_DIR_COUNT]>() as u64;
    (start, end)
}
