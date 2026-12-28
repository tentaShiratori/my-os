# ビルド成果物を、QEMU が FAT ディスクとして見せる esp フォルダへ置く。
$ErrorActionPreference = "Stop"

$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

function Find-Artifact {
    param([string[]]$Candidates)
    foreach ($candidate in $Candidates) {
        if (Test-Path -LiteralPath $candidate -PathType Leaf) {
            return $candidate
        }
    }
    return $null
}

$bootloader = Find-Artifact @(
    "target\x86_64-unknown-uefi\release\BOOTX64.efi",
    "target\x86_64-unknown-uefi\release\BOOTX64.exe",
    "target\x86_64-unknown-uefi\release\BOOTX64"
)
if (-not $bootloader) {
    Write-Error "ブートローダが見つかりません。先に mise run build を実行してください。"
}

$kernel = Find-Artifact @(
    "target\x86_64-unknown-none\release\kernel",
    "target\x86_64-unknown-none\release\kernel.elf",
    "target\x86_64-unknown-none\release\kernel.exe"
)
if (-not $kernel) {
    Write-Error "カーネルが見つかりません。先に mise run build を実行してください。"
}

New-Item -ItemType Directory -Force -Path "esp\EFI\BOOT" | Out-Null
Copy-Item -LiteralPath $bootloader -Destination "esp\EFI\BOOT\BOOTX64.EFI" -Force
Copy-Item -LiteralPath $kernel -Destination "esp\kernel.elf" -Force

Write-Host "起動ディスクを用意しました: esp\EFI\BOOT\BOOTX64.EFI と esp\kernel.elf"
