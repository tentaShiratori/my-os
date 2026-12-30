//! 黒いターミナル窓。専用のタスクが、文字入力・コマンド・カーソル点滅を行う。
//!
//! メインのタスクはキーをここへ送り、画面への写しだけを引き受ける。
//! 内側の左上は、枠を除いた (4, 24)。文字は 8×16。

use crate::font;
use crate::layer;
use crate::mainloop::{self, Message, WindowOp};
use crate::pci;
use crate::task;
use crate::window;

/// 点滅の通知。メインが 0.5 秒ごとにここへ転送する。
pub const BLINK: i64 = 2;

pub const COLS: u32 = 60;
pub const ROWS: u32 = 15;
/// 左右 4、上 24、下 4。中は 8×16 の文字が 60×15。
pub const WIDTH: u32 = 4 + COLS * 8 + 4;
pub const HEIGHT: u32 = 24 + ROWS * 16 + 4;

const LINE_MAX: usize = 128;
const HISTORY_MAX: usize = 8;
const KEY_UP: u8 = 0x52;
const KEY_DOWN: u8 = 0x51;

static mut LAYER_ID: usize = 0;
static mut TASK_ID: u64 = 0;
/// 起動直後の描画では、まだタスクが無いので画面への依頼をしない。
static mut LIVE: bool = false;
/// レイヤ番号から、キーを受け取るタスク番号。0 は「送らない」。
static mut LAYER_TASK: [u64; 64] = [0; 64];
const MAX_TERMS: usize = 8;
static mut TERMS: [Terminal; MAX_TERMS] = [Terminal::new(); MAX_TERMS];
static mut TERM_COUNT: usize = 0;

pub fn set_layer(id: usize) {
    unsafe {
        LAYER_ID = id;
        if TERM_COUNT == 0 {
            TERMS[0] = Terminal::new();
            TERMS[0].used = true;
            TERMS[0].layer = id;
            TERMS[0].windowed = true;
            TERMS[0].focused = true;
            TERM_COUNT = 1;
        } else {
            TERMS[0].layer = id;
        }
    }
}

pub fn set_task(id: u64) {
    unsafe {
        TASK_ID = id;
        TERMS[0].task = id;
    }
}

pub fn task_id() -> u64 {
    unsafe { TASK_ID }
}

pub fn layer_id() -> usize {
    let t = screen();
    if t.task != 0 || t.layer != 0 || t.windowed {
        return t.layer;
    }
    unsafe { LAYER_ID }
}

/// いまのタスクが受け持つターミナルの窓。窓が無ければ最初のターミナル。
pub fn current_layer_id() -> usize {
    let t = term();
    if t.windowed {
        t.layer
    } else {
        unsafe { LAYER_ID }
    }
}

/// アプリの PutString。いまのターミナルへ書く。
pub fn write_app(bytes: &[u8]) {
    print_bytes(bytes);
}

/// このレイヤがアクティブなとき、キーを渡すタスクを覚える。
pub fn bind_layer_task(layer: usize, task: u64) {
    if layer < 64 {
        unsafe {
            LAYER_TASK[layer] = task;
        }
    }
}

/// レイヤに対応するタスク。無ければ 0。
pub fn task_for_layer(layer: usize) -> u64 {
    if layer < 64 {
        unsafe { LAYER_TASK[layer] }
    } else {
        0
    }
}

#[derive(Clone, Copy)]
struct Terminal {
    cursor_x: u32,
    cursor_y: u32,
    cursor_on: bool,
    line: [u8; LINE_MAX],
    line_len: usize,
    history: [[u8; LINE_MAX]; HISTORY_MAX],
    history_len: [usize; HISTORY_MAX],
    history_count: usize,
    /// 0 はいま打っている行。1 以上は履歴をさかのぼっている。
    history_index: usize,
    /// 履歴をさかのぼる前の、打ちかけの行。
    draft: [u8; LINE_MAX],
    draft_len: usize,
    layer: usize,
    task: u64,
    /// 窓を持つか。`noterm` は持たない。
    windowed: bool,
    /// いま選ばれているか。選ばれていない窓は点滅しない。
    focused: bool,
    used: bool,
    /// `noterm` が起動時に流し込むコマンド。
    command: [u8; LINE_MAX],
    command_len: usize,
    /// `>` の書き込み先。無いときは画面。
    redirect_on: bool,
    redirect_entry: usize,
    redirect_off: u32,
    /// 直前のコマンドの終了コード。
    last_exit: i32,
    /// コマンドを1回実行して終わる。パイプの右側。
    exit_after: bool,
    /// 標準入力のパイプ。無いときは `usize::MAX`。
    stdin_pipe: usize,
    /// 標準出力のパイプ。無いときは `usize::MAX`。
    pipe_out: usize,
    /// 窓が無いとき、文字を出す親ターミナル。無いときは `usize::MAX`。
    host: usize,
}

