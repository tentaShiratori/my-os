//! タスクと、レジスタの保存・復元。
//!
//! C++ では構造体の番地をそのままアセンブリへ渡します。
//! Rust でも同じ形の `TaskContext` を 16 バイト境界に置き、
//! 切り替えの本体だけを短いアセンブリで書きます。
//! 共有のタスク一覧は、切り替え中に割り込みが入らない場所で触ります。

use crate::interrupt;
use crate::mainloop::Message;
use crate::paging;
use crate::queue::ArrayQueue;
use crate::segment;
use alloc::vec;
use alloc::vec::Vec;
use core::arch::naked_asm;
use core::mem::offset_of;
use core::ptr::addr_of_mut;

const DEFAULT_STACK: usize = 32 * 1024;
const MAX_TASKS: usize = 32;
const QUEUE_SIZE: usize = 32;
const LEVELS: usize = 4;
/// タイマと xHCI の通知先。メインのタスク ID。
pub const MAIN_TASK: u64 = 1;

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
    level: usize,
    sleeping: bool,
    messages: ArrayQueue<Message, QUEUE_SIZE>,
    /// CallApp が保存した、OS 側スタック位置へのポインタ。
    os_stack_slot: u64,
    /// リダイレクト中の標準出力。`usize::MAX` なら端末。
    redirect_entry: usize,
    /// 標準入力のパイプ。`usize::MAX` なら端末。
    stdin_pipe: usize,
    /// 標準出力のパイプ。`usize::MAX` なら端末かリダイレクト。
    stdout_pipe: usize,
    /// 終わったタスク。枠は次のタスクで使い回す。
    finished: bool,
    exit_code: i32,
    /// このタスクの終了を待っているタスク。0 なら誰も待っていない。
    waiter: u64,
    /// このタスクのアプリが使っているフレーム。
    app_frames: Vec<u64>,
    /// アプリのファイル記述子。0 は標準入力、1 は標準出力、2 は標準エラー。
    files: [FileDesc; 11],
    /// デマンドページングの範囲。終端は含まない。
    dpaging_begin: u64,
    dpaging_end: u64,
    /// 次のファイルマップを置く、下側へ伸びる終端。
    file_map_end: u64,
    file_maps: [FileMapping; 8],
    file_map_len: usize,
}

/// ファイルを貼った仮想アドレスの範囲。
#[derive(Clone, Copy)]
pub struct FileMapping {
    pub fd: u64,
    pub begin: u64,
    pub end: u64,
}

impl FileMapping {
    const fn empty() -> Self {
        Self {
            fd: 0,
            begin: 0,
            end: 0,
        }
    }
}

/// アプリから見えるファイル記述子。
///
/// C++ では `FileDescriptor` を仮想関数で分け、端末とファイルが継承する。
/// Rust では継承の代わりに、種類を enum で持つ。読み書きの分岐は呼び出し側が行う。
#[derive(Clone, Copy)]
pub enum FileDesc {
    Empty,
    /// 端末。読みはキー、書きはいまのターミナル。
    Terminal,
    /// FAT 上のファイル。位置はディレクトリエントリの番地で覚える。
    File {
        entry_offset: usize,
        offset: u32,
        writable: bool,
    },
    /// パイプ。`write` が true なら書き側。
    Pipe { id: usize, write: bool },
}

pub struct TaskManager {
    tasks: Vec<Task>,
    current: usize,
    /// 優先度ごとの実行可能タスク。先頭が次に動く候補。
    runnable: [[usize; MAX_TASKS]; LEVELS],
    runnable_len: [usize; LEVELS],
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
            id: MAIN_TASK,
            context: TaskContext::empty(),
            _stack: Vec::new(),
            level: 3,
            sleeping: false,
            messages: ArrayQueue::new(Message::zero()),
            os_stack_slot: 0,
            redirect_entry: usize::MAX,
            stdin_pipe: usize::MAX,
            stdout_pipe: usize::MAX,
            finished: false,
            exit_code: 0,
            waiter: 0,
            app_frames: Vec::new(),
            files: [FileDesc::Empty; 11],
            dpaging_begin: 0,
            dpaging_end: 0,
            file_map_end: 0,
            file_maps: [FileMapping::empty(); 8],
            file_map_len: 0,
        };
        NEXT_ID = 2;
        let mut manager = TaskManager {
            tasks: {
                let mut tasks = Vec::new();
                tasks.push(main);
                tasks
            },
            current: 0,
            runnable: [[0; MAX_TASKS]; LEVELS],
            runnable_len: [0; LEVELS],
        };
        manager.push_runnable(0);
        *addr_of_mut!(MANAGER) = Some(manager);
        READY = true;
    }
}

