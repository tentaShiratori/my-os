//! FAT32 の読み取り。起動時に渡されたディスクの先頭を、自分で解釈する。
//!
//! FAT の各要素が、次のクラスタ番号を指す。0x0ffffff8 以上は終わり。
//! 長い名前のエントリは飛ばし、短い名前だけを使う。

use alloc::vec::Vec;
use common::VolumeImage;
use core::ptr::addr_of_mut;

const ATTR_VOLUME: u8 = 0x08;
const ATTR_DIRECTORY: u8 = 0x10;
const ATTR_LONG_NAME: u8 = 0x0f;

/// ディレクトリの1件。名前は短い名前。
#[derive(Clone, Copy)]
pub struct EntryInfo {
    pub name: [u8; 13],
    pub name_len: usize,
    pub attr: u8,
    pub cluster: u32,
    pub size: u32,
}

impl EntryInfo {
    pub fn is_dir(&self) -> bool {
        self.attr & ATTR_DIRECTORY != 0
    }

    pub fn name_str(&self) -> &str {
        unsafe { core::str::from_utf8_unchecked(&self.name[..self.name_len]) }
    }
}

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

/// ルートディレクトリのクラスタ。
pub fn root_cluster() -> u32 {
    let Some(fat) = (unsafe { (*addr_of_mut!(FAT)).as_ref() }) else {
        return 2;
    };
    if fat.root_cluster < 2 {
        2
    } else {
        fat.root_cluster
    }
}

/// パスをたどる。戻り値は、見つかったエントリと、途中または末尾に `/` があったか。
/// 先頭の `/` はルート。カレントディレクトリは無いので、相対パスもルートから探す。
pub fn find_path(path: &str) -> (Option<EntryInfo>, bool) {
    let Some(fat) = (unsafe { (*addr_of_mut!(FAT)).as_ref() }) else {
        return (None, false);
    };
    let bytes = path.as_bytes();
    let mut i = 0usize;
    if i < bytes.len() && bytes[i] == b'/' {
        i += 1;
    }
    let mut dir = root_cluster();
    let mut current = EntryInfo {
        name: [0; 13],
        name_len: 0,
        attr: ATTR_DIRECTORY,
        cluster: dir,
        size: 0,
    };
    if i >= bytes.len() {
        return (Some(current), path.starts_with('/'));
    }
    loop {
        let start = i;
        while i < bytes.len() && bytes[i] != b'/' {
            i += 1;
        }
        let element = &path[start..i];
        let post_slash = i < bytes.len() && bytes[i] == b'/';
        if post_slash {
            i += 1;
        }
        if element.is_empty() {
            return (Some(current), true);
        }
        let Some(found) = fat.find_in_dir(dir, element) else {
            return (None, post_slash || i < bytes.len());
        };
        current = found;
        if i >= bytes.len() {
            return (Some(found), post_slash);
        }
        if !found.is_dir() {
            return (None, true);
        }
        dir = found.cluster;
    }
}

/// ディレクトリの中身を、1件ずつ渡す。`.` と `..` は飛ばす。
pub fn for_each_in_dir(cluster: u32, mut f: impl FnMut(&EntryInfo)) {
    let Some(fat) = (unsafe { (*addr_of_mut!(FAT)).as_ref() }) else {
        return;
    };
    fat.for_each_entry(cluster, |entry| {
        if let Some(info) = entry_info(entry) {
            let name = info.name_str();
            if name != "." && name != ".." {
                f(&info);
            }
        }
        true
    });
}

/// パスのファイルを、まるごと読む。ディレクトリなら `None`。
pub fn read_file(path: &str) -> Option<Vec<u8>> {
    let (found, post_slash) = find_path(path);
    let entry = found?;
    if post_slash || entry.is_dir() {
        return None;
    }
    let fat = unsafe { (*addr_of_mut!(FAT)).as_ref() }?;
    Some(fat.read_chain(entry.cluster, entry.size as usize))
}

/// ファイルの `offset` から、最大 `out.len()` バイト読む。読めた長さを返す。
pub fn read_at(first_cluster: u32, file_size: u32, offset: u32, out: &mut [u8]) -> usize {
    let Some(fat) = (unsafe { (*addr_of_mut!(FAT)).as_ref() }) else {
        return 0;
    };
    if offset >= file_size || out.is_empty() {
        return 0;
    }
    let mut remain = (file_size - offset) as usize;
    if remain > out.len() {
        remain = out.len();
    }
    let cluster_bytes = fat.cluster_bytes();
    let mut cluster = first_cluster;
    let mut skip = offset as usize;
    while skip >= cluster_bytes && cluster >= 2 && cluster < 0x0fff_fff8 {
        cluster = fat.next_cluster(cluster);
        skip -= cluster_bytes;
    }
    let mut written = 0usize;
    while written < remain && cluster >= 2 && cluster < 0x0fff_fff8 {
        let start = fat.cluster_offset(cluster) + skip;
        let chunk = cluster_bytes - skip;
        let mut i = 0;
        while i < chunk && written < remain && start + i < fat.image.len() {
            out[written] = fat.image[start + i];
            written += 1;
            i += 1;
        }
        cluster = fat.next_cluster(cluster);
        skip = 0;
    }
    written
}

