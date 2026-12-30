# esp フォルダの中身を、FAT32 の disk.img に入れる。
# Windows には mkfs.fat が無いので、リポジトリ内の fatimg を使う。
$ErrorActionPreference = "Stop"

$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

if (-not (Test-Path -LiteralPath "esp\EFI\BOOT\BOOTX64.EFI") -or -not (Test-Path -LiteralPath "esp\kernel.elf")) {
    Write-Error "esp フォルダが足りません。先に mise run image を実行してください。"
}

if (-not (Test-Path -LiteralPath "esp\memmap")) {
    # 起動前の仮の中身。ブートローダが、実際のメモリマップで上書きする。
    [System.IO.File]::WriteAllText((Join-Path $root "esp\memmap"), "memory map is written at boot`r`n")
}

cargo build --release -p fatimg
if ($LASTEXITCODE -ne 0) {
    exit $LASTEXITCODE
}

$fatimg = ".\target\release\fatimg.exe"
if (-not (Test-Path -LiteralPath $fatimg)) {
    $fatimg = ".\target\release\fatimg"
}
& $fatimg disk.img esp
exit $LASTEXITCODE
