//! FAT32 の起動ディスクを作る。
//!
//! Windows には mkfs.fat が無いので、Rust の fatfs で同じことをする。
//! 大きさは 128MiB。セクタ 512 バイト、クラスタ 1024 バイト、FAT は2個。

use fatfs::{FatType, FileSystem, FormatVolumeOptions, FsOptions};
use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

const IMAGE_BYTES: u64 = 128 * 1024 * 1024;
const TOTAL_SECTORS: u32 = 128 * 1024 * 1024 / 512;

fn main() {
    let mut args = env::args().skip(1);
    let image_path = args.next().unwrap_or_else(|| "disk.img".to_string());
    let source = args.next().unwrap_or_else(|| "esp".to_string());
    if let Err(message) = build(&image_path, &source) {
        eprintln!("{message}");
        std::process::exit(1);
    }
    println!("FAT32 の起動ディスクを作りました: {image_path}");
}

fn build(image_path: &str, source: &str) -> Result<(), String> {
    let source = Path::new(source);
    if !source.is_dir() {
        return Err(format!("フォルダがありません: {}", source.display()));
    }

    // fatfs は読み書きの両方が必要なので、書き込み専用では開かない。
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(true)
        .open(image_path)
        .map_err(|e| e.to_string())?;
    file.set_len(IMAGE_BYTES).map_err(|e| e.to_string())?;
    file.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;

    // 本の mkfs.fat -n 'MIKAN OS' -s 2 -f 2 -R 32 -F 32 に近い設定。
    // 予約セクタ数は fatfs が決める。カーネルは BPB を読んで位置を求める。
    let options = FormatVolumeOptions::new()
        .bytes_per_sector(512)
        .bytes_per_cluster(1024)
        .total_sectors(TOTAL_SECTORS)
        .fats(2)
        .fat_type(FatType::Fat32)
        .volume_label(*b"MIKAN OS   ");
    fatfs::format_volume(&mut file, options).map_err(|e| e.to_string())?;
    file.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;

    let fs = FileSystem::new(file, FsOptions::new()).map_err(|e| e.to_string())?;
    copy_dir(&fs.root_dir(), source)?;
    // ここで FileSystem を落とすと、書き込みがディスクへ確定する。
    drop(fs);
    Ok(())
}

fn copy_dir<T: fatfs::ReadWriteSeek>(
    dir: &fatfs::Dir<'_, T>,
    source: &Path,
) -> Result<(), String> {
    let entries = fs::read_dir(source).map_err(|e| e.to_string())?;
    for entry in entries {
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if path.is_dir() {
            let child = dir.create_dir(&name).map_err(|e| e.to_string())?;
            copy_dir(&child, &path)?;
        } else if path.is_file() {
            copy_file(dir, &name, &path)?;
        }
    }
    Ok(())
}

fn copy_file<T: fatfs::ReadWriteSeek>(
    dir: &fatfs::Dir<'_, T>,
    name: &str,
    path: &PathBuf,
) -> Result<(), String> {
    let mut input = File::open(path).map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    input.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    let mut output = dir.create_file(name).map_err(|e| e.to_string())?;
    output.write_all(&bytes).map_err(|e| e.to_string())?;
    output.flush().map_err(|e| e.to_string())?;
    Ok(())
}
