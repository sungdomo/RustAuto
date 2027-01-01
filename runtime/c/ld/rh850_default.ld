/* GENERATED FILE -- DO NOT EDIT DIRECTLY.
 * Template:   bsp/common/ld/rh850-flash.x.in
 * Parameters: bsp/common/ld/targets.json
 * Regenerate: python3 scripts/gen-bsp-linker-scripts.py
 */

/* RustAuto Standalone C/C++17 Default Linker Script for Renesas RH850/U2B (PE0 self view) */

MEMORY
{
  CFLASH         (rx)  : ORIGIN = 0x00000000, LENGTH = 6M
  LOCAL_RAM      (rwx) : ORIGIN = 0xFDE00000, LENGTH = 64K
  CLUSTER_RAM    (rwx) : ORIGIN = 0xFE000000, LENGTH = 384K
}

ENTRY(_start)
EXTERN(_start)

PROVIDE(__STACK_SIZE = 16K);
PROVIDE(__HEAP_SIZE  = 64K);
__LRAM_BEGIN = ORIGIN(LOCAL_RAM);
__LRAM_END   = ORIGIN(LOCAL_RAM) + LENGTH(LOCAL_RAM);
__CRAM_BEGIN = ORIGIN(CLUSTER_RAM);
__CRAM_END   = ORIGIN(CLUSTER_RAM) + LENGTH(CLUSTER_RAM);
PROVIDE(__gp = ORIGIN(LOCAL_RAM) + 0x8000);
PROVIDE(__tp = ORIGIN(CFLASH));
PROVIDE(__ep = ORIGIN(LOCAL_RAM));

