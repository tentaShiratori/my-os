# アプリを、カーネルとは別の置き場所でリンクする。
$ErrorActionPreference = "Stop"

$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

# ルートの設定はカーネル用なので、アプリでは打ち消す。
$env:RUSTFLAGS = "-C relocation-model=static -C code-model=large -C link-arg=-Tapps/linker.ld"

$apps = @("onlyhlt", "rpn", "fault", "winhello", "large", "stars", "lines", "eye", "paint", "timer", "cube", "blocks", "readfile", "grep", "cp", "dpage", "mmap", "winjpn", "sort", "more", "tview", "gview")
foreach ($app in $apps) {
    cargo build --release -p $app --target x86_64-unknown-none
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
}

New-Item -ItemType Directory -Force -Path "esp\apps" | Out-Null
foreach ($app in $apps) {
    $old = "esp\$app"
    if (Test-Path -LiteralPath $old) {
        Remove-Item -LiteralPath $old -Force
    }
    $exe = "target\x86_64-unknown-none\release\$app.exe"
    $bin = "target\x86_64-unknown-none\release\$app"
    if (Test-Path -LiteralPath $exe) {
        Copy-Item -LiteralPath $exe -Destination "esp\apps\$app" -Force
    } else {
        Copy-Item -LiteralPath $bin -Destination "esp\apps\$app" -Force
    }
}

Write-Host "アプリを esp\apps に置きました: $($apps -join ' ')"
