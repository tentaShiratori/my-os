# アプリを、カーネルとは別の置き場所でリンクする。
$ErrorActionPreference = "Stop"

$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

# ルートの設定はカーネル用なので、アプリでは打ち消す。
$env:RUSTFLAGS = "-C relocation-model=static -C code-model=large -C link-arg=-Tapps/linker.ld"

cargo build --release -p onlyhlt --target x86_64-unknown-none
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
cargo build --release -p rpn --target x86_64-unknown-none
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
cargo build --release -p fault --target x86_64-unknown-none
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

New-Item -ItemType Directory -Force -Path "esp" | Out-Null
Copy-Item -LiteralPath "target\x86_64-unknown-none\release\onlyhlt.exe" -Destination "esp\onlyhlt" -Force -ErrorAction SilentlyContinue
if (-not (Test-Path -LiteralPath "esp\onlyhlt")) {
    Copy-Item -LiteralPath "target\x86_64-unknown-none\release\onlyhlt" -Destination "esp\onlyhlt" -Force
}
Copy-Item -LiteralPath "target\x86_64-unknown-none\release\rpn.exe" -Destination "esp\rpn" -Force -ErrorAction SilentlyContinue
if (-not (Test-Path -LiteralPath "esp\rpn")) {
    Copy-Item -LiteralPath "target\x86_64-unknown-none\release\rpn" -Destination "esp\rpn" -Force
}
Copy-Item -LiteralPath "target\x86_64-unknown-none\release\fault.exe" -Destination "esp\fault" -Force -ErrorAction SilentlyContinue
if (-not (Test-Path -LiteralPath "esp\fault")) {
    Copy-Item -LiteralPath "target\x86_64-unknown-none\release\fault" -Destination "esp\fault" -Force
}

Write-Host "アプリを esp に置きました: onlyhlt と rpn と fault"
