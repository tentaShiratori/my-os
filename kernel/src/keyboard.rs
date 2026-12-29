//! USB キーボードのキーコードを、文字に変える。
//!
//! 配列の番号がキーコード。A のキーコードは 4。
//! Shift を押しているときは、大文字と記号の表を使う。

/// 修飾キー。下位から LCtrl, LShift, LAlt, LGUI, RCtrl, RShift, RAlt, RGUI。
pub const MOD_LCTRL: u8 = 0x01;
pub const MOD_LSHIFT: u8 = 0x02;
pub const MOD_RSHIFT: u8 = 0x20;
pub const MOD_RCTRL: u8 = 0x10;

const NORMAL: [u8; 256] = make_normal();
const SHIFTED: [u8; 256] = make_shifted();

const fn make_normal() -> [u8; 256] {
    let mut map = [0u8; 256];
    map[4] = b'a';
    map[5] = b'b';
    map[6] = b'c';
    map[7] = b'd';
    map[8] = b'e';
    map[9] = b'f';
    map[10] = b'g';
    map[11] = b'h';
    map[12] = b'i';
    map[13] = b'j';
    map[14] = b'k';
    map[15] = b'l';
    map[16] = b'm';
    map[17] = b'n';
    map[18] = b'o';
    map[19] = b'p';
    map[20] = b'q';
    map[21] = b'r';
    map[22] = b's';
    map[23] = b't';
    map[24] = b'u';
    map[25] = b'v';
    map[26] = b'w';
    map[27] = b'x';
    map[28] = b'y';
    map[29] = b'z';
    map[30] = b'1';
    map[31] = b'2';
    map[32] = b'3';
    map[33] = b'4';
    map[34] = b'5';
    map[35] = b'6';
    map[36] = b'7';
    map[37] = b'8';
    map[38] = b'9';
    map[39] = b'0';
    map[40] = b'\n';
    map[42] = 0x08; // Backspace
    map[44] = b' ';
    map[45] = b'-';
    map[46] = b'=';
    map[47] = b'[';
    map[48] = b']';
    map[49] = b'\\';
    map[51] = b';';
    map[52] = b'\'';
    map[53] = b'`';
    map[54] = b',';
    map[55] = b'.';
    map[56] = b'/';
    map
}

const fn make_shifted() -> [u8; 256] {
    let mut map = make_normal();
    map[4] = b'A';
    map[5] = b'B';
    map[6] = b'C';
    map[7] = b'D';
    map[8] = b'E';
    map[9] = b'F';
    map[10] = b'G';
    map[11] = b'H';
    map[12] = b'I';
    map[13] = b'J';
    map[14] = b'K';
    map[15] = b'L';
    map[16] = b'M';
    map[17] = b'N';
    map[18] = b'O';
    map[19] = b'P';
    map[20] = b'Q';
    map[21] = b'R';
    map[22] = b'S';
    map[23] = b'T';
    map[24] = b'U';
    map[25] = b'V';
    map[26] = b'W';
    map[27] = b'X';
    map[28] = b'Y';
    map[29] = b'Z';
    map[30] = b'!';
    map[31] = b'@';
    map[32] = b'#';
    map[33] = b'$';
    map[34] = b'%';
    map[35] = b'^';
    map[36] = b'&';
    map[37] = b'*';
    map[38] = b'(';
    map[39] = b')';
    map[45] = b'_';
    map[46] = b'+';
    map[47] = b'{';
    map[48] = b'}';
    map[49] = b'|';
    map[51] = b':';
    map[52] = b'"';
    map[53] = b'~';
    map[54] = b'<';
    map[55] = b'>';
    map[56] = b'?';
    // 日本語キーボードの `|`。USB HID のキーコード 137 のシフト側。
    map[137] = b'|';
    map
}

pub fn to_ascii(keycode: u8, modifier: u8) -> u8 {
    let shift = modifier & (MOD_LSHIFT | MOD_RSHIFT) != 0;
    if shift {
        SHIFTED[keycode as usize]
    } else {
        NORMAL[keycode as usize]
    }
}

/// 前回の報告に無く、今回新しく押されたキーだけを取り出す。
pub fn newly_pressed(prev: &[u8; 8], now: &[u8; 8], out: &mut [u8; 6]) -> usize {
    let mut count = 0;
    let mut i = 2;
    while i < 8 {
        let key = now[i];
        if key != 0 && !contains(prev, key) {
            out[count] = key;
            count += 1;
        }
        i += 1;
    }
    count
}

/// 前回は押されていて、今回は離されたキーだけを取り出す。
pub fn newly_released(prev: &[u8; 8], now: &[u8; 8], out: &mut [u8; 6]) -> usize {
    let mut count = 0;
    let mut i = 2;
    while i < 8 {
        let key = prev[i];
        if key != 0 && !contains(now, key) {
            out[count] = key;
            count += 1;
        }
        i += 1;
    }
    count
}

fn contains(report: &[u8; 8], key: u8) -> bool {
    let mut i = 2;
    while i < 8 {
        if report[i] == key {
            return true;
        }
        i += 1;
    }
    false
}
