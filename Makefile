# Cargo が本体のビルド道具。この Makefile は、よく使う手順に短い名前を付けるだけ。
# Windows では README の cargo コマンドを使えばよい。

BOOT_TARGET := x86_64-unknown-uefi
KERNEL_TARGET := x86_64-unknown-none
ESP := esp

.PHONY: all bootloader kernel image clean

all: bootloader kernel

bootloader:
	cargo build --release -p bootloader --target $(BOOT_TARGET)

kernel:
	cargo build --release -p kernel --target $(KERNEL_TARGET)

image: all
	mkdir -p $(ESP)/EFI/BOOT
	cp target/$(BOOT_TARGET)/release/BOOTX64.efi $(ESP)/EFI/BOOT/BOOTX64.EFI
	cp target/$(KERNEL_TARGET)/release/kernel $(ESP)/kernel.elf

clean:
	cargo clean
	rm -rf $(ESP)
