/* RustAuto LLD Linker Script Template for Renesas RH850/U2x (PE0) */
/* Representative memory layout; adjust sizes per U2A / U2B / F1KM variant. */

MEMORY
{
  CFLASH     (rx)  : ORIGIN = 0x00000000, LENGTH = 4M
  LOCAL_RAM  (rwx) : ORIGIN = 0xFEDE0000, LENGTH = 128K
  GLOBAL_RAM (rwx) : ORIGIN = 0xFE000000, LENGTH = 512K
}

ENTRY(_start)

__STACK_SIZE = 16K;

SECTIONS
{
  .vectortable 0x00000000 : ALIGN(512)
  {
    KEEP(*(.vectortable))
    KEEP(*(.eiint_table))
  } > CFLASH

  .text : ALIGN(4)
  {
    KEEP(*(.text._start))
    *(.text .text.*)
  } > CFLASH

  .rodata : ALIGN(4)
  {
    *(.rodata .rodata.*)
  } > CFLASH

  .data : ALIGN(4)
  {
    __DATA_BEGIN = .;
    *(.data .data.*)
    *(.sdata .sdata.*)
    __DATA_END = .;
  } > LOCAL_RAM AT > CFLASH
  __DATA_LMA = LOADADDR(.data);

  .bss (NOLOAD) : ALIGN(4)
  {
    __BSS_BEGIN = .;
    *(.bss .bss.*)
    *(.sbss .sbss.*)
    *(COMMON)
    __BSS_END = .;
  } > LOCAL_RAM

  .stack (NOLOAD) : ALIGN(8)
  {
    __STACK_END = .;
    . += __STACK_SIZE;
    . = ALIGN(8);
    __STACK_BEGIN = .;
  } > LOCAL_RAM

  /DISCARD/ :
  {
    *(.eh_frame*)
  }
}
