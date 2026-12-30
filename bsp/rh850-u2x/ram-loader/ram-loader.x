/* RustAuto Resident RAM-Loader Linker Script for Renesas RH850/U2B24-E.
 *
 * Lives in Code Flash (0x0000_0000..0x0004_0000) and keeps all loader RAM
 * state in LOADER_RAM (0xFE08_0000..0xFE09_0000), strictly disjoint from the
 * HIL payload windows:
 *   - LOCAL_RAM   0xFDE0_0000..0xFDE1_0000
 *   - CLUSTER_RAM 0xFE00_0000..0xFE04_0000
 *
 * STRICTLY NO OPBT / Configuration Setting Area output (safe for rfp-cli).
 */

MEMORY
{
  CFLASH     (rx)  : ORIGIN = 0x00000000, LENGTH = 256K
  LOADER_RAM (rwx) : ORIGIN = 0xFE080000, LENGTH = 64K
}

ENTRY(_start)

PROVIDE(__STACK_SIZE = 16K);
PROVIDE(__gp = ORIGIN(LOADER_RAM) + 0x8000);

SECTIONS
{
  .vectortable 0x00000000 : ALIGN(512)
  {
    KEEP(*(.vectortable))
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
    . = ALIGN(4);
    __DATA_END = .;
  } > LOADER_RAM AT > CFLASH
  __DATA_LMA = LOADADDR(.data);

  .bss (NOLOAD) : ALIGN(4)
  {
    __BSS_BEGIN = .;
    *(.bss .bss.*)
    *(.sbss .sbss.*)
    *(COMMON)
    . = ALIGN(4);
    __BSS_END = .;
  } > LOADER_RAM

  .stack (NOLOAD) : ALIGN(8)
  {
    __STACK_END = .;
    . += __STACK_SIZE;
    . = ALIGN(8);
    __STACK_BEGIN = .;
  } > LOADER_RAM

  /DISCARD/ :
  {
    *(.comment)
    *(.note*)
  }
}