SECTIONS
{
  .vectortable 0x00000000 : ALIGN(512)
  {
    KEEP(*(.vectortable))
  } > CFLASH

  .eiint_table : ALIGN(512)
  {
    __EIINT_TABLE = .;
    KEEP(*(.eiint_table .eiint_table.*))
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

  .init_array : ALIGN(4)
  {
    PROVIDE_HIDDEN(__init_array_start = .);
    PROVIDE_HIDDEN(___init_array_start = .);
    KEEP(*(SORT_BY_INIT_PRIORITY(.init_array.*) SORT_BY_INIT_PRIORITY(.ctors.*)))
    KEEP(*(.init_array .ctors))
    PROVIDE_HIDDEN(__init_array_end = .);
    PROVIDE_HIDDEN(___init_array_end = .);
  } > CFLASH

  .fini_array : ALIGN(4)
  {
    PROVIDE_HIDDEN(__fini_array_start = .);
    PROVIDE_HIDDEN(___fini_array_start = .);
    KEEP(*(SORT_BY_INIT_PRIORITY(.fini_array.*) SORT_BY_INIT_PRIORITY(.dtors.*)))
    KEEP(*(.fini_array .dtors))
    PROVIDE_HIDDEN(__fini_array_end = .);
    PROVIDE_HIDDEN(___fini_array_end = .);
  } > CFLASH

  .gcc_except_table : ALIGN(4)
  {
    KEEP(*(.gcc_except_table .gcc_except_table.*))
  } > CFLASH

  .eh_frame_hdr : ALIGN(4)
  {
    PROVIDE_HIDDEN(__eh_frame_hdr_start = .);
    PROVIDE_HIDDEN(___eh_frame_hdr_start = .);
    KEEP(*(.eh_frame_hdr))
    PROVIDE_HIDDEN(__eh_frame_hdr_end = .);
    PROVIDE_HIDDEN(___eh_frame_hdr_end = .);
  } > CFLASH

  .eh_frame : ALIGN(4)
  {
    PROVIDE_HIDDEN(__eh_frame_start = .);
    PROVIDE_HIDDEN(___eh_frame_start = .);
    KEEP(*(.eh_frame .eh_frame.*))
    LONG(0);
    PROVIDE_HIDDEN(__eh_frame_end = .);
    PROVIDE_HIDDEN(___eh_frame_end = .);
  } > CFLASH

  __llvm_prf_names : ALIGN(8)
  {
    PROVIDE(__start___llvm_prf_names = .);
    PROVIDE(___start___llvm_prf_names = .);
    KEEP(*(__llvm_prf_names))
    PROVIDE(__stop___llvm_prf_names = .);
    PROVIDE(___stop___llvm_prf_names = .);
  } > CFLASH

  __llvm_prf_data : ALIGN(8)
  {
    PROVIDE(__start___llvm_prf_data = .);
    PROVIDE(___start___llvm_prf_data = .);
    KEEP(*(__llvm_prf_data))
    PROVIDE(__stop___llvm_prf_data = .);
    PROVIDE(___stop___llvm_prf_data = .);
  } > CFLASH

  __llvm_prf_cnts (NOLOAD) : ALIGN(8)
  {
    PROVIDE(__start___llvm_prf_cnts = .);
    PROVIDE(___start___llvm_prf_cnts = .);
    KEEP(*(__llvm_prf_cnts))
    PROVIDE(__stop___llvm_prf_cnts = .);
    PROVIDE(___stop___llvm_prf_cnts = .);
  } > LOCAL_RAM

  __llvm_prf_bits (NOLOAD) : ALIGN(8)
  {
    PROVIDE(__start___llvm_prf_bits = .);
    PROVIDE(___start___llvm_prf_bits = .);
    KEEP(*(__llvm_prf_bits))
    PROVIDE(__stop___llvm_prf_bits = .);
    PROVIDE(___stop___llvm_prf_bits = .);
  } > LOCAL_RAM

  .data : ALIGN(4)
  {
    __DATA_BEGIN = .;
    *(.data .data.*)
    *(.sdata .sdata.*)
    . = ALIGN(4);
    __DATA_END = .;
  } > LOCAL_RAM AT > CFLASH
  __DATA_LMA = LOADADDR(.data);

  .bss (NOLOAD) : ALIGN(4)
  {
    __BSS_BEGIN = .;
    *(.bss .bss.*)
    *(.sbss .sbss.*)
    *(COMMON)
    . = ALIGN(4);
    __BSS_END = .;
  } > LOCAL_RAM

  .shared_data : ALIGN(4)
  {
    __SHARED_DATA_BEGIN = .;
    *(.shared_data .shared_data.*)
    . = ALIGN(4);
    __SHARED_DATA_END = .;
  } > CLUSTER_RAM AT > CFLASH
  __SHARED_DATA_LMA = LOADADDR(.shared_data);

  .shared_bss (NOLOAD) : ALIGN(4)
  {
    __SHARED_BSS_BEGIN = .;
    *(.shared_bss .shared_bss.*)
    . = ALIGN(4);
    __SHARED_BSS_END = .;
  } > CLUSTER_RAM

  .noinit (NOLOAD) : ALIGN(4)
  {
    __NOINIT_BEGIN = .;
    *(.noinit .noinit.*)
    . = ALIGN(4);
    __NOINIT_END = .;
  } > CLUSTER_RAM

  .shared_noinit (NOLOAD) : ALIGN(4)
  {
    __SHARED_NOINIT_BEGIN = .;
    *(.shared_noinit .shared_noinit.*)
    . = ALIGN(4);
    __SHARED_NOINIT_END = .;
  } > CLUSTER_RAM
  __CRAM_NOINIT_BEGIN = __NOINIT_BEGIN;
  __CRAM_NOINIT_END   = __SHARED_NOINIT_END;

  .heap (NOLOAD) : ALIGN(8)
  {
    __HEAP_BEGIN = .;
    PROVIDE(___HEAP_BEGIN = .);
    . += __HEAP_SIZE;
    . = ALIGN(8);
    __HEAP_END = .;
    PROVIDE(___HEAP_END = .);
  } > CLUSTER_RAM

  .stack (NOLOAD) : ALIGN(8)
  {
    __STACK_END = .;
    PROVIDE(___STACK_END = .);
    . += __STACK_SIZE;
    . = ALIGN(8);
    __STACK_BEGIN = .;
    PROVIDE(___STACK_BEGIN = .);
  } > LOCAL_RAM

  /DISCARD/ :
  {
    *(.ARM.exidx*)
  }
}
