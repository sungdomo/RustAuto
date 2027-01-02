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
__CRAM1_BEGIN = ORIGIN(CLUSTER1_RAM);
__CRAM1_END   = ORIGIN(CLUSTER1_RAM) + LENGTH(CLUSTER1_RAM);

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
    *(.text .text.* .text_fast .text_fast.*)
  } > CFLASH

  .rodata : ALIGN(4)
  {
    *(.rodata .rodata.* .srodata .srodata.*)
  } > CFLASH

  .cal_overlay : ALIGN(4)
  {
    __CAL_OVERLAY_BEGIN = .;
    *(.cal_overlay .cal_overlay.*)
    . = ALIGN(4);
    __CAL_OVERLAY_END = .;
  } > CFLASH
  __CAL_OVERLAY_LMA = LOADADDR(.cal_overlay);

  /* AUTOSAR MPU safety partition code & const sections (4-byte aligned) */

  .autosar_code_qm : ALIGN(4)
  {
    __AUTOSAR_CODE_QM_BEGIN = .;
    *(.autosar_code_qm .autosar_code_qm.*)
    . = ALIGN(4);
    __AUTOSAR_CODE_QM_END = .;
  } > CFLASH

  .autosar_const_qm : ALIGN(4)
  {
    __AUTOSAR_CONST_QM_BEGIN = .;
    *(.autosar_const_qm .autosar_const_qm.*)
    . = ALIGN(4);
    __AUTOSAR_CONST_QM_END = .;
  } > CFLASH

  .autosar_code_asil_a : ALIGN(4)
  {
    __AUTOSAR_CODE_ASIL_A_BEGIN = .;
    *(.autosar_code_asil_a .autosar_code_asil_a.*)
    . = ALIGN(4);
    __AUTOSAR_CODE_ASIL_A_END = .;
  } > CFLASH

  .autosar_const_asil_a : ALIGN(4)
  {
    __AUTOSAR_CONST_ASIL_A_BEGIN = .;
    *(.autosar_const_asil_a .autosar_const_asil_a.*)
    . = ALIGN(4);
    __AUTOSAR_CONST_ASIL_A_END = .;
  } > CFLASH

  .autosar_code_asil_b : ALIGN(4)
  {
    __AUTOSAR_CODE_ASIL_B_BEGIN = .;
    *(.autosar_code_asil_b .autosar_code_asil_b.*)
    . = ALIGN(4);
    __AUTOSAR_CODE_ASIL_B_END = .;
  } > CFLASH

  .autosar_const_asil_b : ALIGN(4)
  {
    __AUTOSAR_CONST_ASIL_B_BEGIN = .;
    *(.autosar_const_asil_b .autosar_const_asil_b.*)
    . = ALIGN(4);
    __AUTOSAR_CONST_ASIL_B_END = .;
  } > CFLASH

  .autosar_code_asil_c : ALIGN(4)
  {
    __AUTOSAR_CODE_ASIL_C_BEGIN = .;
    *(.autosar_code_asil_c .autosar_code_asil_c.*)
    . = ALIGN(4);
    __AUTOSAR_CODE_ASIL_C_END = .;
  } > CFLASH

  .autosar_const_asil_c : ALIGN(4)
  {
    __AUTOSAR_CONST_ASIL_C_BEGIN = .;
    *(.autosar_const_asil_c .autosar_const_asil_c.*)
    . = ALIGN(4);
    __AUTOSAR_CONST_ASIL_C_END = .;
  } > CFLASH

  .autosar_code_asil_d : ALIGN(4)
  {
    __AUTOSAR_CODE_ASIL_D_BEGIN = .;
    *(.autosar_code_asil_d .autosar_code_asil_d.*)
    . = ALIGN(4);
    __AUTOSAR_CODE_ASIL_D_END = .;
  } > CFLASH

  .autosar_const_asil_d : ALIGN(4)
  {
    __AUTOSAR_CONST_ASIL_D_BEGIN = .;
    *(.autosar_const_asil_d .autosar_const_asil_d.*)
    . = ALIGN(4);
    __AUTOSAR_CONST_ASIL_D_END = .;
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

  /* AUTOSAR MPU safety partition initialized data (4-byte aligned) */

  .autosar_data_qm : ALIGN(4)
  {
    __AUTOSAR_DATA_QM_BEGIN = .;
    *(.autosar_data_qm .autosar_data_qm.*)
    . = ALIGN(4);
    __AUTOSAR_DATA_QM_END = .;
  } > CLUSTER_RAM AT > CFLASH
  __AUTOSAR_DATA_QM_LMA = LOADADDR(.autosar_data_qm);

  .autosar_data_asil_a : ALIGN(4)
  {
    __AUTOSAR_DATA_ASIL_A_BEGIN = .;
    *(.autosar_data_asil_a .autosar_data_asil_a.*)
    . = ALIGN(4);
    __AUTOSAR_DATA_ASIL_A_END = .;
  } > CLUSTER_RAM AT > CFLASH
  __AUTOSAR_DATA_ASIL_A_LMA = LOADADDR(.autosar_data_asil_a);

  .autosar_data_asil_b : ALIGN(4)
  {
    __AUTOSAR_DATA_ASIL_B_BEGIN = .;
    *(.autosar_data_asil_b .autosar_data_asil_b.*)
    . = ALIGN(4);
    __AUTOSAR_DATA_ASIL_B_END = .;
  } > CLUSTER_RAM AT > CFLASH
  __AUTOSAR_DATA_ASIL_B_LMA = LOADADDR(.autosar_data_asil_b);

  .autosar_data_asil_c : ALIGN(4)
  {
    __AUTOSAR_DATA_ASIL_C_BEGIN = .;
    *(.autosar_data_asil_c .autosar_data_asil_c.*)
    . = ALIGN(4);
    __AUTOSAR_DATA_ASIL_C_END = .;
  } > CLUSTER_RAM AT > CFLASH
  __AUTOSAR_DATA_ASIL_C_LMA = LOADADDR(.autosar_data_asil_c);

  .autosar_data_asil_d : ALIGN(4)
  {
    __AUTOSAR_DATA_ASIL_D_BEGIN = .;
    *(.autosar_data_asil_d .autosar_data_asil_d.*)
    . = ALIGN(4);
    __AUTOSAR_DATA_ASIL_D_END = .;
  } > CLUSTER_RAM AT > CFLASH
  __AUTOSAR_DATA_ASIL_D_LMA = LOADADDR(.autosar_data_asil_d);

  .shared_bss (NOLOAD) : ALIGN(4)
  {
    __SHARED_BSS_BEGIN = .;
    *(.shared_bss .shared_bss.*)
    . = ALIGN(4);
    __SHARED_BSS_END = .;
  } > CLUSTER_RAM

  /* AUTOSAR MPU safety partition zero-initialized BSS (4-byte aligned) */

  .autosar_bss_qm (NOLOAD) : ALIGN(4)
  {
    __AUTOSAR_BSS_QM_BEGIN = .;
    *(.autosar_bss_qm .autosar_bss_qm.*)
    . = ALIGN(4);
    __AUTOSAR_BSS_QM_END = .;
  } > CLUSTER_RAM

  .autosar_bss_asil_a (NOLOAD) : ALIGN(4)
  {
    __AUTOSAR_BSS_ASIL_A_BEGIN = .;
    *(.autosar_bss_asil_a .autosar_bss_asil_a.*)
    . = ALIGN(4);
    __AUTOSAR_BSS_ASIL_A_END = .;
  } > CLUSTER_RAM

  .autosar_bss_asil_b (NOLOAD) : ALIGN(4)
  {
    __AUTOSAR_BSS_ASIL_B_BEGIN = .;
    *(.autosar_bss_asil_b .autosar_bss_asil_b.*)
    . = ALIGN(4);
    __AUTOSAR_BSS_ASIL_B_END = .;
  } > CLUSTER_RAM

  .autosar_bss_asil_c (NOLOAD) : ALIGN(4)
  {
    __AUTOSAR_BSS_ASIL_C_BEGIN = .;
    *(.autosar_bss_asil_c .autosar_bss_asil_c.*)
    . = ALIGN(4);
    __AUTOSAR_BSS_ASIL_C_END = .;
  } > CLUSTER_RAM

  .autosar_bss_asil_d (NOLOAD) : ALIGN(4)
  {
    __AUTOSAR_BSS_ASIL_D_BEGIN = .;
    *(.autosar_bss_asil_d .autosar_bss_asil_d.*)
    . = ALIGN(4);
    __AUTOSAR_BSS_ASIL_D_END = .;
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

  /* AUTOSAR MPU safety partition non-initialized RAM (4-byte aligned, preserved on warm reset) */

  .autosar_noinit_qm (NOLOAD) : ALIGN(4)
  {
    __AUTOSAR_NOINIT_QM_BEGIN = .;
    *(.autosar_noinit_qm .autosar_noinit_qm.*)
    . = ALIGN(4);
    __AUTOSAR_NOINIT_QM_END = .;
  } > CLUSTER_RAM

  .autosar_noinit_asil_a (NOLOAD) : ALIGN(4)
  {
    __AUTOSAR_NOINIT_ASIL_A_BEGIN = .;
    *(.autosar_noinit_asil_a .autosar_noinit_asil_a.*)
    . = ALIGN(4);
    __AUTOSAR_NOINIT_ASIL_A_END = .;
  } > CLUSTER_RAM

  .autosar_noinit_asil_b (NOLOAD) : ALIGN(4)
  {
    __AUTOSAR_NOINIT_ASIL_B_BEGIN = .;
    *(.autosar_noinit_asil_b .autosar_noinit_asil_b.*)
    . = ALIGN(4);
    __AUTOSAR_NOINIT_ASIL_B_END = .;
  } > CLUSTER_RAM

  .autosar_noinit_asil_c (NOLOAD) : ALIGN(4)
  {
    __AUTOSAR_NOINIT_ASIL_C_BEGIN = .;
    *(.autosar_noinit_asil_c .autosar_noinit_asil_c.*)
    . = ALIGN(4);
    __AUTOSAR_NOINIT_ASIL_C_END = .;
  } > CLUSTER_RAM

  .autosar_noinit_asil_d (NOLOAD) : ALIGN(4)
  {
    __AUTOSAR_NOINIT_ASIL_D_BEGIN = .;
    *(.autosar_noinit_asil_d .autosar_noinit_asil_d.*)
    . = ALIGN(4);
    __AUTOSAR_NOINIT_ASIL_D_END = .;
  } > CLUSTER_RAM
  __CRAM_NOINIT_BEGIN = __NOINIT_BEGIN;
  __CRAM_NOINIT_END   = __AUTOSAR_NOINIT_ASIL_D_END;

  .heap (NOLOAD) : ALIGN(8)
  {
    __HEAP_BEGIN = .;
    PROVIDE(___HEAP_BEGIN = .);
    . += __HEAP_SIZE;
    . = ALIGN(8);
    __HEAP_END = .;
    PROVIDE(___HEAP_END = .);
  } > CLUSTER_RAM
  __LOCAL_RAM_USED = ALIGN(__STACK_BEGIN - ORIGIN(LOCAL_RAM), 8);

  /* Per-PE global Local RAM views (PE0_LRAM..PE3_LRAM) placed after self-mapped LOCAL_RAM usage */
  .data_pe0 (ORIGIN(PE0_LRAM) + __LOCAL_RAM_USED) : ALIGN(4)
  {
    __DATA_PE0_BEGIN = .;
    *(.data_pe0 .data_pe0.*)
    . = ALIGN(4);
    __DATA_PE0_END = .;
  } > PE0_LRAM AT > CFLASH
  __DATA_PE0_LMA = LOADADDR(.data_pe0);

  .bss_pe0 (NOLOAD) : ALIGN(4)
  {
    __BSS_PE0_BEGIN = .;
    *(.bss_pe0 .bss_pe0.*)
    . = ALIGN(4);
    __BSS_PE0_END = .;
  } > PE0_LRAM

  .data_pe1 (ORIGIN(PE1_LRAM) + __LOCAL_RAM_USED) : ALIGN(4)
  {
    __DATA_PE1_BEGIN = .;
    *(.data_pe1 .data_pe1.*)
    . = ALIGN(4);
    __DATA_PE1_END = .;
  } > PE1_LRAM AT > CFLASH
  __DATA_PE1_LMA = LOADADDR(.data_pe1);

  .bss_pe1 (NOLOAD) : ALIGN(4)
  {
    __BSS_PE1_BEGIN = .;
    *(.bss_pe1 .bss_pe1.*)
    . = ALIGN(4);
    __BSS_PE1_END = .;
  } > PE1_LRAM

  .data_pe2 (ORIGIN(PE2_LRAM) + __LOCAL_RAM_USED) : ALIGN(4)
  {
    __DATA_PE2_BEGIN = .;
    *(.data_pe2 .data_pe2.*)
    . = ALIGN(4);
    __DATA_PE2_END = .;
  } > PE2_LRAM AT > CFLASH
  __DATA_PE2_LMA = LOADADDR(.data_pe2);

  .bss_pe2 (NOLOAD) : ALIGN(4)
  {
    __BSS_PE2_BEGIN = .;
    *(.bss_pe2 .bss_pe2.*)
    . = ALIGN(4);
    __BSS_PE2_END = .;
  } > PE2_LRAM

  .data_pe3 (ORIGIN(PE3_LRAM) + __LOCAL_RAM_USED) : ALIGN(4)
  {
    __DATA_PE3_BEGIN = .;
    *(.data_pe3 .data_pe3.*)
    . = ALIGN(4);
    __DATA_PE3_END = .;
  } > PE3_LRAM AT > CFLASH
  __DATA_PE3_LMA = LOADADDR(.data_pe3);

  .bss_pe3 (NOLOAD) : ALIGN(4)
  {
    __BSS_PE3_BEGIN = .;
    *(.bss_pe3 .bss_pe3.*)
    . = ALIGN(4);
    __BSS_PE3_END = .;
  } > PE3_LRAM

  /* Secondary shared Cluster RAM (CLUSTER1_RAM) sections */
  .cluster1_data : ALIGN(4)
  {
    __CLUSTER1_DATA_BEGIN = .;
    *(.cluster1_data .cluster1_data.*)
    . = ALIGN(4);
    __CLUSTER1_DATA_END = .;
  } > CLUSTER1_RAM AT > CFLASH
  __CLUSTER1_DATA_LMA = LOADADDR(.cluster1_data);

  .cluster1_bss (NOLOAD) : ALIGN(4)
  {
    __CLUSTER1_BSS_BEGIN = .;
    *(.cluster1_bss .cluster1_bss.*)
    . = ALIGN(4);
    __CLUSTER1_BSS_END = .;
  } > CLUSTER1_RAM

  .cluster1_noinit (NOLOAD) : ALIGN(4)
  {
    __CLUSTER1_NOINIT_BEGIN = .;
    *(.cluster1_noinit .cluster1_noinit.*)
    . = ALIGN(4);
    __CLUSTER1_NOINIT_END = .;
  } > CLUSTER1_RAM

  /DISCARD/ :
  {
    *(.ARM.exidx*)
  }
}