impl Terminal {
    const fn new() -> Self {
        Self {
            cursor_x: 0,
            cursor_y: 0,
            cursor_on: true,
            line: [0; LINE_MAX],
            line_len: 0,
            history: [[0; LINE_MAX]; HISTORY_MAX],
            history_len: [0; HISTORY_MAX],
            history_count: 0,
            history_index: 0,
            draft: [0; LINE_MAX],
            draft_len: 0,
            layer: 0,
            task: 0,
            windowed: true,
            focused: true,
            used: false,
            command: [0; LINE_MAX],
            command_len: 0,
            redirect_on: false,
            redirect_entry: 0,
            redirect_off: 0,
            last_exit: 0,
            exit_after: false,
            stdin_pipe: usize::MAX,
            pipe_out: usize::MAX,
            host: usize::MAX,
        }
    }
}

fn term() -> &'static mut Terminal {
    let id = task::current_id();
    unsafe {
        let mut i = 0;
        while i < TERM_COUNT {
            if TERMS[i].used && TERMS[i].task == id {
                return &mut TERMS[i];
            }
            i += 1;
        }
        // 起動直後は、まだタスクが無いので最初のターミナルを使う。
        &mut TERMS[0]
    }
}

/// 文字を描くターミナル。パイプの子は、親の窓へ出す。
fn screen() -> &'static mut Terminal {
    unsafe {
        let t = term();
        if !t.windowed && t.host < TERM_COUNT && TERMS[t.host].used {
            return &mut TERMS[t.host];
        }
        t
    }
}

fn inner_x(cx: u32) -> u32 {
    4 + 8 * cx
}

fn inner_y(cy: u32) -> u32 {
    24 + 16 * cy
}

/// 窓の中を黒く塗り、プロンプトとカーソルを置く。割り込みを止めたまま呼ぶ。
pub fn draw_initial() {
    {
        let t = term();
        t.cursor_x = 0;
        t.cursor_y = 0;
        t.cursor_on = true;
        t.line_len = 0;
    }
    let id = layer_id();
    layer::with_layers(|layers| {
        let window = &mut layers.layer_mut(id).window;
        window.fill_rect(4, 24, COLS * 8, ROWS * 16, window::rgb(0x000000));
    });
    print_prompt();
    draw_cursor(true);
}

/// タスクが動き出したあとで呼ぶ。これ以降は、変わった矩形をメインへ頼む。
pub fn start_live() {
    unsafe {
        LIVE = true;
    }
}

/// ターミナルのタスク。キーと点滅を受け取る。
pub extern "C" fn task_entry() {
    let windowed = term().windowed;
    if term().exit_after {
        run_pipe_command();
    } else if windowed {
        draw_prompt_screen();
        arm_blink();
    } else {
        run_noterm_command();
    }
    loop {
        if let Some((ascii, keycode, _, press)) = mainloop::take_pending_key() {
            if press && term().windowed {
                input_key(ascii, keycode);
            }
            continue;
        }
        if mainloop::take_pending_blink() {
            blink();
            continue;
        }
        if let Some(active) = mainloop::take_pending_focus() {
            set_focused(active);
            continue;
        }
        match task::receive_message() {
            Message::Timer { value } if value == BLINK => {
                blink();
                if term().windowed {
                    arm_blink();
                }
            }
            Message::WindowActive { active } => set_focused(active),
            Message::WindowClose { layer } => {
                if term().windowed && term().layer == layer {
                    mainloop::request_window(WindowOp::Close { layer });
                    bind_layer_task(layer, 0);
                    term().used = false;
                    task::finish(0);
                }
            }
            Message::Key {
                ascii,
                keycode,
                press,
                ..
            } => {
                if press && term().windowed {
                    input_key(ascii, keycode);
                }
            }
            _ => {}
        }
    }
}

fn arm_blink() {
    crate::timer::add_timer_for(crate::timer::tick() + 50, BLINK, task::current_id());
}

fn draw_prompt_screen() {
    let id = {
        let t = term();
        t.cursor_x = 0;
        t.cursor_y = 0;
        t.line_len = 0;
        t.layer
    };
    layer::with_layers(|layers| {
        let window = &mut layers.layer_mut(id).window;
        window.fill_rect(4, 24, COLS * 8, ROWS * 16, window::rgb(0x000000));
    });
    print_prompt();
    draw_cursor(true);
    // 文字の矩形だけだと、塗った黒が画面へ出ない。窓全体を写す。
    if unsafe { LIVE } {
        mainloop::request_window(WindowOp::Draw { layer: id });
    }
}

fn run_noterm_command() {
    let t = term();
    let len = t.command_len;
    let mut i = 0;
    while i < len {
        let c = t.command[i];
        input_key(c, 0);
        i += 1;
    }
    input_key(b'\n', 0);
}

