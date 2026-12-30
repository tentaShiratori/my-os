//! 基本的な JPEG（SOF0）を読む。
//!
//! ハフマン復号、逆量子化、整数の逆 DCT、YCbCr から RGB への変換を行う。

const MAX_COMP: usize = 3;

pub fn decode(bytes: &[u8], out: &mut [u32], max_w: usize, max_h: usize) -> Option<(usize, usize)> {
    let mut reader = Reader { data: bytes, pos: 0 };
    if reader.u8()? != 0xff || reader.u8()? != 0xd8 {
        return None;
    }
    let mut quant = [[0u16; 64]; 4];
    let mut dc = [Huffman::empty(); 4];
    let mut ac = [Huffman::empty(); 4];
    let mut frame = Frame::empty();
    loop {
        let marker = reader.marker()?;
        match marker {
            0xc0 => frame = read_frame(&mut reader)?,
            0xc4 => read_huffman(&mut reader, &mut dc, &mut ac)?,
            0xdb => read_quant(&mut reader, &mut quant)?,
            0xda => {
                let scan = read_scan(&mut reader)?;
                return decode_scan(
                    &mut reader, &frame, &scan, &quant, &dc, &ac, out, max_w, max_h,
                );
            }
            0xd9 => return None,
            0xd0..=0xd7 => {}
            _ => {
                let len = reader.u16()? as usize;
                if len < 2 {
                    return None;
                }
                reader.skip(len - 2)?;
            }
        }
    }
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn u8(&mut self) -> Option<u8> {
        let value = *self.data.get(self.pos)?;
        self.pos += 1;
        Some(value)
    }

    fn u16(&mut self) -> Option<u16> {
        let hi = self.u8()? as u16;
        let lo = self.u8()? as u16;
        Some((hi << 8) | lo)
    }

    fn skip(&mut self, n: usize) -> Option<()> {
        if self.pos + n > self.data.len() {
            return None;
        }
        self.pos += n;
        Some(())
    }

    fn marker(&mut self) -> Option<u8> {
        while self.pos < self.data.len() && self.data[self.pos] != 0xff {
            self.pos += 1;
        }
        while self.pos < self.data.len() && self.data[self.pos] == 0xff {
            self.pos += 1;
        }
        self.u8()
    }
}

#[derive(Clone, Copy)]
struct Component {
    id: u8,
    h: u8,
    v: u8,
    quant: u8,
}

#[derive(Clone, Copy)]
struct Frame {
    width: usize,
    height: usize,
    count: usize,
    comps: [Component; MAX_COMP],
}

impl Frame {
    const fn empty() -> Self {
        Self {
            width: 0,
            height: 0,
            count: 0,
            comps: [Component {
                id: 0,
                h: 1,
                v: 1,
                quant: 0,
            }; MAX_COMP],
        }
    }
}

#[derive(Clone, Copy)]
struct ScanComp {
    id: u8,
    dc: u8,
    ac: u8,
}

#[derive(Clone, Copy)]
struct Scan {
    count: usize,
    comps: [ScanComp; MAX_COMP],
}

#[derive(Clone, Copy)]
struct Huffman {
    counts: [u8; 16],
    symbols: [u8; 256],
    total: usize,
}

impl Huffman {
    const fn empty() -> Self {
        Self {
            counts: [0; 16],
            symbols: [0; 256],
            total: 0,
        }
    }
}

fn read_frame(reader: &mut Reader) -> Option<Frame> {
    let len = reader.u16()? as usize;
    let precision = reader.u8()?;
    let height = reader.u16()? as usize;
    let width = reader.u16()? as usize;
    let count = reader.u8()? as usize;
    if precision != 8 || count == 0 || count > MAX_COMP || width == 0 || height == 0 {
        return None;
    }
    let mut frame = Frame::empty();
    frame.width = width;
    frame.height = height;
    frame.count = count;
    let mut i = 0;
    while i < count {
        let id = reader.u8()?;
        let hv = reader.u8()?;
        let quant = reader.u8()?;
        frame.comps[i] = Component {
            id,
            h: hv >> 4,
            v: hv & 0x0f,
            quant,
        };
        if frame.comps[i].h == 0 || frame.comps[i].v == 0 {
            return None;
        }
        i += 1;
    }
    let _ = len;
    Some(frame)
}

