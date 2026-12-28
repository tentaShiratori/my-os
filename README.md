# my-os

x86-64 の PC で、OS を介さずに UEFI からプログラムを起動する学習用リポジトリです。

いま入っているのは、第 2 章相当の内容です。

- UEFI アプリとして起動し、画面にメッセージを出す
- UEFI からメモリマップを取得し、起動ディスク上の `\memmap` に保存する

UEFI の型と定数には [r-efi](https://crates.io/crates/r-efi) を使います。選んだ理由と、EDK II との関係は [docs/uefi-and-r-efi.md](docs/uefi-and-r-efi.md) に書いてあります。

実行ファイルの名前は `BOOTX64.EFI` です。FAT 形式のディスクの `/EFI/BOOT` に置くと、UEFI ファームウェアがそれを見つけて起動します。

## 必要なもの（Windows）

- [Rust](https://rustup.rs/)（MSVC ツールチェーン）
- [QEMU for Windows](https://www.qemu.org/download/#windows)
- UEFI ファームウェア（OVMF / EDK2）。QEMU の Windows インストーラに `edk2-x86_64-code.fd` が同梱されていることが多いです

Visual Studio の C++ ビルドツールも入れておくと、Rust の MSVC ツールチェーンが使いやすくなります。

EDK II 本体を Windows に入れる必要はありません。アプリのビルドは Rust だけで足ります。QEMU で使うファームウェアが EDK II ベース、という意味です。

## ビルド

PowerShell で、このリポジトリのフォルダに移動してから実行します。

```powershell
rustup target add x86_64-unknown-uefi
cargo build --release
```

成功すると、次のファイルができます。

```text
target\x86_64-unknown-uefi\release\BOOTX64.efi
```

UEFI の慣習に合わせて、ディスク上では `BOOTX64.EFI` という名前で置きます。

## 起動ディスクの用意

QEMU は、フォルダを FAT ディスクとして見せる機能があります。追加のディスク作成ツールは不要です。メモリマップのファイルをホスト側へ書き戻すため、`fat:rw:` を使います。

```powershell
New-Item -ItemType Directory -Force -Path esp\EFI\BOOT | Out-Null
Copy-Item target\x86_64-unknown-uefi\release\BOOTX64.efi esp\EFI\BOOT\BOOTX64.EFI
```

これで `esp` フォルダの中身が、次の配置になります。

```text
esp\
  EFI\
    BOOT\
      BOOTX64.EFI
```

起動に成功すると、同じ `esp` フォルダに `memmap` ができます。

## QEMU で実行

QEMU と EDK2 ファームウェアの場所は、インストール先に合わせて変えてください。よくある場所の例です。

UEFI は、読み取り専用のファームウェア本体と、書き込み可能な変数ファイルの組で動きます。変数ファイルは毎回コピーして使います。

```powershell
$qemu = "C:\Program Files\qemu\qemu-system-x86_64.exe"
$ovmfCode = "C:\Program Files\qemu\share\edk2-x86_64-code.fd"
Copy-Item "C:\Program Files\qemu\share\edk2-i386-vars.fd" .\edk2-vars.fd -Force

& $qemu `
  -machine q35 `
  -drive if=pflash,format=raw,readonly=on,file="$ovmfCode" `
  -drive if=pflash,format=raw,file=edk2-vars.fd `
  -drive format=raw,file=fat:rw:esp `
  -net none
```

起動すると、QEMU の画面に次のような文字が出ます。

```text
Hello, my-os!
Getting memory map...
Saved memory map to \memmap (... entries).
Halting.
```

ウィンドウを閉じると QEMU が終了します。そのあと、リポジトリの `esp\memmap` をメモ帳などで開けます。1 行がメモリのひとまとまりで、種類・開始アドレス・ページ数などが並びます。

ファームウェアファイルが見つからない場合は、QEMU の `share` フォルダを確認してください。名前が `OVMF.fd` や `OVMF_CODE.fd` になっていることもあります。

FAT のディスクイメージを自分で作る場合も、配置は同じです。イメージの `/EFI/BOOT/BOOTX64.EFI` に実行ファイルを置き、`-drive format=raw,file=disk.img` のように指定します。書き戻しができるイメージ形式にしてください。

## プログラムがしていること

1. UEFI が `efi_main` を呼ぶ
2. 引数のシステムテーブルから、画面出力用の `ConOut` を取り出す
3. `OutputString` でメッセージを表示する
4. ブートサービスの `GetMemoryMap` で、いまのメモリの使われ方を取得する
5. 起動に使ったディスクを開き、`\memmap` へ文字として書き出す
6. 結果が消えないように、その場で停止する

`src/` 以下は標準ライブラリを使いません（`no_std`）。OS がまだ無いので、Rust の `println!` は使えず、UEFI が用意した画面出力とファイル操作を直接呼びます。

第 1 章では、必要な構造体だけを自分で定義していました。第 2 章からは、UEFI 仕様の定義を持つ r-efi を使います。

## ソースの見方

- `src/main.rs` … 起動処理の入口
- `src/console.rs` … 画面への文字出力
- `src/memory_map.rs` … メモリマップの取得とファイル保存
- `Cargo.toml` … 実行ファイル名を `BOOTX64` にし、r-efi を依存にしている
- `.cargo/config.toml` … 常に `x86_64-unknown-uefi` 向けにビルドする
- `docs/uefi-and-r-efi.md` … EDK II とは何か、r-efi を使う判断
