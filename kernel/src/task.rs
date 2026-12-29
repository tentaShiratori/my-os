//! タスクと、レジスタの保存・復元。
//!
//! C++ では構造体の番地をそのままアセンブリへ渡します。
//! Rust でも同じ形の `TaskContext` を 16 バイト境界に置き、
//! 切り替えの本体だけを短いアセンブリで書きます。
//! 共有のタスク一覧は、切り替え中に割り込みが入らない場所で触ります。

use crate::paging;
use crate::segment;
use alloc::vec;
use alloc::vec::Vec;
use core::arch::naked_asm;
use core::mem::offset_of;
use core::ptr::addr_of_mut;

const DEFAULT_STACK: usize = 4096;
const MAX_TASKS: usize = 8;

/// 1つのタスクを再開するために必要な値。
/// 先頭から CR3, RIP, RFLAGS の順。FPU の状態は末尾の 512 バイト。
#[repr(C, align(16))]
#[derive(Clone, Copy)]
pub struct TaskContext {
    pub cr3: u64,
    pub rip: u64,
    pub rflags: u64,
    pub reserved: u64,
    pub cs: u64,
    pub ss: u64,
    pub fs: u64,
    pub gs: u64,
    pub rax: u64,
    pub rbx: u64,
    pub rcx: u64,
    pub rdx: u64,
    pub rdi: u64,
    pub rsi: u64,
    pub rsp: u64,
    pub rbp: u64,
    pub r8: u64,
    pub r9: u64,
    pub r10: u64,
    pub r11: u64,
    pub r12: u64,
    pub r13: u64,
    pub r14: u64,
    pub r15: u64,
    pub fxsave: [u8; 512],
}

impl TaskContext {
    const fn empty() -> Self {
        Self {
            cr3: 0,
            rip: 0,
            rflags: 0,
            reserved: 0,
            cs: 0,
            ss: 0,
            fs: 0,
            gs: 0,
            rax: 0,
            rbx: 0,
            rcx: 0,
            rdx: 0,
            rdi: 0,
            rsi: 0,
            rsp: 0,
            rbp: 0,
            r8: 0,
            r9: 0,
            r10: 0,
            r11: 0,
            r12: 0,
            r13: 0,
            r14: 0,
            r15: 0,
            fxsave: [0; 512],
        }
    }
}

pub struct Task {
    pub id: u64,
    pub context: TaskContext,
    /// メインのタスクは、起動時のスタックをそのまま使う。
    _stack: Vec<u8>,
}

pub struct TaskManager {
    tasks: Vec<Task>,
    current: usize,
}

static mut MANAGER: Option<TaskManager> = None;
static mut NEXT_ID: u64 = 1;
static mut READY: bool = false;

pub fn ready() -> bool {
    unsafe { READY }
}

/// いま動いている流れを、最初のタスクとして登録する。
pub fn init() {
    unsafe {
        NEXT_ID = 1;
        let main = Task {
            id: 1,
            context: TaskContext::empty(),
            _stack: Vec::new(),
        };
        NEXT_ID = 2;
        *addr_of_mut!(MANAGER) = Some(TaskManager {
            tasks: {
                let mut tasks = Vec::new();
                tasks.push(main);
                tasks
            },
            current: 0,
        });
        READY = true;
    }
}

/// 新しいタスクを作る。入口とスタックを用意し、最初の切り替えで動き出す。
pub fn new_task(entry: extern "C" fn(), stack_size: usize) -> u64 {
    let size = if stack_size == 0 {
        DEFAULT_STACK
    } else {
        stack_size
    };
    let mut stack = vec![0u8; size];
    let stack_end = stack.as_mut_ptr() as u64 + size as u64;
    // 末尾を 16 の倍数に切り下げ、さらに 8 を引く。
    let rsp = (stack_end & !0xf) - 8;

    let mut context = TaskContext::empty();
    context.cr3 = paging::current_cr3();
    context.rip = entry as u64;
    context.rflags = 0x202;
    context.cs = segment::KERNEL_CS as u64;
    context.ss = segment::KERNEL_SS as u64;
    context.fs = segment::KERNEL_SS as u64;
    context.gs = segment::KERNEL_SS as u64;
    context.rsp = rsp;
    // MXCSR の初期値。fxsave 領域のオフセット 24。
    context.fxsave[24] = 0x80;
    context.fxsave[25] = 0x1f;
    // x87 の制御語の初期値。
    context.fxsave[0] = 0x7f;
    context.fxsave[1] = 0x03;

    let id = unsafe {
        let id = NEXT_ID;
        NEXT_ID += 1;
        id
    };
    unsafe {
        if let Some(manager) = (*addr_of_mut!(MANAGER)).as_mut() {
            if manager.tasks.len() < MAX_TASKS {
                manager.tasks.push(Task {
                    id,
                    context,
                    _stack: stack,
                });
            }
        }
    }
    id
}

