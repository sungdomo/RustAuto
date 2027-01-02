/* GENERATED FILE -- DO NOT EDIT DIRECTLY.
 * Template:   bsp/common/ld/rh850-ram-hil.x.in
 * Parameters: bsp/common/ld/targets.json
 * Regenerate: python3 scripts/gen-bsp-linker-scripts.py
 */

/* RustAuto RAM-only HIL Linker Script for Rust std + panic=unwind on RH850/U2B24E
 * STRICTLY NO CODE FLASH / DATA FLASH OUTPUT: every PT_LOAD segment lives inside
 * CLUSTER_RAM (0xFE000000..0xFE040000) or LOCAL_RAM (0xFDE00000..0xFDE10000).
 */

MEMORY
{
  LOCAL_RAM   (rwx) : ORIGIN = 0xFDE00000, LENGTH = 64K
  CLUSTER_RAM (rwx) : ORIGIN = 0xFE000000, LENGTH = 256K
}

ENTRY(_start)

PROVIDE(__STACK_SIZE = 16K);
PROVIDE(__HEAP_SIZE  = 24K);
PROVIDE(__gp = ORIGIN(LOCAL_RAM) + 0x8000);
PROVIDE(__tp = ORIGIN(CLUSTER_RAM));
PROVIDE(__ep = ORIGIN(LOCAL_RAM));

