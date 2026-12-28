# pci.rs と xhci.rs の読み方

この文書は、第 6 章の [`kernel/src/pci.rs`](https://github.com/tentaShiratori/my-os/blob/031ac5f5168d489c223f4397f16a94c15910de2e/kernel/src/pci.rs) と [`kernel/src/xhci.rs`](https://github.com/tentaShiratori/my-os/blob/031ac5f5168d489c223f4397f16a94c15910de2e/kernel/src/xhci.rs) を、初めて読む人が上から順に追えるように説明する学習用のメモです。

いまの `main` には、第 6 章の PCI 探索と USB マウスの実装はまだ入っていません。対象のコードは、未マージの [PR #10](https://github.com/tentaShiratori/my-os/pull/10)（ブランチ `cursor/chapter6-mouse-pci-ef4c`）にあります。この文書のリンクは、その時点のコミット [`031ac5f`](https://github.com/tentaShiratori/my-os/commit/031ac5f5168d489c223f4397f16a94c15910de2e) に固定しています。ドライバーの役割分担だけを先に見たい場合は、[PR #16](https://github.com/tentaShiratori/my-os/pull/16) の PCI と USB のドライバー説明を参照してください。

この 2 ファイルがやっていることは、大きく次の 2 つです。

- `pci.rs` は、マザーボード上の PCI 機器を探し、USB の窓口である xHCI を見つける
- `xhci.rs` は、その xHCI を初期化し、USB マウスから移動量を受け取る

第 6 章では、カーネルがイベントを繰り返し見に行く **ポーリング** で動かします。

## 全体像

起動後のカーネルは、[`kernel/src/main.rs`](https://github.com/tentaShiratori/my-os/blob/031ac5f5168d489c223f4397f16a94c15910de2e/kernel/src/main.rs) の `kernel_main` から始まります。デスクトップを描いたあと、PCI を探索し、xHCI を初期化し、マウスの移動に合わせてカーソルを動かします。

```mermaid
flowchart TD
  A["kernel_main"] --> B["デスクトップを描く"]
  B --> C["pci::scan_all<br/>PCI 機器を探す"]
  C --> D["PCI 一覧を画面に出す"]
  D --> E["カーソルを描く"]
  E --> F["pci::find_xhci<br/>クラスコード 0x0c0330 を探す"]
  F --> G["xhci::init_from_pci<br/>コントローラとマウスを初期化"]
  G --> H["ループで poll_mouse"]
  H --> I["移動量があれば cursor.move_by"]
  I --> H
```

流れを文章で追うと、次のようになります。

1. `graphics::draw_desktop` が青いデスクトップとタスクバーを描く
2. `pci::scan_all` が PCI につながっている機器を探し、`draw_pci_list` が一覧を出す
3. `MouseCursor` を `(200, 160)` に置き、最初のカーソルを描く
4. `pci::find_xhci` が見つけた機器を `xhci::init_from_pci` に渡す
5. 初期化に成功すると、画面左上に `xHCI mouse ready. Move the mouse.` が出る
6. 以降は無限ループで `poll_mouse` を呼び、移動があれば `cursor.move_by` でカーソルを動かす

USB マウスは、PCI 上の xHCI コントローラの先にぶら下がっています。カーネルはマウスのケーブルを直接触れないので、まず PCI で xHCI を見つけ、そのレジスタとメモリ上のリングを通してマウスとやり取りします。

## pci.rs を実行順に読む

`pci.rs` の入口は `scan_all` です。見つかった機器は静的配列に溜め、あとから `devices`、`find_xhci`、`read_bar0` で使います。

### なぜ PCI を探すのか

USB マウスを動かす前に、PC 側の USB 窓口である **xHCI**（eXtensible Host Controller Interface）を見つける必要があります。xHCI 自体は、多くの PC で **PCI**（Peripheral Component Interconnect。機器をつなぐ共通のバス）上の機器として現れます。PCI を探索しないと、xHCI のレジスタ番地も分かりません。

対応する関数は `scan_all` です。`kernel_main` は、デスクトップを描いた直後にこれを呼びます。

```rust
pci::scan_all();
draw_pci_list();
```

### バス、デバイス、ファンクション

PCI の機器は、次の 3 つの番号で位置を表します。

- **バス**: 機器がつながっている系統の番号。根元はバス 0
- **デバイス**: そのバス上の差し込み位置。0 から 31 まで
- **ファンクション**: 1 つのデバイスの中の機能番号。0 から 7 まで

1 つの差し込み位置に、複数の機能が入っていることがあります。これを **マルチファンクションデバイス** と呼びます。`scan_bus` はバス上のデバイス 0〜31 を順に見ます。`scan_device` は、まずファンクション 0 を調べ、マルチファンクションならファンクション 1〜7 も見ます。

```rust
fn scan_bus(bus: u8) {
    let mut device = 0u8;
    while device < 32 {
        scan_device(bus, device);
        device += 1;
    }
}
```

見つかった機器は `PciDevice` にまとめます。中身は、位置（`bus` / `device` / `function`）、メーカーを表す `vendor_id`、種類を表す `class_code` です。

### 設定空間と I/O ポート 0xCF8 / 0xCFC

各 PCI 機器は、自分の情報を **設定空間**（コンフィギュレーション空間）という小さな表に持っています。ベンダ ID、クラスコード、後述の BAR などがここにあります。

この表は、普通のメモリ番地としては読めません。x86 では、決まった **I/O ポート** を使います。I/O ポートは、メモリとは別の番号付き窓口です。

- `0x0cf8`（`CONFIG_ADDRESS`）: 「どの機器の、どの位置を読むか」を書く
- `0x0cfc`（`CONFIG_DATA`）: その位置の 4 バイトを読み書きする

`read_config` は、先にアドレスを `0xCF8` へ書き、続けて `0xCFC` から値を読みます。`write_config` は、同じアドレス指定のあと `0xCFC` へ値を書きます。

```rust
pub fn read_config(bus: u8, device: u8, function: u8, offset: u8) -> u32 {
    let address = 0x8000_0000u32
        | ((bus as u32) << 16)
        | ((device as u32) << 11)
        | ((function as u32) << 8)
        | ((offset as u32) & 0xfc);
    unsafe {
        outl(CONFIG_ADDRESS, address);
        inl(CONFIG_DATA)
    }
}
```

### ビット演算でアドレスを組み立てる

`0xCF8` に書く 32 ビット値は、次の意味を持ちます。

| ビット | 内容 |
| --- | --- |
| 31 | 設定空間へのアクセスを有効にする。`0x8000_0000` を立てる |
| 23〜16 | バス番号。`bus << 16` |
| 15〜11 | デバイス番号。`device << 11` |
| 10〜8 | ファンクション番号。`function << 8` |
| 7〜0 | 設定空間内の位置。4 バイト単位なので `offset & 0xfc` |

たとえばバス 0、デバイス 2、ファンクション 0、オフセット `0x08` なら、アドレスは `0x8000_1008` になります。計算は `0x80000000 | (0 << 16) | (2 << 11) | (0 << 8) | 0x08` です。

値を取り出すときもビット演算を使います。設定空間は 4 バイト単位で返るので、欲しいフィールドだけをシフトとマスクで切り出します。

- ベンダ ID: オフセット `0x00` の下位 16 ビット。`read_vendor` が `read_config(...) & 0xffff` で取る
- ヘッダタイプ: オフセット `0x0c` のビット 16〜23。`read_header_type` が `(read_config(...) >> 16) & 0xff` で取る
- クラスコード: オフセット `0x08` を読んで 8 ビット右シフト。下位 8 ビットのリビジョン ID を捨て、上位 24 ビットを `class_code` にする

機器が無い位置を読むと、ベンダ ID は `0xffff` になります。`scan_device` と `scan_function` は、この値を見てその位置を飛ばします。

### クラスコードで種類を見分ける

**クラスコード** は、その機器が何をする装置かを表す 24 ビット値です。上位から、クラス、サブクラス、プログラミングインターフェースが並びます。

`scan_function` は、見つけた機器を配列へ入れたあと、クラスとサブクラスを取り出します。

```rust
let class = ((class_code >> 16) & 0xff) as u8;
let subclass = ((class_code >> 8) & 0xff) as u8;
```

xHCI のクラスコードは `0x0c0330` です。内訳は、クラス `0x0c`（シリアルバス）、サブクラス `0x03`（USB）、プログラミングインターフェース `0x30`（xHCI）です。`is_xhci` は、この値との一致だけを見ます。

```rust
pub fn is_xhci(device: &PciDevice) -> bool {
    device.class_code == 0x0c0330
}
```

### PCI ブリッジの先へ降りる

クラス `0x06`、サブクラス `0x04` は **PCI-PCI ブリッジ** です。ブリッジは、手前のバスと奥のバスをつなぐ機器です。奥のバス番号は、設定空間オフセット `0x18` のビット 8〜15 に入っています。これを **セカンダリバス** と呼びます。

`scan_function` は、ブリッジを見つけると `scan_bus(secondary)` を呼び、奥のバスも同じ手順で探します。セカンダリバスが 0、または今のバスと同じときは、無限に降りないように探索しません。

```rust
if class == 0x06 && subclass == 0x04 {
    let buses = read_config(bus, device, function, 0x18);
    let secondary = ((buses >> 8) & 0xff) as u8;
    if secondary != 0 && secondary != bus {
        scan_bus(secondary);
    }
}
```

探索結果は `DEVICES` に最大 `MAX_DEVICES`（32）件まで入ります。それ以上見つかっても、配列がいっぱいなら追加しません。

### xHCI を選び、BAR から操作番地を取る

一覧を出したあと、`kernel_main` は `pci::find_xhci` を呼びます。この関数は、見つかった機器を順に見て、クラスコードが xHCI のものを探します。Intel 製（`vendor_id == 0x8086`）があればそれを優先し、無ければ最初に見つけた xHCI を返します。

xHCI を操作するには、その機器のレジスタが載っているメモリ番地が必要です。その番地は **BAR**（Base Address Register）に入っています。BAR0 は設定空間オフセット `0x10` です。

`read_bar0` は、次の手順で番地を組み立てます。

1. BAR0 を読む
2. 下位 4 ビットは種類を表す旗なので、`bar0 & !0x0f` で落とす
3. ビット 2〜1 が `0b10`（`bar0 & 0x06 == 0x04`）なら 64 ビット BAR なので、次の BAR1（オフセット `0x14`）を上位 32 ビットとして足す

```rust
pub fn read_bar0(device: &PciDevice) -> u64 {
    let bar0 = read_config(device.bus, device.device, device.function, 0x10);
    let mut addr = (bar0 & !0x0f) as u64;
    if bar0 & 0x06 == 0x04 {
        let bar1 = read_config(device.bus, device.device, device.function, 0x14);
        addr |= (bar1 as u64) << 32;
    }
    addr
}
```

この番地から先が、xHCI のレジスタ領域です。CPU から見ると普通のメモリ読み書きに見えますが、実際には機器のレジスタです。この方式を **MMIO**（Memory-Mapped I/O）と呼びます。

### バスマスタを有効にする

xHCI は、CPU に頼らず自分でメモリを読み書きします。この動きを **DMA**（Direct Memory Access）と呼びます。リングやマウスの受信バッファは、カーネルのメモリ上にあり、コントローラが DMA で読み書きします。

DMA を許すには、PCI のコマンドレジスタ（オフセット `0x04`）で、メモリアクセスとバスマスタを有効にする必要があります。`enable_bus_master` は、今の値に `0x0006` を足して書き戻します。`0x0006` は、ビット 1（Memory Space）とビット 2（Bus Master）です。

```rust
pub fn enable_bus_master(device: &PciDevice) {
    let mut command = read_config(device.bus, device.device, device.function, 0x04);
    command |= 0x0006; // Memory Space | Bus Master
    write_config(device.bus, device.device, device.function, 0x04, command);
}
```

Intel 製の xHCI では、USB ポートが古い EHCI 側に残っていることがあります。`switch_intel_ehci_to_xhci` は、ベンダが Intel のときだけ、オフセット `0xd0` のポート情報を読み、`0xd8` と `0xd0` へ書き戻して xHCI 側へ切り替えます。

### pci.rs で使う Rust の書き方

PCI の I/O ポート操作は、普通の Rust のメモリ読み書きでは書けません。`outl` と `inl` は、`asm!` で x86 の `out` / `in` 命令を直接出します。

```rust
unsafe fn outl(port: u16, value: u32) {
    asm!("out dx, eax", in("dx") port, in("eax") value, options(nomem, nostack, preserves_flags));
}
```

`in("dx")` などは、値をどのレジスタへ入れるかの指定です。`options(nomem, nostack, preserves_flags)` は、この命令がメモリやスタックやフラグを壊さない、とコンパイラへ伝える印です。I/O ポートへのアクセスはコンパイラから見えない副作用なので、`unsafe` が必要です。

探索結果はヒープが無いので、`static mut DEVICES` と `static mut DEVICE_COUNT` に置きます。`devices` は、件数分のスライスを返します。書き換え可能な静的変数へのアクセスは、同時に触る危険があるので `unsafe` です。このカーネルは、まだ 1 本の流れで動いている前提です。

## xhci.rs を実行順に読む

`xhci.rs` の入口は `init_from_pci` です。PCI で見つけた機器を受け取り、コントローラを初期化し、つながっている USB マウスを使える状態にします。そのあと `poll_mouse` が、移動量を返します。

ファイル先頭のコメントどおり、この実装は qemu-xhci と USB マウスに必要な範囲だけを持っています。割り込みは使わず、イベントリングをポーリングします。

### なぜ MMIO と DMA が必要なのか

BAR0 から得た番地は、xHCI のレジスタの入口です。カーネルは、この番地へ値を書いてコントローラへ指示し、値を読んで状態を確認します。これが MMIO です。

一方、送受信するデータ本体や、「次に何をするか」の指示書は、コントローラ内部には置ききれません。カーネルがメモリ上に用意し、コントローラが DMA で読み書きします。指示書の 1 件を **TRB**（Transfer Request Block）と呼びます。TRB を輪のように並べたものを **リング** と呼びます。

`init_from_pci` は、最初にバスマスタを有効にし、Intel 向けのポート切り替えを試し、BAR0 を読みます。BAR0 が 0 なら、操作番地が取れていないので失敗します。

```rust
pub fn init_from_pci(device: &PciDevice) -> Result<(), &'static str> {
    pci::enable_bus_master(device);
    pci::switch_intel_ehci_to_xhci(device);
    let mmio = pci::read_bar0(device);
    if mmio == 0 {
        return Err("xHCI BAR0 is zero");
    }
    // ...
}
```

コントローラ本体は、リングの番地を動かさないために `static mut CONTROLLER` へ置きます。初期化が終わるまで `CONTROLLER_READY` は偽のままです。`kernel_main` のループは、`xhci::controller()` が `Some` を返したときだけ `poll_mouse` を呼びます。

### レジスタ領域の地図

xHCI の MMIO 領域は、先頭から次のように分かれます。位置は機種ごとに少し違うので、先頭の能力レジスタからオフセットを読みます。

| 領域 | このコードでの求め方 | 主な用途 |
| --- | --- | --- |
| Capability | `mmio + 0` から。長さは先頭バイトの `cap_length` | 版、ポート数、スロット数、後ろの領域の位置 |
| Operational | `mmio + cap_length` | 起動・停止、リセット、コマンドリング、スロット数 |
| Runtime | `mmio + rtsoff`（能力レジスタ `0x18`） | イベントリングの管理 |
| Doorbell | `mmio + dboff`（能力レジスタ `0x14`） | 「リングに仕事を置いた」と知らせる |

`initialize` は、能力レジスタから次を読みます。

- `0x00`: 下位 8 ビットが `cap_length`
- `0x04`（HCSPARAMS1）: 下位 8 ビットが最大スロット数、ビット 24〜31 が最大ポート数
- `0x10`（HCCPARAMS1）: ビット 2 が立っていれば、コンテキスト 1 件が 64 バイト。立っていなければ 32 バイト
- `0x14`: ドアベル領域のオフセット
- `0x18`: ランタイム領域のオフセット

レジスタの読み書きは、`read_cap`、`read_op`、`write_op`、`write_rt` が担当します。64 ビットのレジスタは、`write_op64` と `write_rt64` が下位 32 ビット、上位 32 ビットの順に書きます。

### コントローラを止めてリセットする

前の持ち主（ファームウェアなど）がコントローラを動かしたまま渡してくることがあります。`initialize` は、まず安全な初期状態へ戻します。

1. USBCMD（オペレーショナル領域オフセット `0x00`）の `USBCMD_RS` が立っていれば、走行ビットを落とし、USBSTS の `USBSTS_HCH`（停止中）が立つまで待つ
2. `USBCMD_HCRST` を書いてリセットし、そのビットが落ちるまで待つ
3. USBSTS の `USBSTS_CNR`（Controller Not Ready）が落ちるまで待つ

待ちは `wait_until` が担当します。条件が満たされるまで最大 20_000_000 回繰り返し、満たされなければ `"xHCI wait timeout"` を返します。

そのあと、使うスロット数を CONFIG レジスタ（オフセット `0x38`）へ書きます。スロット数は、コントローラが許す最大値と、この実装の上限 `MAX_SLOTS`（16）の小さい方です。

### スロットとコンテキスト

USB 機器 1 台をコントローラが扱う単位を **スロット** と呼びます。スロットごとに、機器の状態を書いた **デバイスコンテキスト** があります。

**DCBAA**（Device Context Base Address Array）は、「スロット番号 → デバイスコンテキストの番地」の表です。`initialize` は、DCBAAP（オフセット `0x30`）へ `dcbaa` の番地を書きます。配列の長さは `MAX_SLOTS + 1` です。スロット番号は 1 から始まるので、0 番は使いません。

コンテキストを新しく書くときは、**入力コンテキスト** を使います。先頭に「どの項目を更新するか」の制御情報があり、その後ろにスロット用とエンドポイント用の内容が続きます。この実装では、デバイスコンテキストを 2048 バイト、入力コンテキストを 2112 バイトのバイト列として持っています。

### TRB とリング

TRB は 16 バイトです。このコードの `Trb` は、次の 3 フィールドです。

```rust
#[repr(C)]
struct Trb {
    parameter: u64,
    status: u32,
    control: u32,
}
```

`control` のビット 10〜15 が TRB の種類、最下位ビットがサイクルビットです。種類の例は次のとおりです。

| 定数 | 値 | 意味 |
| --- | --- | --- |
| `TRB_NORMAL` | 1 | 普通のデータ転送 |
| `TRB_SETUP` | 2 | USB のセットアップ段階 |
| `TRB_DATA` | 3 | USB のデータ段階 |
| `TRB_STATUS` | 4 | USB のステータス段階 |
| `TRB_LINK` | 6 | リングの末尾から先頭へ戻る |
| `TRB_ENABLE_SLOT` | 9 | 空きスロットをください |
| `TRB_ADDRESS_DEVICE` | 11 | 機器へアドレスを付ける |
| `TRB_CONFIGURE_ENDPOINT` | 12 | エンドポイントを使えるようにする |
| `TRB_TRANSFER_EVENT` | 32 | 転送が終わった、という通知 |
| `TRB_CMD_COMPLETION` | 33 | コマンドが終わった、という通知 |

リングの大きさは `RING_SIZE`（64）です。この実装は、次のリングを持ちます。

- **コマンドリング**（`cmd`）: スロット確保、アドレス設定、エンドポイント設定などの指示
- **転送リング**（`ep0` と `interrupt`）: USB のコントロール転送と、マウスのデータ受信
- **イベントリング**（`event`）: コントローラが「終わった」と書き込む通知

コマンドリングと転送リングは、ソフトウェアが書き、コントローラが読みます。イベントリングは、コントローラが書き、ソフトウェアが読みます。

```mermaid
flowchart LR
  subgraph CMD["コマンドリング / 転送リング"]
    C0["TRB 0"] --> C1["TRB 1"] --> C2["..."] --> C63["TRB 63<br/>Link"]
    C63 --> C0
  end

  subgraph EVT["イベントリング"]
    E0["TRB 0"] --> E1["TRB 1"] --> E2["..."] --> E63["TRB 63"]
    E63 --> E0
  end

  SW["カーネル"] -->|"push で書く"| CMD
  CMD -->|"ドアベルで知らせる"| HC["xHCI"]
  HC -->|"完了を書く"| EVT
  EVT -->|"peek_event で読む"| SW
```

コマンドリングと転送リングでは、末尾の 1 件を Link TRB 専用にします。`Ring::push` は、書き込み位置 `enqueue` が `RING_SIZE - 1` に来ると、先頭へ戻る Link TRB を置き、`enqueue` を 0 に戻し、サイクルビットを反転します。Link TRB の `control` には、種類 6、Toggle Cycle ビット（`1 << 1`）、その時点のサイクルビットを入れます。

イベントリングには Link TRB を置きません。ソフトウェア側の読み出し位置 `dequeue` が末尾を過ぎたら 0 に戻し、サイクルビットを反転します。

### サイクルビット

リングは輪なので、「この TRB は新しい仕事か、前回の残りか」を番号だけでは区別できません。そのために使うのが **サイクルビット** です。

コマンドリングと転送リングでは、ソフトウェアが TRB を書くときに、今のサイクル値を最下位ビットへ入れます。一周して先頭へ戻ると、サイクルを反転します。コントローラは、期待するサイクルと一致する TRB だけを新しい仕事として読みます。

イベントリングでは、向きが逆です。コントローラが新しいイベントを書くとき、今のサイクルに合うビットを付けます。`peek_event` は、読み出し位置の TRB のサイクルビットが、ソフトウェア側の `event.cycle` と一致したときだけ「新しいイベントがある」と判断します。

```rust
fn peek_event(&self) -> Option<Trb> {
    let trb = self.event.trbs.0[self.event.dequeue];
    let cycle = trb.control & 1 != 0;
    if cycle == self.event.cycle {
        Some(trb)
    } else {
        None
    }
}
```

初期化時、コマンドリングの Link TRB と CRCR（オフセット `0x18`）には、サイクル 1 を入れます。`Ring::new` も `cycle: true` から始まります。

### イベントリングの登録

イベントリングは、TRB の配列だけでは足りません。コントローラは **ERST**（Event Ring Segment Table）という小さな表を見て、イベントの置き場を知ります。

`initialize` は、次をランタイム領域のインタラプタ（`runtime + 0x20`）へ書きます。

- ERST の 0 番: イベント TRB 配列の番地
- ERST の 1 番: リングの大きさ `RING_SIZE`
- ERSTSZ（オフセット `0x08`）: セグメント数 1
- ERSTBA（オフセット `0x10`）: ERST 自体の番地
- ERDP（オフセット `0x18`）: 最初の読み出し位置。先頭 TRB の番地

準備が終わると、USBCMD に `USBCMD_RS` を立ててコントローラを走らせ、`USBSTS_HCH` が落ちるまで待ちます。

### ドアベル

リングへ TRB を置いただけでは、コントローラは気づきません。**ドアベル** レジスタへ値を書いて、「このスロットの、この相手のリングを見て」と知らせます。

`ring_doorbell` は、ドアベル領域の `slot * 4` バイト目へ `target` を書きます。

- コマンドを出したあと: `ring_doorbell(0, 0)`
- コントロール転送のあと: `ring_doorbell(slot_id, 1)`。1 は制御用エンドポイントの番号
- マウス受信を予約したあと: `ring_doorbell(slot_id, mouse_dci)`

コマンドの完了待ちは `wait_event(TRB_CMD_COMPLETION)`、転送の完了待ちは `wait_event(TRB_TRANSFER_EVENT)` です。最大 50_000_000 回イベントを覗き、目的の種類が来るまで待ちます。

イベントを 1 件処理したら `advance_event` が読み出し位置を進め、ERDP を更新します。更新時はビット 3 も立てます。

### ポートを見てマウスを探す

コントローラが動き出したら、`find_and_setup_mouse` がポート 1 から `max_ports` までを見ます。各ポートの状態は PORTSC にあります。位置は、オペレーショナル領域の `0x400 + 0x10 * (port - 1)` です。

PORTSC の最下位ビットが立っていれば、そのポートに機器がつながっています。最初に見つかったポートをリセットし、その機器をマウスとして設定します。この学習用実装は、最初の 1 台だけを見ます。

`reset_port` は、変化を表すビット（`0x00fe_0000`）を落としてから、リセットビット（ビット 4）を立てます。リセットが終わり、ポートが有効（ビット 1）になるまで待ちます。

### スロットを取り、アドレスを付ける

`setup_mouse_device` は、次の順で機器を使える状態にします。

1. `enable_slot` で空きスロットをもらう
2. DCBAA のそのスロットへ、デバイスコンテキストの番地を書く
3. ポート速度から、制御用エンドポイントの最大パケット長を決める
4. `address_device` で、機器へアドレスを付ける
5. USB ディスクリプタを読み、マウス用エンドポイントを探す
6. 設定を選び、HID のプロトコルとアイドルをセットする
7. 割り込みエンドポイントを設定し、最初の受信を予約する

ポート速度は PORTSC のビット 10〜13 です。速度 4 または 5 なら最大パケット 512、速度 3 なら 64、それ以外は 8 です。

`address_device` は、入力コンテキストへ次を書きます。

- 制御情報: A0 と A1（スロットと制御エンドポイントを更新する）
- スロットコンテキスト: 速度と、使うコンテキスト数 1、ルートハブのポート番号
- 制御エンドポイント: 種別は制御、最大パケット長、転送リング `ep0` の番地

そのあと Address Device コマンドを出し、完了コードが 1（成功）かを見ます。完了コードは、イベント TRB の `status` の上位 8 ビットです。

### USB ディスクリプタ、コントロール転送、HID

アドレスが付いた機器には、USB の標準的な問い合わせができます。問い合わせの 1 回分が **コントロール転送** です。制御用のやり取りは、エンドポイント 0 を使います。

`control_in` は、機器からデータを受け取る転送です。リングへ次の TRB を置きます。

1. Setup TRB: 8 バイトの要求を TRB 本体へ直接入れる
2. Data TRB: 受け取り先バッファの番地と長さ。向きは入力
3. Status TRB: 転送の締め。完了をイベントで知らせる指定を付ける

要求の中身は `setup_packet` が 64 ビット値へ詰めます。たとえばデバイスディスクリプタの取得は、`control_in(0x80, 6, 0x0100, 0, &mut desc)` です。`0x80` は「機器からホストへ」、`6` は GET_DESCRIPTOR、`0x0100` はデバイスディスクリプタ、という意味です。

設定ディスクリプタは、最初に先頭 9 バイトだけ読み、全体の長さを取り出してから、最大 256 バイトまで読み直します。

**HID**（Human Interface Device）は、マウスやキーボードなど入力機器の USB クラスです。`parse_mouse_endpoint` は、設定ディスクリプタの並びを先頭から歩き、次の条件に合うエンドポイントを探します。

- インターフェースのクラスが 3（HID）
- サブクラスが 1（Boot）または 0
- エンドポイントが入力方向（アドレスのビット 7）
- 転送種別が割り込み（属性の下位 2 ビットが `0x03`）

見つかると、設定値、インターフェース番号、最大パケット長、そして **DCI**（Device Context Index）を返します。入力エンドポイント番号 `n` の DCI は `n * 2 + 1` です。制御エンドポイントの DCI は 1 です。

エンドポイントが見つかったら、`control_out` で次を送ります。

- SET_CONFIGURATION: `control_out(0x00, 9, config_value, 0)`
- SET_PROTOCOL（boot）: `control_out(0x21, 0x0b, 0, interface)`
- SET_IDLE: `control_out(0x21, 0x0a, 0, interface)`

boot プロトコルにすると、マウスは決まった短い形式で報告を返します。この実装は、その報告の 2 バイト目を左右の移動 `dx`、3 バイト目を上下の移動 `dy` として読みます。ボタン状態は見ていません。

### 割り込みエンドポイントとポーリング

マウスの移動は、**割り込みエンドポイント** から届きます。ここでの「割り込み」は USB の転送種別の名前です。ホストが聞きに行くと、機器がデータを返します。

`configure_interrupt_endpoint` は、入力コンテキストへ次を書きます。

- 制御情報: A0 と、対象 DCI のビット
- 既存のスロットコンテキストをデバイスコンテキストからコピーし、使うコンテキスト数をその DCI まで広げる
- 対象エンドポイント: 間隔、種別は割り込み入力、最大パケット長、転送リング `interrupt` の番地

設定が終わると `queue_mouse_transfer` が、受信バッファ `report` へ最大 8 バイト受け取る Normal TRB を置き、ドアベルを鳴らします。

`poll_mouse` は、次のときだけ移動量を返します。

1. マウス準備ができている
2. イベントリングに新しいイベントがある
3. そのイベントが転送完了である

転送完了なら、`report[1]` と `report[2]` を `i8` として `(dx, dy)` にし、次の受信をすぐ予約します。転送完了以外のイベントは読み飛ばして `None` を返します。イベントが無ければ、その場で `None` を返します。

`kernel_main` のループは、この `Option` を見てカーソルを動かします。

```rust
loop {
    if let Some(xhc) = xhci::controller() {
        if let Some((dx, dy)) = xhc.poll_mouse() {
            cursor.move_by(dx as i32, dy as i32, width as i32, height as i32);
        }
    }
}
```

`move_by` は、今の位置のカーソルを背景色で消し、移動量を足し、画面内へ収めてから描き直します。カーソルの見た目と位置の処理は [`kernel/src/mouse.rs`](https://github.com/tentaShiratori/my-os/blob/031ac5f5168d489c223f4397f16a94c15910de2e/kernel/src/mouse.rs) にあります。

### xhci.rs で使う Rust の書き方

MMIO の読み書きには、`ptr::read_volatile` と `ptr::write_volatile` を使います。普通の読み書きだと、コンパイラが「同じ番地を何度も読む必要はない」「この書き込みは後回しでよい」と判断して、命令を消したり並べ替えたりすることがあります。機器のレジスタでは、読むたびに値が変わり、書いた順番にも意味があります。volatile は、その読み書きを省略も並べ替えもしない、という指定です。

番地は `u64` で持っているので、`(self.mmio + offset) as *const u32` のように **生ポインタ** へ変換してから読みます。生ポインタの先が本当に有効なレジスタかどうかは、コンパイラには分かりません。そのため `unsafe` が必要です。

`Trb` には `#[repr(C)]` を付けています。コンテキストと、リングを包む `Aligned` には `#[repr(C, align(64))]` を付けています。Rust の既定の並びに頼らず、フィールドの順番と大きさを C と同じ規則で固定するためです。コントローラは、メモリ上の決まった位置にあるバイト列として TRB を読みます。`Trb` が 16 バイトで、`parameter`、`status`、`control` の順である必要があります。

リングやコンテキストには `#[repr(C, align(64))]` も付いています。xHCI は、いくつかの構造体を 64 バイト境界に置くことを求めます。`Aligned<T>` は、中身の型を 64 バイト境界へ載せるための包みです。

リングの番地は `as_ptr() as u64` で取ります。この段階のカーネルは独自のページテーブルを作っておらず、起動時の対応のまま動いています。そのため、このポインタ値をコントローラへ渡す番地として使っています。番地が途中で動くとコントローラは古い場所を見に行くので、コントローラ本体とリングは `static mut CONTROLLER` に置いています。機器との同期は、volatile なレジスタ読み書き、サイクルビット、ドアベル、完了待ちで行っています。

## マウスを一度動かしたときに起きること

初期化が終わり、画面に `xHCI mouse ready. Move the mouse.` が出たあと、マウスを右へ少し動かすと、次のことが順に起きます。

1. USB マウスが、移動量を含む短い報告を用意する
2. xHCI は、あらかじめ予約されていた受信 TRB に従い、報告を `report` バッファへ DMA で書く
3. xHCI は、イベントリングへ転送完了の TRB を書き、そのサイクルビットを今の値に合わせる
4. `kernel_main` のループが `poll_mouse` を呼ぶ
5. `peek_event` が、サイクルビットの一致で新しいイベントを見つける
6. イベントが転送完了なら、`report[1]` を `dx`、`report[2]` を `dy` として取り出す
7. `queue_mouse_transfer` が次の受信を予約し、ドアベルを鳴らす
8. `cursor.move_by` が古いカーソルを消し、新しい位置へ描く

ボタンを押しただけでは、この実装のカーソルは動きません。`poll_mouse` は移動量だけを見ているためです。イベントが無いあいだ、ループは `poll_mouse` を呼び続けます。

## 自分で試せる小さな確認

第 6 章のコードは、まだ `main` に入っていません。確認するときは、PR #10 のブランチ `cursor/chapter6-mouse-pci-ef4c` を使います。

1. そのブランチでビルドし、README の手順どおり QEMU を起動する。起動オプションに `-device qemu-xhci,id=xhci` と `-device usb-mouse,bus=xhci.0` が付いていることを確かめる
2. 画面左の PCI 一覧を見る。`class=0c0330` の行があれば、それが xHCI です。`vendor=8086` なら Intel 製として優先された機器です
3. 左上に `xHCI mouse ready. Move the mouse.` が出ることを確かめる。`xHCI controller not found` なら PCI 探索かクラスコード、赤いエラー文なら初期化のどこかで止まっています
4. QEMU の画面をクリックしてマウスを動かし、カーソルが付いてくることを確かめる
5. ソースを開いて、次の対応を自分で指差し確認する
   - `pci.rs` の `read_config` が、`0x8000_0000` とバス・デバイス・ファンクション・オフセットを組み立てていること
   - `find_xhci` が `0x0c0330` を見ていること
   - `xhci.rs` の `Ring::push` が、末尾で Link TRB を置き、サイクルを反転していること
   - `peek_event` が、サイクルビットの一致で新着を判断していること
   - `poll_mouse` が `report[1]` と `report[2]` だけを移動量にしていること
6. 余裕があれば、`parse_mouse_endpoint` が返す DCI の計算 `ep_num * 2 + 1` を、手元の紙で一度書いてみる。入力エンドポイント 1 なら DCI は 3 です。`Xhc::new` の `mouse_dci` の初期値も 3 です

一覧の `class=` は 16 進 6 桁です。`0c0330` と表示されていれば、クラス `0x0c`、サブクラス `0x03`、プログラミングインターフェース `0x30` です。
