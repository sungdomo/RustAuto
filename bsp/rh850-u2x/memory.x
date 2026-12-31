/* GENERATED FILE -- DO NOT EDIT DIRECTLY.
 * Template:   bsp/common/ld/rh850-flash.x.in
 * Parameters: bsp/common/ld/targets.json
 * Regenerate: python3 scripts/gen-bsp-linker-scripts.py
 */

/* RustAuto LLD Linker Script Template for Renesas RH850/U2B (Multi-PE PE0..PE3) */
/* Memory map per RH850/U2B Group Hardware User's Manual Table 4.1 (Single Map).
 * CFLASH defaults to 6M (valid on U2B6/U2B10/U2B24; U2B10=10M, U2B24=24M).
 * LOCAL_RAM is the 64 KB self-mapped PE LRAM (0xFDE00000-0xFDE0FFFF) — each PE
 * accesses its own private Local RAM through this identical virtual window.
 * PE0_LRAM..PE3_LRAM provide global inter-PE views of each PE's Local RAM.
 * CLUSTER_RAM / CLUSTER1_RAM provide shared Cluster RAM across PEs. */

MEMORY
{
  CFLASH         (rx)  : ORIGIN = 0x00000000, LENGTH = 6M
  OPBT_AREA      (rx)  : ORIGIN = 0xFF320080, LENGTH = 32
  LOCAL_RAM      (rwx) : ORIGIN = 0xFDE00000, LENGTH = 64K
  PE0_LRAM       (rwx) : ORIGIN = 0xFDC00000, LENGTH = 64K
  PE1_LRAM       (rwx) : ORIGIN = 0xFDA00000, LENGTH = 64K
  PE2_LRAM       (rwx) : ORIGIN = 0xFD800000, LENGTH = 64K
  PE3_LRAM       (rwx) : ORIGIN = 0xFD600000, LENGTH = 64K
  CLUSTER_RAM    (rwx) : ORIGIN = 0xFE000000, LENGTH = 384K
  CLUSTER1_RAM   (rwx) : ORIGIN = 0xFE100000, LENGTH = 384K
}

ENTRY(_start)

PROVIDE(__STACK_SIZE = 16K);
PROVIDE(__HEAP_SIZE  = 64K);
__LRAM_BEGIN = ORIGIN(LOCAL_RAM);
__LRAM_END   = ORIGIN(LOCAL_RAM) + LENGTH(LOCAL_RAM);
__CRAM_BEGIN = ORIGIN(CLUSTER_RAM);
__CRAM_END   = ORIGIN(CLUSTER_RAM) + LENGTH(CLUSTER_RAM);

/* Renesas CC-RH cstart.asm register base symbols:
 *   r4 (__gp): Small Data Area global pointer
 *   r5 (__tp): Text / read-only constant base pointer
 *   r30 (__ep): Element pointer for short-offset tiny data (.tdata) */
PROVIDE(__gp = ORIGIN(LOCAL_RAM) + 0x8000);
PROVIDE(__tp = ORIGIN(CFLASH));
PROVIDE(__ep = ORIGIN(LOCAL_RAM));

SECTIONS
{
  /* Dedicated RH850/U2x Option Byte (OPBT0..OPBT7) region in CSA */
  .opbt : ALIGN(4)
  {
    KEEP(*(.opbt .option_bytes))
  } > OPBT_AREA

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

  .tdata (NOLOAD) : ALIGN(4)
  {
    __TDATA_BEGIN = .;
    *(.tdata .tdata.*)
    . = ALIGN(4);
    __TDATA_END = .;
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

  .stack (NOLOAD) : ALIGN(8)
  {
    __STACK_END = .;
    PROVIDE(___STACK_END = .);
    . += __STACK_SIZE;
    . = ALIGN(8);
    __STACK_BEGIN = .;
    PROVIDE(___STACK_BEGIN = .);
  } > LOCAL_RAM

  /* Shared multi-PE Cluster RAM sections */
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

  .heap (NOLOAD) : ALIGN(8)
  {
    __HEAP_BEGIN = .;
    PROVIDE(___HEAP_BEGIN = .);
    . += __HEAP_SIZE;
    . = ALIGN(8);
    __HEAP_END = .;
    PROVIDE(___HEAP_END = .);
  } > CLUSTER_RAM

  /DISCARD/ :
  {
    *(.ARM.exidx*)
  }
}
