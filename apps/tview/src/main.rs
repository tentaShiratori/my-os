//! テキストファイルを窓に出し、上下とページでスクロールする。
//!
//! `tview [-w WIDTH] [-h HEIGHT] [-t TAB] <file>`
//! 既定は 80 列、20 行、タブ幅 8。

#![no_std]
#![no_main]

use syscall::AppEvent;

const KEY_UP: u64 = 0x52;
const KEY_DOWN: u64 = 0x51;
const KEY_PAGE_UP: u64 = 0x4b;
const KEY_PAGE_DOWN: u64 = 0x4e;

#[no_mangle]
pub extern "sysv64" fn _start(argc: i32, argv: *const *const u8) -> ! {
    let mut cols = 80usize;
    let mut rows = 20usize;
    let mut tab = 8usize;
    let mut path: Option<*const u8> = None;
    let mut i = 1i32;
    while i < argc {
        let arg = unsafe { syscall::arg_bytes(*argv.add(i as usize)) };
        if arg == b"-w" || arg == b"-h" || arg == b"-t" {
            if i + 1 >= argc {
                syscall::exit(1);
            }
            i += 1;
            let value = parse_usize(unsafe { syscall::arg_bytes(*argv.add(i as usize)) }).unwrap_or(0);
            if arg == b"-w" && value > 0 {
                cols = value;
            } else if arg == b"-h" && value > 0 {
                rows = value;
            } else if arg == b"-t" && value > 0 {
                tab = value;
            }
        } else {
            path = Some(unsafe { *argv.add(i as usize) });
        }
        i += 1;
    }
    let Some(path) = path else {
        syscall::exit(1);
    };
    let fd = match syscall::open(path, 0) {
        Ok(fd) => fd,
        Err(_) => syscall::exit(1),
    };
    let mut size = 0u64;
    let addr = match syscall::map_file(fd, &mut size) {
        Ok(addr) => addr,
        Err(_) => syscall::exit(1),
    };
    let bytes = unsafe { core::slice::from_raw_parts(addr as *const u8, size as usize) };

    let width = (cols * 8 + 8) as u64;
    let height = (rows * 16 + 28) as u64;
    let layer = match syscall::open_window(width, height, 20, 20, "tview") {
        Ok(id) => id,
        Err(_) => syscall::exit(1),
    };

    let mut top = 0usize;
    draw(layer, bytes, top, cols, rows, tab);
    let mut events = [AppEvent::empty(); 1];
    loop {
        if let Ok(count) = syscall::read_event(&mut events) {
            if count == 0 {
                continue;
            }
            if events[0].kind == syscall::EVENT_QUIT {
                break;
            }
            if events[0].kind == syscall::EVENT_KEY && events[0].arg3 == 1 {
                let key = events[0].arg1;
                let line_count = count_lines(bytes);
                if key == KEY_UP && top > 0 {
                    top -= 1;
                } else if key == KEY_DOWN && top + 1 < line_count {
                    top += 1;
                } else if key == KEY_PAGE_UP {
                    let step = rows / 2;
                    top = top.saturating_sub(step.max(1));
                } else if key == KEY_PAGE_DOWN {
                    let step = (rows / 2).max(1);
                    if top + step < line_count {
                        top += step;
                    }
                }
                draw(layer, bytes, top, cols, rows, tab);
            }
        }
    }
    let _ = syscall::close_window(layer);
    syscall::exit(0);
}

fn draw(layer: u64, bytes: &[u8], top: usize, cols: usize, rows: usize, tab: usize) {
    let _ = syscall::win_fill(
        layer | syscall::LAYER_NO_REDRAW,
        4,
        24,
        (cols * 8) as u64,
        (rows * 16) as u64,
        0x000000,
    );
    let mut line = 0usize;
    let mut row = 0usize;
    let mut i = 0usize;
    while i <= bytes.len() && row < rows {
        let start = i;
        while i < bytes.len() && bytes[i] != b'\n' {
            i += 1;
        }
        if line >= top {
            draw_line(layer, &bytes[start..i], row, cols, tab);
            row += 1;
        }
        line += 1;
        if i < bytes.len() {
            i += 1;
        } else {
            break;
        }
    }
    let _ = syscall::win_redraw(layer);
}

fn draw_line(layer: u64, line: &[u8], row: usize, cols: usize, tab: usize) {
    let mut col = 0usize;
    let mut i = 0usize;
    let y = (24 + row * 16) as u64;
    while i < line.len() && col < cols {
        if line[i] == b'\r' {
            i += 1;
            continue;
        }
        if line[i] == b'\t' {
            let next = (col / tab + 1) * tab;
            while col < next && col < cols {
                let _ = syscall::win_write_string(
                    layer | syscall::LAYER_NO_REDRAW,
                    (4 + col * 8) as u64,
                    y,
                    0xffffff,
                    " ",
                );
                col += 1;
            }
            i += 1;
            continue;
        }
        let (ch, used, width) = decode(&line[i..]);
        if col + width > cols {
            break;
        }
        let mut buf = [0u8; 4];
        let text = ch.encode_utf8(&mut buf);
        let _ = syscall::win_write_string(
            layer | syscall::LAYER_NO_REDRAW,
            (4 + col * 8) as u64,
            y,
            0xffffff,
            text,
        );
        col += width;
        i += used;
    }
}

fn decode(bytes: &[u8]) -> (char, usize, usize) {
    if bytes.is_empty() {
        return (' ', 0, 1);
    }
    let first = bytes[0];
    let need = if first < 0x80 {
        1
    } else if first & 0xe0 == 0xc0 {
        2
    } else if first & 0xf0 == 0xe0 {
        3
    } else {
        1
    };
    if need > 1 && bytes.len() >= need {
        if let Ok(text) = core::str::from_utf8(&bytes[..need]) {
            if let Some(ch) = text.chars().next() {
                return (ch, need, 2);
            }
        }
    }
    (first as char, 1, 1)
}

fn count_lines(bytes: &[u8]) -> usize {
    if bytes.is_empty() {
        return 0;
    }
    let mut count = 1usize;
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\n' {
            count += 1;
        }
        i += 1;
    }
    if bytes[bytes.len() - 1] == b'\n' {
        count -= 1;
    }
    count
}

fn parse_usize(bytes: &[u8]) -> Option<usize> {
    if bytes.is_empty() {
        return None;
    }
    let mut value = 0usize;
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] < b'0' || bytes[i] > b'9' {
            return None;
        }
        value = value * 10 + (bytes[i] - b'0') as usize;
        i += 1;
    }
    Some(value)
}
