//! 割り込みの受け付け。IDT を作り、xHCI 用の入口を登録する。
//!
//! C++ では `__attribute__((interrupt))` がレジスタ退避と `iret` を付けてくれる。
//! Rust の安定版には同じ属性が無いので、入口だけを短いアセンブリで書き、
//! 本体は普通の Rust 関数にする。

use crate::printk;
use core::arch::{asm, naked_asm};
use core::ptr::addr_of;

const IDT_LEN: usize = 256;
/// xHCI の割り込みに使うベクタ番号。
pub const XHCI_VECTOR: u8 = 0x40;
/// Local APIC タイマの割り込みに使うベクタ番号。
pub const TIMER_VECTOR: u8 = 0x41;

const APIC_EOI: u64 = 0xfee0_00b0;
const APIC_ID: u64 = 0xfee0_0020;
const APIC_SVR: u64 = 0xfee0_00f0;

/// IDT の1件。64ビットの割り込みゲートは 16 バイト。
#[repr(C)]
#[derive(Clone, Copy)]
struct IdtEntry {
    offset_low: u16,
    selector: u16,
    ist: u8,
    type_attr: u8,
    offset_mid: u16,
    offset_high: u32,
    reserved: u32,
}

impl IdtEntry {
    const fn empty() -> Self {
        Self {
            offset_low: 0,
            selector: 0,
            ist: 0,
            type_attr: 0,
            offset_high: 0,
            offset_mid: 0,
            reserved: 0,
        }
    }

    fn set_handler(&mut self, handler: u64, selector: u16) {
        self.offset_low = handler as u16;
        self.selector = selector;
        self.ist = 0;
        // present=1, DPL=0, type=14（割り込みゲート）
        self.type_attr = 0x8e;
        self.offset_mid = (handler >> 16) as u16;
        self.offset_high = (handler >> 32) as u32;
        self.reserved = 0;
    }
}

/// lidt に渡す 10 バイトの入れ物。
#[repr(C, packed)]
struct Idtr {
    limit: u16,
    base: u64,
}

static mut IDT: [IdtEntry; IDT_LEN] = [IdtEntry::empty(); IDT_LEN];

/// 割り込みを止める。
pub fn disable() {
    unsafe {
        asm!("cli", options(nomem, nostack));
    }
}

/// 割り込みを許可する。
pub fn enable() {
    unsafe {
        asm!("sti", options(nomem, nostack));
    }
}

/// 割り込みが許可されているか。フラグレジスタの IF ビットを見る。
pub fn enabled() -> bool {
    let flags: u64;
    unsafe {
        asm!("pushfq", "pop {}", out(reg) flags, options(nomem, preserves_flags));
    }
    flags & 0x200 != 0
}

/// 割り込みを許可してから、次の割り込みまで CPU を休ませる。
/// `sti` の直後の `hlt` は、その間に割り込みを取りこぼさない組み合わせ。
pub fn enable_and_halt() {
    unsafe {
        asm!("sti", "hlt", options(nomem, nostack));
    }
}

/// Local APIC の ID。MSI の届け先に使う。
pub fn local_apic_id() -> u8 {
    let value = unsafe { read_mmio_u32(APIC_ID) };
    (value >> 24) as u8
}

/// 割り込み処理の終わりを Local APIC へ知らせる。
pub fn notify_end_of_interrupt() {
    unsafe {
        write_mmio_u32(APIC_EOI, 0);
    }
}

