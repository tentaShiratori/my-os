//! 色分けした立方体を、少しずつ回して描く。
//!
//! 大きさの目安は 50、余白は 10、描画の広さは 160。
//! 奥の面から塗り、手前の面が上に来るようにする。

#![no_std]
#![no_main]

use syscall::AppEvent;

const WIDTH: u64 = 180;
const HEIGHT: u64 = 204;
const SCALE: f64 = 50.0;
const MARGIN: i32 = 10;
const AREA: i32 = 160;
/// 1回の回転で進む角度。
const STEP_DEG: f64 = 4.0;

/// 立方体の8つの頂点。中心が原点。
const VERTS: [[f64; 3]; 8] = [
    [-1.0, -1.0, -1.0],
    [1.0, -1.0, -1.0],
    [1.0, 1.0, -1.0],
    [-1.0, 1.0, -1.0],
    [-1.0, -1.0, 1.0],
    [1.0, -1.0, 1.0],
    [1.0, 1.0, 1.0],
    [-1.0, 1.0, 1.0],
];

/// 6つの面。頂点の番号を、外側から見て反時計回りに並べる。
const FACES: [[usize; 4]; 6] = [
    [0, 1, 2, 3],
    [5, 4, 7, 6],
    [4, 0, 3, 7],
    [1, 5, 6, 2],
    [4, 5, 1, 0],
    [3, 2, 6, 7],
];

const COLORS: [u32; 6] = [0xff0000, 0x00ff00, 0x0000ff, 0xffff00, 0x00ffff, 0xff00ff];

/// アプリの入口。
#[no_mangle]
pub extern "sysv64" fn _start(_argc: i32, _argv: *const *const u8) -> ! {
    let layer = match syscall::open_window(WIDTH, HEIGHT, 80, 40, "cube") {
        Ok(id) => id,
        Err(_) => syscall::exit(1),
    };

    let mut angle = 0.0f64;
    draw_cube(layer, angle);
    if syscall::create_timer(syscall::TIMER_ONESHOT_REL, 1, 50).is_err() {
        syscall::exit(1);
    }

    let mut events = [AppEvent::empty(); 1];
    loop {
        let Ok(count) = syscall::read_event(&mut events) else {
            continue;
        };
        if count == 0 {
            continue;
        }
        if events[0].kind == syscall::EVENT_QUIT {
            break;
        }
        if events[0].kind == syscall::EVENT_TIMER {
            angle += STEP_DEG;
            if angle >= 360.0 {
                angle -= 360.0;
            }
            draw_cube(layer, angle);
            let _ = syscall::create_timer(syscall::TIMER_ONESHOT_REL, 1, 50);
        }
    }
    let _ = syscall::close_window(layer);
    syscall::exit(0);
}

fn draw_cube(layer: u64, angle_deg: f64) {
    let draw = layer | syscall::LAYER_NO_REDRAW;
    let _ = syscall::win_fill(draw, 4, 24, WIDTH - 8, HEIGHT - 28, 0x202020);

    let rad = angle_deg * core::f64::consts::PI / 180.0;
    let mut projected = [[0i32; 2]; 8];
    let mut depth = [0.0f64; 8];
    let mut i = 0;
    while i < 8 {
        let (x, y, z) = rotate(VERTS[i], rad);
        // 少し奥へずらしてから、画面へ落とす。
        let z_view = z + 4.0;
        let cx = MARGIN + AREA / 2;
        let cy = 24 + MARGIN + AREA / 2;
        projected[i][0] = cx + (x * SCALE / z_view) as i32;
        projected[i][1] = cy - (y * SCALE / z_view) as i32;
        depth[i] = z;
        i += 1;
    }

    // 面の奥行きは、4頂点の平均。小さいほど奥。
    let mut order = [0usize, 1, 2, 3, 4, 5];
    let mut a = 0;
    while a < 6 {
        let mut b = a + 1;
        while b < 6 {
            if face_depth(&FACES[order[b]], &depth) < face_depth(&FACES[order[a]], &depth) {
                let tmp = order[a];
                order[a] = order[b];
                order[b] = tmp;
            }
            b += 1;
        }
        a += 1;
    }

    let mut n = 0;
    while n < 6 {
        let face = order[n];
        fill_face(draw, &projected, &FACES[face], COLORS[face]);
        n += 1;
    }
    let _ = syscall::win_redraw(layer);
}

fn rotate(v: [f64; 3], rad: f64) -> (f64, f64, f64) {
    let cy = libm::cos(rad);
    let sy = libm::sin(rad);
    let x1 = v[0] * cy + v[2] * sy;
    let z1 = -v[0] * sy + v[2] * cy;
    let cx = libm::cos(rad * 0.6);
    let sx = libm::sin(rad * 0.6);
    let y2 = v[1] * cx - z1 * sx;
    let z2 = v[1] * sx + z1 * cx;
    (x1, y2, z2)
}

fn face_depth(face: &[usize; 4], depth: &[f64; 8]) -> f64 {
    (depth[face[0]] + depth[face[1]] + depth[face[2]] + depth[face[3]]) / 4.0
}

/// 面を、横1本ずつの線で塗る。
fn fill_face(layer: u64, points: &[[i32; 2]; 8], face: &[usize; 4], color: u32) {
    let mut min_y = points[face[0]][1];
    let mut max_y = min_y;
    let mut i = 1;
    while i < 4 {
        let y = points[face[i]][1];
        if y < min_y {
            min_y = y;
        }
        if y > max_y {
            max_y = y;
        }
        i += 1;
    }
    let mut y = min_y;
    while y <= max_y {
        let mut min_x = i32::MAX;
        let mut max_x = i32::MIN;
        let mut e = 0;
        while e < 4 {
            let a = face[e];
            let b = face[(e + 1) % 4];
            let y0 = points[a][1];
            let y1 = points[b][1];
            if (y0 <= y && y < y1) || (y1 <= y && y < y0) || (y0 == y && y1 == y) {
                let x = if y0 == y1 {
                    points[a][0]
                } else {
                    points[a][0] + (points[b][0] - points[a][0]) * (y - y0) / (y1 - y0)
                };
                if x < min_x {
                    min_x = x;
                }
                if x > max_x {
                    max_x = x;
                }
                if y0 == y1 && points[b][0] < min_x {
                    min_x = points[b][0];
                }
                if y0 == y1 && points[b][0] > max_x {
                    max_x = points[b][0];
                }
            }
            e += 1;
        }
        if min_x <= max_x && y >= 0 {
            let x0 = if min_x < 0 { 0 } else { min_x };
            let _ = syscall::win_draw_line(layer, x0 as u64, y as u64, max_x as u64, y as u64, color);
        }
        y += 1;
    }
}