/// パイプの右側。コマンドを1回実行し、読み側を閉じて終わる。
fn run_pipe_command() {
    let mut command = [0u8; LINE_MAX];
    let len = term().command_len;
    let mut i = 0;
    while i < len {
        command[i] = term().command[i];
        i += 1;
    }
    execute_line(&command, len);
    let code = term().last_exit;
    let pipe = term().stdin_pipe;
    if pipe != usize::MAX {
        crate::pipe::close_read(pipe);
    }
    term().used = false;
    task::finish(code);
}

fn set_focused(active: bool) {
    let t = term();
    t.focused = active;
    if !t.windowed {
        return;
    }
    if active {
        draw_cursor(true);
    } else {
        draw_cursor(false);
    }
    redraw_cursor_cell();
}

fn blink() {
    let t = term();
    if !t.windowed || !t.focused {
        if t.cursor_on {
            draw_cursor(false);
            redraw_cursor_cell();
        }
        return;
    }
    t.cursor_on = !t.cursor_on;
    draw_cursor(t.cursor_on);
    redraw_cursor_cell();
}

/// F2 で、窓付きのターミナルを1つ増やす。
pub fn spawn_windowed() {
    let index = unsafe { TERM_COUNT };
    if index >= MAX_TERMS {
        return;
    }
    let format = crate::graphics::pixel_format();
    let mut window = window::Window::new(WIDTH, HEIGHT, format);
    window::draw_window(&mut window, "MikanTerm", false);
    let x = 100 + (index as i32) * 28;
    let y = 200 + (index as i32) * 24;
    let mut layer_id = 0usize;
    layer::with_layers(|layers| {
        layer_id = layers.add_below_mouse(layer::Layer::new(window, x, y).with_title("MikanTerm"));
        layers.set_draggable(layer_id, true);
    });
    unsafe {
        TERMS[index] = Terminal::new();
        TERMS[index].used = true;
        TERMS[index].layer = layer_id;
        TERMS[index].windowed = true;
        TERMS[index].focused = true;
        TERM_COUNT = index + 1;
    }
    // タスクが先に動き出すと、自分の窓を見つけられない。番号を先に書いてから起こす。
    let enabled = crate::interrupt::enabled();
    crate::interrupt::disable();
    let task = task::new_task(task_entry, 64 * 1024, 1);
    unsafe {
        TERMS[index].task = task;
    }
    if enabled {
        crate::interrupt::enable();
    }
    bind_layer_task(layer_id, task);
    // F2 はメインのタスクで処理するので、自分で窓を手前へ出す。
    layer::with_layers(|layers| {
        layers.activate_clicked(layer_id, layer::mouse_layer());
    });
    sync_focus();
}

/// 窓を作らず、渡したコマンドだけを実行する。
pub fn spawn_noterm(command: &[u8]) {
    let index = unsafe { TERM_COUNT };
    if index >= MAX_TERMS || command.is_empty() {
        return;
    }
    unsafe {
        TERMS[index] = Terminal::new();
        TERMS[index].used = true;
        TERMS[index].windowed = false;
        TERMS[index].focused = false;
        let mut n = command.len();
        if n > LINE_MAX {
            n = LINE_MAX;
        }
        let mut i = 0;
        while i < n {
            TERMS[index].command[i] = command[i];
            i += 1;
        }
        TERMS[index].command_len = n;
        TERM_COUNT = index + 1;
    }
    let enabled = crate::interrupt::enabled();
    crate::interrupt::disable();
    let task = task::new_task(task_entry, 64 * 1024, 1);
    unsafe {
        TERMS[index].task = task;
    }
    if enabled {
        crate::interrupt::enable();
    }
}

/// いま選ばれている窓に合わせて、各ターミナルへ選択状態を送る。
pub fn sync_focus() {
    let mut active = None;
    layer::with_layers(|layers| {
        active = layers.active_id();
    });
    unsafe {
        let mut i = 0;
        while i < TERM_COUNT {
            if TERMS[i].used && TERMS[i].windowed && TERMS[i].task != 0 {
                let want = active == Some(TERMS[i].layer);
                if TERMS[i].focused != want {
                    TERMS[i].focused = want;
                    task::send_message(TERMS[i].task, Message::WindowActive { active: want });
                }
            }
            i += 1;
        }
    }
}

fn input_key(ascii: u8, keycode: u8) {
    if keycode == KEY_UP {
        history_up();
        return;
    }
    if keycode == KEY_DOWN {
        history_down();
        return;
    }
    if ascii == b'\n' {
        newline_and_execute();
        return;
    }
    if ascii == 0x08 {
        backspace();
        return;
    }
    if ascii < 0x20 || ascii > 0x7e {
        return;
    }
    let t = term();
    // 末尾の 0 のために、127 文字まで。
    if t.line_len + 1 >= LINE_MAX {
        return;
    }
    t.line[t.line_len] = ascii;
    t.line_len += 1;
    t.history_index = 0;
    put_char(ascii);
}

