ENTRY(_start)

SECTIONS
{
    /* アプリは、仮想アドレスの後半に置く。 */
    . = 0xffff800000000000;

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
