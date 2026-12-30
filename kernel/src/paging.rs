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
        // WP を立てる。立っていないと、カーネルが読み取り専用ページへ書けてしまう。
        let mut cr0: u64;
        asm!("mov {}, cr0", out(reg) cr0, options(nomem, nostack, preserves_flags));
        cr0 |= 1 << 16;
        asm!("mov cr0, {}", in(reg) cr0, options(nostack, preserves_flags));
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

/// OS が最初に作ったページテーブル。
pub fn os_pml4() -> u64 {
    addr_of!(PML4) as u64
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

/// アプリ用に確保したフレーム。終わったらまとめて返す。
/// `large` の 3MiB は約 768 ページなので、余裕を持って 2048 にする。
pub const APP_FRAME_MAX: usize = 2048;

/// タスクごとのページテーブルを作る。下位 256 個だけ OS 用から写す。
/// 上位はアプリ専用なので、同じ仮想アドレスでもタスクごとに別の物理ページになる。
pub fn new_task_pml4() -> Result<u64, &'static str> {
    let frame = crate::memory::allocate(1)?;
    unsafe {
        core::ptr::write_bytes(frame as *mut u8, 0, 4096);
        let src = addr_of!(PML4) as *const u64;
        let dst = frame as *mut u64;
        let mut i = 0;
        while i < 256 {
            *dst.add(i) = *src.add(i);
            i += 1;
        }
    }
    Ok(frame)
}

/// CR3 を切り替える。
pub fn load_cr3(pml4: u64) {
    unsafe {
        asm!("mov cr3, {}", in(reg) pml4, options(nostack, preserves_flags));
    }
}

/// OS 用のページテーブルへ戻す。
pub fn reset_cr3() {
    load_cr3(os_pml4());
}

/// 仮想アドレス `virt` から `bytes` バイト分を、4KiB ページで用意する。
/// 先に対応を作らないと、高い番地へ書いた時点でページフォルトになる。
pub fn map_app_range(virt: u64, bytes: u64) -> Result<(), &'static str> {
    if bytes == 0 {
        return Ok(());
    }
    let start = virt & !0xfff;
    // いちばん上のページ 0xfffffffffffff000 では、足し算が桁あふれする。
    // 終わりの番地ではなく、最後のページ番号で止める。
    let last = virt.saturating_add(bytes - 1) & !0xfff;
    let mut page = start;
    loop {
        map_app_page(page)?;
        if page == last {
            break;
        }
        page += 4096;
    }
    // さっきまで「無い」と覚えていた対応を捨てる。
    unsafe {
        asm!("mov cr3, {}", in(reg) current_cr3(), options(nostack, preserves_flags));
    }
    Ok(())
}

fn map_app_page(virt: u64) -> Result<(), &'static str> {
    let pml4 = current_cr3() & !0xfff;
    let i4 = ((virt >> 39) & 0x1ff) as usize;
    let i3 = ((virt >> 30) & 0x1ff) as usize;
    let i2 = ((virt >> 21) & 0x1ff) as usize;
    let i1 = ((virt >> 12) & 0x1ff) as usize;
    unsafe {
        let pdpt = next_table(pml4, i4)?;
        let pd = next_table(pdpt, i3)?;
        let pt = next_table(pd, i2)?;
        let entry = (pt as *mut u64).add(i1);
        // 隣のセグメントが同じページを使うことがある。二度は確保しない。
        if *entry & 1 != 0 {
            return Ok(());
        }
        let frame = crate::memory::allocate(1)?;
        core::ptr::write_bytes(frame as *mut u8, 0, 4096);
        if !remember_frame(frame) {
            crate::memory::free(frame, 1);
            return Err("app frames");
        }
        // present, writable, user。リング3から触れるようにする。
        *entry = frame | 0x007;
    }
    Ok(())
}

/// 表が無ければ新しく作り、その番地を返す。
unsafe fn next_table(table: u64, index: usize) -> Result<u64, &'static str> {
    let entry = (table as *mut u64).add(index);
    if *entry & 1 != 0 {
        // 途中の表も、リング3から辿れるように user を足す。
        *entry |= 0x004;
        return Ok(*entry & !0xfff);
    }
    let frame = crate::memory::allocate(1)?;
    core::ptr::write_bytes(frame as *mut u8, 0, 4096);
    if !remember_frame(frame) {
        crate::memory::free(frame, 1);
        return Err("app frames");
    }
    *entry = frame | 0x007;
    Ok(frame)
}

/// テンプレートの読み込み中は、フレームをタスクではなく保管側へ覚える。
static mut KEEP_TEMPLATE: bool = false;
static mut TEMPLATE_FRAMES: [u64; APP_FRAME_MAX] = [0; APP_FRAME_MAX];
static mut TEMPLATE_LEN: usize = 0;