fn backspace() {
    let t = term();
    if t.line_len == 0 {
        return;
    }
    t.line_len -= 1;
    t.line[t.line_len] = 0;
    erase_cursor();
    if t.cursor_x > 0 {
        t.cursor_x -= 1;
    } else if t.cursor_y > 0 {
        t.cursor_y -= 1;
        t.cursor_x = COLS - 1;
    }
    let id = layer_id();
    let x = inner_x(t.cursor_x);
    let y = inner_y(t.cursor_y);
    crate::interrupt::disable();
    layer::with_layers(|layers| {
        layers
            .layer_mut(id)
            .window
            .fill_rect(x, y, 8, 16, window::rgb(0x000000));
    });
    crate::interrupt::enable();
    request_rect(x, y, 8, 16);
    draw_cursor(true);
    redraw_cursor_cell();
}

fn newline_and_execute() {
    let t = term();
    erase_cursor();
    // 打った行を、いったんそのまま残して改行する。
    newline();
    let mut command = [0u8; LINE_MAX];
    let len = t.line_len;
    let mut i = 0;
    while i < len {
        command[i] = t.line[i];
        i += 1;
    }
    if len > 0 {
        push_history(&command, len);
    }
    t.line_len = 0;
    t.line = [0; LINE_MAX];
    t.history_index = 0;
    execute_line(&command, len);
    print_prompt();
    draw_cursor(true);
    redraw_cursor_cell();
}

fn execute_line(line: &[u8; LINE_MAX], len: usize) {
    if len == 0 {
        return;
    }
    let mut body = [0u8; LINE_MAX];
    let mut body_len = len;
    let mut i = 0;
    while i < len {
        body[i] = line[i];
        i += 1;
    }
    if let Some(cut) = find_pipe(&body, len) {
        run_pipe(&body, len, cut);
        return;
    }
    if let Some(cut) = find_redirect(&body, len) {
        if !begin_redirect(&body[cut + 1..len]) {
            return;
        }
        body_len = cut;
        while body_len > 0 && body[body_len - 1] == b' ' {
            body_len -= 1;
        }
    }
    execute_body(&body, body_len);
    end_redirect();
}