/// IDT を作り、xHCI 用の入口を登録して CPU に読み込ませる。
pub fn init(code_selector: u16) {
    disable();
    mask_pic();
    enable_local_apic();

    unsafe {
        let idt = &mut *core::ptr::addr_of_mut!(IDT);
        let mut i = 0;
        while i < IDT_LEN {
            idt[i].set_handler(default_handler as *const () as u64, code_selector);
            i += 1;
        }
        idt[XHCI_VECTOR as usize].set_handler(xhci_handler as *const () as u64, code_selector);
        idt[TIMER_VECTOR as usize].set_handler(timer_handler as *const () as u64, code_selector);
        // syscall の入口は、割り込みを止めたまま OS のスタックへ移る。
        // そのあとで割り込みを戻すので、タイマはいまのタスクのスタックを使える。
        // 専用スタックは1本しかなく、切り替えの途中で次のタイマが上書きしてしまう。
        register_exceptions(&mut *idt, code_selector);

        let idtr = Idtr {
            limit: (core::mem::size_of::<[IdtEntry; IDT_LEN]>() - 1) as u16,
            base: addr_of!(IDT) as u64,
        };
        asm!("lidt [{}]", in(reg) &idtr, options(readonly, nostack, preserves_flags));
    }
}

/// 8259 PIC を全部マスクする。これ以降の外部割り込みは Local APIC 経由にする。
fn mask_pic() {
    unsafe {
        outb(0xa1, 0xff);
        outb(0x21, 0xff);
    }
}

/// Local APIC をソフトウェアから使える状態にする。
fn enable_local_apic() {
    unsafe {
        let svr = read_mmio_u32(APIC_SVR);
        // ビット8がソフトウェア許可。スプリアス割り込みのベクタは 0xff にしておく。
        write_mmio_u32(APIC_SVR, (svr | 0x100) & !0xff | 0xff);
    }
}

/// 登録していない割り込みが来たときの入口。何もせず戻る。
#[unsafe(naked)]
extern "C" fn default_handler() {
    naked_asm!("iretq");
}

/// 例外の入口を IDT に登録する。
/// エラーコード付きは 8, 10-14, 17。それ以外は CPU がエラーコードを積まない。
fn register_exceptions(idt: &mut [IdtEntry; IDT_LEN], code_selector: u16) {
    idt[0].set_handler(exc0 as *const () as u64, code_selector);
    idt[1].set_handler(exc1 as *const () as u64, code_selector);
    idt[3].set_handler(exc3 as *const () as u64, code_selector);
    idt[4].set_handler(exc4 as *const () as u64, code_selector);
    idt[5].set_handler(exc5 as *const () as u64, code_selector);
    idt[6].set_handler(exc6 as *const () as u64, code_selector);
    idt[7].set_handler(exc7 as *const () as u64, code_selector);
    idt[8].set_handler(exc8 as *const () as u64, code_selector);
    idt[10].set_handler(exc10 as *const () as u64, code_selector);
    idt[11].set_handler(exc11 as *const () as u64, code_selector);
    idt[12].set_handler(exc12 as *const () as u64, code_selector);
    idt[13].set_handler(exc13 as *const () as u64, code_selector);
    idt[14].set_handler(pf_entry as *const () as u64, code_selector);
    idt[16].set_handler(exc16 as *const () as u64, code_selector);
    idt[17].set_handler(exc17 as *const () as u64, code_selector);
    idt[18].set_handler(exc18 as *const () as u64, code_selector);
    idt[19].set_handler(exc19 as *const () as u64, code_selector);
    idt[20].set_handler(exc20 as *const () as u64, code_selector);
}

macro_rules! exception_no_error {
    ($name:ident, $vector:expr) => {
        #[unsafe(naked)]
        extern "C" fn $name() {
            naked_asm!(
                "mov rdi, rsp",
                "mov rsi, 0",
                "mov rdx, {vector}",
                "call {handler}",
                // 戻り値が 0 以外なら、アプリを終えて OS のスタックへ戻る。
                "test rax, rax",
                "jz 2f",
                "mov rsp, rax",
                "pop r15",
                "pop r14",
                "pop r13",
                "pop r12",
                "pop rbp",
                "pop rbx",
                "mov eax, 139",
                "sti",
                "ret",
                "2:",
                "hlt",
                "jmp 2b",
                vector = const $vector,
                handler = sym on_exception,
            );
        }
    };
}

