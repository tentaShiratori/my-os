//! 学習用の小さな xHCI ドライバ。初期化中はポーリングし、その後は割り込みでイベントを受け取る。
//!
//! 既存クレートはヒープや USB スタック全体を前提にしやすいので、
//! qemu-xhci と USB マウスに必要な範囲だけを自前で実装する。

use crate::pci::{self, PciDevice};
use core::ptr;

const RING_SIZE: usize = 64;
const MAX_SLOTS: usize = 16;

const TRB_NORMAL: u32 = 1;
const TRB_SETUP: u32 = 2;
const TRB_DATA: u32 = 3;
const TRB_STATUS: u32 = 4;
const TRB_LINK: u32 = 6;
const TRB_ENABLE_SLOT: u32 = 9;
const TRB_ADDRESS_DEVICE: u32 = 11;
const TRB_CONFIGURE_ENDPOINT: u32 = 12;
const TRB_TRANSFER_EVENT: u32 = 32;
const TRB_CMD_COMPLETION: u32 = 33;

const USBCMD_RS: u32 = 1 << 0;
const USBCMD_HCRST: u32 = 1 << 1;
const USBSTS_HCH: u32 = 1 << 0;
const USBSTS_CNR: u32 = 1 << 11;

#[repr(C, align(64))]
struct Aligned<T>(T);

#[repr(C)]
#[derive(Clone, Copy)]
struct Trb {
    parameter: u64,
    status: u32,
    control: u32,
}

impl Trb {
    const fn zero() -> Self {
        Self {
            parameter: 0,
            status: 0,
            control: 0,
        }
    }
}

#[repr(C, align(64))]
struct DeviceContext {
    bytes: [u8; 2048],
}

#[repr(C, align(64))]
struct InputContext {
    bytes: [u8; 2112],
}

struct Ring {
    trbs: Aligned<[Trb; RING_SIZE]>,
    enqueue: usize,
    cycle: bool,
}

impl Ring {
    const fn new() -> Self {
        Self {
            trbs: Aligned([Trb::zero(); RING_SIZE]),
            enqueue: 0,
            cycle: true,
        }
    }

    fn phys(&self) -> u64 {
        self.trbs.0.as_ptr() as u64
    }

    fn push(&mut self, mut trb: Trb) -> u64 {
        if self.enqueue == RING_SIZE - 1 {
            let link = Trb {
                parameter: self.phys(),
                status: 0,
                control: (TRB_LINK << 10) | (1 << 1) | self.cycle_bit(),
            };
            self.trbs.0[self.enqueue] = link;
            self.enqueue = 0;
            self.cycle = !self.cycle;
        }
        trb.control |= self.cycle_bit();
        let addr = self.phys() + (self.enqueue as u64) * 16;
        self.trbs.0[self.enqueue] = trb;
        self.enqueue += 1;
        addr
    }

    fn cycle_bit(&self) -> u32 {
        if self.cycle {
            1
        } else {
            0
        }
    }
}

struct EventRing {
    trbs: Aligned<[Trb; RING_SIZE]>,
    erst: Aligned<[u64; 2]>,
    dequeue: usize,
    cycle: bool,
}

pub struct Xhc {
    mmio: u64,
    max_ports: u8,
    context_size: usize,
    dcbaa: Aligned<[u64; MAX_SLOTS + 1]>,
    cmd: Ring,
    event: EventRing,
    input: InputContext,
    device_ctx: DeviceContext,
    ep0: Ring,
    interrupt: Ring,
    slot_id: u8,
    port_id: u8,
    mouse_dci: u8,
    mouse_ready: bool,
    report: Aligned<[u8; 8]>,
    /// キーボード用。マウスとは別のスロットとリングを使う。
    kbd_ctx: DeviceContext,
    kbd_ep0: Ring,
    kbd_interrupt: Ring,
    kbd_slot: u8,
    kbd_dci: u8,
    kbd_ready: bool,
    kbd_report: Aligned<[u8; 8]>,
    kbd_prev: [u8; 8],
    /// いま設定している装置。制御転送がこちらを見る。
    active_slot: u8,
    active_ep0_is_kbd: bool,
}

