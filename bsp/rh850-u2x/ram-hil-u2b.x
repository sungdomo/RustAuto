/* RustAuto RAM-only HIL Linker Script for Renesas RH850/U2B24E (PE0 self view)
 * STRICTLY NO CODE FLASH / DATA FLASH OUTPUT: every PT_LOAD segment lives inside
 * CLUSTER_RAM (0xFE000000..0xFE040000) or LOCAL_RAM (0xFDE00000..0xFDE10000).
 */

MEMORY
{
  LOCAL_RAM   (rwx) : ORIGIN = 0xFDE00000, LENGTH = 64K
  CLUSTER_RAM (rwx) : ORIGIN = 0xFE000000, LENGTH = 256K
}

ENTRY(_start)

__STACK_SIZE = 16K;
__LRAM_BEGIN = ORIGIN(LOCAL_RAM);
__LRAM_END   = ORIGIN(LOCAL_RAM) + LENGTH(LOCAL_RAM);
PROVIDE(__gp = ORIGIN(LOCAL_RAM) + 0x8000);

SECTIONS
{
  .vectortable 0xFE000000 : ALIGN(512)
  {
    KEEP(*(.vectortable))
    KEEP(*(.eiint_table))
  } > CLUSTER_RAM

  .text : ALIGN(4)
  {
    KEEP(*(.text._start))
    KEEP(*(.text.trap_table))
    KEEP(*(.text.hv_trap_table))
    *(.text .text.*)
  } > CLUSTER_RAM

  .rodata : ALIGN(4)
  {
    *(.rodata .rodata.*)
  } > CLUSTER_RAM

  .hil_mailbox 0xFDE00000 (NOLOAD) : ALIGN(16)
  {
    __MAILBOX_BEGIN = .;
    KEEP(*(.hil_mailbox .hil_mailbox.*))
    . = __MAILBOX_BEGIN + 256;
    __MAILBOX_END = .;
  } > LOCAL_RAM

  .data : ALIGN(4)
  {
    __DATA_BEGIN = .;
    *(.data .data.*)
    *(.sdata .sdata.*)
    __DATA_END = .;
  } > LOCAL_RAM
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
