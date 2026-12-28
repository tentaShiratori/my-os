# my-os

x86-64 の PC で、OS を介さずに UEFI からプログラムを起動し、画面に短いメッセージを表示します。

実行ファイルの名前は `BOOTX64.EFI` です。FAT 形式のディスクの `/EFI/BOOT` に置くと、UEFI ファームウェアがそれを見つけて起動します。

このリポジトリは学習用です。いま入っているのは、起動して文字を出すところまでです。

## 必要なもの（Windows）

- [Rust](https://rustup.rs/)（MSVC ツールチェーン）
- [QEMU for Windows](https://www.qemu.org/download/#windows)
- UEFI ファームウェア（OVMF / EDK2）。QEMU の Windows インストーラに `edk2-x86_64-code.fd` が同梱されていることが多いです

Visual Studio の C++ ビルドツールも入れておくと、Rust の MSVC ツールチェーンが使いやすくなります。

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

QEMU は、フォルダを FAT ディスクとして見せる機能があります。追加のディスク作成ツールは不要です。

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
```

ウィンドウを閉じると QEMU が終了します。

ファームウェアファイルが見つからない場合は、QEMU の `share` フォルダを確認してください。名前が `OVMF.fd` や `OVMF_CODE.fd` になっていることもあります。

FAT のディスクイメージを自分で作る場合も、配置は同じです。イメージの `/EFI/BOOT/BOOTX64.EFI` に実行ファイルを置き、`-drive format=raw,file=disk.img` のように指定します。

## プログラムがしていること

1. UEFI が `efi_main` を呼ぶ
2. 引数のシステムテーブルから、画面出力用の `ConOut` を取り出す
3. `OutputString` で UTF-16 のメッセージを表示する
4. 文字が消えないように、その場で停止する

`src/main.rs` は標準ライブラリを使いません（`no_std`）。OS がまだ無いので、Rust の `println!` は使えず、UEFI が用意した画面出力を直接呼びます。

## ソースの見方

- `src/main.rs` … 起動処理本体
- `Cargo.toml` … 実行ファイル名を `BOOTX64` にしている
- `.cargo/config.toml` … 常に `x86_64-unknown-uefi` 向けにビルドする