// リングの物理番地を固定するため、コントローラは静的領域に置く。
static mut CONTROLLER: Xhc = Xhc::new(0);
static mut CONTROLLER_READY: bool = false;

pub fn controller() -> Option<&'static mut Xhc> {
    unsafe {
        if CONTROLLER_READY {
            Some(&mut *core::ptr::addr_of_mut!(CONTROLLER))
        } else {
            None
        }
    }
}

pub fn init_from_pci(device: &PciDevice) -> Result<(), &'static str> {
    pci::enable_bus_master(device);
    pci::switch_intel_ehci_to_xhci(device);
    let mmio = pci::read_bar0(device);
    if mmio == 0 {
        return Err("xHCI BAR0 is zero");
    }
    // QEMU は xHCI を 64GiB より上に置くことがある。そこも仮想=物理で見えるようにする。
    crate::paging::map_2mib_identity(mmio);

    unsafe {
        let controller = &mut *core::ptr::addr_of_mut!(CONTROLLER);
        *controller = Xhc::new(mmio);
        controller.initialize()?;
        controller.find_and_setup_devices()?;
        CONTROLLER_READY = true;
    }
    Ok(())
}

impl Xhc {
    const fn new(mmio: u64) -> Self {
        Self {
            mmio,
            max_ports: 0,
            context_size: 32,
            dcbaa: Aligned([0; MAX_SLOTS + 1]),
            cmd: Ring::new(),
            event: EventRing {
                trbs: Aligned([Trb::zero(); RING_SIZE]),
                erst: Aligned([0; 2]),
                dequeue: 0,
                cycle: true,
            },
            input: InputContext { bytes: [0; 2112] },
            device_ctx: DeviceContext { bytes: [0; 2048] },
            ep0: Ring::new(),
            interrupt: Ring::new(),
            slot_id: 0,
            port_id: 0,
            mouse_dci: 3,
            mouse_ready: false,
            report: Aligned([0; 8]),
            kbd_ctx: DeviceContext { bytes: [0; 2048] },
            kbd_ep0: Ring::new(),
            kbd_interrupt: Ring::new(),
            kbd_slot: 0,
            kbd_dci: 3,
            kbd_ready: false,
            kbd_report: Aligned([0; 8]),
            kbd_prev: [0; 8],
            active_slot: 0,
            active_ep0_is_kbd: false,
        }
    }

    fn initialize(&mut self) -> Result<(), &'static str> {
        let cap0 = self.read_cap(0x00);
        let cap_length = (cap0 & 0xff) as u64;
        let hcs1 = self.read_cap(0x04);
        let hcc1 = self.read_cap(0x10);
        let dboff = self.read_cap(0x14) as u64;
        let rtsoff = self.read_cap(0x18) as u64;
        self.max_ports = ((hcs1 >> 24) & 0xff) as u8;
        let max_slots = (hcs1 & 0xff) as u8;
        if hcc1 & (1 << 2) != 0 {
            self.context_size = 64;
        }

        let op = self.mmio + cap_length;
        let runtime = self.mmio + rtsoff;
        let doorbell = self.mmio + dboff;

        // 動いていれば止め、コントローラをリセットする。
        let mut cmd = self.read_op(op, 0x00);
        if cmd & USBCMD_RS != 0 {
            self.write_op(op, 0x00, cmd & !USBCMD_RS);
            self.wait_until(|| self.read_op(op, 0x04) & USBSTS_HCH != 0)?;
        }
        self.write_op(op, 0x00, USBCMD_HCRST);
        self.wait_until(|| self.read_op(op, 0x00) & USBCMD_HCRST == 0)?;
        self.wait_until(|| self.read_op(op, 0x04) & USBSTS_CNR == 0)?;