macro_rules! exception_with_error {
    ($name:ident, $vector:expr) => {
        #[unsafe(naked)]
        extern "C" fn $name() {
            naked_asm!(
                "mov rdi, rsp",
                "mov rsi, 1",
                "mov rdx, {vector}",
                "call {handler}",
                // 戻り値が 0 以外なら、アプリを終えて OS のスタックへ戻る。
                "test rax, rax",
                "jz 2f",
                "mov rsp, rax",
                "pop r15",
                "pop r14",
                "pop r13",
                "pop r12",
                "pop rbp",
                "pop rbx",
                "mov eax, 139",
                "sti",
                "ret",
                "2:",
                "hlt",
                "jmp 2b",
                vector = const $vector,
                handler = sym on_exception,
            );
        }
    };
}

exception_no_error!(exc0, 0);
exception_no_error!(exc1, 1);
exception_no_error!(exc3, 3);
exception_no_error!(exc4, 4);
exception_no_error!(exc5, 5);
exception_no_error!(exc6, 6);
exception_no_error!(exc7, 7);
exception_with_error!(exc8, 8);
exception_with_error!(exc10, 10);
exception_with_error!(exc11, 11);
exception_with_error!(exc12, 12);
exception_with_error!(exc13, 13);
/// ページフォルト。直せるときは、保存したレジスタで命令をやり直す。
#[unsafe(naked)]
extern "C" fn pf_entry() {
    naked_asm!(
        "push rax",
        "push rbx",
        "push rcx",
        "push rdx",
        "push rsi",
        "push rdi",
        "push rbp",
        "push r8",
        "push r9",
        "push r10",
        "push r11",
        "push r12",
        "push r13",
        "push r14",
        "push r15",
        // 15 個積むと 8 バイトずれる。呼び出しの前に 16 バイト境界へ戻す。
        "sub rsp, 8",
        "mov rdi, [rsp + 128]",
        "mov rsi, cr2",
        "mov rdx, [rsp + 144]",
        "call {handler}",
        "add rsp, 8",
        "cmp rax, 0",
        "je 2f",
        "cmp rax, 1",
        "je 3f",
        "hlt",
        "jmp 5f",
        "2:",
        "pop r15",
        "pop r14",
        "pop r13",
        "pop r12",
        "pop r11",
        "pop r10",
        "pop r9",
        "pop r8",
        "pop rbp",
        "pop rdi",
        "pop rsi",
        "pop rdx",
        "pop rcx",
        "pop rbx",
        "pop rax",
        "add rsp, 8",
        "iretq",
        "3:",
        "call {os_stack}",
        "mov rsp, rax",
        "pop r15",
        "pop r14",
        "pop r13",
        "pop r12",
        "pop rbp",
        "pop rbx",
        "mov eax, 139",
        "sti",
        "ret",
        "5:",
        "hlt",
        "jmp 5b",
        handler = sym on_page_fault,
        os_stack = sym crate::task::os_stack_top,
    );
}

/// 0 なら再開、1 ならアプリを終える、2 なら止める。
extern "sysv64" fn on_page_fault(error: u64, cr2: u64, cs: u64) -> u64 {
    let present = error & 1 != 0;
    let write = error & 2 != 0;
    let user = error & 4 != 0;
    let handled = if present && write {
        // 利用者の書き込みが本の対象。WP を立てたので、syscall が読み取り専用ページへ書く場合も同じにする。
        let _ = user;
        crate::paging::copy_one_page(cr2).is_ok()
    } else if present {
        false
    } else {
        let (begin, end) = crate::task::dpaging_range();
        if begin <= cr2 && cr2 < end {
            crate::paging::map_one_page(cr2).is_ok()
        } else if let Some(map) = crate::task::file_map_of(cr2) {
            prepare_file_page(map, cr2)
        } else {
            false
        }
    };
    if handled {
        return 0;
    }
    if cs & 3 == 3 && crate::task::os_stack_top() != 0 {
        return 1;
    }
    printk!(
        "#PF err={:#x} CR2={:#x}\n",
        error,
        cr2
    );
    2
}