SECTIONS
{
  .vectortable 0xFE000000 : ALIGN(512)
  {
    KEEP(*(.vectortable))
  } > CLUSTER_RAM

  .eiint_table : ALIGN(512)
  {
    __EIINT_TABLE = .;
    KEEP(*(.eiint_table .eiint_table.*))
  } > CLUSTER_RAM

  .text : ALIGN(4)
  {
    KEEP(*(.text._start))
    KEEP(*(.text.trap_table))
    KEEP(*(.text.hv_trap_table))
    *(.text .text.* .text_fast .text_fast.*)
  } > CLUSTER_RAM

  .rodata : ALIGN(4)
  {
    *(.rodata .rodata.* .srodata .srodata.*)
  } > CLUSTER_RAM

  .cal_overlay : ALIGN(4)
  {
    __CAL_OVERLAY_BEGIN = .;
    *(.cal_overlay .cal_overlay.*)
    . = ALIGN(4);
    __CAL_OVERLAY_END = .;
  } > CLUSTER_RAM
  __CAL_OVERLAY_LMA = LOADADDR(.cal_overlay);

  /* AUTOSAR MPU safety partition code & const sections (4-byte aligned) */

  .autosar_code_qm : ALIGN(4)
  {
    __AUTOSAR_CODE_QM_BEGIN = .;
    *(.autosar_code_qm .autosar_code_qm.*)
    . = ALIGN(4);
    __AUTOSAR_CODE_QM_END = .;
  } > CLUSTER_RAM

  .autosar_const_qm : ALIGN(4)
  {
    __AUTOSAR_CONST_QM_BEGIN = .;
    *(.autosar_const_qm .autosar_const_qm.*)
    . = ALIGN(4);
    __AUTOSAR_CONST_QM_END = .;
  } > CLUSTER_RAM

  .autosar_code_asil_a : ALIGN(4)
  {
    __AUTOSAR_CODE_ASIL_A_BEGIN = .;
    *(.autosar_code_asil_a .autosar_code_asil_a.*)
    . = ALIGN(4);
    __AUTOSAR_CODE_ASIL_A_END = .;
  } > CLUSTER_RAM

  .autosar_const_asil_a : ALIGN(4)
  {
    __AUTOSAR_CONST_ASIL_A_BEGIN = .;
    *(.autosar_const_asil_a .autosar_const_asil_a.*)
    . = ALIGN(4);
    __AUTOSAR_CONST_ASIL_A_END = .;
  } > CLUSTER_RAM

  .autosar_code_asil_b : ALIGN(4)
  {
    __AUTOSAR_CODE_ASIL_B_BEGIN = .;
    *(.autosar_code_asil_b .autosar_code_asil_b.*)
    . = ALIGN(4);
    __AUTOSAR_CODE_ASIL_B_END = .;
  } > CLUSTER_RAM

  .autosar_const_asil_b : ALIGN(4)
  {
    __AUTOSAR_CONST_ASIL_B_BEGIN = .;
    *(.autosar_const_asil_b .autosar_const_asil_b.*)
    . = ALIGN(4);
    __AUTOSAR_CONST_ASIL_B_END = .;
  } > CLUSTER_RAM

  .autosar_code_asil_c : ALIGN(4)
  {
    __AUTOSAR_CODE_ASIL_C_BEGIN = .;
    *(.autosar_code_asil_c .autosar_code_asil_c.*)
    . = ALIGN(4);
    __AUTOSAR_CODE_ASIL_C_END = .;
  } > CLUSTER_RAM

  .autosar_const_asil_c : ALIGN(4)
  {
    __AUTOSAR_CONST_ASIL_C_BEGIN = .;
    *(.autosar_const_asil_c .autosar_const_asil_c.*)
    . = ALIGN(4);
    __AUTOSAR_CONST_ASIL_C_END = .;
  } > CLUSTER_RAM

  .autosar_code_asil_d : ALIGN(4)
  {
    __AUTOSAR_CODE_ASIL_D_BEGIN = .;
    *(.autosar_code_asil_d .autosar_code_asil_d.*)
    . = ALIGN(4);
    __AUTOSAR_CODE_ASIL_D_END = .;
  } > CLUSTER_RAM

  .autosar_const_asil_d : ALIGN(4)
  {
    __AUTOSAR_CONST_ASIL_D_BEGIN = .;
    *(.autosar_const_asil_d .autosar_const_asil_d.*)
    . = ALIGN(4);
    __AUTOSAR_CONST_ASIL_D_END = .;
  } > CLUSTER_RAM

  .init_array : ALIGN(4)
  {
    PROVIDE_HIDDEN(__init_array_start = .);
    KEEP(*(SORT_BY_INIT_PRIORITY(.init_array.*) SORT_BY_INIT_PRIORITY(.ctors.*)))
    KEEP(*(.init_array .ctors))
    PROVIDE_HIDDEN(__init_array_end = .);
  } > CLUSTER_RAM

  .fini_array : ALIGN(4)
  {
    PROVIDE_HIDDEN(__fini_array_start = .);
    KEEP(*(SORT_BY_INIT_PRIORITY(.fini_array.*) SORT_BY_INIT_PRIORITY(.dtors.*)))
    KEEP(*(.fini_array .dtors))
    PROVIDE_HIDDEN(__fini_array_end = .);
  } > CLUSTER_RAM

  .gcc_except_table : ALIGN(4)
  {
    KEEP(*(.gcc_except_table .gcc_except_table.*))
  } > CLUSTER_RAM

  .eh_frame_hdr : ALIGN(4)
  {
    PROVIDE_HIDDEN(__eh_frame_hdr_start = .);
    KEEP(*(.eh_frame_hdr))
    PROVIDE_HIDDEN(__eh_frame_hdr_end = .);
  } > CLUSTER_RAM

  .eh_frame : ALIGN(4)
  {
    PROVIDE_HIDDEN(__eh_frame_start = .);
    KEEP(*(.eh_frame .eh_frame.*))
    LONG(0);
    PROVIDE_HIDDEN(__eh_frame_end = .);
  } > CLUSTER_RAM

  .hil_mailbox 0xFDE00000 (NOLOAD) : ALIGN(16)
  {
    __MAILBOX_BEGIN = .;
    KEEP(*(.hil_mailbox .hil_mailbox.*))
    . = __MAILBOX_BEGIN + 256;
    __MAILBOX_END = .;
  } > LOCAL_RAM

  __llvm_prf_names : ALIGN(8)
  {
    PROVIDE(__start___llvm_prf_names = .);
    KEEP(*(__llvm_prf_names))
    PROVIDE(__stop___llvm_prf_names = .);
  } > CLUSTER_RAM

  __llvm_prf_data : ALIGN(8)
  {
    PROVIDE(__start___llvm_prf_data = .);
    KEEP(*(__llvm_prf_data))
    PROVIDE(__stop___llvm_prf_data = .);
  } > CLUSTER_RAM

  .data : ALIGN(4)
  {
    __DATA_BEGIN = .;
    *(.data .data.*)
    *(.sdata .sdata.*)
    . = ALIGN(4);
    __DATA_END = .;
  } > LOCAL_RAM
  __DATA_LMA = LOADADDR(.data);

  .bss (NOLOAD) : ALIGN(4)
  {
    __BSS_BEGIN = .;
    *(.bss .bss.*)
    *(.sbss .sbss.*)
    *(COMMON)
    . = ALIGN(8);
  } > LOCAL_RAM

  __llvm_prf_cnts (NOLOAD) : ALIGN(8)
  {
    PROVIDE(__start___llvm_prf_cnts = .);
    KEEP(*(__llvm_prf_cnts))
    PROVIDE(__stop___llvm_prf_cnts = .);
  } > LOCAL_RAM

  __llvm_prf_bits (NOLOAD) : ALIGN(8)
  {
    PROVIDE(__start___llvm_prf_bits = .);
    KEEP(*(__llvm_prf_bits))
    PROVIDE(__stop___llvm_prf_bits = .);
    . = ALIGN(4);
    __BSS_END = .;
  } > LOCAL_RAM

  .heap (NOLOAD) : ALIGN(8)
  {
    __HEAP_BEGIN = .;
    . += __HEAP_SIZE;
    . = ALIGN(8);
    __HEAP_END = .;
  } > LOCAL_RAM

  .stack (NOLOAD) : ALIGN(8)
  {
    __STACK_END = .;
    . += __STACK_SIZE;
    . = ALIGN(8);
    __STACK_BEGIN = .;
  } > LOCAL_RAM

  /* Bound Local RAM ECC zeroing to zero-initialized LOCAL_RAM so rh850_crt0.s
   * zeroes .bss/.heap/.stack while preserving .hil_mailbox and RAM-loaded .data. */
  __LRAM_BEGIN = __BSS_BEGIN;
  __LRAM_END   = ORIGIN(LOCAL_RAM) + LENGTH(LOCAL_RAM);

  /* Shared multi-PE Cluster RAM initialized section (e.g. _SEGGER_RTT, g_rand_state) */
  .shared_data : ALIGN(4)
  {
    __SHARED_DATA_BEGIN = .;
    *(.shared_data .shared_data.*)
    . = ALIGN(4);
    __SHARED_DATA_END = .;
  } > CLUSTER_RAM
  __SHARED_DATA_LMA = LOADADDR(.shared_data);

  /* AUTOSAR MPU safety partition initialized data (4-byte aligned) */

  .autosar_data_qm : ALIGN(4)
  {
    __AUTOSAR_DATA_QM_BEGIN = .;
    *(.autosar_data_qm .autosar_data_qm.*)
    . = ALIGN(4);
    __AUTOSAR_DATA_QM_END = .;
  } > CLUSTER_RAM
  __AUTOSAR_DATA_QM_LMA = LOADADDR(.autosar_data_qm);

  .autosar_data_asil_a : ALIGN(4)
  {
    __AUTOSAR_DATA_ASIL_A_BEGIN = .;
    *(.autosar_data_asil_a .autosar_data_asil_a.*)
    . = ALIGN(4);
    __AUTOSAR_DATA_ASIL_A_END = .;
  } > CLUSTER_RAM
  __AUTOSAR_DATA_ASIL_A_LMA = LOADADDR(.autosar_data_asil_a);

  .autosar_data_asil_b : ALIGN(4)
  {
    __AUTOSAR_DATA_ASIL_B_BEGIN = .;
    *(.autosar_data_asil_b .autosar_data_asil_b.*)
    . = ALIGN(4);
    __AUTOSAR_DATA_ASIL_B_END = .;
  } > CLUSTER_RAM
  __AUTOSAR_DATA_ASIL_B_LMA = LOADADDR(.autosar_data_asil_b);

  .autosar_data_asil_c : ALIGN(4)
  {
    __AUTOSAR_DATA_ASIL_C_BEGIN = .;
    *(.autosar_data_asil_c .autosar_data_asil_c.*)
    . = ALIGN(4);
    __AUTOSAR_DATA_ASIL_C_END = .;
  } > CLUSTER_RAM
  __AUTOSAR_DATA_ASIL_C_LMA = LOADADDR(.autosar_data_asil_c);

  .autosar_data_asil_d : ALIGN(4)
  {
    __AUTOSAR_DATA_ASIL_D_BEGIN = .;
    *(.autosar_data_asil_d .autosar_data_asil_d.*)
    . = ALIGN(4);
    __AUTOSAR_DATA_ASIL_D_END = .;
  } > CLUSTER_RAM
  __AUTOSAR_DATA_ASIL_D_LMA = LOADADDR(.autosar_data_asil_d);

  /* Shared multi-PE Cluster RAM zero-initialized section (e.g. rustauto-atomic64 LOCKS) */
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

  /* Bound Cluster RAM ECC zeroing to zero-initialized CLUSTER_RAM while preserving .shared_data. */
  __CRAM_BEGIN = __SHARED_BSS_BEGIN;
  __CRAM_END   = ORIGIN(CLUSTER_RAM) + LENGTH(CLUSTER_RAM);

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

  /DISCARD/ :
  {
    *(.ARM.exidx*)
  }
}