fn remember_frame(frame: u64) -> bool {
    unsafe {
        if KEEP_TEMPLATE {
            if TEMPLATE_LEN >= APP_FRAME_MAX {
                return false;
            }
            TEMPLATE_FRAMES[TEMPLATE_LEN] = frame;
            TEMPLATE_LEN += 1;
            true
        } else {
            crate::task::push_app_frame(frame)
        }
    }
}

/// これ以降に確保するフレームを、共有用の保管へ回す。
pub fn begin_template() {
    unsafe {
        KEEP_TEMPLATE = true;
        TEMPLATE_LEN = 0;
    }
}

/// 保管をやめ、いまの CR3 をテンプレートとして返す。
pub fn end_template() -> u64 {
    unsafe {
        KEEP_TEMPLATE = false;
    }
    current_cr3()
}

/// 1ページだけ用意する。すでにあれば何もしない。
pub fn map_one_page(virt: u64) -> Result<(), &'static str> {
    map_app_page(virt & !0xfff)?;
    unsafe {
        asm!("invlpg [{}]", in(reg) (virt & !0xfff), options(nostack, preserves_flags));
    }
    Ok(())
}

/// 読み取り専用で共有しているページを、書き込み用に1枚コピーする。
pub fn copy_one_page(virt: u64) -> Result<(), &'static str> {
    let page = virt & !0xfff;
    let frame = crate::memory::allocate(1)?;
    unsafe {
        core::ptr::copy_nonoverlapping(page as *const u8, frame as *mut u8, 4096);
    }
    if !crate::task::push_app_frame(frame) {
        crate::memory::free(frame, 1);
        return Err("app frames");
    }
    set_leaf(page, frame | 0x007)?;
    unsafe {
        asm!("invlpg [{}]", in(reg) page, options(nostack, preserves_flags));
    }
    Ok(())
}

fn set_leaf(virt: u64, value: u64) -> Result<(), &'static str> {
    let pml4 = current_cr3() & !0xfff;
    let i4 = ((virt >> 39) & 0x1ff) as usize;
    let i3 = ((virt >> 30) & 0x1ff) as usize;
    let i2 = ((virt >> 21) & 0x1ff) as usize;
    let i1 = ((virt >> 12) & 0x1ff) as usize;
    unsafe {
        let e4 = *(pml4 as *const u64).add(i4);
        if e4 & 1 == 0 {
            return Err("no pml4");
        }
        let e3 = *((e4 & !0xfff) as *const u64).add(i3);
        if e3 & 1 == 0 {
            return Err("no pdpt");
        }
        let e2 = *((e3 & !0xfff) as *const u64).add(i2);
        if e2 & 1 == 0 {
            return Err("no pd");
        }
        *((e2 & !0xfff) as *mut u64).add(i1) = value;
    }
    Ok(())
}

/// 上位のページテーブルを浅く複製する。末端のページは読み取り専用で共有する。
pub fn copy_app_maps(dest_pml4: u64, src_pml4: u64) -> Result<(), &'static str> {
    copy_level(dest_pml4, src_pml4, 4, 256)
}

fn copy_level(dest: u64, src: u64, level: u8, start: usize) -> Result<(), &'static str> {
    let mut i = start;
    while i < 512 {
        let src_entry = unsafe { *((src as *const u64).add(i)) };
        if src_entry & 1 != 0 {
            if level == 1 {
                // 書き込みビットを落として共有する。
                unsafe {
                    *((dest as *mut u64).add(i)) = (src_entry | 0x005) & !0x002;
                }
            } else {
                let frame = crate::memory::allocate(1)?;
                unsafe {
                    core::ptr::write_bytes(frame as *mut u8, 0, 4096);
                }
                if !crate::task::push_app_frame(frame) {
                    crate::memory::free(frame, 1);
                    return Err("app frames");
                }
                unsafe {
                    *((dest as *mut u64).add(i)) = frame | 0x007;
                }
                copy_level(frame, src_entry & !0xfff, level - 1, 0)?;
            }
        }
        i += 1;
    }
    Ok(())
}

/// アプリが使ったページと表を外し、フレームを返す。
/// 共有している読み取り専用ページは、保管側が持ち続けるので返さない。
pub fn unmap_app() {
    let pml4 = current_cr3() & !0xfff;
    unsafe {
        // アプリ本体は 256 番、スタックと引数は 511 番。
        *(pml4 as *mut u64).add(256) = 0;
        *(pml4 as *mut u64).add(511) = 0;
        crate::task::free_app_frames();
        core::arch::asm!("mov cr3, {}", in(reg) pml4, options(nostack, preserves_flags));
    }
}
