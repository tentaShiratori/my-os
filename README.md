# my-os

x86-64 の PC で、OS を介さずに UEFI からプログラムを起動する学習用リポジトリです。

いま入っているのは、第 2 章から第 30 章に相当する内容です。

- 第 2 章: UEFI アプリがメモリマップを取得し、ファイルへ保存する（履歴上の実装）
- 第 3 章: ブートローダがカーネルを読み込み、両方からフレームバッファへピクセルを描く
- 第 4 章: ピクセル形式に応じた描画の抽象化と、メモリマップをカーネルへ渡すローダ
- 第 5 章: 8×16 フォントによる文字表示と、25行×80列のコンソール
- 第 6 章: PCI の探索と、xHCI 経由の USB マウス入力
- 第 7 章: 割り込みと FIFO。ポーリングをやめ、xHCI の MSI 割り込みでマウスを受け取る
- 第 8 章: メモリマップ、専用スタック、GDT、ページング、ビットマップによる物理メモリ管理
- 第 9 章: ヒープ、ウィンドウの重ね合わせ、APIC タイマによる描画時間の計測
- 第 10 章: 枠付きウィンドウ、部分的な再描画、裏画面、マウスでのドラッグ
- 第 11 章: Local APIC タイマ、論理タイマ、UEFI から渡す ACPI の RSDP
- 第 12 章: PM タイマによる周波数測定、USB キーボード、テキストボックス
- 第 13 章: コンテキストの保存と復元、20 ミリ秒ごとのタスク切り替え
- 第 14 章: タスクの睡眠と起床、タスクごとの待ち行列、優先度
- 第 15 章: 窓の操作をメインへ集める、アクティブな窓、ターミナル窓
- 第 16 章: ターミナルへの文字入力、echo / clear / lspci、コマンド履歴
- 第 17 章: FAT32 の起動ディスク、ボリュームの読み込み、ls
- 第 18 章: クラスタの鎖をたどるファイル読み込み、cat、Rust のアプリ onlyhlt と rpn
- 第 19 章: アプリを高い仮想アドレスへ置くページング
- 第 20 章: リング3、TSS、例外の表示、システムコールによるログ
- 第 21 章: タイマの IST、文字表示と終了のシステムコール、アプリの窓
- 第 22 章: 矩形と線、再描画の省略、窓を閉じる操作、Ctrl-Q
- 第 23 章: マウスとキーの出来事、アプリ用タイマ、eye / paint / timer / cube / blocks
- 第 24 章: F2 でターミナルを増やす、タスクごとのページテーブル、noterm、アプリ例外の終了
- 第 25 章: ディレクトリのパス、アプリの `/apps` 配置、ファイル記述子での読み込み、readfile と grep
- 第 26 章: 標準入力、Ctrl-D、FAT へのファイル書き込み、cp
- 第 27 章: デマンドページング、ファイルのメモリマップ、memstat、コピーオンライト
- 第 28 章: UTF-8 の日本語表示、IPA ゴシック、`>` による標準出力のリダイレクト
- 第 29 章: 終了コード、パイプ、sort、タスクの終了待ち
- 第 30 章: アプリのパス、more、cat の標準入力、閉じるボタン、tview、gview