/// 次のタスクへ切り替える。配列を順に回す。
pub fn switch_next() {
    unsafe {
        let Some(manager) = (*addr_of_mut!(MANAGER)).as_mut() else {
            return;
        };
        if manager.tasks.len() <= 1 {
            return;
        }
        let current = manager.current;
        let next = if current + 1 == manager.tasks.len() {
            0
        } else {
            current + 1
        };
        manager.current = next;
        let current_ctx = &mut manager.tasks[current].context as *mut TaskContext;
        let next_ctx = &manager.tasks[next].context as *const TaskContext;
        switch_context(current_ctx, next_ctx);
    }
}

/// いまのレジスタを `current` へ保存し、`next` のレジスタで再開する。
#[unsafe(naked)]
extern "sysv64" fn switch_context(_current: *mut TaskContext, _next: *const TaskContext) {
    naked_asm!(
        "mov [rdi + {rax}], rax",
        "mov [rdi + {rbx}], rbx",
        "mov [rdi + {rcx}], rcx",
        "mov [rdi + {rdx}], rdx",
        "mov [rdi + {rsi}], rsi",
        "mov [rdi + {rbp}], rbp",
        "mov [rdi + {r8}], r8",
        "mov [rdi + {r9}], r9",
        "mov [rdi + {r10}], r10",
        "mov [rdi + {r11}], r11",
        "mov [rdi + {r12}], r12",
        "mov [rdi + {r13}], r13",
        "mov [rdi + {r14}], r14",
        "mov [rdi + {r15}], r15",
        "mov [rdi + {rdi_off}], rdi",
        "lea rax, [rsp + 8]",
        "mov [rdi + {rsp}], rax",
        "mov rax, [rsp]",
        "mov [rdi + {rip}], rax",
        "pushfq",
        "pop rax",
        "mov [rdi + {rflags}], rax",
        "mov rax, cr3",
        "mov [rdi + {cr3}], rax",
        "xor rax, rax",
        "mov ax, cs",
        "mov [rdi + {cs}], rax",
        "mov ax, ss",
        "mov [rdi + {ss}], rax",
        "mov ax, fs",
        "mov [rdi + {fs}], rax",
        "mov ax, gs",
        "mov [rdi + {gs}], rax",
        "fxsave [rdi + {fxsave}]",
        // ここから次のタスクを復元する。
        "fxrstor [rsi + {fxsave}]",
        "mov rax, [rsi + {cr3}]",
        "mov cr3, rax",
        "mov rax, [rsi + {fs}]",
        "mov fs, ax",
        "mov rax, [rsi + {gs}]",
        "mov gs, ax",
        "mov rax, [rsi + {ss}]",
        "mov ss, ax",
        // iretq は RIP, CS, RFLAGS, RSP, SS の順に取り出す。
        // 先に次のタスクのスタックへ移してから積む。
        "mov rsp, [rsi + {rsp}]",
        "push [rsi + {ss}]",
        "push [rsi + {rsp}]",
        "push [rsi + {rflags}]",
        "push [rsi + {cs}]",
        "push [rsi + {rip}]",
        "mov rax, [rsi + {rax}]",
        "mov rbx, [rsi + {rbx}]",
        "mov rcx, [rsi + {rcx}]",
        "mov rdx, [rsi + {rdx}]",
        "mov rdi, [rsi + {rdi_off}]",
        "mov rbp, [rsi + {rbp}]",
        "mov r8, [rsi + {r8}]",
        "mov r9, [rsi + {r9}]",
        "mov r10, [rsi + {r10}]",
        "mov r11, [rsi + {r11}]",
        "mov r12, [rsi + {r12}]",
        "mov r13, [rsi + {r13}]",
        "mov r14, [rsi + {r14}]",
        "mov r15, [rsi + {r15}]",
        "mov rsi, [rsi + {rsi}]",
        "iretq",
        cr3 = const offset_of!(TaskContext, cr3),
        rip = const offset_of!(TaskContext, rip),
        rflags = const offset_of!(TaskContext, rflags),
        cs = const offset_of!(TaskContext, cs),
        ss = const offset_of!(TaskContext, ss),
        fs = const offset_of!(TaskContext, fs),
        gs = const offset_of!(TaskContext, gs),
        rax = const offset_of!(TaskContext, rax),
        rbx = const offset_of!(TaskContext, rbx),
        rcx = const offset_of!(TaskContext, rcx),
        rdx = const offset_of!(TaskContext, rdx),
        rdi_off = const offset_of!(TaskContext, rdi),
        rsi = const offset_of!(TaskContext, rsi),
        rsp = const offset_of!(TaskContext, rsp),
        rbp = const offset_of!(TaskContext, rbp),
        r8 = const offset_of!(TaskContext, r8),
        r9 = const offset_of!(TaskContext, r9),
        r10 = const offset_of!(TaskContext, r10),
        r11 = const offset_of!(TaskContext, r11),
        r12 = const offset_of!(TaskContext, r12),
        r13 = const offset_of!(TaskContext, r13),
        r14 = const offset_of!(TaskContext, r14),
        r15 = const offset_of!(TaskContext, r15),
        fxsave = const offset_of!(TaskContext, fxsave),
    );
}
