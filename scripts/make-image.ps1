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

New-Item -ItemType Directory -Force -Path "esp\resource" | Out-Null
Copy-Item -LiteralPath "resource\nihongo.ttf" -Destination "esp\resource\nihongo.ttf" -Force
Copy-Item -LiteralPath "resource\IPA_Font_License_Agreement_v1.0.txt" -Destination "esp\resource\IPA_Font_License_Agreement_v1.0.txt" -Force
Copy-Item -LiteralPath "resource\jpn.txt" -Destination "esp\resource\jpn.txt" -Force
Copy-Item -LiteralPath "resource\jpn.txt" -Destination "esp\jpn.txt" -Force
Copy-Item -LiteralPath "resource\notes.txt" -Destination "esp\resource\notes.txt" -Force
Copy-Item -LiteralPath "resource\fuji.bmp" -Destination "esp\resource\fuji.bmp" -Force
Copy-Item -LiteralPath "resource\night.bmp" -Destination "esp\resource\night.bmp" -Force
Copy-Item -LiteralPath "resource\station.jpg" -Destination "esp\resource\station.jpg" -Force

Write-Host "起動ディスクを用意しました: esp\EFI\BOOT\BOOTX64.EFI と esp\kernel.elf"