fn read_quant(reader: &mut Reader, quant: &mut [[u16; 64]; 4]) -> Option<()> {
    let len = reader.u16()? as usize;
    let mut left = len.checked_sub(2)?;
    while left > 0 {
        let info = reader.u8()?;
        left -= 1;
        let id = (info & 0x0f) as usize;
        if id >= 4 {
            return None;
        }
        let wide = info >> 4 != 0;
        let mut i = 0;
        while i < 64 {
            quant[id][ZIGZAG[i]] = if wide {
                left = left.checked_sub(2)?;
                reader.u16()?
            } else {
                left = left.checked_sub(1)?;
                reader.u8()? as u16
            };
            i += 1;
        }
    }
    Some(())
}

fn read_huffman(
    reader: &mut Reader,
    dc: &mut [Huffman; 4],
    ac: &mut [Huffman; 4],
) -> Option<()> {
    let len = reader.u16()? as usize;
    let mut left = len.checked_sub(2)?;
    while left > 0 {
        let info = reader.u8()?;
        left -= 1;
        let id = (info & 0x0f) as usize;
        if id >= 4 {
            return None;
        }
        let mut table = Huffman::empty();
        let mut total = 0usize;
        let mut i = 0;
        while i < 16 {
            table.counts[i] = reader.u8()?;
            total += table.counts[i] as usize;
            i += 1;
        }
        left = left.checked_sub(16)?;
        if total > 256 || left < total {
            return None;
        }
        let mut i = 0;
        while i < total {
            table.symbols[i] = reader.u8()?;
            i += 1;
        }
        table.total = total;
        left -= total;
        if info >> 4 == 0 {
            dc[id] = table;
        } else {
            ac[id] = table;
        }
    }
    Some(())
}

fn read_scan(reader: &mut Reader) -> Option<Scan> {
    let len = reader.u16()? as usize;
    let count = reader.u8()? as usize;
    if count == 0 || count > MAX_COMP {
        return None;
    }
    let mut scan = Scan {
        count,
        comps: [ScanComp {
            id: 0,
            dc: 0,
            ac: 0,
        }; MAX_COMP],
    };
    let mut i = 0;
    while i < count {
        let id = reader.u8()?;
        let tables = reader.u8()?;
        scan.comps[i] = ScanComp {
            id,
            dc: tables >> 4,
            ac: tables & 0x0f,
        };
        i += 1;
    }
    reader.skip(3)?;
    let _ = len;
    Some(scan)
}

struct Bits<'a> {
    data: &'a [u8],
    pos: usize,
    buf: u32,
    n: u8,
}

impl<'a> Bits<'a> {
    fn bit(&mut self) -> Option<u8> {
        if self.n == 0 {
            let byte = *self.data.get(self.pos)?;
            self.pos += 1;
            if byte == 0xff {
                let next = *self.data.get(self.pos)?;
                if next == 0x00 {
                    self.pos += 1;
                } else {
                    return None;
                }
            }
            self.buf = byte as u32;
            self.n = 8;
        }
        self.n -= 1;
        Some(((self.buf >> self.n) & 1) as u8)
    }

    fn bits(&mut self, count: u8) -> Option<i32> {
        let mut value = 0i32;
        let mut i = 0;
        while i < count {
            value = (value << 1) | self.bit()? as i32;
            i += 1;
        }
        Some(value)
    }
}

fn huff_decode(bits: &mut Bits, table: &Huffman) -> Option<u8> {
    let mut code = 0i32;
    let mut first = 0i32;
    let mut index = 0usize;
    let mut len = 0usize;
    while len < 16 {
        code = (code << 1) | bits.bit()? as i32;
        let count = table.counts[len] as i32;
        if code - first < count {
            return Some(table.symbols[index + (code - first) as usize]);
        }
        index += count as usize;
        first = (first + count) << 1;
        len += 1;
    }
    None
}

fn receive(bits: &mut Bits, len: u8) -> Option<i32> {
    if len == 0 {
        return Some(0);
    }
    let value = bits.bits(len)?;
    let limit = 1 << (len - 1);
    if value < limit {
        Some(value - ((1 << len) - 1))
    } else {
        Some(value)
    }
}