        let slots = core::cmp::min(max_slots, MAX_SLOTS as u8);
        self.write_op(op, 0x38, slots as u32);

        self.write_op64(op, 0x30, self.dcbaa.0.as_ptr() as u64);

        // コマンドリング
        self.cmd.trbs.0[RING_SIZE - 1] = Trb {
            parameter: self.cmd.phys(),
            status: 0,
            control: (TRB_LINK << 10) | (1 << 1) | 1,
        };
        self.write_op64(op, 0x18, self.cmd.phys() | 1);

        // イベントリング
        self.event.erst.0[0] = self.event.trbs.0.as_ptr() as u64;
        self.event.erst.0[1] = RING_SIZE as u64;
        let interrupter = runtime + 0x20;
        self.write_rt(interrupter, 0x08, 1); // ERSTSZ
        self.write_rt64(interrupter, 0x10, self.event.erst.0.as_ptr() as u64);
        self.write_rt64(interrupter, 0x18, self.event.trbs.0.as_ptr() as u64);

        cmd = self.read_op(op, 0x00);
        self.write_op(op, 0x00, cmd | USBCMD_RS);
        self.wait_until(|| self.read_op(op, 0x04) & USBSTS_HCH == 0)?;

        // 後で使うので、オペレーショナル基点などを覚えておく代わりに毎回計算する。
        let _ = doorbell;
        Ok(())
    }

    fn find_and_setup_devices(&mut self) -> Result<(), &'static str> {
        let mut found = false;
        let mut port = 1u8;
        while port <= self.max_ports {
            let portsc = self.portsc(port);
            if portsc & 1 != 0 {
                self.reset_port(port)?;
                self.port_id = port;
                if self.setup_one_device().is_ok() {
                    found = true;
                }
            }
            port += 1;
        }
        if found {
            Ok(())
        } else {
            Err("no USB device on xHCI ports")
        }
    }

    /// つながっている装置を1つ設定する。マウスかキーボードかを見て分ける。
    fn setup_one_device(&mut self) -> Result<(), &'static str> {
        let slot = self.enable_slot()?;
        let speed = ((self.portsc(self.port_id) >> 10) & 0x0f) as u8;
        let max_packet0 = match speed {
            4 | 5 => 512,
            3 => 64,
            _ => 8,
        };

        // まず種類を調べるため、空いている側の入れ物でアドレスを付ける。
        let use_kbd_slot = self.mouse_ready;
        self.active_ep0_is_kbd = use_kbd_slot;
        self.active_slot = slot;
        if use_kbd_slot {
            self.kbd_slot = slot;
            self.dcbaa.0[slot as usize] = self.kbd_ctx.bytes.as_ptr() as u64;
            self.address_device_on(slot, speed, max_packet0, true)?;
        } else {
            self.slot_id = slot;
            self.dcbaa.0[slot as usize] = self.device_ctx.bytes.as_ptr() as u64;
            self.address_device_on(slot, speed, max_packet0, false)?;
        }

        let mut conf_head = [0u8; 9];
        self.control_in(0x80, 6, 0x0200, 0, &mut conf_head)?;
        let total = u16::from_le_bytes([conf_head[2], conf_head[3]]) as usize;
        let mut conf = [0u8; 256];
        let read_len = core::cmp::min(total, conf.len());
        self.control_in(0x80, 6, 0x0200, 0, &mut conf[..read_len])?;

        if let Some(kbd) = parse_keyboard_endpoint(&conf[..read_len]) {
            if self.kbd_ready {
                return Ok(());
            }
            // 先にマウス用の入れ物で調べていたら、キーボード用へ載せ替える。
            if !use_kbd_slot {
                self.kbd_slot = slot;
                self.dcbaa.0[slot as usize] = self.kbd_ctx.bytes.as_ptr() as u64;
                self.active_ep0_is_kbd = true;
                self.active_slot = slot;
                self.address_device_on(slot, speed, max_packet0, true)?;
                self.control_in(0x80, 6, 0x0200, 0, &mut conf[..read_len])?;
            }
            self.control_out(0x00, 9, kbd.config_value as u16, 0)?;
            let _ = self.control_out(0x21, 0x0b, 0, kbd.interface as u16);
            let _ = self.control_out(0x21, 0x0a, 0, kbd.interface as u16);
            self.kbd_dci = kbd.dci;
            self.configure_keyboard_endpoint(slot, &kbd)?;
            self.queue_keyboard_transfer();
            self.kbd_ready = true;
            return Ok(());
        }

        let mouse = parse_mouse_endpoint(&conf[..read_len]).ok_or("HID endpoint not found")?;
        if self.mouse_ready {
            return Ok(());
        }
        if use_kbd_slot {
            self.slot_id = slot;
            self.dcbaa.0[slot as usize] = self.device_ctx.bytes.as_ptr() as u64;
            self.active_ep0_is_kbd = false;
            self.active_slot = slot;
            self.address_device_on(slot, speed, max_packet0, false)?;
        }
        self.control_out(0x00, 9, mouse.config_value as u16, 0)?;
        let _ = self.control_out(0x21, 0x0b, 0, mouse.interface as u16);
        let _ = self.control_out(0x21, 0x0a, 0, mouse.interface as u16);
        self.mouse_dci = mouse.dci;
        self.configure_interrupt_endpoint(slot, &mouse)?;
        self.queue_mouse_transfer();
        self.mouse_ready = true;
        Ok(())
    }

    fn enable_slot(&mut self) -> Result<u8, &'static str> {
        self.cmd.push(Trb {
            parameter: 0,
            status: 0,
            control: TRB_ENABLE_SLOT << 10,
        });
        self.ring_doorbell(0, 0);
        let event = self.wait_event(TRB_CMD_COMPLETION)?;
        let slot = ((event.control >> 24) & 0xff) as u8;
        if slot == 0 {
            return Err("Enable Slot failed");
        }
        Ok(slot)
    }

    fn address_device_on(
        &mut self,
        slot: u8,
        speed: u8,
        max_packet0: u16,
        keyboard: bool,
    ) -> Result<(), &'static str> {
        self.input.bytes = [0; 2112];
        // Input Control Context: A0 と A1
        write_u32(&mut self.input.bytes, 4, 0b11);

        let slot_off = self.context_size;
        // Route=0, Speed, Context Entries=1
        write_u32(
            &mut self.input.bytes,
            slot_off,
            ((speed as u32) << 20) | (1 << 27),
        );
        write_u32(
            &mut self.input.bytes,
            slot_off + 4,
            (self.port_id as u32) << 16,
        );

        let ep0_phys = if keyboard {
            self.kbd_ep0.phys()
        } else {
            self.ep0.phys()
        };
        let ep0_off = self.context_size * 2;
        write_u32(&mut self.input.bytes, ep0_off + 4, (3 << 1) | (4 << 3) | ((max_packet0 as u32) << 16));
        write_u64(&mut self.input.bytes, ep0_off + 8, ep0_phys | 1);
        write_u32(&mut self.input.bytes, ep0_off + 16, 8);

        if keyboard {
            self.kbd_ep0.trbs.0[RING_SIZE - 1] = Trb {
                parameter: ep0_phys,
                status: 0,
                control: (TRB_LINK << 10) | (1 << 1) | 1,
            };
        } else {
            self.ep0.trbs.0[RING_SIZE - 1] = Trb {
                parameter: ep0_phys,
                status: 0,
                control: (TRB_LINK << 10) | (1 << 1) | 1,
            };
        }

        self.cmd.push(Trb {
            parameter: self.input.bytes.as_ptr() as u64,
            status: 0,
            control: (TRB_ADDRESS_DEVICE << 10) | ((slot as u32) << 24),
        });
        self.ring_doorbell(0, 0);
        let event = self.wait_event(TRB_CMD_COMPLETION)?;
        if completion_code(event) != 1 {
            return Err("Address Device failed");
        }
        Ok(())
    }

    fn configure_interrupt_endpoint(
        &mut self,
        slot: u8,
        mouse: &MouseEndpoint,
    ) -> Result<(), &'static str> {
        self.input.bytes = [0; 2112];
        let dci = mouse.dci as usize;
        write_u32(&mut self.input.bytes, 4, 1 | (1 << dci));

        // 既存の Slot Context をデバイスコンテキストからコピーする。
        let slot_off = self.context_size;
        let ctx = if slot == self.kbd_slot {
            &self.kbd_ctx.bytes[0..self.context_size]
        } else {
            &self.device_ctx.bytes[0..self.context_size]
        };
        copy_context(ctx, &mut self.input.bytes[slot_off..slot_off + self.context_size]);
        let slot_dw0 = read_u32(&self.input.bytes, slot_off);
        write_u32(
            &mut self.input.bytes,
            slot_off,
            (slot_dw0 & !(0x1f << 27)) | ((dci as u32) << 27),
        );

        let ep_off = self.context_size * (dci + 1);
        let interval = 3u32;
        write_u32(&mut self.input.bytes, ep_off, interval << 16);
        write_u32(
            &mut self.input.bytes,
            ep_off + 4,
            (3 << 1) | (7 << 3) | ((mouse.max_packet as u32) << 16),
        );
        write_u64(&mut self.input.bytes, ep_off + 8, self.interrupt.phys() | 1);
        write_u32(&mut self.input.bytes, ep_off + 16, mouse.max_packet as u32);

        self.interrupt.trbs.0[RING_SIZE - 1] = Trb {
            parameter: self.interrupt.phys(),
            status: 0,
            control: (TRB_LINK << 10) | (1 << 1) | 1,
        };

        self.cmd.push(Trb {
            parameter: self.input.bytes.as_ptr() as u64,
            status: 0,
            control: (TRB_CONFIGURE_ENDPOINT << 10) | ((slot as u32) << 24),
        });
        self.ring_doorbell(0, 0);
        let event = self.wait_event(TRB_CMD_COMPLETION)?;
        if completion_code(event) != 1 {
            return Err("Configure Endpoint failed");
        }
        Ok(())
    }

    fn control_in(
        &mut self,
        request_type: u8,
        request: u8,
        value: u16,
        index: u16,
        data: &mut [u8],
    ) -> Result<(), &'static str> {
        let setup = setup_packet(request_type, request, value, index, data.len() as u16);
        self.active_ep0().push(Trb {
            parameter: setup,
            status: 8,
            control: (TRB_SETUP << 10) | (1 << 6) | (3 << 16),
        });
        if !data.is_empty() {
            self.active_ep0().push(Trb {
                parameter: data.as_ptr() as u64,
                status: data.len() as u32,
                control: (TRB_DATA << 10) | (1 << 16),
            });
        }
        self.active_ep0().push(Trb {
            parameter: 0,
            status: 0,
            control: (TRB_STATUS << 10) | (1 << 5),
        });
        self.ring_doorbell(self.active_slot, 1);
        let event = self.wait_event(TRB_TRANSFER_EVENT)?;
        if completion_code(event) != 1 && completion_code(event) != 13 {
            return Err("control IN transfer failed");
        }
        Ok(())
    }

    fn control_out(
        &mut self,
        request_type: u8,
        request: u8,
        value: u16,
        index: u16,
    ) -> Result<(), &'static str> {
        let setup = setup_packet(request_type, request, value, index, 0);
        self.active_ep0().push(Trb {
            parameter: setup,
            status: 8,
            control: (TRB_SETUP << 10) | (1 << 6),
        });
        self.active_ep0().push(Trb {
            parameter: 0,
            status: 0,
            control: (TRB_STATUS << 10) | (1 << 5) | (1 << 16),
        });
        self.ring_doorbell(self.active_slot, 1);
        let event = self.wait_event(TRB_TRANSFER_EVENT)?;
        if completion_code(event) != 1 {
            return Err("control OUT transfer failed");
        }
        Ok(())
    }

    fn active_ep0(&mut self) -> &mut Ring {
        if self.active_ep0_is_kbd {
            &mut self.kbd_ep0
        } else {
            &mut self.ep0
        }
    }

    fn queue_mouse_transfer(&mut self) {
        self.interrupt.push(Trb {
            parameter: self.report.0.as_ptr() as u64,
            status: 8,
            control: (TRB_NORMAL << 10) | (1 << 5),
        });
        self.ring_doorbell(self.slot_id, self.mouse_dci);
    }

    fn queue_keyboard_transfer(&mut self) {
        self.kbd_interrupt.push(Trb {
            parameter: self.kbd_report.0.as_ptr() as u64,
            status: 8,
            control: (TRB_NORMAL << 10) | (1 << 5),
        });
        self.ring_doorbell(self.kbd_slot, self.kbd_dci);
    }

    fn configure_keyboard_endpoint(
        &mut self,
        slot: u8,
        kbd: &MouseEndpoint,
    ) -> Result<(), &'static str> {
        self.input.bytes = [0; 2112];
        let dci = kbd.dci as usize;
        write_u32(&mut self.input.bytes, 4, 1 | (1 << dci));

        let slot_off = self.context_size;
        copy_context(
            &self.kbd_ctx.bytes[0..self.context_size],
            &mut self.input.bytes[slot_off..slot_off + self.context_size],
        );
        let slot_dw0 = read_u32(&self.input.bytes, slot_off);
        write_u32(
            &mut self.input.bytes,
            slot_off,
            (slot_dw0 & !(0x1f << 27)) | ((dci as u32) << 27),
        );

        let ep_off = self.context_size * (dci + 1);
        let interval = 3u32;
        write_u32(&mut self.input.bytes, ep_off, interval << 16);
        write_u32(
            &mut self.input.bytes,
            ep_off + 4,
            (3 << 1) | (7 << 3) | ((kbd.max_packet as u32) << 16),
        );
        write_u64(
            &mut self.input.bytes,
            ep_off + 8,
            self.kbd_interrupt.phys() | 1,
        );
        write_u32(&mut self.input.bytes, ep_off + 16, kbd.max_packet as u32);

        self.kbd_interrupt.trbs.0[RING_SIZE - 1] = Trb {
            parameter: self.kbd_interrupt.phys(),
            status: 0,
            control: (TRB_LINK << 10) | (1 << 1) | 1,
        };

        self.cmd.push(Trb {
            parameter: self.input.bytes.as_ptr() as u64,
            status: 0,
            control: (TRB_CONFIGURE_ENDPOINT << 10) | ((slot as u32) << 24),
        });
        self.ring_doorbell(0, 0);
        let event = self.wait_event(TRB_CMD_COMPLETION)?;
        if completion_code(event) != 1 {
            return Err("Configure keyboard endpoint failed");
        }
        Ok(())
    }

    /// イベントを処理し、マウスなら移動、キーボードなら新しく押されたキーを返す。
    pub fn take_event(&mut self) -> Option<HidEvent> {
        loop {
            let event = self.peek_event()?;
            self.advance_event();
            if trb_type(event) != TRB_TRANSFER_EVENT {
                continue;
            }
            let slot = ((event.control >> 24) & 0xff) as u8;
            if self.mouse_ready && slot == self.slot_id {
                let buttons = self.report.0[0];
                let dx = self.report.0[1] as i8;
                let dy = self.report.0[2] as i8;
                self.queue_mouse_transfer();
                return Some(HidEvent::Mouse { buttons, dx, dy });
            }
            if self.kbd_ready && slot == self.kbd_slot {
                let now = self.kbd_report.0;
                let prev = self.kbd_prev;
                self.kbd_prev = now;
                self.queue_keyboard_transfer();
                return Some(HidEvent::Keyboard { prev, now });
            }
        }
    }

    /// xHCI 側の割り込みを許可する。MSI の設定後に呼ぶ。
    pub fn enable_interrupt(&mut self) {
        let cap_length = (self.read_cap(0x00) & 0xff) as u64;
        let op = self.mmio + cap_length;
        let cmd = self.read_op(op, 0x00);
        // USBCMD.INTE
        self.write_op(op, 0x00, cmd | (1 << 2));

        let rtsoff = self.read_cap(0x18) as u64;
        let interrupter = self.mmio + rtsoff + 0x20;
        let iman = self.read_rt(interrupter, 0x00);
        // IMAN.IE を立て、IP は 1 を書いて落とす。
        self.write_rt(interrupter, 0x00, iman | 0b11);
    }

    fn reset_port(&mut self, port: u8) -> Result<(), &'static str> {
        let cap_length = (self.read_cap(0x00) & 0xff) as u64;
        let op = self.mmio + cap_length;
        let addr = 0x400 + 0x10 * ((port as u64) - 1);
        let mut portsc = self.read_op(op, addr);
        // 変化ビットを落としてからリセットする。
        portsc &= !0x00fe_0000;
        self.write_op(op, addr, portsc | (1 << 4));
        self.wait_until(|| self.portsc(port) & (1 << 4) == 0)?;
        self.wait_until(|| self.portsc(port) & (1 << 1) != 0)?;
        Ok(())
    }

    fn portsc(&self, port: u8) -> u32 {
        let cap_length = (self.read_cap(0x00) & 0xff) as u64;
        let op = self.mmio + cap_length;
        self.read_op(op, 0x400 + 0x10 * ((port as u64) - 1))
    }

    fn ring_doorbell(&self, slot: u8, target: u8) {
        let dboff = self.read_cap(0x14) as u64;
        let addr = self.mmio + dboff + (slot as u64) * 4;
        unsafe {
            ptr::write_volatile(addr as *mut u32, target as u32);
        }
    }

    fn wait_event(&mut self, expected_type: u32) -> Result<Trb, &'static str> {
        let mut spins = 0u32;
        while spins < 50_000_000 {
            if let Some(event) = self.peek_event() {
                self.advance_event();
                if trb_type(event) == expected_type {
                    return Ok(event);
                }
            }
            spins += 1;
        }
        Err("xHCI event timeout")
    }

    fn peek_event(&self) -> Option<Trb> {
        let trb = self.event.trbs.0[self.event.dequeue];
        let cycle = trb.control & 1 != 0;
        if cycle == self.event.cycle {
            Some(trb)
        } else {
            None
        }
    }

    fn advance_event(&mut self) {
        self.event.dequeue += 1;
        if self.event.dequeue == RING_SIZE {
            self.event.dequeue = 0;
            self.event.cycle = !self.event.cycle;
        }
        let cap_length = (self.read_cap(0x00) & 0xff) as u64;
        let _ = cap_length;
        let rtsoff = self.read_cap(0x18) as u64;
        let interrupter = self.mmio + rtsoff + 0x20;
        let erdp = (self.event.trbs.0.as_ptr() as u64) + (self.event.dequeue as u64) * 16;
        self.write_rt64(interrupter, 0x18, erdp | (1 << 3));
    }

    fn wait_until<F: Fn() -> bool>(&self, pred: F) -> Result<(), &'static str> {
        let mut spins = 0u32;
        while spins < 20_000_000 {
            if pred() {
                return Ok(());
            }
            spins += 1;
        }
        Err("xHCI wait timeout")
    }

    fn read_cap(&self, offset: u64) -> u32 {
        unsafe { ptr::read_volatile((self.mmio + offset) as *const u32) }
    }

    fn read_op(&self, op: u64, offset: u64) -> u32 {
        unsafe { ptr::read_volatile((op + offset) as *const u32) }
    }

    fn write_op(&self, op: u64, offset: u64, value: u32) {
        unsafe { ptr::write_volatile((op + offset) as *mut u32, value) }
    }

    fn write_op64(&self, op: u64, offset: u64, value: u64) {
        self.write_op(op, offset, value as u32);
        self.write_op(op, offset + 4, (value >> 32) as u32);
    }

    fn read_rt(&self, interrupter: u64, offset: u64) -> u32 {
        unsafe { ptr::read_volatile((interrupter + offset) as *const u32) }
    }

    fn write_rt(&self, interrupter: u64, offset: u64, value: u32) {
        unsafe { ptr::write_volatile((interrupter + offset) as *mut u32, value) }
    }

    fn write_rt64(&self, interrupter: u64, offset: u64, value: u64) {
        self.write_rt(interrupter, offset, value as u32);
        self.write_rt(interrupter, offset + 4, (value >> 32) as u32);
    }
}

