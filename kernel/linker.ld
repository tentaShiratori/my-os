ENTRY(kernel_main)

SECTIONS
{
    /* QEMU のメモリマップでは、1MiB 付近が空きメモリになりやすい。 */
    . = 1M;
    kernel_start = .;

    .text : {
        *(.text .text.*)
    }

    .rodata : {
        *(.rodata .rodata.*)
    }

    .data : {
        *(.data .data.*)
    }

    .bss : {
        *(.bss .bss.*)
        *(COMMON)
    }

    kernel_end = .;
}
