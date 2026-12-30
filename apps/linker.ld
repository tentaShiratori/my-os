ENTRY(_start)

SECTIONS
{
    /* 第18章では、いったん 0 番地に置く前提でリンクする。 */
    . = 0;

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