fn decode_scan(
    reader: &mut Reader,
    frame: &Frame,
    scan: &Scan,
    quant: &[[u16; 64]; 4],
    dc_tables: &[Huffman; 4],
    ac_tables: &[Huffman; 4],
    out: &mut [u32],
    max_w: usize,
    max_h: usize,
) -> Option<(usize, usize)> {
    if frame.width > max_w || frame.height > max_h {
        return None;
    }
    let mut max_h_samp = 1u8;
    let mut max_v_samp = 1u8;
    let mut i = 0;
    while i < frame.count {
        if frame.comps[i].h > max_h_samp {
            max_h_samp = frame.comps[i].h;
        }
        if frame.comps[i].v > max_v_samp {
            max_v_samp = frame.comps[i].v;
        }
        i += 1;
    }
    let mcu_w = max_h_samp as usize * 8;
    let mcu_h = max_v_samp as usize * 8;
    let mcus_x = (frame.width + mcu_w - 1) / mcu_w;
    let mcus_y = (frame.height + mcu_h - 1) / mcu_h;

    let mut bits = Bits {
        data: reader.data,
        pos: reader.pos,
        buf: 0,
        n: 0,
    };
    let mut pred = [0i32; MAX_COMP];
    let mut planes = [[0i32; 64]; 6];
    let mut my = 0usize;
    while my < mcus_y {
        let mut mx = 0usize;
        while mx < mcus_x {
            let mut plane_count = 0usize;
            let mut ci = 0usize;
            while ci < scan.count {
                let comp = find_comp(frame, scan.comps[ci].id)?;
                let mut vy = 0u8;
                while vy < comp.v {
                    let mut hx = 0u8;
                    while hx < comp.h {
                        if plane_count >= planes.len() {
                            return None;
                        }
                        decode_block(
                            &mut bits,
                            &dc_tables[scan.comps[ci].dc as usize],
                            &ac_tables[scan.comps[ci].ac as usize],
                            &quant[comp.quant as usize],
                            &mut pred[ci],
                            &mut planes[plane_count],
                        )?;
                        // ブロックを、成分ごとの一時面へ置く代わりに、すぐ画素へは書かない。
                        // ここでは MCU 内のブロックを順に読み、あとでまとめて色へ変える。
                        store_block(
                            frame, &comp, mx, my, hx, vy, &planes[plane_count], ci, max_w,
                        );
                        plane_count += 1;
                        hx += 1;
                    }
                    vy += 1;
                }
                ci += 1;
            }
            mx += 1;
        }
        my += 1;
    }
    colorize(frame, out, max_w);
    Some((frame.width, frame.height))
}

// 成分ごとの係数面。最大 400x300 を 8 の倍数に切り上げる。
static mut Y_PLANE: [i32; 408 * 304] = [0; 408 * 304];
static mut CB_PLANE: [i32; 408 * 304] = [0; 408 * 304];
static mut CR_PLANE: [i32; 408 * 304] = [0; 408 * 304];
static mut PLANE_W: usize = 0;
static mut PLANE_H: usize = 0;

fn store_block(
    frame: &Frame,
    comp: &Component,
    mx: usize,
    my: usize,
    hx: u8,
    vy: u8,
    block: &[i32; 64],
    comp_index: usize,
    _max_w: usize,
) {
    unsafe {
        PLANE_W = ((frame.width + 7) / 8) * 8;
        PLANE_H = ((frame.height + 7) / 8) * 8;
        let scale_x = comp.h as usize;
        let scale_y = comp.v as usize;
        // 成分の標本化に合わせ、ブロックを面へ置く。
        let origin_x = (mx * scale_x + hx as usize) * 8;
        let origin_y = (my * scale_y + vy as usize) * 8;
        let plane = match comp_index {
            0 => &mut *core::ptr::addr_of_mut!(Y_PLANE),
            1 => &mut *core::ptr::addr_of_mut!(CB_PLANE),
            _ => &mut *core::ptr::addr_of_mut!(CR_PLANE),
        };
        let stride = if comp_index == 0 {
            PLANE_W
        } else {
            // 色差は標本化が粗いことがある。面の幅は成分のブロック数に合わせる。
            ((frame.width * comp.h as usize + max_h(frame) as usize - 1) / max_h(frame) as usize
                + 7)
                / 8
                * 8
        };
        let mut y = 0usize;
        while y < 8 {
            let mut x = 0usize;
            while x < 8 {
                let px = origin_x + x;
                let py = origin_y + y;
                if px < 408 && py < 304 {
                    plane[py * 408 + px] = block[y * 8 + x];
                }
                x += 1;
            }
            y += 1;
        }
        let _ = stride;
    }
}

fn max_h(frame: &Frame) -> u8 {
    let mut value = 1u8;
    let mut i = 0;
    while i < frame.count {
        if frame.comps[i].h > value {
            value = frame.comps[i].h;
        }
        i += 1;
    }
    value
}

