# my-os

x86-64 の PC で、OS を介さずに UEFI からプログラムを起動する学習用リポジトリです。

いま入っているのは、第 2 章から第 9 章に相当する内容です。

- 第 2 章: UEFI アプリがメモリマップを取得し、ファイルへ保存する（履歴上の実装）
- 第 3 章: ブートローダがカーネルを読み込み、両方からフレームバッファへピクセルを描く
- 第 4 章: ピクセル形式に応じた描画の抽象化と、メモリマップをカーネルへ渡すローダ
- 第 5 章: 8×16 フォントによる文字表示と、25行×80列のコンソール
- 第 6 章: PCI の探索と、xHCI 経由の USB マウス入力
- 第 7 章: 割り込みと FIFO。ポーリングをやめ、xHCI の MSI 割り込みでマウスを受け取る
- 第 8 章: メモリマップ、専用スタック、GDT、ページング、ビットマップによる物理メモリ管理
- 第 9 章: ヒープ、ウィンドウの重ね合わせ、APIC タイマによる描画時間の計測

UEFI の型と定数には [r-efi](https://crates.io/crates/r-efi) を使います。選んだ理由と、EDK II との関係は [docs/uefi-and-r-efi.md](docs/uefi-and-r-efi.md) に書いてあります。

起動の流れは次のとおりです。

1. UEFI ファームウェアが `/EFI/BOOT/BOOTX64.EFI`（ブートローダ）を実行する
2. ブートローダが画面に文字と緑の矩形を描く
3. ブートローダが `\kernel.elf` を読み込み、メモリへ配置する
4. メモリマップを取得し、UEFI のブートサービスを終了する
5. カーネルがメモリマップを読み、専用スタック・GDT・ページテーブルを用意する
6. ヒープを用意し、背景・コンソール・マウスをレイヤとして重ねる
7. メモリマップと描画時間を表示し、割り込みでマウスの移動を受け取ってカーソルを動かす

## mise で準備・ビルド・実行

Rust の版とビルド対象は [mise](https://mise.jdx.dev/) で揃えます。QEMU と UEFI ファームウェアは mise では入らないので、OS 側で入れます。

### 入れるもの

mise:

- Windows: PowerShell で `irm https://mise.run/powershell | iex`
- Linux: `curl -fsSL https://mise.run | sh`

QEMU とファームウェア:

- Windows: `winget install --id SoftwareFreedomConservancy.QEMU --exact`
- Debian / Ubuntu: `sudo apt install qemu-system-x86 qemu-utils ovmf`

Windows では、Rust の MSVC ツールチェーン用に Visual Studio の C++ ビルドツールも入れてください。Linux では、カーネルのリンクに `gcc` が必要です。

Windows の `mise run image` と `mise run run` は、`.ps1` を PowerShell 7（`pwsh`）で実行します。`pwsh` が入っていない場合は入れてください。

### 使い方

リポジトリのフォルダで実行します。

```text
mise install
mise run build
mise run run
```

`mise install` が Rust 1.95.0 と、`x86_64-unknown-uefi` / `x86_64-unknown-none` を入れます。`mise run build` はブートローダとカーネルを作ります。`mise run run` は `esp/EFI/BOOT/BOOTX64.EFI` と `esp/kernel.elf` を置いてから QEMU を起動します。起動ディスクだけ欲しいときは `mise run image` です。

QEMU の場所は自動で探します。Windows では PATH に無くても、`C:\Program Files\qemu\qemu-system-x86_64.exe` を見ます。見つからないときは、環境変数 `QEMU` と `OVMF_CODE` にパスを入れてください。Windows の QEMU には `edk2-x86_64-code.fd` があっても、変数ファイルの雛形 `edk2-i386-vars.fd` が無いことがあります。そのときは `mise run run` が `qemu-img create -f raw edk2-vars.fd 540672` で書き込み用の変数ファイルを作ります。

第 6 章以降の USB マウス用に、起動時は常に `-device qemu-xhci,id=xhci -device usb-mouse,bus=xhci.0` を付けます。第 9 章のヒープは約 128MiB 使うので、QEMU のメモリは `-m 512M` にしています。既定の 128MiB では、カーネルやページテーブルを除くとヒープが入りません。

## 必要なもの（Windows）

- [Rust](https://rustup.rs/)（MSVC ツールチェーン）
- [PowerShell 7](https://learn.microsoft.com/powershell/scripting/install/installing-powershell-on-windows)（`pwsh`）
- [QEMU for Windows](https://www.qemu.org/download/#windows)
- UEFI ファームウェア（OVMF / EDK2）。QEMU の Windows インストーラに `edk2-x86_64-code.fd` が同梱されていることが多いです

Visual Studio の C++ ビルドツールも入れておくと、Rust の MSVC ツールチェーンが使いやすくなります。

EDK II 本体を Windows に入れる必要はありません。アプリのビルドは Rust だけで足ります。QEMU で使うファームウェアが EDK II ベース、という意味です。

## ビルド

PowerShell で、このリポジトリのフォルダに移動してから実行します。ビルドの本体は Cargo です。

```powershell
rustup target add x86_64-unknown-uefi
rustup target add x86_64-unknown-none
cargo build --release -p bootloader --target x86_64-unknown-uefi
cargo build --release -p kernel --target x86_64-unknown-none
```

成功すると、次のファイルができます。

```text
target\x86_64-unknown-uefi\release\BOOTX64.efi
target\x86_64-unknown-none\release\kernel
```

UEFI の慣習に合わせて、ブートローダはディスク上で `BOOTX64.EFI` という名前で置きます。カーネルは `kernel.elf` という名前で、ディスクのルートに置きます。

Linux や WSL では、同じ Cargo コマンドに加えて、`make kernel`、`make image`、`make clean` も使えます。`Makefile` は Cargo を呼び出す短い別名です。本の `kernel.elf` 生成と clean に相当します。

## 起動ディスクの用意

QEMU は、フォルダを FAT ディスクとして見せる機能があります。追加のディスク作成ツールは不要です。

```powershell
New-Item -ItemType Directory -Force -Path esp\EFI\BOOT | Out-Null
Copy-Item target\x86_64-unknown-uefi\release\BOOTX64.efi esp\EFI\BOOT\BOOTX64.EFI
Copy-Item target\x86_64-unknown-none\release\kernel esp\kernel.elf
```

これで `esp` フォルダの中身が、次の配置になります。

```text
esp\
  EFI\
    BOOT\
      BOOTX64.EFI
  kernel.elf
```

## QEMU で実行

`mise run run` を使うのが簡単です。手で起動する場合は、QEMU と EDK2 ファームウェアの場所をインストール先に合わせて変えてください。

UEFI は、読み取り専用のファームウェア本体と、書き込み可能な変数ファイルの組で動きます。変数ファイルは起動のたびに用意します。Windows の QEMU には `edk2-i386-vars.fd` が無いことがあるので、その場合は `qemu-img` で作ります。

```powershell
$qemuDir = "C:\Program Files\qemu"
$qemu = Join-Path $qemuDir "qemu-system-x86_64.exe"
$ovmfCode = Join-Path $qemuDir "share\edk2-x86_64-code.fd"
$varsTemplate = Join-Path $qemuDir "share\edk2-i386-vars.fd"
if (Test-Path $varsTemplate) {
  Copy-Item $varsTemplate .\edk2-vars.fd -Force
} else {
  & (Join-Path $qemuDir "qemu-img.exe") create -f raw .\edk2-vars.fd 540672
}

& $qemu `
  -machine q35 `
  -drive if=pflash,format=raw,readonly=on,file="$ovmfCode" `
  -drive if=pflash,format=raw,file=edk2-vars.fd `
  -drive format=raw,file=fat:rw:esp `
  -device qemu-xhci,id=xhci `
  -device usb-mouse,bus=xhci.0 `
  -net none
```

起動すると、QEMU の画面に次のような文字が出たあと、カーネルが画面を塗り直します。

```text
Hello, my-os bootloader!
Drawing from bootloader...
Loading kernel.elf...
Getting memory map...
Exiting boot services...
```

青いデスクトップと下のタスクバーが出て、左上に PCI デバイスの一覧が表示されます。`xHCI interrupt ready` と出たら、マウスを動かすとカーソルが移動します。QEMU の画面をクリックするとマウスがキャプチャされます。ウィンドウを閉じると QEMU が終了します。

ファームウェアファイルが見つからない場合は、QEMU の `share` フォルダを確認してください。名前が `OVMF.fd` や `OVMF_CODE.fd` になっていることもあります。

`kernel.elf` が無い、または壊れている場合は、ブートローダが `ERROR:` から始まるメッセージを出して止まります。

FAT のディスクイメージを自分で作る場合も、配置は同じです。

## プログラムがしていること

### ブートローダ

1. UEFI が `efi_main` を呼ぶ
2. システムテーブルから `ConOut` を取り出し、メッセージを表示する
3. GOP（Graphics Output Protocol）からフレームバッファの番地と解像度を得る
4. ピクセル形式に合った書き込み役を選び、緑の矩形を描く
5. 起動ディスクから `\kernel.elf` を読む
6. ELF のロード可能なセグメントを、リンク時に決めた番地へコピーする
7. メモリマップを取り、`ExitBootServices` を呼ぶ
8. カーネルの入口へ飛び、フレームバッファ情報とメモリマップを渡す

### カーネル

1. ブートローダからフレームバッファ情報とメモリマップを受け取る
2. デスクトップとタスクバー、マウスカーソルを描く
3. PCI デバイスを探索し、位置・ベンダ ID・クラスコードを表示する
4. IDT を作り、xHCI の MSI 割り込みを設定する。MSI が無い機器では MSI-X を使う
5. 割り込みハンドラはマウスの移動量を FIFO に積み、メインループがカーソルを動かす。待ちのときは `hlt` で CPU を休ませる

`bootloader/` と `kernel/` は標準ライブラリを使いません（`no_std`）。カーネルは UEFI をもう使えないので、画面出力も自分でフレームバッファへ書きます。

RGB と BGR では、フレームバッファ上のバイトの並びが違います。`RgbPixelWriter` と `BgrPixelWriter` がそれぞれの書き方を持ち、呼び出し側はトレイトだけを見ます。C++ では仮想関数と配置 new で同じことをします。Rust ではヒープがまだ無いので、書き込み役を静的領域に置き、トレイトオブジェクトとして扱います。

文字表示には、再配布できる Unscii フォントを使います。8×16 の字形は 256 文字 × 16 バイトで、ライセンス表記は `kernel/src/font/LICENSE.unscii` にあります。書式付き出力は、C の `sprintf` / `printk` の代わりに、Rust の `core::fmt` と `printk!` / `log!` マクロで行います。

USB は、既存クレートがヒープや大きな USB スタックを前提にしやすいので、qemu-xhci と USB マウスに必要な範囲だけを小さく実装しています。カーソルは背景色で消すため、タスクバーに重なると表示が崩れます。重ね合わせ処理は第9章の範囲です。

C++ では割り込みハンドラに `__attribute__((interrupt))` を付けます。Rust の安定版には同じ属性が無いので、入口だけ短いアセンブリでレジスタを退避し、`iretq` で戻します。FIFO はヒープが無いので、容量 32 の配列で作ります。

エラーが起きたときは、ブートローダがステータスを見てメッセージを出し、そこで止まります。

## ソースの見方

- `bootloader/src/main.rs` … ブートローダの入口
- `bootloader/src/elf.rs` … カーネル ELF の読み込み
- `bootloader/src/fs.rs` … 起動ディスクからのファイル読み込み
- `kernel/src/main.rs` … カーネルの入口
- `kernel/src/graphics.rs` … カーネル側の画面描画
- `kernel/src/font.rs` … ビットマップフォントによる文字描画
- `kernel/src/console.rs` … 25×80 のコンソールと `printk!`
- `kernel/src/pci.rs` … PCI デバイスの探索と MSI の設定
- `kernel/src/xhci.rs` … xHCI と USB マウス
- `kernel/src/interrupt.rs` … IDT、割り込みの許可、EOI
- `kernel/src/queue.rs` … 固定長の FIFO
- `kernel/src/mainloop.rs` … 割り込みとメインループの受け渡し
- `kernel/src/mouse.rs` … マウスカーソル
- `kernel/src/font/` … Unscii の字形データとライセンス
- `kernel/linker.ld` … カーネルを 1MiB 付近へ配置する
- `common/src/lib.rs` … フレームバッファ情報、メモリマップ、ピクセル描画のトレイト
- `Makefile` … Cargo を呼び出す短い別名
- `docs/uefi-and-r-efi.md` … EDK II とは何か、r-efi を使う判断
- `mise.toml` … Rust の版と、ビルド・起動の mise タスク
- `scripts/` … 起動ディスクの用意と、QEMU / ファームウェアの場所探し

## 章ごとの差分

第 1 章から第 9 章まで、各章で何が変わったかを GitHub の比較ページで左右に並べて見られます。リンク先は、その章のコードだけが出るように選んだ範囲です。第 10 章以降はまだ `main` に入っていないので、ここには載せていません。

- 第 1 章: UEFI から起動して画面にメッセージを出す — [差分](https://github.com/tentaShiratori/my-os/compare/685bb2ece122b5df7f836818f22d9b4a04e46bd6...25f795ec1025361da3f2df3a8011768fb3591bbe?diff=split)（[PR #1](https://github.com/tentaShiratori/my-os/pull/1)）
- 第 2 章: メモリマップを取得してファイルへ保存する — [差分](https://github.com/tentaShiratori/my-os/compare/0facdb33445c7be540b0442f915e6d6a766fceea...088023553dc0ece72d3ae75d2b6b5c4a4ad70ab5?diff=split)（[PR #2](https://github.com/tentaShiratori/my-os/pull/2)）
- 第 3 章: ブートローダがカーネルを読み込み、フレームバッファへ描く — [差分](https://github.com/tentaShiratori/my-os/compare/a6aad4d8b0c93ce149b81f466d8faa5bd0fab4d7...0f0dcf81cd4686f6f43a2546c98872d54189c911?diff=split)（[PR #3](https://github.com/tentaShiratori/my-os/pull/3)）
- 第 4 章: ピクセル形式に応じた描画と、メモリマップを渡すローダ — [差分](https://github.com/tentaShiratori/my-os/compare/9a339d3ef57570f1e0e75dc667d92106f0d42e95...a33f52c309ea457579c84b8643c6d8c16dc4fd43?diff=split)（[PR #7](https://github.com/tentaShiratori/my-os/pull/7)）
- 第 5 章: 8×16 フォントの文字表示と 25×80 のコンソール — [差分](https://github.com/tentaShiratori/my-os/compare/8ba5d922cf14674a8ab7591be4b6a9e5494f9426...5138949791c7305c2443e4daa8f1781be9cf35f4?diff=split)（[PR #8](https://github.com/tentaShiratori/my-os/pull/8)）
- 第 6 章: PCI の探索と USB マウス入力 — [差分](https://github.com/tentaShiratori/my-os/compare/0cb74e8be072fbc6f49a7d9a1ad1be4f55e5275d...031ac5f5168d489c223f4397f16a94c15910de2e?diff=split)（[PR #10](https://github.com/tentaShiratori/my-os/pull/10)）
- 第 7 章: 割り込みと FIFO でマウスを受け取る — [差分](https://github.com/tentaShiratori/my-os/compare/919ebce00e5b4d890e8b2e6a0182bda388d21e9e...5155e9d268ca890ae38fb4502ddefce9e1d257dc?diff=split)（[PR #18](https://github.com/tentaShiratori/my-os/pull/18)）
- 第 8 章: メモリマップ、専用スタック、GDT、ページング、物理メモリ管理 — [差分](https://github.com/tentaShiratori/my-os/compare/5155e9d268ca890ae38fb4502ddefce9e1d257dc...6b1c68b3bcf25eff7ff439664c0f59f7416562b2?diff=split)（[PR #19](https://github.com/tentaShiratori/my-os/pull/19)）
- 第 9 章: ヒープ、ウィンドウの重ね合わせ、描画時間の計測 — [差分](https://github.com/tentaShiratori/my-os/compare/6b1c68b3bcf25eff7ff439664c0f59f7416562b2...3446644b084ce2699cc84dc8560f827ed15f5773?diff=split)（[PR #20](https://github.com/tentaShiratori/my-os/pull/20)）

手元で見るときは、上のリンクと同じ 2 つのコミットを指定します。`A` が比較元、`B` が比較先です。

```text
git diff A B
git diff A B --stat
git difftool -d A B
```

`git diff A B` は変更の中身、`git diff A B --stat` は変わったファイルの一覧です。Cursor で横並びに見るときは `git difftool -d A B` を使います。先に次を一度実行しておくと、Cursor が差分ツールになります。

```text
git config --global diff.tool vscode
git config --global difftool.vscode.cmd 'cursor --wait --diff "$LOCAL" "$REMOTE"'
```