/// 新しいタスクを作る。入口とスタックを用意し、最初の切り替えで動き出す。
pub fn new_task(entry: extern "C" fn(), stack_size: usize, level: usize) -> u64 {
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
            let mut reuse = None;
            let mut i = 0;
            while i < manager.tasks.len() {
                if manager.tasks[i].finished {
                    reuse = Some(i);
                    break;
                }
                i += 1;
            }
            if reuse.is_some() || manager.tasks.len() < MAX_TASKS {
                let task = Task {
                    id,
                    context,
                    _stack: stack,
                    level: if level > 3 { 3 } else { level },
                    sleeping: false,
                    messages: ArrayQueue::new(Message::zero()),
                    os_stack_slot: 0,
                    redirect_entry: usize::MAX,
                    stdin_pipe: usize::MAX,
                    stdout_pipe: usize::MAX,
                    finished: false,
                    exit_code: 0,
                    waiter: 0,
                    app_frames: Vec::new(),
                    files: [FileDesc::Empty; 11],
                    dpaging_begin: 0,
                    dpaging_end: 0,
                    file_map_end: 0,
                    file_maps: [FileMapping::empty(); 8],
                    file_map_len: 0,
                };
                let index = if let Some(index) = reuse {
                    manager.tasks[index] = task;
                    index
                } else {
                    let index = manager.tasks.len();
                    manager.tasks.push(task);
                    index
                };
                manager.push_runnable(index);
            }
        }
    }
    id
}

/// いまのタスクの CR3 を覚える。切り替えで同じ表へ戻れるようにする。
pub fn set_current_cr3(cr3: u64) {
    unsafe {
        if let Some(manager) = (*addr_of_mut!(MANAGER)).as_mut() {
            let current = manager.current;
            manager.tasks[current].context.cr3 = cr3;
        }
    }
}

/// アプリ用フレームを、いまのタスクへ覚える。入り切らなければ false。
pub fn push_app_frame(frame: u64) -> bool {
    unsafe {
        let Some(manager) = (*addr_of_mut!(MANAGER)).as_mut() else {
            return false;
        };
        let current = manager.current;
        if manager.tasks[current].app_frames.len() >= paging::APP_FRAME_MAX {
            return false;
        }
        manager.tasks[current].app_frames.push(frame);
        true
    }
}

/// 指定タスクのパイプをつなぐ。`None` で外す。
pub fn set_pipes(id: u64, stdin: Option<usize>, stdout: Option<usize>) {
    unsafe {
        if let Some(manager) = (*addr_of_mut!(MANAGER)).as_mut() {
            if let Some(index) = manager.index_of(id) {
                manager.tasks[index].stdin_pipe = stdin.unwrap_or(usize::MAX);
                manager.tasks[index].stdout_pipe = stdout.unwrap_or(usize::MAX);
            }
        }
    }
}

/// いまのタスクのパイプをつなぐ。
pub fn set_current_pipes(stdin: Option<usize>, stdout: Option<usize>) {
    set_pipes(current_id(), stdin, stdout);
}

/// 標準出力のリダイレクト先を覚える。`None` で端末へ戻す。
pub fn set_redirect(entry: Option<usize>) {
    unsafe {
        if let Some(manager) = (*addr_of_mut!(MANAGER)).as_mut() {
            let current = manager.current;
            manager.tasks[current].redirect_entry = entry.unwrap_or(usize::MAX);
        }
    }
}

/// アプリ起動時に、標準入出力を端末へつなぐ。
pub fn open_stdio() {
    unsafe {
        if let Some(manager) = (*addr_of_mut!(MANAGER)).as_mut() {
            let current = manager.current;
            let stdin_pipe = manager.tasks[current].stdin_pipe;
            if stdin_pipe != usize::MAX {
                manager.tasks[current].files[0] = FileDesc::Pipe {
                    id: stdin_pipe,
                    write: false,
                };
            } else {
                manager.tasks[current].files[0] = FileDesc::Terminal;
            }
            let stdout_pipe = manager.tasks[current].stdout_pipe;
            let redirect = manager.tasks[current].redirect_entry;
            if stdout_pipe != usize::MAX {
                manager.tasks[current].files[1] = FileDesc::Pipe {
                    id: stdout_pipe,
                    write: true,
                };
            } else if redirect != usize::MAX {
                manager.tasks[current].files[1] = FileDesc::File {
                    entry_offset: redirect,
                    offset: 0,
                    writable: true,
                };
            } else {
                manager.tasks[current].files[1] = FileDesc::Terminal;
            }
            manager.tasks[current].files[2] = FileDesc::Terminal;
        }
    }
}

