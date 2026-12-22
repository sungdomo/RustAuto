/* RustAuto RAM-only HIL Linker Script for Infineon AURIX TC4D9XP (Core 0, TC1.8) */
/* Places code/rodata in PSPR0 and mailbox/data/bss/CSA/stack in upper DSPR0.     */
/* Zero sections are placed in PFLASH (0x8000_0000 / 0xA000_0000).                */

MEMORY
{
  PSPR0 (rwx) : ORIGIN = 0x70100000, LENGTH = 64K
  DSPR0 (rwx) : ORIGIN = 0x70030000, LENGTH = 32K
}

ENTRY(_start)

__CSA_SIZE   = 8K;  /* Must be a multiple of 64 bytes */
__STACK_SIZE = 4K;

SECTIONS
{
  .text : ALIGN(4)
  {
    KEEP(*(.text._start))
    . = ALIGN(256);
    KEEP(*(.text.trap_table))
    . = ALIGN(256);
    KEEP(*(.text.hv_trap_table))
    *(.text .text.*)
  } > PSPR0

  .rodata : ALIGN(4)
  {
    *(.rodata .rodata.*)
  } > PSPR0

  .mailbox (NOLOAD) : ALIGN(64)
  {
    __MAILBOX_BEGIN = .;
    . += 128;
    __MAILBOX_END = .;
  } > DSPR0

  .sdata : ALIGN(4)
  {
    __SDATA_BEGIN = .;
    _SMALL_DATA_ = .;
    *(.sdata .sdata.*)
    __SDATA_END = .;
  } > DSPR0

  .sbss (NOLOAD) : ALIGN(4)
  {
    __SBSS_BEGIN = .;
    *(.sbss .sbss.*)
    __SBSS_END = .;
  } > DSPR0

  .data : ALIGN(4)
  {
    __DATA_BEGIN = .;
    *(.data .data.*)
    __DATA_END = .;
  } > DSPR0

  .bss (NOLOAD) : ALIGN(4)
  {
    __BSS_BEGIN = .;
    *(.bss .bss.*)
    *(COMMON)
    __BSS_END = .;
  } > DSPR0
  __ALL_BSS_BEGIN = __SBSS_BEGIN;

  /* Hardware Context Save Area (CSA): strictly 64-byte aligned */
  .csa (NOLOAD) : ALIGN(64)
  {
    __CSA_BEGIN = .;
    . += __CSA_SIZE;
    . = ALIGN(64);
    __CSA_END = .;
  } > DSPR0

  .stack (NOLOAD) : ALIGN(8)
  {
    __STACK_END = .;
    . += __STACK_SIZE;
    . = ALIGN(8);
    __STACK_BEGIN = .;
  } > DSPR0

  /DISCARD/ :
  {
    *(.eh_frame*)
    *(.ARM.exidx*)
  }
}