fn find_pipe(line: &[u8], len: usize) -> Option<usize> {
    let mut i = 0;
    while i < len {
        if line[i] == b'|' {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// 左の出力をパイプへ送り、右を窓なしの子ターミナルで同時に動かす。
fn run_pipe(line: &[u8], len: usize, cut: usize) {
    let mut left_end = cut;
    while left_end > 0 && line[left_end - 1] == b' ' {
        left_end -= 1;
    }
    let mut right_start = cut + 1;
    while right_start < len && line[right_start] == b' ' {
        right_start += 1;
    }
    if left_end == 0 || right_start >= len {
        print_err("pipe: need two commands");
        print_err_newline();
        term().last_exit = 1;
        return;
    }
    let Some(pipe) = crate::pipe::create() else {
        print_err("pipe: cannot open");
        print_err_newline();
        term().last_exit = 1;
        return;
    };
    let host = term_index();
    let Some(child) = spawn_pipe_child(&line[right_start..len], pipe, host) else {
        crate::pipe::release(pipe);
        print_err("pipe: cannot start");
        print_err_newline();
        term().last_exit = 1;
        return;
    };
    // パイプのあいだ、キーは右側のコマンドへ渡す。
    let parent_task = task::current_id();
    let parent_layer = unsafe { TERMS[host].layer };
    if unsafe { TERMS[host].windowed } {
        bind_layer_task(parent_layer, child);
    }
    term().pipe_out = pipe;
    task::set_current_pipes(None, Some(pipe));
    let mut left = [0u8; LINE_MAX];
    let mut i = 0;
    while i < left_end {
        left[i] = line[i];
        i += 1;
    }
    execute_body(&left, left_end);
    term().pipe_out = usize::MAX;
    task::set_current_pipes(None, None);
    crate::pipe::finish_write(pipe);
    let code = task::wait_finish(child);
    if unsafe { TERMS[host].windowed } {
        bind_layer_task(parent_layer, parent_task);
    }
    crate::pipe::release(pipe);
    term().last_exit = code;
}

fn term_index() -> usize {
    let id = task::current_id();
    unsafe {
        let mut i = 0;
        while i < TERM_COUNT {
            if TERMS[i].used && TERMS[i].task == id {
                return i;
            }
            i += 1;
        }
    }
    0
}

fn spawn_pipe_child(command: &[u8], pipe: usize, host: usize) -> Option<u64> {
    let index = unsafe {
        let mut found = None;
        let mut i = 0;
        while i < TERM_COUNT {
            if !TERMS[i].used {
                found = Some(i);
                break;
            }
            i += 1;
        }
        found.unwrap_or(TERM_COUNT)
    };
    if index >= MAX_TERMS || command.is_empty() {
        return None;
    }
    let enabled = crate::interrupt::enabled();
    crate::interrupt::disable();
    let task = task::new_task(task_entry, 64 * 1024, 1);
    task::set_pipes(task, Some(pipe), None);
    unsafe {
        TERMS[index] = Terminal::new();
        TERMS[index].used = true;
        TERMS[index].windowed = false;
        TERMS[index].focused = false;
        TERMS[index].exit_after = true;
        TERMS[index].stdin_pipe = pipe;
        TERMS[index].host = host;
        TERMS[index].task = task;
        let mut n = command.len();
        if n > LINE_MAX {
            n = LINE_MAX;
        }
        let mut i = 0;
        while i < n {
            TERMS[index].command[i] = command[i];
            i += 1;
        }
        TERMS[index].command_len = n;
        if index == TERM_COUNT {
            TERM_COUNT = index + 1;
        }
    }
    if enabled {
        crate::interrupt::enable();
    }
    Some(task)
}

fn execute_body(line: &[u8; LINE_MAX], len: usize) {
    if len == 0 {
        return;
    }
    let mut cmd_end = 0;
    while cmd_end < len && line[cmd_end] != b' ' {
        cmd_end += 1;
    }
    let mut arg_start = cmd_end;
    while arg_start < len && line[arg_start] == b' ' {
        arg_start += 1;
    }
    let cmd = &line[..cmd_end];
    if cmd != b"echo" {
        term().last_exit = 0;
    }
    if cmd == b"echo" {
        if arg_start < len {
            let arg = &line[arg_start..len];
            if arg == b"$?" {
                print_i32(term().last_exit);
            } else {
                print_bytes(arg);
            }
        }
        newline();
        term().last_exit = 0;
        return;
    }
    if cmd == b"clear" {
        clear();
        return;
    }
    if cmd == b"lspci" {
        lspci();
        return;
    }
    if cmd == b"ls" {
        ls(&line[arg_start..len]);
        return;
    }
    if cmd == b"cat" {
        cat(&line[arg_start..len]);
        return;
    }
    if cmd == b"memstat" {
        memstat();
        return;
    }
    if cmd == b"noterm" {
        if arg_start < len {
            spawn_noterm(&line[arg_start..len]);
        }
        return;
    }
    // 組み込みでなければ、同じ名前のファイルをアプリとして探す。
    if run_app(line, len, cmd_end) {
        return;
    }
    print_err("no such command: ");
    print_err_bytes(cmd);
    print_err_newline();
    term().last_exit = 1;
}

fn memstat() {
    let used = crate::memory::allocated_frames();
    let total = crate::memory::total_frames();
    print_str("Phys used : ");
    print_u32(used as u32);
    print_str(" frames (");
    print_u32((used * 4096 / 1024 / 1024) as u32);
    print_str(" MiB)");
    newline();
    print_str("Phys total: ");
    print_u32(total as u32);
    print_str(" frames (");
    print_u32((total * 4096 / 1024 / 1024) as u32);
    print_str(" MiB)");
    newline();
}

fn cat(name: &[u8]) {
    if name.is_empty() {
        cat_stdin();
        return;
    }
    let text = unsafe { core::str::from_utf8_unchecked(name) };
    match crate::fat::read_file(text) {
        Some(bytes) => {
            print_bytes(&bytes);
            if !bytes.is_empty() && bytes[bytes.len() - 1] != b'\n' && term().cursor_x != 0 {
                newline();
            }
        }
        None => {
            print_err("file not found: ");
            print_err_bytes(name);
            print_err_newline();
            term().last_exit = 1;
        }
    }
}

/// 標準入力を Ctrl-D まで読み、標準出力へ書く。
fn cat_stdin() {
    loop {
        let message = task::receive_message();
        let Message::Key {
            ascii,
            keycode,
            modifier,
            press,
        } = message
        else {
            continue;
        };
        if !press {
            continue;
        }
        let ctrl = modifier & (crate::keyboard::MOD_LCTRL | crate::keyboard::MOD_RCTRL) != 0;
        if ctrl && keycode == 7 {
            break;
        }
        if ascii == b'\n' {
            if term().redirect_on {
                print_err_newline();
            }
            newline();
        } else if ascii >= 0x20 && ascii <= 0x7e {
            if term().redirect_on {
                print_err_bytes(&[ascii]);
            }
            put_char(ascii);
        }
    }
    if !term().redirect_on && screen().cursor_x != 0 {
        newline();
    }
}

fn run_app(line: &[u8; LINE_MAX], len: usize, cmd_end: usize) -> bool {
    let name = unsafe { core::str::from_utf8_unchecked(&line[..cmd_end]) };
    let mut args: [&str; 32] = [""; 32];
    let mut argc = 0usize;
    let mut start = 0usize;
    while start < len && argc < 32 {
        while start < len && line[start] == b' ' {
            start += 1;
        }
        if start >= len {
            break;
        }
        let mut end = start;
        while end < len && line[end] != b' ' {
            end += 1;
        }
        args[argc] = unsafe { core::str::from_utf8_unchecked(&line[start..end]) };
        argc += 1;
        start = end;
    }
    // アプリの標準出力だけをリダイレクト先へつなぐ。終了の知らせは画面に残す。
    if term().redirect_on {
        task::set_redirect(Some(term().redirect_entry));
    }
    let result = crate::app::run(name, &args[..argc]);
    task::set_redirect(None);
    match result {
        Some(ret) => {
            term().last_exit = ret;
            true
        }
        None => false,
    }
}

fn print_i32(value: i32) {
    if value < 0 {
        put_char(b'-');
        print_u32((-(value as i64)) as u32);
    } else {
        print_u32(value as u32);
    }
}

fn print_u32(mut value: u32) {
    if value == 0 {
        put_char(b'0');
        return;
    }
    let mut buf = [0u8; 10];
    let mut i = 10;
    while value > 0 {
        i -= 1;
        buf[i] = b'0' + (value % 10) as u8;
        value /= 10;
    }
    print_bytes(&buf[i..]);
}

/// 引数が無ければルート、ディレクトリなら中身、ファイルなら名前だけを出す。
fn ls(path: &[u8]) {
    let text = if path.is_empty() {
        "/"
    } else {
        unsafe { core::str::from_utf8_unchecked(path) }
    };
    let (found, post_slash) = crate::fat::find_path(text);
    let Some(entry) = found else {
        print_err("no such file: ");
        print_err_bytes(path);
        print_err_newline();
        term().last_exit = 1;
        return;
    };
    if entry.is_dir() {
        crate::fat::for_each_in_dir(entry.cluster, |child| {
            print_str(child.name_str());
            newline();
        });
        return;
    }
    if post_slash {
        print_err("not a directory: ");
        print_err_bytes(path);
        print_err_newline();
        term().last_exit = 1;
        return;
    }
    print_str(entry.name_str());
    newline();
}

fn lspci() {
    for device in pci::devices() {
        let header = pci::header_type(device);
        let mut buf = [0u8; 64];
        let text = format_pci(device, header, &mut buf);
        print_str(text);
        newline();
    }
}

fn format_pci<'a>(device: &pci::PciDevice, header: u8, buf: &'a mut [u8; 64]) -> &'a str {
    // 例: 00:03.0 vendor=1b36 head=00 class=0c0330
    let mut i = 0;
    i = write_hex8(buf, i, device.bus);
    buf[i] = b':';
    i += 1;
    i = write_hex8(buf, i, device.device);
    buf[i] = b'.';
    i += 1;
    buf[i] = b'0' + device.function;
    i += 1;
    i = write_str(buf, i, b" vendor=");
    i = write_hex16(buf, i, device.vendor_id);
    i = write_str(buf, i, b" head=");
    i = write_hex8(buf, i, header);
    i = write_str(buf, i, b" class=");
    i = write_hex8(buf, i, ((device.class_code >> 16) & 0xff) as u8);
    i = write_hex8(buf, i, ((device.class_code >> 8) & 0xff) as u8);
    i = write_hex8(buf, i, (device.class_code & 0xff) as u8);
    unsafe { core::str::from_utf8_unchecked(&buf[..i]) }
}

fn write_str(buf: &mut [u8], mut i: usize, s: &[u8]) -> usize {
    let mut k = 0;
    while k < s.len() && i < buf.len() {
        buf[i] = s[k];
        i += 1;
        k += 1;
    }
    i
}

fn write_hex8(buf: &mut [u8], i: usize, value: u8) -> usize {
    write_hex_digit(buf, i, value >> 4);
    write_hex_digit(buf, i + 1, value & 0x0f)
}

fn write_hex16(buf: &mut [u8], i: usize, value: u16) -> usize {
    let i = write_hex8(buf, i, (value >> 8) as u8);
    write_hex8(buf, i, (value & 0xff) as u8)
}

fn write_hex_digit(buf: &mut [u8], i: usize, digit: u8) -> usize {
    buf[i] = if digit < 10 {
        b'0' + digit
    } else {
        b'a' + (digit - 10)
    };
    i + 1
}

fn clear() {
    let t = term();
    t.cursor_x = 0;
    t.cursor_y = 0;
    let id = layer_id();
    crate::interrupt::disable();
    layer::with_layers(|layers| {
        layers.layer_mut(id).window.fill_rect(
            4,
            24,
            COLS * 8,
            ROWS * 16,
            window::rgb(0x000000),
        );
    });
    crate::interrupt::enable();
    if unsafe { LIVE } {
        mainloop::request_window(WindowOp::Draw { layer: id });
    }
}

fn print_prompt() {
    print_str("> ");
}

fn print_str(text: &str) {
    print_bytes(text.as_bytes());
}

/// エラーと終了の知らせ。リダイレクト中も画面へ出す。
fn print_err(text: &str) {
    let saved = term().redirect_on;
    let pipe = term().pipe_out;
    term().redirect_on = false;
    term().pipe_out = usize::MAX;
    print_str(text);
    term().redirect_on = saved;
    term().pipe_out = pipe;
}

fn print_err_bytes(bytes: &[u8]) {
    let saved = term().redirect_on;
    let pipe = term().pipe_out;
    term().redirect_on = false;
    term().pipe_out = usize::MAX;
    print_bytes(bytes);
    term().redirect_on = saved;
    term().pipe_out = pipe;
}

fn print_err_newline() {
    let saved = term().redirect_on;
    let pipe = term().pipe_out;
    term().redirect_on = false;
    term().pipe_out = usize::MAX;
    newline();
    term().redirect_on = saved;
    term().pipe_out = pipe;
}

fn print_err_i32(value: i32) {
    let saved = term().redirect_on;
    term().redirect_on = false;
    print_i32(value);
    term().redirect_on = saved;
}

fn find_redirect(line: &[u8], len: usize) -> Option<usize> {
    let mut i = 0;
    while i < len {
        if line[i] == b'>' {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// `>` の右をファイルとして開く。無ければ作り、あれば先頭から上書きする。
fn begin_redirect(rest: &[u8]) -> bool {
    let mut start = 0;
    while start < rest.len() && rest[start] == b' ' {
        start += 1;
    }
    let mut end = rest.len();
    while end > start && rest[end - 1] == b' ' {
        end -= 1;
    }
    if start >= end {
        print_err("redirect: need a file name");
        print_err_newline();
        return false;
    }
    let path = unsafe { core::str::from_utf8_unchecked(&rest[start..end]) };
    let (found, post_slash) = crate::fat::find_path(path);
    if let Some(entry) = found {
        if entry.is_dir() || post_slash {
            print_err("redirect: is a directory");
            print_err_newline();
            return false;
        }
    }
    let loc = match crate::fat::create_file(path) {
        Ok(loc) => loc,
        Err(_) => {
            print_err("redirect: cannot open ");
            print_err_bytes(&rest[start..end]);
            print_err_newline();
            return false;
        }
    };
    if !crate::fat::truncate(loc.entry_offset) {
        print_err("redirect: cannot truncate");
        print_err_newline();
        return false;
    }
    let t = term();
    t.redirect_on = true;
    t.redirect_entry = loc.entry_offset;
    t.redirect_off = 0;
    true
}

fn end_redirect() {
    term().redirect_on = false;
    task::set_redirect(None);
}

fn write_redirect(bytes: &[u8]) {
    let (entry, off) = {
        let t = term();
        (t.redirect_entry, t.redirect_off)
    };
    let wrote = crate::fat::write_at(entry, off, bytes) as u32;
    term().redirect_off = off.saturating_add(wrote);
}

/// UTF-8 を1文字読む。壊れていれば、そのバイトをそのまま1文字にする。
fn decode_utf8(bytes: &[u8]) -> (char, usize) {
    if bytes.is_empty() {
        return ('\0', 0);
    }
    let first = bytes[0];
    let need = if first < 0x80 {
        1
    } else if first & 0xe0 == 0xc0 {
        2
    } else if first & 0xf0 == 0xe0 {
        3
    } else if first & 0xf8 == 0xf0 {
        4
    } else {
        1
    };
    if need == 1 || bytes.len() < need {
        return (first as char, 1);
    }
    match core::str::from_utf8(&bytes[..need]) {
        Ok(text) => (text.chars().next().unwrap_or(first as char), need),
        Err(_) => (first as char, 1),
    }
}

fn print_bytes(bytes: &[u8]) {
    if term().pipe_out != usize::MAX {
        let _ = crate::pipe::write(term().pipe_out, bytes);
        return;
    }
    if term().redirect_on {
        write_redirect(bytes);
        return;
    }
    let mut i = 0;
    while i < bytes.len() {
        let (c, used) = decode_utf8(&bytes[i..]);
        i += used;
        if c == '\r' {
            continue;
        }
        if c == '\n' {
            newline();
            continue;
        }
        if (c as u32) < 0x20 {
            continue;
        }
        put_glyph(c);
    }
}

fn put_char(c: u8) {
    if term().pipe_out != usize::MAX {
        let _ = crate::pipe::write(term().pipe_out, &[c]);
        return;
    }
    if term().redirect_on {
        write_redirect(&[c]);
        return;
    }
    put_glyph(c as char);
}

fn put_glyph(c: char) {
    let width_cols = if crate::kanji::char_width(c) == 16 { 2 } else { 1 };
    let (id, x, y) = {
        let t = screen();
        if !t.windowed {
            return;
        }
        if t.cursor_x + width_cols > COLS {
            // 行末に全角が入らないときは、先に改行する。
            drop_cursor_for_wrap();
        }
        let t = screen();
        (t.layer, inner_x(t.cursor_x), inner_y(t.cursor_y))
    };
    erase_cursor();
    let mut buf = [0u8; 4];
    let text = c.encode_utf8(&mut buf);
    crate::interrupt::disable();
    layer::with_layers(|layers| {
        layers.layer_mut(id).window.write_string(
            x,
            y,
            text,
            window::rgb(0xffffff),
            Some(window::rgb(0x000000)),
            &font::FONT_UNSCII_16,
        );
    });
    crate::interrupt::enable();
    request_rect(x, y, width_cols * 8, 16);
    let wrap = {
        let t = screen();
        t.cursor_x += width_cols;
        t.cursor_x >= COLS
    };
    if wrap {
        screen().cursor_x = 0;
        newline();
    } else {
        draw_cursor(true);
        redraw_cursor_cell();
    }
}

/// 全角が行末に入らないとき、カーソルだけ次の行へ送る。
fn drop_cursor_for_wrap() {
    let t = screen();
    if !t.windowed {
        return;
    }
    erase_cursor();
    t.cursor_x = 0;
    if t.cursor_y + 1 < ROWS {
        t.cursor_y += 1;
    } else {
        scroll1();
    }
}

fn newline() {
    if term().pipe_out != usize::MAX {
        let _ = crate::pipe::write(term().pipe_out, b"\n");
        return;
    }
    if term().redirect_on {
        write_redirect(b"\n");
        return;
    }
    let t = screen();
    if !t.windowed {
        return;
    }
    erase_cursor();
    t.cursor_x = 0;
    if t.cursor_y + 1 < ROWS {
        t.cursor_y += 1;
    } else {
        scroll1();
    }
    draw_cursor(true);
    redraw_cursor_cell();
}

fn scroll1() {
    let id = layer_id();
    crate::interrupt::disable();
    layer::with_layers(|layers| {
        let window = &mut layers.layer_mut(id).window;
        // 内側だけを 16 ピクセル上げる。窓全体の scroll_up は使わない。
        let mut row = 1;
        while row < ROWS {
            copy_row(window, row, row - 1);
            row += 1;
        }
        window.fill_rect(4, inner_y(ROWS - 1), COLS * 8, 16, window::rgb(0x000000));
    });
    crate::interrupt::enable();
    if unsafe { LIVE } {
        mainloop::request_window(WindowOp::Draw { layer: id });
    }
}

fn copy_row(window: &mut window::Window, from: u32, to: u32) {
    window.copy_rect(4, inner_y(from), 4, inner_y(to), COLS * 8, 16);
}

fn history_up() {
    let t = term();
    // size() - 1 は、件数が 0 のとき符号なしで巨大になるので使わない。
    if t.history_index < t.history_count {
        if t.history_index == 0 {
            t.draft = t.line;
            t.draft_len = t.line_len;
        }
        t.history_index += 1;
        let slot = t.history_index - 1;
        replace_line(&t.history[slot], t.history_len[slot]);
    }
}

fn history_down() {
    let t = term();
    if t.history_index == 0 {
        return;
    }
    t.history_index -= 1;
    if t.history_index == 0 {
        let draft = t.draft;
        let len = t.draft_len;
        replace_line(&draft, len);
    } else {
        let slot = t.history_index - 1;
        let line = t.history[slot];
        let len = t.history_len[slot];
        replace_line(&line, len);
    }
}

fn replace_line(src: &[u8; LINE_MAX], len: usize) {
    // いまの入力を消してから、履歴の行を出す。
    while term().line_len > 0 {
        backspace();
    }
    let t = term();
    let mut i = 0;
    while i < len {
        t.line[i] = src[i];
        i += 1;
    }
    t.line_len = len;
    print_bytes(&src[..len]);
}

fn push_history(line: &[u8; LINE_MAX], len: usize) {
    let t = term();
    // 先頭が最新。古いものは後ろへずらす。
    let mut i = HISTORY_MAX - 1;
    while i > 0 {
        t.history[i] = t.history[i - 1];
        t.history_len[i] = t.history_len[i - 1];
        i -= 1;
    }
    t.history[0] = *line;
    t.history_len[0] = len;
    if t.history_count < HISTORY_MAX {
        t.history_count += 1;
    }
}

fn erase_cursor() {
    let t = term();
    if !t.cursor_on {
        return;
    }
    draw_cursor(false);
}

fn draw_cursor(on: bool) {
    let t = term();
    if !t.windowed {
        t.cursor_on = false;
        return;
    }
    t.cursor_on = on;
    let id = layer_id();
    let x = inner_x(t.cursor_x);
    let y = inner_y(t.cursor_y);
    let color = if on {
        window::rgb(0xffffff)
    } else {
        window::rgb(0x000000)
    };
    crate::interrupt::disable();
    layer::with_layers(|layers| {
        layers
            .layer_mut(id)
            .window
            .fill_rect(x, y, 7, 15, color);
    });
    crate::interrupt::enable();
}

fn redraw_cursor_cell() {
    let t = term();
    request_rect(inner_x(t.cursor_x), inner_y(t.cursor_y), 8, 16);
}

fn request_rect(x: u32, y: u32, w: u32, h: u32) {
    if unsafe { !LIVE } || !term().windowed {
        return;
    }
    mainloop::request_window(WindowOp::DrawRect {
        layer: layer_id(),
        x: x as i32,
        y: y as i32,
        w: w as i32,
        h: h as i32,
    });
}
