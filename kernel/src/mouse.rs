//! マウスカーソルの見た目。透明な画素の下は、重ね合わせで下のレイヤが見える。

use crate::graphics;
use crate::layer;
use crate::window::Window;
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

/// カーソルの透明色。画面の他の色とぶつからない色にする。
pub const TRANSPARENT: PixelColor = PixelColor::new(1, 0, 1);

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

/// カーソル用のウィンドウを作り、形を描く。
pub fn make_cursor_window() -> Window {
    let mut window = Window::new(
        CURSOR_WIDTH as u32,
        CURSOR_HEIGHT as u32,
        graphics::pixel_format(),
    );
    window.set_transparent(TRANSPARENT);
    window.fill(TRANSPARENT);

    let mut y = 0;
    while y < CURSOR_HEIGHT {
        let row = CURSOR_SHAPE[y as usize].as_bytes();
        let mut x = 0;
        while x < CURSOR_WIDTH {
            let pixel = row[x as usize];
            if pixel == b'@' {
                window_write(&mut window, x, y, PixelColor::new(0, 0, 0));
            } else if pixel == b'.' {
                window_write(&mut window, x, y, PixelColor::new(255, 255, 255));
            }
            x += 1;
        }
        y += 1;
    }
    window
}

fn window_write(window: &mut Window, x: i32, y: i32, color: PixelColor) {
    use common::PixelWriter;
    window.write_pixel(x as u32, y as u32, color);
}

pub struct MouseCursor {
    pub pos: Vector2D,
    layer_id: usize,
    /// 左ボタンを押しているあいだ、つかんでいるレイヤ。
    grabbed: Option<usize>,
    /// 前回の左ボタン。押した瞬間だけ、つかむ判定をする。
    prev_left: bool,
}

impl MouseCursor {
    pub fn new(pos: Vector2D, layer_id: usize) -> Self {
        Self {
            pos,
            layer_id,
            grabbed: None,
            prev_left: false,
        }
    }

    /// いま窓をつかんで動かしているか。
    pub fn dragging(&self) -> bool {
        self.grabbed.is_some()
    }

    /// 移動とボタンの状態を受け取る。左ボタンはビット0。
    pub fn on_report(&mut self, dx: i32, dy: i32, buttons: u8, screen_w: i32, screen_h: i32) {
        let old_x = self.pos.x;
        let old_y = self.pos.y;
        // 画面の外へ出ないようにする。端で反対側へ回り込まない。
        self.pos.x = clamp(self.pos.x + dx, 0, screen_w - 1);
        self.pos.y = clamp(self.pos.y + dy, 0, screen_h - 1);
        let moved_x = self.pos.x - old_x;
        let moved_y = self.pos.y - old_y;
        let left = buttons & 1 != 0;

        layer::with_layers(|layers| {
            layers.move_to(self.layer_id, self.pos.x, self.pos.y);

            if left && !self.prev_left {
                // 押した瞬間に、カーソルの下のいちばん手前を探す。
                if let Some(id) = layers.find_top_at(self.pos.x, self.pos.y, self.layer_id) {
                    layers.activate_clicked(id, self.layer_id);
                    // タイトルバーの上で押したときだけ、窓をつかむ。
                    let layer = layers.layer(id);
                    let local_y = self.pos.y - layer.y;
                    if layer.draggable && local_y >= 0 && local_y < 24 {
                        self.grabbed = Some(id);
                    }
                } else {
                    layers.deactivate_all();
                }
            }
            if left {
                if let Some(id) = self.grabbed {
                    layers.move_by(id, moved_x, moved_y);
                }
            } else {
                self.grabbed = None;
            }
            self.prev_left = left;
        });
    }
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
