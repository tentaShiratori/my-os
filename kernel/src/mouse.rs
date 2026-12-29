//! マウスカーソルの見た目と位置。背景色で消すので、タスクバーに重なると表示が崩れる。

use crate::graphics;
use common::PixelColor;

pub const CURSOR_WIDTH: i32 = 12;
pub const CURSOR_HEIGHT: i32 = 19;

/// `@` が黒、`.` が白、空白は透明。
const CURSOR_SHAPE: [&str; 19] = [
    "@           ",
    "@@          ",
    "@.@         ",
    "@..@        ",
    "@...@       ",
    "@....@      ",
    "@.....@     ",
    "@......@    ",
    "@.......@   ",
    "@........@  ",
    "@.........@ ",
    "@..........@",
    "@......@@@@@",
    "@...@..@    ",
    "@..@ @..@   ",
    "@.@  @..@   ",
    "@@    @..@  ",
    "@     @..@  ",
    "       @@   ",
];

#[derive(Clone, Copy)]
pub struct Vector2D {
    pub x: i32,
    pub y: i32,
}

impl Vector2D {
    pub const fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }
}

pub struct MouseCursor {
    pub pos: Vector2D,
    desktop: PixelColor,
}

impl MouseCursor {
    pub fn new(pos: Vector2D, desktop: PixelColor) -> Self {
        Self { pos, desktop }
    }

    pub fn draw(&self) {
        draw_shape(self.pos, false, self.desktop);
    }

    pub fn erase(&self) {
        draw_shape(self.pos, true, self.desktop);
    }

    pub fn move_by(&mut self, dx: i32, dy: i32, screen_w: i32, screen_h: i32) {
        self.erase();
        self.pos.x = clamp(self.pos.x + dx, 0, screen_w - 1);
        self.pos.y = clamp(self.pos.y + dy, 0, screen_h - 1);
        self.draw();
    }
}

fn draw_shape(pos: Vector2D, erase: bool, desktop: PixelColor) {
    graphics::with_writer(|writer| {
        let mut y = 0;
        while y < CURSOR_HEIGHT {
            let row = CURSOR_SHAPE[y as usize].as_bytes();
            let mut x = 0;
            while x < CURSOR_WIDTH {
                let px = pos.x + x;
                let py = pos.y + y;
                if px >= 0 && py >= 0 {
                    let pixel = row[x as usize];
                    if erase {
                        if pixel != b' ' {
                            writer.write_pixel(px as u32, py as u32, desktop);
                        }
                    } else if pixel == b'@' {
                        writer.write_pixel(px as u32, py as u32, PixelColor::new(0, 0, 0));
                    } else if pixel == b'.' {
                        writer.write_pixel(px as u32, py as u32, PixelColor::new(255, 255, 255));
                    }
                }
                x += 1;
            }
            y += 1;
        }
    });
}

fn clamp(value: i32, min: i32, max: i32) -> i32 {
    if value < min {
        min
    } else if value > max {
        max
    } else {
        value
    }
}