UEFI の型と定数には [r-efi](https://crates.io/crates/r-efi) を使います。選んだ理由と、EDK II との関係は [docs/uefi-and-r-efi.md](docs/uefi-and-r-efi.md) に書いてあります。

起動の流れは次のとおりです。

1. UEFI ファームウェアが `/EFI/BOOT/BOOTX64.EFI`（ブートローダ）を実行する
2. ブートローダが画面に文字と緑の矩形を描く
3. ブートローダが `\kernel.elf` を読み込み、メモリへ配置する
4. メモリマップを取得し、UEFI のブートサービスを終了する
5. カーネルがメモリマップを読み、専用スタック・GDT・ページテーブルを用意する
6. ヒープを用意し、背景・コンソール・マウスをレイヤとして重ねる
7. メモリマップと描画時間を表示し、割り込みでマウスを受け取ってカーソルを動かす
8. 「Hello Window」に回数を出し、左ボタンでつかんで動かせる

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

`mise install` が Rust 1.95.0 と、`x86_64-unknown-uefi` / `x86_64-unknown-none` を入れます。`mise run build` はブートローダとカーネルを作ります。`mise run image` は `esp` フォルダを用意し、その中身を FAT32 の `disk.img` に入れます。Windows には `mkfs.fat` が無いので、イメージ作りはリポジトリ内の `fatimg`（fatfs）が行います。`mise run run` は `disk.img` から QEMU を起動します。

QEMU の場所は自動で探します。Windows では PATH に無くても、`C:\Program Files\qemu\qemu-system-x86_64.exe` を見ます。見つからないときは、環境変数 `QEMU` と `OVMF_CODE` にパスを入れてください。Windows の QEMU には `edk2-x86_64-code.fd` があっても、変数ファイルの雛形 `edk2-i386-vars.fd` が無いことがあります。そのときは `mise run run` が `qemu-img create -f raw edk2-vars.fd 540672` で書き込み用の変数ファイルを作ります。

第 6 章以降の USB マウス用に `-device qemu-xhci,id=xhci -device usb-mouse,bus=xhci.0` を付けます。第 12 章以降は、同じバスに `-device usb-kbd,bus=xhci.0` も付けます。第 9 章のヒープは約 128MiB 使うので、QEMU のメモリは `-m 512M` にしています。既定の 128MiB では、カーネルやページテーブルを除くとヒープが入りません。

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
7. メモリマップを取り、`\memmap` に書いてから、ディスクの先頭 32MiB を読む
8. `ExitBootServices` を呼ぶ
9. カーネルの入口へ飛び、フレームバッファ情報、メモリマップ、ボリュームを渡す

### カーネル

1. ブートローダからフレームバッファ情報とメモリマップを受け取る
2. デスクトップとタスクバー、マウスカーソルを描く
3. PCI デバイスを探索し、位置・ベンダ ID・クラスコードを表示する
4. IDT を作り、xHCI の MSI 割り込みを設定する。MSI が無い機器では MSI-X を使う
5. 割り込みハンドラはマウスの移動量を FIFO に積み、メインループがカーソルを動かす。待ちのときは `hlt` で CPU を休ませる

`bootloader/` と `kernel/` は標準ライブラリを使いません（`no_std`）。カーネルは UEFI をもう使えないので、画面出力も自分でフレームバッファへ書きます。

RGB と BGR では、フレームバッファ上のバイトの並びが違います。`RgbPixelWriter` と `BgrPixelWriter` がそれぞれの書き方を持ち、呼び出し側はトレイトだけを見ます。C++ では仮想関数と配置 new で同じことをします。Rust ではヒープがまだ無いので、書き込み役を静的領域に置き、トレイトオブジェクトとして扱います。

文字表示には、再配布できる Unscii フォントを使います。8×16 の字形は 256 文字 × 16 バイトで、ライセンス表記は `kernel/src/font/LICENSE.unscii` にあります。日本語は IPA ゴシック（`resource/nihongo.ttf`）を使い、ライセンスは `resource/IPA_Font_License_Agreement_v1.0.txt` です。字形の輪郭は `ttf-parser` で読み、16×16 への塗りはカーネル側で行います。書式付き出力は、C の `sprintf` / `printk` の代わりに、Rust の `core::fmt` と `printk!` / `log!` マクロで行います。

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
- `kernel/src/mouse.rs` … マウスカーソルと、ウィンドウのドラッグ
- `kernel/src/window.rs` … 影バッファ付きウィンドウと、枠・タイトルの描画
- `kernel/src/layer.rs` … 重ね順と、範囲を限った再描画
- `kernel/src/font/` … Unscii の字形データとライセンス
- `kernel/linker.ld` … カーネルを 1MiB 付近へ配置する
- `common/src/lib.rs` … フレームバッファ情報、メモリマップ、ピクセル描画のトレイト
- `Makefile` … Cargo を呼び出す短い別名
- `docs/uefi-and-r-efi.md` … EDK II とは何か、r-efi を使う判断
- `mise.toml` … Rust の版と、ビルド・起動の mise タスク
- `scripts/` … 起動ディスクの用意と、QEMU / ファームウェアの場所探し

## 章ごとの差分

第 1 章から第 30 章まで、各章で何が変わったかを GitHub の比較ページで左右に並べて見られます。リンク先は、その章のコードだけが出るように選んだ範囲です。各章のマージにはタグ `ch01` から `ch30` を付けています。`git diff ch10 ch11` で章の差分を見たり、`git checkout ch10` でその章の状態を出したりできます。第 10 章の比較リンクだけは、直前に入ったドキュメント用の変更を外すため、タグではなくコミットを指定しています。

- 第 1 章: UEFI から起動して画面にメッセージを出す — [差分](https://github.com/tentaShiratori/my-os/compare/685bb2ece122b5df7f836818f22d9b4a04e46bd6...25f795ec1025361da3f2df3a8011768fb3591bbe?diff=split)（[PR #1](https://github.com/tentaShiratori/my-os/pull/1)）
- 第 2 章: メモリマップを取得してファイルへ保存する — [差分](https://github.com/tentaShiratori/my-os/compare/0facdb33445c7be540b0442f915e6d6a766fceea...088023553dc0ece72d3ae75d2b6b5c4a4ad70ab5?diff=split)（[PR #2](https://github.com/tentaShiratori/my-os/pull/2)）
- 第 3 章: ブートローダがカーネルを読み込み、フレームバッファへ描く — [差分](https://github.com/tentaShiratori/my-os/compare/a6aad4d8b0c93ce149b81f466d8faa5bd0fab4d7...0f0dcf81cd4686f6f43a2546c98872d54189c911?diff=split)（[PR #3](https://github.com/tentaShiratori/my-os/pull/3)）
- 第 4 章: ピクセル形式に応じた描画と、メモリマップを渡すローダ — [差分](https://github.com/tentaShiratori/my-os/compare/9a339d3ef57570f1e0e75dc667d92106f0d42e95...a33f52c309ea457579c84b8643c6d8c16dc4fd43?diff=split)（[PR #7](https://github.com/tentaShiratori/my-os/pull/7)）
- 第 5 章: 8×16 フォントの文字表示と 25×80 のコンソール — [差分](https://github.com/tentaShiratori/my-os/compare/8ba5d922cf14674a8ab7591be4b6a9e5494f9426...5138949791c7305c2443e4daa8f1781be9cf35f4?diff=split)（[PR #8](https://github.com/tentaShiratori/my-os/pull/8)）
- 第 6 章: PCI の探索と USB マウス入力 — [差分](https://github.com/tentaShiratori/my-os/compare/0cb74e8be072fbc6f49a7d9a1ad1be4f55e5275d...031ac5f5168d489c223f4397f16a94c15910de2e?diff=split)（[PR #10](https://github.com/tentaShiratori/my-os/pull/10)）
- 第 7 章: 割り込みと FIFO でマウスを受け取る — [差分](https://github.com/tentaShiratori/my-os/compare/919ebce00e5b4d890e8b2e6a0182bda388d21e9e...5155e9d268ca890ae38fb4502ddefce9e1d257dc?diff=split)（[PR #18](https://github.com/tentaShiratori/my-os/pull/18)）
- 第 8 章: メモリマップ、専用スタック、GDT、ページング、物理メモリ管理 — [差分](https://github.com/tentaShiratori/my-os/compare/5155e9d268ca890ae38fb4502ddefce9e1d257dc...6b1c68b3bcf25eff7ff439664c0f59f7416562b2?diff=split)（[PR #19](https://github.com/tentaShiratori/my-os/pull/19)）
- 第 9 章: ヒープ、ウィンドウの重ね合わせ、描画時間の計測 — [差分](https://github.com/tentaShiratori/my-os/compare/6b1c68b3bcf25eff7ff439664c0f59f7416562b2...3446644b084ce2699cc84dc8560f827ed15f5773?diff=split)（[PR #20](https://github.com/tentaShiratori/my-os/pull/20)）
- 第 10 章: 枠付きウィンドウ、部分的な再描画、裏画面、マウスでのドラッグ — [差分](https://github.com/tentaShiratori/my-os/compare/0dcb39456d765044a1b257774663ad09f0fdee47...ac4c864f78350c729fd871bfe8c9c24fd16b5513?diff=split)（[PR #21](https://github.com/tentaShiratori/my-os/pull/21)）
- 第 11 章: Local APIC タイマ、論理タイマ、UEFI から渡す ACPI の RSDP — [差分](https://github.com/tentaShiratori/my-os/compare/ch10...ch11?diff=split)（[PR #22](https://github.com/tentaShiratori/my-os/pull/22)）
- 第 12 章: PM タイマによる周波数測定、USB キーボード、テキストボックス — [差分](https://github.com/tentaShiratori/my-os/compare/ch11...ch12?diff=split)（[PR #24](https://github.com/tentaShiratori/my-os/pull/24)）
- 第 13 章: コンテキストの保存と復元、20 ミリ秒ごとのタスク切り替え — [差分](https://github.com/tentaShiratori/my-os/compare/ch12...ch13?diff=split)（[PR #25](https://github.com/tentaShiratori/my-os/pull/25)）
- 第 14 章: タスクの睡眠と起床、タスクごとの待ち行列、優先度 — [差分](https://github.com/tentaShiratori/my-os/compare/ch13...ch14?diff=split)（[PR #26](https://github.com/tentaShiratori/my-os/pull/26)）
- 第 15 章: 窓の操作をメインへ集める、アクティブな窓、ターミナル窓 — [差分](https://github.com/tentaShiratori/my-os/compare/ch14...ch15?diff=split)（[PR #27](https://github.com/tentaShiratori/my-os/pull/27)）
- 第 16 章: ターミナルへの文字入力、echo / clear / lspci、コマンド履歴 — [差分](https://github.com/tentaShiratori/my-os/compare/ch15...ch16?diff=split)（[PR #28](https://github.com/tentaShiratori/my-os/pull/28)）
- 第 17 章: FAT32 の起動ディスク、ボリュームの読み込み、ls — [差分](https://github.com/tentaShiratori/my-os/compare/ch16...ch17?diff=split)（[PR #29](https://github.com/tentaShiratori/my-os/pull/29)）
- 第 18 章: クラスタの鎖をたどるファイル読み込み、cat、Rust のアプリ onlyhlt と rpn — [差分](https://github.com/tentaShiratori/my-os/compare/ch17...ch18?diff=split)（[PR #30](https://github.com/tentaShiratori/my-os/pull/30)）
- 第 19 章: アプリを高い仮想アドレスへ置くページング — [差分](https://github.com/tentaShiratori/my-os/compare/ch18...ch19?diff=split)（[PR #31](https://github.com/tentaShiratori/my-os/pull/31)）
- 第 20 章: リング3、TSS、例外の表示、システムコールによるログ — [差分](https://github.com/tentaShiratori/my-os/compare/ch19...ch20?diff=split)（[PR #32](https://github.com/tentaShiratori/my-os/pull/32)）
- 第 21 章: タイマの IST、文字表示と終了のシステムコール、アプリの窓 — [差分](https://github.com/tentaShiratori/my-os/compare/ch20...ch21?diff=split)（[PR #33](https://github.com/tentaShiratori/my-os/pull/33)）
- 第 22 章: 矩形と線、再描画の省略、窓を閉じる操作、Ctrl-Q — [差分](https://github.com/tentaShiratori/my-os/compare/ch21...ch22?diff=split)（[PR #35](https://github.com/tentaShiratori/my-os/pull/35)）
- 第 23 章: マウスとキーの出来事、アプリ用タイマ、eye / paint / timer / cube / blocks — [差分](https://github.com/tentaShiratori/my-os/compare/ch22...ch23?diff=split)（[PR #36](https://github.com/tentaShiratori/my-os/pull/36)）
- 第 24 章: F2 でターミナルを増やす、タスクごとのページテーブル、noterm、アプリ例外の終了 — [差分](https://github.com/tentaShiratori/my-os/compare/ch23...ch24?diff=split)（[PR #37](https://github.com/tentaShiratori/my-os/pull/37)）
- 第 25 章: ディレクトリのパス、アプリの `/apps` 配置、ファイル記述子での読み込み、readfile と grep — [差分](https://github.com/tentaShiratori/my-os/compare/ch24...ch25?diff=split)（[PR #38](https://github.com/tentaShiratori/my-os/pull/38)）
- 第 26 章: 標準入力、Ctrl-D、FAT へのファイル書き込み、cp — [差分](https://github.com/tentaShiratori/my-os/compare/ch25...ch26?diff=split)（[PR #39](https://github.com/tentaShiratori/my-os/pull/39)）
- 第 27 章: デマンドページング、ファイルのメモリマップ、memstat、コピーオンライト — [差分](https://github.com/tentaShiratori/my-os/compare/ch26...ch27?diff=split)（[PR #40](https://github.com/tentaShiratori/my-os/pull/40)）
- 第 28 章: UTF-8 の日本語表示、IPA ゴシック、`>` による標準出力のリダイレクト — [差分](https://github.com/tentaShiratori/my-os/compare/ch27...ch28?diff=split)（[PR #41](https://github.com/tentaShiratori/my-os/pull/41)）
- 第 29 章: 終了コード、パイプ、sort、タスクの終了待ち — [差分](https://github.com/tentaShiratori/my-os/compare/ch28...ch29?diff=split)（[PR #42](https://github.com/tentaShiratori/my-os/pull/42)）
- 第 30 章: アプリのパス、more、cat の標準入力、閉じるボタン、tview、gview — [差分](https://github.com/tentaShiratori/my-os/compare/ch29...ch30?diff=split)（[PR #43](https://github.com/tentaShiratori/my-os/pull/43)）

手元で見るときは、上のリンクと同じ 2 点を指定します。`A` が比較元、`B` が比較先です。第 11 章以降は `ch10` のようなタグ名でも指定できます。

```text
git diff A B
git diff A B --stat
git difftool -d A B
```

`git diff A B` は変更の中身、`git diff A B --stat` は変わったファイルの一覧です。たとえば第 11 章なら `git diff ch10 ch11` です。Cursor で横並びに見るときは `git difftool -d A B` を使います。先に次を一度実行しておくと、Cursor が差分ツールになります。

```text
git config --global diff.tool vscode
git config --global difftool.vscode.cmd 'cursor --wait --diff "$LOCAL" "$REMOTE"'
```
