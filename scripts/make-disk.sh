#!/usr/bin/env bash
# esp フォルダの中身を、FAT32 の disk.img に入れる。
# mkfs.fat が無い環境でも動くよう、リポジトリ内の fatimg を使う。
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

if [[ ! -f esp/EFI/BOOT/BOOTX64.EFI || ! -f esp/kernel.elf ]]; then
  echo "esp フォルダが足りません。先に mise run image を実行してください。" >&2
  exit 1
fi

# 起動前の仮の中身。ブートローダが、実際のメモリマップで上書きする。
if [[ ! -f esp/memmap ]]; then
  printf 'memory map is written at boot\r\n' > esp/memmap
fi

cargo build --release -p fatimg
./target/release/fatimg disk.img esp
