//! BMP と JPEG を窓に表示する。Ctrl-Q か閉じる操作で終わる。
//!
//! 本は `stb_image` を使う。こちらは BMP と、基本的な JPEG を自分で読む。

#![no_std]
#![no_main]

mod jpeg;

use syscall::AppEvent;

const MAX_W: usize = 400;
const MAX_H: usize = 300;

static mut PIXELS: [u32; MAX_W * MAX_H] = [0; MAX_W * MAX_H];

#[no_mangle]
pub extern "sysv64" fn _start(argc: i32, argv: *const *const u8) -> ! {
    if argc < 2 {
        syscall::exit(1);
    }
    let path = unsafe { *argv.add(1) };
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
    let Some((width, height)) = decode(bytes) else {
        syscall::exit(1);
    };
    let layer = match syscall::open_window(
        width as u64 + 8,
        height as u64 + 28,
        10,
        10,
        "gview",
    ) {
        Ok(id) => id,
        Err(_) => syscall::exit(1),
    };
    draw(layer, width, height);
    let _ = syscall::win_redraw(layer);

    let mut events = [AppEvent::empty(); 1];
    loop {
        if let Ok(count) = syscall::read_event(&mut events) {
            if count > 0 && events[0].kind == syscall::EVENT_QUIT {
                break;
            }
        }
    }
    let _ = syscall::close_window(layer);
    syscall::exit(0);
}

fn decode(bytes: &[u8]) -> Option<(usize, usize)> {
    if bytes.len() >= 2 && bytes[0] == b'B' && bytes[1] == b'M' {
        return decode_bmp(bytes);
    }
    if bytes.len() >= 2 && bytes[0] == 0xff && bytes[1] == 0xd8 {
        return jpeg::decode(bytes, unsafe { &mut *core::ptr::addr_of_mut!(PIXELS) }, MAX_W, MAX_H);
    }
    None
}

fn decode_bmp(bytes: &[u8]) -> Option<(usize, usize)> {
    if bytes.len() < 54 {
        return None;
    }
    let offset = read_u32(bytes, 10) as usize;
    let width = read_i32(bytes, 18);
    let height = read_i32(bytes, 22);
    let planes = read_u16(bytes, 26);
    let bpp = read_u16(bytes, 28);
    let compression = read_u32(bytes, 30);
    // 0 は無圧縮。3 はマスク付きの 32 ビットで、ImageMagick がよく書く。
    if planes != 1 || (compression != 0 && compression != 3) || width <= 0 || height == 0 {
        return None;
    }
    if compression == 3 && bpp != 32 {
        return None;
    }
    let width = width as usize;
    let top_down = height < 0;
    let height = if height < 0 { (-height) as usize } else { height as usize };
    if width > MAX_W || height > MAX_H || (bpp != 24 && bpp != 32) {
        return None;
    }
    let mut red_mask = 0x00ff_0000u32;
    let mut green_mask = 0x0000_ff00u32;
    let mut blue_mask = 0x0000_00ffu32;
    if compression == 3 {
        if bytes.len() < 66 {
            return None;
        }
        red_mask = read_u32(bytes, 54);
        green_mask = read_u32(bytes, 58);
        blue_mask = read_u32(bytes, 62);
        if red_mask == 0 || green_mask == 0 || blue_mask == 0 {
            return None;
        }
    }
    let row_bytes = ((bpp as usize * width + 31) / 32) * 4;
    if offset + row_bytes * height > bytes.len() {
        return None;
    }
    let mut y = 0usize;
    while y < height {
        let src_y = if top_down { y } else { height - 1 - y };
        let row = offset + src_y * row_bytes;
        let mut x = 0usize;
        while x < width {
            let p = row + x * (bpp as usize / 8);
            let (r, g, b) = if bpp == 24 || compression == 0 {
                (bytes[p + 2] as u32, bytes[p + 1] as u32, bytes[p] as u32)
            } else {
                let pixel = read_u32(bytes, p);
                (
                    mask_channel(pixel, red_mask),
                    mask_channel(pixel, green_mask),
                    mask_channel(pixel, blue_mask),
                )
            };
            unsafe {
                PIXELS[y * MAX_W + x] = (r << 16) | (g << 8) | b;
            }
            x += 1;
        }
        y += 1;
    }
    Some((width, height))
}

fn mask_channel(pixel: u32, mask: u32) -> u32 {
    let mut shift = 0u32;
    let mut bits = mask;
    while bits & 1 == 0 {
        bits >>= 1;
        shift += 1;
    }
    let value = (pixel & mask) >> shift;
    let max = bits;
    if max == 0 || max == 255 {
        value
    } else {
        value * 255 / max
    }
}

fn draw(layer: u64, width: usize, height: usize) {
    let mut y = 0usize;
    while y < height {
        let mut x = 0usize;
        while x < width {
            let color = unsafe { PIXELS[y * MAX_W + x] };
            let mut run = 1usize;
            while x + run < width && unsafe { PIXELS[y * MAX_W + x + run] } == color {
                run += 1;
            }
            let _ = syscall::win_fill(
                layer | syscall::LAYER_NO_REDRAW,
                (4 + x) as u64,
                (24 + y) as u64,
                run as u64,
                1,
                color,
            );
            x += run;
        }
        y += 1;
    }
}

fn read_u16(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}

fn read_u32(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

fn read_i32(bytes: &[u8], at: usize) -> i32 {
    i32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}
