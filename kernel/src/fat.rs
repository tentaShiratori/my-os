//! FAT32 の読み書き。起動時に渡されたディスクの先頭を、自分で解釈する。
//!
//! FAT の各要素が、次のクラスタ番号を指す。0x0ffffff8 以上は終わり。
//! 長い名前のエントリは飛ばし、短い名前だけを使う。
//! 書き込みはメモリ上のイメージだけを変え、ディスクへは戻さない。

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
    image: &'static mut [u8],
    bytes_per_sector: usize,
    sectors_per_cluster: usize,
    reserved_sectors: usize,
    fat_count: usize,
    fat_sectors: usize,
    root_cluster: u32,
}

/// ディレクトリエントリの、イメージ内の位置。書き込みのときに中身を更新する。
#[derive(Clone, Copy)]
pub struct FileLoc {
    pub entry_offset: usize,
    pub cluster: u32,
    pub size: u32,
}

/// ファイルを作れなかった理由。
#[derive(Clone, Copy)]
pub enum CreateError {
    /// パスの途中がファイルだった。
    IsDirectory,
    /// 親ディレクトリが無い。
    NoSuchEntry,
    /// 空きクラスタが無い。
    NoSpace,
    /// 短い名前に収まらない。
    BadName,
}

static mut FAT: Option<Fat> = None;

/// ボリュームの先頭から、寸法を覚える。
pub fn init(volume: &VolumeImage) -> Result<(), &'static str> {
    if volume.data.is_null() || volume.bytes < 512 {
        return Err("volume image is empty");
    }
    // ブートローダが確保したバッファなので、カーネルは書き換えてよい。
    let image = unsafe { core::slice::from_raw_parts_mut(volume.data as *mut u8, volume.bytes) };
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

/// パスのファイルを探す。見つかれば、エントリの位置とクラスタと大きさを返す。
pub fn locate(path: &str) -> Option<(FileLoc, bool, bool)> {
    let fat = unsafe { (*addr_of_mut!(FAT)).as_ref() }?;
    fat.locate(path)
}

/// ディレクトリエントリから、いまの先頭クラスタと大きさを読む。
pub fn file_meta(entry_offset: usize) -> Option<(u32, u32)> {
    let fat = unsafe { (*addr_of_mut!(FAT)).as_ref() }?;
    if entry_offset + 32 > fat.image.len() {
        return None;
    }
    let entry = &fat.image[entry_offset..entry_offset + 32];
    Some((cluster_of(entry), read_u32(entry, 28)))
}

/// 空のファイルを作る。すでにあれば、その位置を返す。
pub fn create_file(path: &str) -> Result<FileLoc, CreateError> {
    let Some(fat) = (unsafe { (*addr_of_mut!(FAT)).as_mut() }) else {
        return Err(CreateError::NoSuchEntry);
    };
    fat.create_file(path)
}

/// ファイルの大きさを 0 にする。クラスタの鎖は残し、次の書き込みで上書きする。
pub fn truncate(entry_offset: usize) -> bool {
    let Some(fat) = (unsafe { (*addr_of_mut!(FAT)).as_mut() }) else {
        return false;
    };
    fat.set_size(entry_offset, 0)
}

