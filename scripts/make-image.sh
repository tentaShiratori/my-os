#!/usr/bin/env bash
# ビルド成果物を、QEMU が FAT ディスクとして見せる esp フォルダへ置く。
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

find_artifact() {
  local candidate
  for candidate in "$@"; do
    if [[ -f "$candidate" ]]; then
      printf '%s\n' "$candidate"
      return 0
    fi
  done
  return 1
}

bootloader="$(find_artifact \
  target/x86_64-unknown-uefi/release/BOOTX64.efi \
  target/x86_64-unknown-uefi/release/BOOTX64.exe \
  target/x86_64-unknown-uefi/release/BOOTX64)" || {
  echo "ブートローダが見つかりません。先に mise run build を実行してください。" >&2
  exit 1
}

kernel="$(find_artifact \
  target/x86_64-unknown-none/release/kernel \
  target/x86_64-unknown-none/release/kernel.elf \
  target/x86_64-unknown-none/release/kernel.exe)" || {
  echo "カーネルが見つかりません。先に mise run build を実行してください。" >&2
  exit 1
}

mkdir -p esp/EFI/BOOT
cp "$bootloader" esp/EFI/BOOT/BOOTX64.EFI
cp "$kernel" esp/kernel.elf

mkdir -p esp/resource
cp resource/nihongo.ttf esp/resource/nihongo.ttf
cp resource/IPA_Font_License_Agreement_v1.0.txt esp/resource/IPA_Font_License_Agreement_v1.0.txt
cp resource/jpn.txt esp/resource/jpn.txt
cp resource/jpn.txt esp/jpn.txt
cp resource/notes.txt esp/resource/notes.txt
cp resource/fuji.bmp esp/resource/fuji.bmp
cp resource/night.bmp esp/resource/night.bmp
cp resource/station.jpg esp/resource/station.jpg

echo "起動ディスクを用意しました: esp/EFI/BOOT/BOOTX64.EFI と esp/kernel.elf"
