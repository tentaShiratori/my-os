# UEFI メモリマップ

この文書は、UEFI のメモリマップが何を表すかと、my-os のブートローダがそれを取得してカーネルへ渡す手順を説明する学習用のメモです。

いまの `main` に入っているのは、第 5 章相当の内容です。ブートローダは [`bootloader/src/main.rs`](../bootloader/src/main.rs) でメモリマップを取り、[`common/src/lib.rs`](../common/src/lib.rs) の `MemoryMap` としてカーネルへ渡します。第 5 章のカーネルは、受け取った `bytes` と `descriptor_size` をコンソールへ出します。第 6 章の実装は、未マージのブランチ `cursor/chapter6-mouse-pci-ef4c` にあります。

メモリマップは、物理メモリのどのアドレス範囲が空いていて、どの範囲が何に使われているかを示す一覧です。カーネルはこれを見て、自由に使えるメモリを判断します。`ExitBootServices` の後は UEFI から取得できなくなるため、ブートローダが事前に取得してカーネルに渡します。

## 1件分のデータ

メモリマップは「メモリディスクリプタ」という構造体の配列で、1件が連続したメモリ領域を表します。

- `Type`: その領域の種類
- `PhysicalStart`: 領域の開始アドレス
- `VirtualStart`: 仮想アドレス。通常、取得した時点では 0
- `NumberOfPages`: 領域の大きさ。UEFI では 1 ページが 4096 バイト
- `Attribute`: キャッシュの方式など、その領域の属性

たとえば開始アドレスが `0x200000` でページ数が 2 なら、`0x200000` から 8192 バイトの領域です。

種類ごとの意味は、次のとおりです。

- `EfiConventionalMemory`: カーネルが自由に使えるメモリです。
- `EfiLoaderCode`、`EfiLoaderData`: ブートローダーやカーネルが使っているメモリです。
- `EfiBootServicesCode`、`EfiBootServicesData`: UEFI が起動中に使っていたメモリで、`ExitBootServices` の後ならカーネルが再利用できます。
- `EfiRuntimeServicesCode`、`EfiRuntimeServicesData`、`EfiReservedMemoryType`: 勝手に使ってはいけない領域です。
- `EfiMemoryMappedIO`: デバイスを操作するためのアドレス範囲です。

## my-osでの取得と受け渡し

取得と受け渡しは、次の順で進みます。

1. [`bootloader/src/main.rs`](../bootloader/src/main.rs) の `obtain_memory_map` が、保存先を指定せずに `GetMemoryMap` を呼んで、必要なバッファのサイズを調べます。最初の呼び出しでは、バッファへのポインタに `ptr::null_mut()` を渡します。サイズが足りないので、UEFI は `BUFFER_TOO_SMALL` を返し、必要なバイト数を `map_size` に書き込みます。
2. メモリを確保するとメモリマップ自体が増えることがあるので、ディスクリプタ 8 件分の余裕を足して `AllocatePool` で確保し、もう一度 `GetMemoryMap` を呼びます。余裕は `descriptor_size.saturating_mul(8)` です。確保した種類は `LOADER_DATA` です。
3. `exit_boot_services` がメモリマップを取り直して、`ExitBootServices` を呼びます。`GetMemoryMap` はマップの状態を表す `map_key` も返していて、取得後にマップが変わると `ExitBootServices` が失敗するため、その場合は最大 8 回までやり直します。
4. 保存用のバッファは解放せずに残して、[`common/src/lib.rs`](../common/src/lib.rs) の `MemoryMap` を第 2 引数としてカーネルに渡します。第 1 引数はフレームバッファの設定です。

カーネルへ渡す構造体は、次の形です。

```rust
pub struct MemoryMap {
    pub buffer: *const u8,      // ディスクリプタの配列の先頭
    pub bytes: usize,           // サイズ（バイト数）
    pub descriptor_size: usize, // 次のディスクリプタまでのバイト数
}
```

`buffer` は、`AllocatePool` で確保した配列の先頭です。`descriptor_size` は、`GetMemoryMap` が返した、次のディスクリプタまでのバイト数です。`bytes` の意味は、このあとの「今のコードで直すべき点」で見ます。

`obtain_memory_map` の 2 回目の `GetMemoryMap` は、実際に書き込んだサイズを `current_size` に返します。いまのコードは、この値を `let _ = current_size;` で捨てています。`exit_boot_services` でも、取り直しのたびに `current_size` が更新されますが、成功したあとに `MemoryMap` へ書き戻してはいません。

## Rustで読むときの注意

次のディスクリプタへ進むときは、`size_of::<MemoryDescriptor>()` ではなく、UEFI が返した `descriptor_size` だけ進みます。将来の拡張に備えて、UEFI の実装が構造体より大きい間隔を使えるようになっているためです。

`buffer` は `*const u8` なので、`buffer.add(i * descriptor_size)` と書けばバイト単位で位置を計算できます。`i` 件目の先頭を得たあと、その位置を `MemoryDescriptor` として読みます。

## 今のコードで直すべき点

現在の `MemoryMap.bytes` には、実際に書き込まれたメモリマップのサイズではなく、余裕分を含めたバッファの確保サイズが入っています。`obtain_memory_map` は、`bytes: map_size` として、8 件分の余裕を足したあとの値を渡しています。

いまの `main` のカーネルは、[`kernel/src/main.rs`](../kernel/src/main.rs) で `memory map: bytes={} descriptor_size={}` と表示します。この `bytes=` も、確保サイズです。

このまま `bytes / descriptor_size` 件を読むと、末尾の無効なデータまで読んでしまいます。確保サイズは実際の書き込みサイズより大きいので、割り算の件数も多くなります。カーネルで一覧を使う前に、`ExitBootServices` が成功したときの実際のサイズ（`current_size`）を保存するように直す必要があります。

第 8 章の実装では、`ExitBootServices` が成功したときの `current_size` を `MemoryMap.bytes` に書き戻します。カーネルはそのサイズだけをコピーして読みます。

`main` と第 6 章・第 7 章のカーネルは、まだメモリマップを割り当てには使っていません。この文書の前半が「今のコード」と書いているのは、その修正前の `main` のことです。
