ENTRY(kernel_main)

SECTIONS
{
    /* QEMU のメモリマップでは、1MiB 付近が空きメモリになりやすい。 */
    . = 1M;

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
}