fn prepare_file_page(map: crate::task::FileMapping, cr2: u64) -> bool {
    let page = cr2 & !0xfff;
    if crate::paging::map_one_page(page).is_err() {
        return false;
    }
    let Some(crate::task::FileDesc::File { entry_offset, .. }) = crate::task::desc_of(map.fd) else {
        return false;
    };
    let Some((cluster, size)) = crate::fat::file_meta(entry_offset) else {
        return false;
    };
    let offset = page.saturating_sub(map.begin);
    if offset >= size as u64 {
        return true;
    }
    let dest = unsafe { core::slice::from_raw_parts_mut(page as *mut u8, 4096) };
    let _got = crate::fat::read_at(cluster, size, offset as u32, dest);
    true
}

exception_no_error!(exc16, 16);
exception_with_error!(exc17, 17);
exception_no_error!(exc18, 18);
exception_no_error!(exc19, 19);
exception_no_error!(exc20, 20);

/// 例外の名前、止まった場所、スタックを画面の右上へ出す。
/// アプリ（CS の下位2ビットが 3）なら、戻る先の OS スタックを返す。
extern "sysv64" fn on_exception(frame: u64, has_error: u64, vector: u64) -> u64 {
    disable();
    let (error, rip, cs, rflags, rsp, ss) = unsafe { read_exception_frame(frame, has_error != 0) };
    if cs & 3 == 3 {
        let stack = crate::task::os_stack_top();
        if stack != 0 {
            // アプリだけを終わらせる。終了コードは 128 + SIGSEGV。
            return stack;
        }
    }
    let name = exception_name(vector);
    let cr2: u64;
    unsafe {
        core::arch::asm!("mov {}, cr2", out(reg) cr2, options(nomem, nostack, preserves_flags));
    }
    printk!(
        "{} CS:RIP={:#x}:{:#x} RFLAGS={:#x} SS:RSP={:#x}:{:#x} err={:#x} CR2={:#x}\n",
        name,
        cs,
        rip,
        rflags,
        ss,
        rsp,
        error,
        cr2
    );

    let (width, _) = crate::graphics::screen_size();
    let x = if width > 360 { width - 360 } else { 0 };
    let white = common::PixelColor::new(255, 255, 255);
    crate::font::write_string(x, 8, name, white, &crate::font::FONT_UNSCII_16);
    draw_hex_line(x, 28, "CS:RIP", cs, rip);
    draw_hex_line(x, 48, "RFLAGS", rflags, 0);
    draw_hex_line(x, 68, "SS:RSP", ss, rsp);
    0
}

unsafe fn read_exception_frame(frame: u64, has_error: bool) -> (u64, u64, u64, u64, u64, u64) {
    let ptr = frame as *const u64;
    if has_error {
        (
            *ptr,
            *ptr.add(1),
            *ptr.add(2),
            *ptr.add(3),
            *ptr.add(4),
            *ptr.add(5),
        )
    } else {
        (
            0,
            *ptr,
            *ptr.add(1),
            *ptr.add(2),
            *ptr.add(3),
            *ptr.add(4),
        )
    }
}

fn exception_name(vector: u64) -> &'static str {
    match vector {
        0 => "#DE",
        1 => "#DB",
        3 => "#BP",
        4 => "#OF",
        5 => "#BR",
        6 => "#UD",
        7 => "#NM",
        8 => "#DF",
        10 => "#TS",
        11 => "#NP",
        12 => "#SS",
        13 => "#GP",
        14 => "#PF",
        16 => "#MF",
        17 => "#AC",
        18 => "#MC",
        19 => "#XM",
        20 => "#VE",
        _ => "#??",
    }
}

