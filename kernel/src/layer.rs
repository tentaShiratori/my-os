//! レイヤと、重ね順の管理。下から順に描き、透明な画素は下のレイヤを見せる。

use crate::graphics;
use crate::window::Window;
use alloc::vec::Vec;
use core::ptr::addr_of_mut;

pub struct Layer {
    pub window: Window,
    pub x: i32,
    pub y: i32,
    /// マウスでつかんで動かせるか。
    pub draggable: bool,
    /// タイトルバーを持つ窓か。背景やコンソールは持たない。
    pub titled: bool,
    pub title: &'static str,
    pub active: bool,
    /// 閉じたレイヤ。重ね順からは外すが、番号は残す。
    pub removed: bool,
}

impl Layer {
    pub fn new(window: Window, x: i32, y: i32) -> Self {
        Self {
            window,
            x,
            y,
            draggable: false,
            titled: false,
            title: "",
            active: false,
            removed: false,
        }
    }

    pub fn with_title(mut self, title: &'static str) -> Self {
        self.titled = true;
        self.title = title;
        self
    }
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

    /// マウスより下へ足す。新しく作った窓がカーソルより手前に出ないようにする。
    pub fn add_below_mouse(&mut self, layer: Layer) -> usize {
        let id = self.add(layer);
        let mouse = mouse_layer();
        if mouse == 0 && self.order.len() == 1 {
            return id;
        }
        // いったん末尾にあるので、マウスのすぐ下へ移す。
        self.raise_below(id, mouse);
        id
    }

    pub fn layer(&self, id: usize) -> &Layer {
        &self.layers[id]
    }

    pub fn layer_mut(&mut self, id: usize) -> &mut Layer {
        &mut self.layers[id]
    }

    /// いま持っているレイヤの数。
    pub fn len(&self) -> usize {
        self.layers.len()
    }

    /// レイヤを重ね順から外し、その場所を描き直す。
    pub fn remove(&mut self, id: usize) {
        if id >= self.layers.len() || self.layers[id].removed {
            return;
        }
        let x = self.layers[id].x;
        let y = self.layers[id].y;
        let w = self.layers[id].window.width() as i32;
        let h = self.layers[id].window.height() as i32;
        self.layers[id].removed = true;
        self.layers[id].active = false;
        let mut i = 0;
        while i < self.order.len() {
            if self.order[i] == id {
                self.order.remove(i);
                break;
            }
            i += 1;
        }
        self.draw_rect(x, y, w, h);
    }

    pub fn set_draggable(&mut self, id: usize, draggable: bool) {
        self.layers[id].draggable = draggable;
    }

    pub fn move_to(&mut self, id: usize, x: i32, y: i32) {
        let old_x = self.layers[id].x;
        let old_y = self.layers[id].y;
        let width = self.layers[id].window.width() as i32;
        let height = self.layers[id].window.height() as i32;
        self.layers[id].x = x;
        self.layers[id].y = y;
        // 移動前と移動後の両方を描き直す。
        self.draw_rect(old_x, old_y, width, height);
        self.draw_rect(x, y, width, height);
    }

    pub fn move_by(&mut self, id: usize, dx: i32, dy: i32) {
        let x = self.layers[id].x + dx;
        let y = self.layers[id].y + dy;
        self.move_to(id, x, y);
    }

    /// 画面の矩形を、下のレイヤから描き直す。
    /// 各レイヤは影バッファの重なった部分をまとめて写す。透明な画素は飛ばす。
    pub fn draw_rect(&self, x: i32, y: i32, width: i32, height: i32) {
        self.draw_rect_from(0, x, y, width, height);
    }

    /// 指定した重ね順より下は描き直さない。内容だけ変えたときに使う。
    pub fn draw_id(&self, id: usize) {
        let layer = &self.layers[id];
        self.draw_id_rect(
            id,
            0,
            0,
            layer.window.width() as i32,
            layer.window.height() as i32,
        );
    }

    /// 窓の中の矩形だけを描き直す。座標は窓の左上から。
    pub fn draw_id_rect(&self, id: usize, x: i32, y: i32, width: i32, height: i32) {
        let layer = &self.layers[id];
        let height_index = self.height_of(id);
        self.draw_rect_from(height_index, layer.x + x, layer.y + y, width, height);
    }

