#!/usr/bin/env bash
# アプリを、カーネルとは別の置き場所でリンクする。
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

# ルートの設定はカーネル用なので、アプリでは打ち消す。
export RUSTFLAGS="-C relocation-model=static -C code-model=large -C link-arg=-Tapps/linker.ld"

cargo build --release -p onlyhlt --target x86_64-unknown-none
cargo build --release -p rpn --target x86_64-unknown-none
cargo build --release -p fault --target x86_64-unknown-none

mkdir -p esp
cp target/x86_64-unknown-none/release/onlyhlt esp/onlyhlt
cp target/x86_64-unknown-none/release/rpn esp/rpn
cp target/x86_64-unknown-none/release/fault esp/fault
echo "アプリを esp に置きました: onlyhlt と rpn と fault"