fn draw_hex_line(x: u32, y: u32, label: &str, first: u64, second: u64) {
    let mut buf = [0u8; 48];
    let mut n = 0usize;
    for byte in label.as_bytes() {
        buf[n] = *byte;
        n += 1;
    }
    buf[n] = b' ';
    n += 1;
    n = write_hex(&mut buf, n, first);
    if second != 0 || label.as_bytes() != b"RFLAGS" {
        buf[n] = b':';
        n += 1;
        n = write_hex(&mut buf, n, second);
    }
    let text = unsafe { core::str::from_utf8_unchecked(&buf[..n]) };
    crate::font::write_string(
        x,
        y,
        text,
        common::PixelColor::new(255, 220, 80),
        &crate::font::FONT_UNSCII_16,
    );
}

fn write_hex(buf: &mut [u8; 48], mut n: usize, mut value: u64) -> usize {
    buf[n] = b'0';
    n += 1;
    buf[n] = b'x';
    n += 1;
    let mut started = false;
    let mut shift = 60;
    loop {
        let digit = ((value >> shift) & 0xf) as u8;
        if digit != 0 || started || shift == 0 {
            started = true;
            buf[n] = if digit < 10 { b'0' + digit } else { b'a' + digit - 10 };
            n += 1;
        }
        if shift == 0 {
            break;
        }
        shift -= 4;
        let _ = &mut value;
    }
    n
}

/// xHCI 割り込みの入口。レジスタを退避してから Rust の処理を呼ぶ。
#[unsafe(naked)]
extern "C" fn xhci_handler() {
    naked_asm!(
        "push rax",
        "push rcx",
        "push rdx",
        "push rsi",
        "push rdi",
        "push r8",
        "push r9",
        "push r10",
        "push r11",
        "call {handler}",
        "pop r11",
        "pop r10",
        "pop r9",
        "pop r8",
        "pop rdi",
        "pop rsi",
        "pop rdx",
        "pop rcx",
        "pop rax",
        "iretq",
        handler = sym xhci_interrupt,
    );
}

/// 割り込みの本体。イベントを FIFO に積み、EOI を送る。
extern "C" fn xhci_interrupt() {
    crate::mainloop::on_xhci_interrupt();
    notify_end_of_interrupt();
}

/// APIC タイマ割り込みの入口。
#[unsafe(naked)]
extern "C" fn timer_handler() {
    naked_asm!(
        "push rax",
        "push rcx",
        "push rdx",
        "push rsi",
        "push rdi",
        "push r8",
        "push r9",
        "push r10",
        "push r11",
        "call {handler}",
        "pop r11",
        "pop r10",
        "pop r9",
        "pop r8",
        "pop rdi",
        "pop rsi",
        "pop rdx",
        "pop rcx",
        "pop rax",
        "iretq",
        handler = sym timer_interrupt,
    );
}

/// tick を進め、期限が来たタイマをキューへ入れる。最後に必ず EOI を送る。
/// 切り替え用の通知はメインの待ち行列へ入れず、EOI のあとでタスクを切り替える。
extern "C" fn timer_interrupt() {
    crate::timer::on_interrupt();
    notify_end_of_interrupt();
    // 論理タイマは 10 ミリ秒ごと。切り替えは 20 ミリ秒ごと。
    if crate::task::ready() && crate::timer::tick() % 2 == 0 {
        crate::task::switch_next();
    }
}

unsafe fn read_mmio_u32(addr: u64) -> u32 {
    core::ptr::read_volatile(addr as *const u32)
}

unsafe fn write_mmio_u32(addr: u64, value: u32) {
    core::ptr::write_volatile(addr as *mut u32, value);
}

unsafe fn outb(port: u16, value: u8) {
    asm!("out dx, al", in("dx") port, in("al") value, options(nomem, nostack, preserves_flags));
}