    /// いま手前にある窓。どれも選ばれていなければ `None`。
    pub fn active_id(&self) -> Option<usize> {
        let mut i = 0;
        while i < self.layers.len() {
            if self.layers[i].active {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    /// クリックした窓をアクティブにし、マウスのすぐ下へ上げる。
    /// 背景やコンソールなら、全部の窓を非アクティブにする。
    pub fn activate_clicked(&mut self, id: usize, mouse_id: usize) {
        if !self.layers[id].titled {
            self.deactivate_all();
            return;
        }
        let previous = self.active_id();
        if previous != Some(id) {
            self.deactivate_all();
            self.layers[id].active = true;
            let title = self.layers[id].title;
            crate::window::draw_title(&mut self.layers[id].window, title, true);
        }
        self.raise_below(id, mouse_id);
        let layer = &self.layers[id];
        self.draw_rect(
            layer.x,
            layer.y,
            layer.window.width() as i32,
            layer.window.height() as i32,
        );
        if let Some(prev) = previous {
            if prev != id {
                let layer = &self.layers[prev];
                self.draw_rect(
                    layer.x,
                    layer.y,
                    layer.window.width() as i32,
                    layer.window.height() as i32,
                );
            }
        }
    }

    pub fn deactivate_all(&mut self) {
        let mut i = 0;
        while i < self.layers.len() {
            if self.layers[i].active {
                self.layers[i].active = false;
                let title = self.layers[i].title;
                crate::window::draw_title(&mut self.layers[i].window, title, false);
                let x = self.layers[i].x;
                let y = self.layers[i].y;
                let w = self.layers[i].window.width() as i32;
                let h = self.layers[i].window.height() as i32;
                self.draw_rect(x, y, w, h);
            }
            i += 1;
        }
    }

    /// `id` を `below_id` のすぐ下へ移す。マウスより手前にはしない。
    fn raise_below(&mut self, id: usize, below_id: usize) {
        let mut from = None;
        let mut i = 0;
        while i < self.order.len() {
            if self.order[i] == id {
                from = Some(i);
                break;
            }
            i += 1;
        }
        let Some(from) = from else {
            return;
        };
        self.order.remove(from);
        let mut mouse_at = self.order.len();
        let mut j = 0;
        while j < self.order.len() {
            if self.order[j] == below_id {
                mouse_at = j;
                break;
            }
            j += 1;
        }
        self.order.insert(mouse_at, id);
    }

    pub fn draw_all(&self) {
        let (width, height) = graphics::screen_size();
        self.draw_rect(0, 0, width as i32, height as i32);
    }

    /// その座標で、いちばん上にある不透明なレイヤを返す。
    /// `skip` は探さないレイヤ。マウスカーソル自身を除くときに使う。
    pub fn find_top_at(&self, x: i32, y: i32, skip: usize) -> Option<usize> {
        let mut i = self.order.len();
        while i > 0 {
            i -= 1;
            let id = self.order[i];
            if id == skip {
                continue;
            }
            let layer = &self.layers[id];
            let local_x = x - layer.x;
            let local_y = y - layer.y;
            if local_x < 0 || local_y < 0 {
                continue;
            }
            let local_x = local_x as u32;
            let local_y = local_y as u32;
            if local_x >= layer.window.width() || local_y >= layer.window.height() {
                continue;
            }
            if !layer.window.is_transparent_at(local_x, local_y) {
                return Some(id);
            }
        }
        None
    }

    fn height_of(&self, id: usize) -> usize {
        let mut i = 0;
        while i < self.order.len() {
            if self.order[i] == id {
                return i;
            }
            i += 1;
        }
        0
    }

    fn draw_rect_from(&self, start: usize, x: i32, y: i32, width: i32, height: i32) {
        let (screen_w, screen_h) = graphics::screen_size();
        // 描く範囲を画面の内側へ切り詰める。
        let left = max_i32(x, 0);
        let top = max_i32(y, 0);
        let right = min_i32(x + width, screen_w as i32);
        let bottom = min_i32(y + height, screen_h as i32);
        if left >= right || top >= bottom {
            return;
        }

        let mut i = start;
        while i < self.order.len() {
            let layer = &self.layers[self.order[i]];
            self.blit_overlap(layer, left, top, right - left, bottom - top);
            i += 1;
        }
        graphics::flush_rect(left, top, right - left, bottom - top);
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
static mut MOUSE_LAYER: usize = 0;

/// マウスカーソルのレイヤ番号を覚える。
pub fn set_mouse_layer(id: usize) {
    unsafe {
        MOUSE_LAYER = id;
    }
}

/// マウスカーソルのレイヤ番号。
pub fn mouse_layer() -> usize {
    unsafe { MOUSE_LAYER }
}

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