fn max_v(frame: &Frame) -> u8 {
    let mut value = 1u8;
    let mut i = 0;
    while i < frame.count {
        if frame.comps[i].v > value {
            value = frame.comps[i].v;
        }
        i += 1;
    }
    value
}

fn colorize(frame: &Frame, out: &mut [u32], max_w: usize) {
    let mh = max_h(frame) as usize;
    let mv = max_v(frame) as usize;
    let mut y = 0usize;
    while y < frame.height {
        let mut x = 0usize;
        while x < frame.width {
            let yy = unsafe { Y_PLANE[y * 408 + x] };
            let (cb, cr) = if frame.count == 1 {
                (0, 0)
            } else {
                let cx = x * frame.comps[1].h as usize / mh;
                let cy = y * frame.comps[1].v as usize / mv;
                unsafe { (CB_PLANE[cy * 408 + cx], CR_PLANE[cy * 408 + cx]) }
            };
            let r = clamp(yy + ((91881 * cr) >> 16));
            let g = clamp(yy - ((22554 * cb + 46802 * cr) >> 16));
            let b = clamp(yy + ((116130 * cb) >> 16));
            out[y * max_w + x] = ((r as u32) << 16) | ((g as u32) << 8) | b as u32;
            x += 1;
        }
        y += 1;
    }
}

fn clamp(value: i32) -> i32 {
    if value < 0 {
        0
    } else if value > 255 {
        255
    } else {
        value
    }
}

fn find_comp(frame: &Frame, id: u8) -> Option<Component> {
    let mut i = 0;
    while i < frame.count {
        if frame.comps[i].id == id {
            return Some(frame.comps[i]);
        }
        i += 1;
    }
    None
}

fn decode_block(
    bits: &mut Bits,
    dc: &Huffman,
    ac: &Huffman,
    quant: &[u16; 64],
    pred: &mut i32,
    block: &mut [i32; 64],
) -> Option<()> {
    let mut coeff = [0i32; 64];
    let dc_len = huff_decode(bits, dc)?;
    *pred += receive(bits, dc_len)?;
    coeff[0] = *pred * quant[0] as i32;
    let mut k = 1usize;
    while k < 64 {
        let rs = huff_decode(bits, ac)?;
        let run = rs >> 4;
        let size = rs & 0x0f;
        if size == 0 {
            if run == 15 {
                k += 16;
                continue;
            }
            break;
        }
        k += run as usize;
        if k >= 64 {
            return None;
        }
        coeff[ZIGZAG[k]] = receive(bits, size)? * quant[ZIGZAG[k]] as i32;
        k += 1;
    }
    idct(coeff, block);
    Some(())
}

fn idct(coeff: [i32; 64], out: &mut [i32; 64]) {
    // 整数の近似。表示用なので、厳密な浮動小数は使わない。
    let mut tmp = [0i32; 64];
    let mut y = 0usize;
    while y < 8 {
        let mut x = 0usize;
        while x < 8 {
            let mut sum = 0i32;
            let mut u = 0usize;
            while u < 8 {
                sum += coeff[y * 8 + u] * COS[x][u];
                u += 1;
            }
            tmp[y * 8 + x] = sum >> 10;
            x += 1;
        }
        y += 1;
    }
    let mut x = 0usize;
    while x < 8 {
        let mut y = 0usize;
        while y < 8 {
            let mut sum = 0i32;
            let mut v = 0usize;
            while v < 8 {
                sum += tmp[v * 8 + x] * COS[y][v];
                v += 1;
            }
            out[y * 8 + x] = (sum >> 10) + 128;
            y += 1;
        }
        x += 1;
    }
}

const ZIGZAG: [usize; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20,
    13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59, 52,
    45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];

// cos((2x+1)u*pi/16) * 1024、u=0 は 724。
const COS: [[i32; 8]; 8] = [
    [724, 1004, 946, 851, 724, 569, 392, 200],
    [724, 851, 392, -200, -724, -1004, -946, -569],
    [724, 569, -392, -1004, -724, 200, 946, 851],
    [724, 200, -946, -569, 724, 851, -392, -1004],
    [724, -200, -946, 569, 724, -851, -392, 1004],
    [724, -569, -392, 1004, -724, -200, 946, -851],
    [724, -851, 392, 200, -724, 1004, -946, 569],
    [724, -1004, 946, -851, 724, -569, 392, -200],
];