/// 空きの fd を探し、ファイルを登録する。戻り値は fd。空きが無ければ 0。
pub fn alloc_fd(entry_offset: usize, writable: bool) -> u64 {
    unsafe {
        let Some(manager) = (*addr_of_mut!(MANAGER)).as_mut() else {
            return 0;
        };
        let current = manager.current;
        let mut i = 3;
        while i < 11 {
            if matches!(manager.tasks[current].files[i], FileDesc::Empty) {
                manager.tasks[current].files[i] = FileDesc::File {
                    entry_offset,
                    offset: 0,
                    writable,
                };
                return i as u64;
            }
            i += 1;
        }
        0
    }
}

/// fd の記述子を返す。
pub fn desc_of(fd: u64) -> Option<FileDesc> {
    if fd >= 11 {
        return None;
    }
    unsafe {
        let manager = (*addr_of_mut!(MANAGER)).as_ref()?;
        let desc = manager.tasks[manager.current].files[fd as usize];
        if matches!(desc, FileDesc::Empty) {
            None
        } else {
            Some(desc)
        }
    }
}

/// fd の読み書き位置を進める。
pub fn advance_fd(fd: u64, bytes: u32) {
    if fd >= 11 {
        return;
    }
    unsafe {
        if let Some(manager) = (*addr_of_mut!(MANAGER)).as_mut() {
            if let FileDesc::File { offset, .. } = &mut manager.tasks[manager.current].files[fd as usize]
            {
                *offset = offset.saturating_add(bytes);
            }
        }
    }
}

/// デマンドページングの範囲を覚える。
pub fn set_dpaging(begin: u64, end: u64) {
    unsafe {
        if let Some(manager) = (*addr_of_mut!(MANAGER)).as_mut() {
            let task = &mut manager.tasks[manager.current];
            task.dpaging_begin = begin;
            task.dpaging_end = end;
        }
    }
}

/// デマンドページングの範囲。
pub fn dpaging_range() -> (u64, u64) {
    unsafe {
        let Some(manager) = (*addr_of_mut!(MANAGER)).as_ref() else {
            return (0, 0);
        };
        let task = &manager.tasks[manager.current];
        (task.dpaging_begin, task.dpaging_end)
    }
}

/// デマンドページングの終端を伸ばし、伸ばす前の終端を返す。
pub fn extend_dpaging(pages: u64) -> u64 {
    unsafe {
        let Some(manager) = (*addr_of_mut!(MANAGER)).as_mut() else {
            return 0;
        };
        let task = &mut manager.tasks[manager.current];
        let end = task.dpaging_end;
        task.dpaging_end = end.saturating_add(pages.saturating_mul(4096));
        end
    }
}

/// ファイルマップの開始位置を、`0xffffffffffffe000` に戻す。
pub fn reset_file_maps() {
    unsafe {
        if let Some(manager) = (*addr_of_mut!(MANAGER)).as_mut() {
            let task = &mut manager.tasks[manager.current];
            task.file_map_end = 0xffff_ffff_ffff_7000;
            task.file_map_len = 0;
            task.file_maps = [FileMapping::empty(); 8];
        }
    }
}

/// ファイルマップを1件足し、開始アドレスを返す。入り切らなければ 0。
pub fn push_file_map(fd: u64, size: u64) -> u64 {
    unsafe {
        let Some(manager) = (*addr_of_mut!(MANAGER)).as_mut() else {
            return 0;
        };
        let task = &mut manager.tasks[manager.current];
        if task.file_map_len >= 8 || task.file_map_end == 0 {
            return 0;
        }
        let end = task.file_map_end;
        let begin = end.saturating_sub(size) & !0xfff;
        task.file_maps[task.file_map_len] = FileMapping { fd, begin, end };
        task.file_map_len += 1;
        task.file_map_end = begin;
        begin
    }
}