fn entry_info(entry: &[u8]) -> Option<EntryInfo> {
    if entry[0] == 0x00 || entry[0] == 0xe5 || entry[11] == ATTR_LONG_NAME {
        return None;
    }
    let mut name = [0u8; 13];
    let name_len = short_name(entry, entry[11], &mut name);
    if name_len == 0 {
        return None;
    }
    Some(EntryInfo {
        name,
        name_len,
        attr: entry[11],
        cluster: cluster_of(entry),
        size: read_u32(entry, 28),
    })
}

impl Fat {
    /// クラスタ番号から、イメージ内の位置を求める。
    fn cluster_offset(&self, cluster: u32) -> usize {
        let cluster = if cluster < 2 { 2 } else { cluster };
        let sector = self.reserved_sectors
            + self.fat_count * self.fat_sectors
            + (cluster as usize - 2) * self.sectors_per_cluster;
        sector * self.bytes_per_sector
    }

    fn cluster_bytes(&self) -> usize {
        self.sectors_per_cluster * self.bytes_per_sector
    }

    /// 1つ目の FAT から、次のクラスタ番号を読む。
    fn next_cluster(&self, cluster: u32) -> u32 {
        let fat_start = self.reserved_sectors * self.bytes_per_sector;
        let offset = fat_start + (cluster as usize) * 4;
        if offset + 4 > self.image.len() {
            return 0x0fff_ffff;
        }
        read_u32(self.image, offset) & 0x0fff_ffff
    }

    fn find_in_dir(&self, cluster: u32, name: &str) -> Option<EntryInfo> {
        let want = to_short_name(name)?;
        let mut found = None;
        self.for_each_entry(cluster, |entry| {
            if entry[0] == 0xe5 || entry[11] == ATTR_LONG_NAME {
                return true;
            }
            if entry[..11] == want {
                found = entry_info(entry);
                return false;
            }
            true
        });
        found
    }

    fn for_each_entry(&self, start_cluster: u32, mut f: impl FnMut(&[u8]) -> bool) {
        let mut cluster = if start_cluster < 2 {
            2
        } else {
            start_cluster
        };
        let bytes = self.cluster_bytes();
        loop {
            let start = self.cluster_offset(cluster);
            if start + bytes > self.image.len() {
                return;
            }
            let mut offset = 0;
            while offset + 32 <= bytes {
                let entry = &self.image[start + offset..start + offset + 32];
                if entry[0] == 0x00 {
                    return;
                }
                if !f(entry) {
                    return;
                }
                offset += 32;
            }
            let next = self.next_cluster(cluster);
            if next >= 0x0fff_fff8 || next < 2 {
                return;
            }
            cluster = next;
        }
    }

    fn read_chain(&self, mut cluster: u32, size: usize) -> Vec<u8> {
        let mut out = Vec::new();
        let bytes = self.cluster_bytes();
        while out.len() < size && cluster >= 2 && cluster < 0x0fff_fff8 {
            let start = self.cluster_offset(cluster);
            if start >= self.image.len() {
                break;
            }
            let end = core::cmp::min(start + bytes, self.image.len());
            let mut i = start;
            while i < end && out.len() < size {
                out.push(self.image[i]);
                i += 1;
            }
            cluster = self.next_cluster(cluster);
        }
        out
    }
}

fn cluster_of(entry: &[u8]) -> u32 {
    let high = read_u16(entry, 20) as u32;
    let low = read_u16(entry, 26) as u32;
    (high << 16) | low
}

/// `memmap` を `MEMMAP     ` のような 11 文字にする。
fn to_short_name(name: &str) -> Option<[u8; 11]> {
    let bytes = name.as_bytes();
    if bytes.is_empty() || bytes.len() > 12 {
        return None;
    }
    let mut out = [b' '; 11];
    let mut i = 0;
    let mut base = 0;
    while i < bytes.len() && bytes[i] != b'.' {
        if base >= 8 {
            return None;
        }
        out[base] = upper(bytes[i]);
        base += 1;
        i += 1;
    }
    if i < bytes.len() && bytes[i] == b'.' {
        i += 1;
        let mut ext = 0;
        while i < bytes.len() {
            if ext >= 3 {
                return None;
            }
            out[8 + ext] = upper(bytes[i]);
            ext += 1;
            i += 1;
        }
    }
    Some(out)
}

fn upper(c: u8) -> u8 {
    if c >= b'a' && c <= b'z' {
        c - 32
    } else {
        c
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
