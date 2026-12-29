//! FAT32 の読み取り。起動時に渡されたディスクの先頭を、自分で解釈する。
//!
//! この章では、ルートディレクトリの最初の1クラスタだけを見る。
//! 長い名前のエントリは飛ばし、短い名前だけを出す。

use common::VolumeImage;
use core::ptr::addr_of_mut;

const ATTR_VOLUME: u8 = 0x08;
const ATTR_LONG_NAME: u8 = 0x0f;

struct Fat {
    image: &'static [u8],
    bytes_per_sector: usize,
    sectors_per_cluster: usize,
    reserved_sectors: usize,
    fat_count: usize,
    fat_sectors: usize,
    root_cluster: u32,
}

static mut FAT: Option<Fat> = None;

/// ボリュームの先頭から、寸法を覚える。
pub fn init(volume: &VolumeImage) -> Result<(), &'static str> {
    if volume.data.is_null() || volume.bytes < 512 {
        return Err("volume image is empty");
    }
    let image = unsafe { core::slice::from_raw_parts(volume.data, volume.bytes) };
    let bytes_per_sector = read_u16(image, 11) as usize;
    let sectors_per_cluster = image[13] as usize;
    let reserved_sectors = read_u16(image, 14) as usize;
    let fat_count = image[16] as usize;
    let fat_sectors = read_u32(image, 36) as usize;
    let root_cluster = read_u32(image, 44);
    if bytes_per_sector == 0 || sectors_per_cluster == 0 || fat_count == 0 {
        return Err("bad FAT header");
    }
    unsafe {
        *addr_of_mut!(FAT) = Some(Fat {
            image,
            bytes_per_sector,
            sectors_per_cluster,
            reserved_sectors,
            fat_count,
            fat_sectors,
            root_cluster,
        });
    }
    Ok(())
}

/// ルートの短い名前を、1件ずつ渡す。
pub fn for_each_root_name(mut f: impl FnMut(&str)) {
    let Some(fat) = (unsafe { (*addr_of_mut!(FAT)).as_ref() }) else {
        return;
    };
    let start = fat.root_offset();
    let bytes = fat.sectors_per_cluster * fat.bytes_per_sector;
    if start + bytes > fat.image.len() {
        return;
    }
    let mut offset = 0;
    while offset + 32 <= bytes {
        let entry = &fat.image[start + offset..start + offset + 32];
        let first = entry[0];
        if first == 0x00 {
            break;
        }
        let attr = entry[11];
        if first != 0xe5 && attr != ATTR_LONG_NAME {
            let mut name = [0u8; 13];
            let len = short_name(entry, attr, &mut name);
            if len > 0 {
                let text = unsafe { core::str::from_utf8_unchecked(&name[..len]) };
                f(text);
            }
        }
        offset += 32;
    }
}

impl Fat {
    /// クラスタ番号から、イメージ内の位置を求める。
    fn root_offset(&self) -> usize {
        let cluster = if self.root_cluster < 2 {
            2
        } else {
            self.root_cluster
        };
        let sector = self.reserved_sectors
            + self.fat_count * self.fat_sectors
            + (cluster as usize - 2) * self.sectors_per_cluster;
        sector * self.bytes_per_sector
    }
}

/// 短い名前を、末尾の空白を除いて並べる。ボリューム名は11文字をそのまま見る。
fn short_name(entry: &[u8], attr: u8, out: &mut [u8; 13]) -> usize {
    if attr & ATTR_VOLUME != 0 {
        let mut len = 11;
        while len > 0 && entry[len - 1] == b' ' {
            len -= 1;
        }
        out[..len].copy_from_slice(&entry[..len]);
        return len;
    }
    let mut len = 0;
    let mut i = 0;
    while i < 8 {
        if entry[i] == b' ' {
            break;
        }
        out[len] = entry[i];
        len += 1;
        i += 1;
    }
    let mut ext = 0;
    while ext < 3 && entry[8 + ext] != b' ' {
        ext += 1;
    }
    if ext > 0 {
        out[len] = b'.';
        len += 1;
        let mut k = 0;
        while k < ext {
            out[len] = entry[8 + k];
            len += 1;
            k += 1;
        }
    }
    len
}

fn read_u16(image: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([image[offset], image[offset + 1]])
}

fn read_u32(image: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        image[offset],
        image[offset + 1],
        image[offset + 2],
        image[offset + 3],
    ])
}
