//! レイヤと、重ね順の管理。下から順に描き、透明な画素は下のレイヤを見せる。

use crate::graphics;
use crate::window::Window;
use alloc::vec::Vec;
use core::ptr::addr_of_mut;

pub struct Layer {
    pub window: Window,
    pub x: i32,
    pub y: i32,
}

pub struct LayerManager {
    layers: Vec<Layer>,
    /// 下から上へのレイヤ番号。
    order: Vec<usize>,
}

impl LayerManager {
    pub fn new() -> Self {
        Self {
            layers: Vec::new(),
            order: Vec::new(),
        }
    }

    pub fn add(&mut self, layer: Layer) -> usize {
        let id = self.layers.len();
        self.layers.push(layer);
        self.order.push(id);
        id
    }

    pub fn layer_mut(&mut self, id: usize) -> &mut Layer {
        &mut self.layers[id]
    }

    pub fn move_to(&mut self, id: usize, x: i32, y: i32) {
        self.layers[id].x = x;
        self.layers[id].y = y;
    }

    /// 画面の矩形を、下のレイヤから描き直す。
    /// 各レイヤは影バッファの重なった部分をまとめて写す。透明な画素は飛ばす。
    pub fn draw_rect(&self, x: i32, y: i32, width: i32, height: i32) {
        let mut i = 0;
        while i < self.order.len() {
            let layer = &self.layers[self.order[i]];
            self.blit_overlap(layer, x, y, width, height);
            i += 1;
        }
    }

    pub fn draw_all(&self) {
        let (width, height) = graphics::screen_size();
        self.draw_rect(0, 0, width as i32, height as i32);
    }

    fn blit_overlap(&self, layer: &Layer, x: i32, y: i32, width: i32, height: i32) {
        let left = max_i32(x, layer.x);
        let top = max_i32(y, layer.y);
        let right = min_i32(x + width, layer.x + layer.window.width() as i32);
        let bottom = min_i32(y + height, layer.y + layer.window.height() as i32);
        if left >= right || top >= bottom {
            return;
        }
        let src_x = (left - layer.x) as u32;
        let src_y = (top - layer.y) as u32;
        layer.window.blit_rect(
            src_x,
            src_y,
            (right - left) as u32,
            (bottom - top) as u32,
            left,
            top,
        );
    }
}

fn max_i32(a: i32, b: i32) -> i32 {
    if a > b {
        a
    } else {
        b
    }
}

fn min_i32(a: i32, b: i32) -> i32 {
    if a < b {
        a
    } else {
        b
    }
}

static mut LAYERS: Option<LayerManager> = None;

pub fn init() {
    unsafe {
        *addr_of_mut!(LAYERS) = Some(LayerManager::new());
    }
}

pub fn with_layers<F: FnOnce(&mut LayerManager)>(f: F) {
    unsafe {
        if let Some(layers) = (*addr_of_mut!(LAYERS)).as_mut() {
            f(layers);
        }
    }
}