/// アドレスを含むファイルマップ。
pub fn file_map_of(addr: u64) -> Option<FileMapping> {
    unsafe {
        let manager = (*addr_of_mut!(MANAGER)).as_ref()?;
        let task = &manager.tasks[manager.current];
        let mut i = 0;
        while i < task.file_map_len {
            let map = task.file_maps[i];
            if map.begin <= addr && addr < map.end {
                return Some(map);
            }
            i += 1;
        }
        None
    }
}

/// いまのタスクが開いたファイルを、すべて閉じる。
pub fn close_all_files() {
    unsafe {
        if let Some(manager) = (*addr_of_mut!(MANAGER)).as_mut() {
            let current = manager.current;
            manager.tasks[current].files = [FileDesc::Empty; 11];
        }
    }
}

/// いまのタスクが覚えたアプリ用フレームを返す。
pub fn free_app_frames() {
    unsafe {
        let Some(manager) = (*addr_of_mut!(MANAGER)).as_mut() else {
            return;
        };
        let current = manager.current;
        while let Some(frame) = manager.tasks[current].app_frames.pop() {
            crate::memory::free(frame, 1);
        }
    }
}

/// CallApp が、OS スタックの保存先をいまのタスクへ覚える。
pub fn set_os_stack_slot(slot: u64) {
    unsafe {
        if let Some(manager) = (*addr_of_mut!(MANAGER)).as_mut() {
            let current = manager.current;
            manager.tasks[current].os_stack_slot = slot;
        }
    }
}

/// CallApp が保存した、OS 側の RSP。無ければ 0。
pub extern "sysv64" fn os_stack_top() -> u64 {
    let slot = os_stack_slot();
    if slot == 0 {
        return 0;
    }
    unsafe { *(slot as *const u64) }
}

/// いまのタスクが覚えた、OS スタックの保存先。無ければ 0。
pub fn os_stack_slot() -> u64 {
    unsafe {
        let Some(manager) = (*addr_of_mut!(MANAGER)).as_ref() else {
            return 0;
        };
        manager.tasks[manager.current].os_stack_slot
    }
}

pub fn current_id() -> u64 {
    unsafe {
        let Some(manager) = (*addr_of_mut!(MANAGER)).as_ref() else {
            return MAIN_TASK;
        };
        manager.tasks[manager.current].id
    }
}

/// 指定したタスクを眠らせる。実行中なら、別のタスクへ切り替える。
pub fn sleep(id: u64) {
    let enabled = interrupt::enabled();
    interrupt::disable();
    unsafe {
        let Some(manager) = (*addr_of_mut!(MANAGER)).as_mut() else {
            return;
        };
        let Some(index) = manager.index_of(id) else {
            if enabled {
                interrupt::enable();
            }
            return;
        };
        if manager.tasks[index].sleeping {
            if enabled {
                interrupt::enable();
            }
            return;
        }
        manager.tasks[index].sleeping = true;
        manager.remove_runnable(index);
        if index == manager.current {
            manager.switch_to_next();
        }
    }
    if enabled {
        interrupt::enable();
    }
}

/// 割り込みを止めたまま、いまのタスクを眠らせる。戻ったあとも止めたまま。
pub fn sleep_current_locked() {
    unsafe {
        let Some(manager) = (*addr_of_mut!(MANAGER)).as_mut() else {
            return;
        };
        let current = manager.current;
        if manager.tasks[current].sleeping || manager.tasks[current].finished {
            return;
        }
        manager.tasks[current].sleeping = true;
        manager.remove_runnable(current);
        manager.switch_to_next();
    }
}

/// いまのタスクを終わらせ、待っているタスクを起こす。ここへは戻らない。
pub fn finish(code: i32) -> ! {
    interrupt::disable();
    unsafe {
        if let Some(manager) = (*addr_of_mut!(MANAGER)).as_mut() {
            let current = manager.current;
            manager.tasks[current].finished = true;
            manager.tasks[current].exit_code = code;
            manager.tasks[current].sleeping = true;
            manager.remove_runnable(current);
            let waiter = manager.tasks[current].waiter;
            manager.tasks[current].waiter = 0;
            if waiter != 0 {
                if let Some(index) = manager.index_of(waiter) {
                    if manager.tasks[index].sleeping && !manager.tasks[index].finished {
                        manager.tasks[index].sleeping = false;
                        manager.push_runnable(index);
                    }
                }
            }
            manager.switch_to_next();
        }
    }
    loop {
        unsafe {
            core::arch::asm!("hlt");
        }
    }
}

