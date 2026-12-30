#!/usr/bin/env bash
# アプリを、カーネルとは別の置き場所でリンクする。
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

# ルートの設定はカーネル用なので、アプリでは打ち消す。
export RUSTFLAGS="-C relocation-model=static -C code-model=large -C link-arg=-Tapps/linker.ld"

apps=(onlyhlt rpn fault winhello large stars lines eye paint timer cube blocks readfile grep cp dpage mmap winjpn sort more tview gview)
for app in "${apps[@]}"; do
  cargo build --release -p "$app" --target x86_64-unknown-none
done

mkdir -p esp/apps
for app in "${apps[@]}"; do
  # 以前の章でルートへ置いた分が残っていれば消す。
  rm -f "esp/$app"
  cp "target/x86_64-unknown-none/release/$app" "esp/apps/$app"
done
echo "アプリを esp/apps に置きました: ${apps[*]}"
