#!/usr/bin/env bash
# QEMU と UEFI ファームウェアの場所を探し、esp フォルダから起動する。
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

first_existing() {
  local candidate
  for candidate in "$@"; do
    if [[ -n "$candidate" && -e "$candidate" ]]; then
      printf '%s\n' "$candidate"
      return 0
    fi
  done
  return 1
}

find_qemu() {
  if [[ -n "${QEMU:-}" ]]; then
    printf '%s\n' "$QEMU"
    return 0
  fi
  if command -v qemu-system-x86_64 >/dev/null 2>&1; then
    command -v qemu-system-x86_64
    return 0
  fi
  return 1
}

find_qemu_img() {
  local qemu_path="$1"
  local qemu_dir
  qemu_dir="$(dirname "$qemu_path")"
  first_existing \
    "${QEMU_IMG:-}" \
    "$qemu_dir/qemu-img" \
    "$(command -v qemu-img 2>/dev/null || true)"
}

find_ovmf_code() {
  first_existing \
    "${OVMF_CODE:-}" \
    /usr/share/OVMF/OVMF_CODE_4M.fd \
    /usr/share/OVMF/OVMF_CODE.fd \
    /usr/share/ovmf/OVMF_CODE.fd \
    /usr/share/edk2/ovmf/OVMF_CODE.fd \
    /usr/share/edk2-ovmf/x64/OVMF_CODE.fd \
    /usr/share/edk2/x64/OVMF_CODE.fd \
    /usr/share/qemu/edk2-x86_64-code.fd \
    /usr/local/share/qemu/edk2-x86_64-code.fd
}

find_ovmf_vars_template() {
  local code_path="$1"
  local code_dir code_base
  code_dir="$(dirname "$code_path")"
  code_base="$(basename "$code_path")"

  local paired_code="${code_path/CODE/VARS}"
  local paired_lower="$code_dir/${code_base/code/vars}"
  if [[ "$paired_code" == "$code_path" ]]; then
    paired_code=""
  fi
  if [[ "$paired_lower" == "$code_path" ]]; then
    paired_lower=""
  fi

  first_existing \
    "${OVMF_VARS:-}" \
    "$paired_code" \
    "$paired_lower" \
    "$code_dir/OVMF_VARS_4M.fd" \
    "$code_dir/OVMF_VARS.fd" \
    "$code_dir/edk2-i386-vars.fd" \
    "$code_dir/edk2-x86_64-vars.fd" \
    /usr/share/OVMF/OVMF_VARS_4M.fd \
    /usr/share/OVMF/OVMF_VARS.fd \
    /usr/share/edk2/ovmf/OVMF_VARS.fd \
    /usr/share/qemu/edk2-i386-vars.fd
}

qemu="$(find_qemu)" || {
  echo "qemu-system-x86_64 が見つかりません。QEMU を入れるか、環境変数 QEMU に実行ファイルのパスを入れてください。" >&2
  exit 1
}

ovmf_code="$(find_ovmf_code)" || {
  echo "UEFI ファームウェアが見つかりません。OVMF / EDK2 を入れるか、環境変数 OVMF_CODE にファームウェアのパスを入れてください。" >&2
  exit 1
}

vars_file="$root/edk2-vars.fd"
vars_template="$(find_ovmf_vars_template "$ovmf_code" || true)"
if [[ -n "${vars_template}" ]]; then
  cp "$vars_template" "$vars_file"
else
  qemu_img="$(find_qemu_img "$qemu")" || {
    echo "変数ファイルの雛形が無く、qemu-img も見つかりません。" >&2
    exit 1
  }
  echo "変数ファイルの雛形が無いので、qemu-img で edk2-vars.fd を作ります。"
  "$qemu_img" create -f raw "$vars_file" 540672 >/dev/null
fi

if [[ -f disk.img ]]; then
  boot_drive="format=raw,file=disk.img"
elif [[ -f esp/EFI/BOOT/BOOTX64.EFI && -f esp/kernel.elf ]]; then
  boot_drive="format=raw,file=fat:rw:esp"
else
  echo "起動ディスクがありません。先に mise run image を実行してください。" >&2
  exit 1
fi

qemu_args=(
  -machine q35
  -m 512M
  -drive "if=pflash,format=raw,readonly=on,file=$ovmf_code"
  -drive "if=pflash,format=raw,file=$vars_file"
  -drive "$boot_drive"
  -device qemu-xhci,id=xhci
  -device usb-mouse,bus=xhci.0
  -device usb-kbd,bus=xhci.0
  -net none
)

if [[ "${MY_OS_QEMU_HEADLESS:-}" == "1" ]]; then
  qemu_args+=(-display none)
fi
if [[ -n "${MY_OS_QEMU_MONITOR:-}" ]]; then
  qemu_args+=(-monitor "$MY_OS_QEMU_MONITOR")
fi

echo "QEMU: $qemu"
echo "UEFI: $ovmf_code"
exec "$qemu" "${qemu_args[@]}" "$@"