pub enum HidEvent {
    Mouse { buttons: u8, dx: i8, dy: i8 },
    Keyboard { prev: [u8; 8], now: [u8; 8] },
}

struct MouseEndpoint {
    config_value: u8,
    interface: u8,
    dci: u8,
    max_packet: u16,
}

fn parse_mouse_endpoint(conf: &[u8]) -> Option<MouseEndpoint> {
    parse_hid_endpoint(conf, 2)
}

fn parse_keyboard_endpoint(conf: &[u8]) -> Option<MouseEndpoint> {
    parse_hid_endpoint(conf, 1)
}

/// `protocol` は 1 がキーボード、2 がマウス。
fn parse_hid_endpoint(conf: &[u8], protocol: u8) -> Option<MouseEndpoint> {
    if conf.len() < 9 {
        return None;
    }
    let config_value = conf[5];
    let mut i = 0usize;
    let mut interface = 0u8;
    let mut is_hid = false;
    while i + 2 <= conf.len() {
        let len = conf[i] as usize;
        let ty = conf[i + 1];
        if len < 2 || i + len > conf.len() {
            break;
        }
        if ty == 4 && len >= 9 {
            interface = conf[i + 2];
            let class = conf[i + 5];
            let subclass = conf[i + 6];
            let proto = conf[i + 7];
            is_hid = class == 3 && (subclass == 1 || subclass == 0) && proto == protocol;
        } else if ty == 5 && len >= 7 && is_hid {
            let addr = conf[i + 2];
            let attr = conf[i + 3];
            if addr & 0x80 != 0 && attr & 0x03 == 0x03 {
                let ep_num = addr & 0x0f;
                return Some(MouseEndpoint {
                    config_value,
                    interface,
                    dci: ep_num * 2 + 1,
                    max_packet: u16::from_le_bytes([conf[i + 4], conf[i + 5]]),
                });
            }
        }
        i += len;
    }
    None
}

fn setup_packet(request_type: u8, request: u8, value: u16, index: u16, length: u16) -> u64 {
    (request_type as u64)
        | ((request as u64) << 8)
        | ((value as u64) << 16)
        | ((index as u64) << 32)
        | ((length as u64) << 48)
}

fn trb_type(trb: Trb) -> u32 {
    (trb.control >> 10) & 0x3f
}

fn completion_code(trb: Trb) -> u32 {
    (trb.status >> 24) & 0xff
}

fn write_u32(buf: &mut [u8], offset: usize, value: u32) {
    buf[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn write_u64(buf: &mut [u8], offset: usize, value: u64) {
    buf[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
}

fn read_u32(buf: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(buf[offset..offset + 4].try_into().unwrap())
}

fn copy_context(src: &[u8], dst: &mut [u8]) {
    let n = core::cmp::min(src.len(), dst.len());
    dst[..n].copy_from_slice(&src[..n]);
}