/// ファイルの `offset` から `data` を書く。書けた長さを返す。足りなければクラスタを足す。
pub fn write_at(entry_offset: usize, offset: u32, data: &[u8]) -> usize {
    let Some(fat) = (unsafe { (*addr_of_mut!(FAT)).as_mut() }) else {
        return 0;
    };
    fat.write_at(entry_offset, offset, data)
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

    fn locate(&self, path: &str) -> Option<(FileLoc, bool, bool)> {
        let bytes = path.as_bytes();
        let mut i = 0usize;
        if i < bytes.len() && bytes[i] == b'/' {
            i += 1;
        }
        let mut dir = root_cluster();
        if i >= bytes.len() {
            return Some((
                FileLoc {
                    entry_offset: 0,
                    cluster: dir,
                    size: 0,
                },
                path.starts_with('/'),
                true,
            ));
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
                return None;
            }
            let (found, offset) = self.find_in_dir_loc(dir, element)?;
            if i >= bytes.len() {
                return Some((
                    FileLoc {
                        entry_offset: offset,
                        cluster: found.cluster,
                        size: found.size,
                    },
                    post_slash,
                    found.is_dir(),
                ));
            }
            if !found.is_dir() {
                return None;
            }
            dir = found.cluster;
        }
    }

    fn find_in_dir_loc(&self, cluster: u32, name: &str) -> Option<(EntryInfo, usize)> {
        let want = to_short_name(name)?;
        let mut found = None;
        self.for_each_entry_loc(cluster, |entry, offset| {
            if entry[0] == 0xe5 || entry[11] == ATTR_LONG_NAME {
                return true;
            }
            if entry[..11] == want {
                if let Some(info) = entry_info(entry) {
                    found = Some((info, offset));
                }
                return false;
            }
            true
        });
        found
    }

    fn for_each_entry_loc(&self, start_cluster: u32, mut f: impl FnMut(&[u8], usize) -> bool) {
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
                let at = start + offset;
                let entry = &self.image[at..at + 32];
                if entry[0] == 0x00 {
                    return;
                }
                if !f(entry, at) {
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

    fn create_file(&mut self, path: &str) -> Result<FileLoc, CreateError> {
        if let Some((loc, post_slash, is_dir)) = self.locate(path) {
            if post_slash || is_dir {
                return Err(CreateError::IsDirectory);
            }
            return Ok(loc);
        }
        let (parent, name) = split_parent(path).ok_or(CreateError::BadName)?;
        let parent_cluster = if parent.is_empty() || parent == "/" {
            root_cluster()
        } else {
            let Some((loc, post_slash, is_dir)) = self.locate(parent) else {
                return Err(CreateError::NoSuchEntry);
            };
            if post_slash && !is_dir {
                return Err(CreateError::NoSuchEntry);
            }
            if !is_dir {
                return Err(CreateError::IsDirectory);
            }
            loc.cluster
        };
        let short = to_short_name(name).ok_or(CreateError::BadName)?;
        let offset = self.allocate_entry(parent_cluster)?;
        let entry = &mut self.image[offset..offset + 32];
        let mut i = 0;
        while i < 32 {
            entry[i] = 0;
            i += 1;
        }
        entry[..11].copy_from_slice(&short);
        entry[11] = 0x20;
        Ok(FileLoc {
            entry_offset: offset,
            cluster: 0,
            size: 0,
        })
    }

    fn allocate_entry(&mut self, dir_cluster: u32) -> Result<usize, CreateError> {
        let mut cluster = if dir_cluster < 2 { 2 } else { dir_cluster };
        let bytes = self.cluster_bytes();
        loop {
            let start = self.cluster_offset(cluster);
            if start + bytes > self.image.len() {
                return Err(CreateError::NoSpace);
            }
            let mut offset = 0;
            while offset + 32 <= bytes {
                let at = start + offset;
                let first = self.image[at];
                if first == 0x00 || first == 0xe5 {
                    // 終端の 0 を使ったら、次の枠を新しい終端にする。
                    if first == 0x00 && offset + 64 <= bytes {
                        self.image[at + 32] = 0;
                    }
                    return Ok(at);
                }
                offset += 32;
            }
            let next = self.next_cluster(cluster);
            if next >= 0x0fff_fff8 || next < 2 {
                break;
            }
            cluster = next;
        }
        let new_cluster = self.extend_cluster(cluster, 1)?;
        let start = self.cluster_offset(new_cluster);
        if start + bytes > self.image.len() {
            return Err(CreateError::NoSpace);
        }
        let mut i = 0;
        while i < bytes {
            self.image[start + i] = 0;
            i += 1;
        }
        Ok(start)
    }

    fn write_at(&mut self, entry_offset: usize, offset: u32, data: &[u8]) -> usize {
        if data.is_empty() || entry_offset + 32 > self.image.len() {
            return 0;
        }
        let mut first = cluster_of(&self.image[entry_offset..entry_offset + 32]);
        let cluster_bytes = self.cluster_bytes();
        let need = offset as usize + data.len();
        let need_clusters = (need + cluster_bytes - 1) / cluster_bytes;
        if first < 2 {
            match self.allocate_chain(need_clusters.max(1)) {
                Ok(cluster) => {
                    first = cluster;
                    self.set_cluster(entry_offset, first);
                }
                Err(_) => return 0,
            }
        } else {
            let have = self.chain_len(first);
            if have < need_clusters {
                if self.extend_cluster(first, need_clusters - have).is_err() {
                    return 0;
                }
            }
        }
        let mut cluster = first;
        let mut skip = offset as usize;
        while skip >= cluster_bytes && cluster >= 2 && cluster < 0x0fff_fff8 {
            cluster = self.next_cluster(cluster);
            skip -= cluster_bytes;
        }
        let mut written = 0usize;
        while written < data.len() && cluster >= 2 && cluster < 0x0fff_fff8 {
            let start = self.cluster_offset(cluster) + skip;
            let chunk = cluster_bytes - skip;
            let mut i = 0;
            while i < chunk && written < data.len() && start + i < self.image.len() {
                self.image[start + i] = data[written];
                written += 1;
                i += 1;
            }
            cluster = self.next_cluster(cluster);
            skip = 0;
        }
        let new_size = offset.saturating_add(written as u32);
        let old_size = read_u32(&self.image[entry_offset..entry_offset + 32], 28);
        if new_size > old_size {
            let _ = self.set_size(entry_offset, new_size);
        }
        written
    }

    fn set_size(&mut self, entry_offset: usize, size: u32) -> bool {
        if entry_offset + 32 > self.image.len() {
            return false;
        }
        let bytes = size.to_le_bytes();
        self.image[entry_offset + 28] = bytes[0];
        self.image[entry_offset + 29] = bytes[1];
        self.image[entry_offset + 30] = bytes[2];
        self.image[entry_offset + 31] = bytes[3];
        true
    }

    fn set_cluster(&mut self, entry_offset: usize, cluster: u32) {
        if entry_offset + 32 > self.image.len() {
            return;
        }
        let low = (cluster & 0xffff) as u16;
        let high = ((cluster >> 16) & 0xffff) as u16;
        let low_bytes = low.to_le_bytes();
        let high_bytes = high.to_le_bytes();
        self.image[entry_offset + 26] = low_bytes[0];
        self.image[entry_offset + 27] = low_bytes[1];
        self.image[entry_offset + 20] = high_bytes[0];
        self.image[entry_offset + 21] = high_bytes[1];
    }

    fn chain_len(&self, mut cluster: u32) -> usize {
        let mut n = 0usize;
        while cluster >= 2 && cluster < 0x0fff_fff8 && n < 1_000_000 {
            n += 1;
            cluster = self.next_cluster(cluster);
        }
        n
    }

    fn allocate_chain(&mut self, n: usize) -> Result<u32, CreateError> {
        let first = self.find_free_cluster().ok_or(CreateError::NoSpace)?;
        self.set_fat_entry(first, 0x0fff_ffff);
        self.zero_cluster(first);
        if n > 1 {
            self.extend_cluster(first, n - 1)?;
        }
        Ok(first)
    }

    fn extend_cluster(&mut self, eoc_cluster: u32, n: usize) -> Result<u32, CreateError> {
        let mut current = eoc_cluster;
        while {
            let next = self.next_cluster(current);
            next >= 2 && next < 0x0fff_fff8
        } {
            current = self.next_cluster(current);
        }
        let mut allocated = 0usize;
        while allocated < n {
            let free = self.find_free_cluster().ok_or(CreateError::NoSpace)?;
            self.set_fat_entry(current, free);
            self.set_fat_entry(free, 0x0fff_ffff);
            self.zero_cluster(free);
            current = free;
            allocated += 1;
        }
        Ok(current)
    }

    fn find_free_cluster(&self) -> Option<u32> {
        let data_start = self.cluster_offset(2);
        if self.image.len() <= data_start {
            return None;
        }
        let max = 2 + (self.image.len() - data_start) / self.cluster_bytes();
        let mut cluster = 2u32;
        while (cluster as usize) < max {
            if self.next_cluster(cluster) == 0 {
                return Some(cluster);
            }
            cluster += 1;
        }
        None
    }

    fn set_fat_entry(&mut self, cluster: u32, value: u32) {
        let fat_start = self.reserved_sectors * self.bytes_per_sector;
        let fat_bytes = self.fat_sectors * self.bytes_per_sector;
        let mut copy = 0usize;
        while copy < self.fat_count {
            let offset = fat_start + copy * fat_bytes + (cluster as usize) * 4;
            if offset + 4 <= self.image.len() {
                let old = read_u32(&self.image, offset);
                let merged = (old & 0xf000_0000) | (value & 0x0fff_ffff);
                let bytes = merged.to_le_bytes();
                self.image[offset] = bytes[0];
                self.image[offset + 1] = bytes[1];
                self.image[offset + 2] = bytes[2];
                self.image[offset + 3] = bytes[3];
            }
            copy += 1;
        }
    }

    fn zero_cluster(&mut self, cluster: u32) {
        let start = self.cluster_offset(cluster);
        let bytes = self.cluster_bytes();
        if start + bytes > self.image.len() {
            return;
        }
        let mut i = 0;
        while i < bytes {
            self.image[start + i] = 0;
            i += 1;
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

/// 最後の `/` より前を親、後ろをファイル名にする。
fn split_parent(path: &str) -> Option<(&str, &str)> {
    let bytes = path.as_bytes();
    if bytes.is_empty() {
        return None;
    }
    let mut slash = None;
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'/' {
            slash = Some(i);
        }
        i += 1;
    }
    match slash {
        Some(at) => {
            let name = &path[at + 1..];
            if name.is_empty() {
                return None;
            }
            let parent = if at == 0 { "/" } else { &path[..at] };
            Some((parent, name))
        }
        None => Some(("", path)),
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