/// 指定タスクが終わるまで待ち、終了コードを返す。
pub fn wait_finish(id: u64) -> i32 {
    let waiter = current_id();
    interrupt::disable();
    loop {
        let done = unsafe {
            let Some(manager) = (*addr_of_mut!(MANAGER)).as_mut() else {
                interrupt::enable();
                return -1;
            };
            let Some(index) = manager.index_of(id) else {
                interrupt::enable();
                return -1;
            };
            if manager.tasks[index].finished {
                Some(manager.tasks[index].exit_code)
            } else {
                manager.tasks[index].waiter = waiter;
                None
            }
        };
        if let Some(code) = done {
            interrupt::enable();
            return code;
        }
        sleep_current_locked();
    }
}

/// 眠っているタスクを起こす。すでに動けるなら何もしない。
pub fn wake(id: u64) {
    let enabled = interrupt::enabled();
    interrupt::disable();
    unsafe {
        if let Some(manager) = (*addr_of_mut!(MANAGER)).as_mut() {
            if let Some(index) = manager.index_of(id) {
                if manager.tasks[index].sleeping {
                    manager.tasks[index].sleeping = false;
                    manager.push_runnable(index);
                }
            }
        }
    }
    if enabled {
        interrupt::enable();
    }
}

/// メッセージを積み、相手が眠っていれば起こす。
/// 待ち行列は割り込みとタスクの両方から触るので、触る間は割り込みを止める。
pub fn send_message(id: u64, message: Message) {
    let enabled = interrupt::enabled();
    interrupt::disable();
    unsafe {
        if let Some(manager) = (*addr_of_mut!(MANAGER)).as_mut() {
            if let Some(index) = manager.index_of(id) {
                let _ = manager.tasks[index].messages.push(message);
                if manager.tasks[index].sleeping {
                    manager.tasks[index].sleeping = false;
                    manager.push_runnable(index);
                }
            }
        }
    }
    if enabled {
        interrupt::enable();
    }
}

/// 自分の待ち行列から1件取る。空なら眠る。
pub fn receive_message() -> Message {
    loop {
        interrupt::disable();
        let message = unsafe {
            let Some(manager) = (*addr_of_mut!(MANAGER)).as_mut() else {
                interrupt::enable();
                return Message::zero();
            };
            let current = manager.current;
            manager.tasks[current].messages.pop()
        };
        if let Some(message) = message {
            interrupt::enable();
            return message;
        }
        // 空なので眠る。起こされて戻ってきたら、もう一度見る。
        let id = current_id();
        sleep(id);
    }
}

/// 次のタスクへ切り替える。高い優先度があればそちらを先に動かす。
pub fn switch_next() {
    unsafe {
        let Some(manager) = (*addr_of_mut!(MANAGER)).as_mut() else {
            return;
        };
        let current = manager.current;
        if !manager.tasks[current].sleeping {
            manager.remove_runnable(current);
            manager.push_runnable(current);
        }
        manager.switch_to_next();
    }
}

impl TaskManager {
    fn index_of(&self, id: u64) -> Option<usize> {
        let mut i = 0;
        while i < self.tasks.len() {
            if self.tasks[i].id == id {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    fn push_runnable(&mut self, index: usize) {
        let level = self.tasks[index].level;
        let len = self.runnable_len[level];
        let mut i = 0;
        while i < len {
            if self.runnable[level][i] == index {
                return;
            }
            i += 1;
        }
        if len < MAX_TASKS {
            self.runnable[level][len] = index;
            self.runnable_len[level] = len + 1;
        }
    }

    fn remove_runnable(&mut self, index: usize) {
        let level = self.tasks[index].level;
        let len = self.runnable_len[level];
        let mut i = 0;
        while i < len {
            if self.runnable[level][i] == index {
                let mut j = i;
                while j + 1 < len {
                    self.runnable[level][j] = self.runnable[level][j + 1];
                    j += 1;
                }
                self.runnable_len[level] = len - 1;
                return;
            }
            i += 1;
        }
    }

    fn pick_next(&self) -> usize {
        let mut level = LEVELS;
        while level > 0 {
            level -= 1;
            if self.runnable_len[level] > 0 {
                return self.runnable[level][0];
            }
        }
        self.current
    }

    fn switch_to_next(&mut self) {
        let next = self.pick_next();
        if next == self.current {
            return;
        }
        let current = self.current;
        self.current = next;
        let current_ctx = &mut self.tasks[current].context as *mut TaskContext;
        let next_ctx = &self.tasks[next].context as *const TaskContext;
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
