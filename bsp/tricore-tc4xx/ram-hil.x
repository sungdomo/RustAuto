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
__HEAP_SIZE  = 4K;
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

  .sdata2 : ALIGN(4)
  {
    _SMALL_DATA2_ = .;
    *(.sdata2 .sdata2.* .srodata .srodata.* .zrodata .zrodata.*)
  } > PSPR0

  .init_array : ALIGN(4)
  {
    __init_array_start = .;
    KEEP(*(SORT_BY_INIT_PRIORITY(.init_array.*)))
    KEEP(*(.init_array))
    __init_array_end = .;
  } > PSPR0

  .fini_array : ALIGN(4)
  {
    __fini_array_start = .;
    KEEP(*(SORT_BY_INIT_PRIORITY(.fini_array.*)))
    KEEP(*(.fini_array))
    __fini_array_end = .;
  } > PSPR0

  .gcc_except_table : ALIGN(4)
  {
    KEEP(*(.gcc_except_table .gcc_except_table.*))
  } > PSPR0

  .eh_frame_hdr : ALIGN(4)
  {
    PROVIDE_HIDDEN(__eh_frame_hdr_start = .);
    KEEP(*(.eh_frame_hdr))
    PROVIDE_HIDDEN(__eh_frame_hdr_end = .);
  } > PSPR0

  .eh_frame : ALIGN(4)
  {
    PROVIDE_HIDDEN(__eh_frame_start = .);
    KEEP(*(.eh_frame .eh_frame.*))
    LONG(0);
    PROVIDE_HIDDEN(__eh_frame_end = .);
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

  .sdata3 : ALIGN(4)
  {
    _SMALL_DATA3_ = .;
    *(.sdata3 .sdata3.* .a8data .a8data.*)
  } > DSPR0

  .sbss3 (NOLOAD) : ALIGN(4)
  {
    *(.sbss3 .sbss3.*)
  } > DSPR0

  .sdata4 : ALIGN(4)
  {
    _SMALL_DATA4_ = .;
    *(.sdata4 .sdata4.* .a9data .a9data.*)
  } > DSPR0

  .sbss4 (NOLOAD) : ALIGN(4)
  {
    *(.sbss4 .sbss4.*)
  } > DSPR0

  .heap (NOLOAD) : ALIGN(8)
  {
    __HEAP_BEGIN = .;
    . += __HEAP_SIZE;
    . = ALIGN(8);
    __HEAP_END = .;
  } > DSPR0

  __llvm_prf_names : ALIGN(8)
  {
    PROVIDE(__start___llvm_prf_names = .);
    KEEP(*(__llvm_prf_names))
    PROVIDE(__stop___llvm_prf_names = .);
  } > PSPR0

  __llvm_prf_data : ALIGN(8)
  {
    PROVIDE(__start___llvm_prf_data = .);
    KEEP(*(__llvm_prf_data))
    PROVIDE(__stop___llvm_prf_data = .);
  } > DSPR0

  __llvm_prf_cnts : ALIGN(8)
  {
    PROVIDE(__start___llvm_prf_cnts = .);
    KEEP(*(__llvm_prf_cnts))
    PROVIDE(__stop___llvm_prf_cnts = .);
  } > DSPR0

  __llvm_prf_bits : ALIGN(8)
  {
    PROVIDE(__start___llvm_prf_bits = .);
    KEEP(*(__llvm_prf_bits))
    PROVIDE(__stop___llvm_prf_bits = .);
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
    *(.ARM.exidx*)
  }
}
