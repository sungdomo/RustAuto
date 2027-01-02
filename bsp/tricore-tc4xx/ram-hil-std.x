/* GENERATED FILE -- DO NOT EDIT DIRECTLY.
 * Template:   bsp/common/ld/tricore-ram-hil.x.in
 * Parameters: bsp/common/ld/targets.json
 * Regenerate: python3 scripts/gen-bsp-linker-scripts.py
 */

/* RustAuto RAM-only HIL Linker Script for Rust std + panic=unwind on TC4D9XP */
/* Places .text in PSPR0 (64 KiB) and rodata/EH/data/bss/CSA/heap/stack in    */
/* DSPR0_DATA (128 KiB), with a fixed 128B mailbox at 0x7003_0000.             */
/* Zero sections are placed in PFLASH (0x8000_0000 / 0xA000_0000).             */

MEMORY
{
  PSPR0          (rwx) : ORIGIN = 0x70100000, LENGTH = 64K
  DSPR0_DATA     (rwx) : ORIGIN = 0x70010000, LENGTH = 128K
  DSPR0_MBOX     (rwx) : ORIGIN = 0x70030000, LENGTH = 4K
}

ENTRY(_start)

PROVIDE(__CSA_SIZE     = 8K);  /* Must be a multiple of 64 bytes */
PROVIDE(__HEAP_SIZE    = 16K);
PROVIDE(__STACK_SIZE   = 16K);
PROVIDE(__ISTACK0_SIZE = 4K);

SECTIONS
{
  .inttab_tc0 : ALIGN(8192)
  {
    __INTTAB_CPU0 = .;
    KEEP(*(.inttab_tc0 .inttab*))
  } > PSPR0

  .traptab_tc0 : ALIGN(256)
  {
    __TRAPTAB_CPU0 = .;
    KEEP(*(.traptab_tc0 .traptab*))
  } > PSPR0

  .hvtab_tc0 : ALIGN(256)
  {
    __HVTAB_CPU0 = .;
    KEEP(*(.hvtab_tc0 .hvtab*))
  } > PSPR0

  .text : ALIGN(4)
  {
    KEEP(*(.text._start))
    . = ALIGN(256);
    KEEP(*(.text.trap_table))
    . = ALIGN(256);
    KEEP(*(.text.hv_trap_table))
    *(.text .text.*)
    . = ALIGN(4);
  } > PSPR0

  .pspr_code : ALIGN(4)
  {
    __PSPR_BEGIN = .;
    *(.pspr .pspr.* .pspr_code_tc0 .pspr_code_tc0.* .text_fast .text_fast.*)
    . = ALIGN(4);
    __PSPR_END = .;
  } > PSPR0

  .rodata : ALIGN(4)
  {
    *(.rodata .rodata.*)
  } > DSPR0_DATA

  .cal_overlay : ALIGN(4)
  {
    __CAL_OVERLAY_BEGIN = .;
    *(.cal_overlay .cal_overlay.*)
    . = ALIGN(4);
    __CAL_OVERLAY_END = .;
  } > DSPR0_DATA
  __CAL_OVERLAY_LMA = LOADADDR(.cal_overlay);

  /* AUTOSAR MPU safety partition code & const sections (8-byte aligned) */

  .autosar_code_qm : ALIGN(8)
  {
    __AUTOSAR_CODE_QM_BEGIN = .;
    *(.autosar_code_qm .autosar_code_qm.*)
    . = ALIGN(8);
    __AUTOSAR_CODE_QM_END = .;
  } > PSPR0

  .autosar_const_qm : ALIGN(8)
  {
    __AUTOSAR_CONST_QM_BEGIN = .;
    *(.autosar_const_qm .autosar_const_qm.*)
    . = ALIGN(8);
    __AUTOSAR_CONST_QM_END = .;
  } > DSPR0_DATA

  .autosar_code_asil_a : ALIGN(8)
  {
    __AUTOSAR_CODE_ASIL_A_BEGIN = .;
    *(.autosar_code_asil_a .autosar_code_asil_a.*)
    . = ALIGN(8);
    __AUTOSAR_CODE_ASIL_A_END = .;
  } > PSPR0

  .autosar_const_asil_a : ALIGN(8)
  {
    __AUTOSAR_CONST_ASIL_A_BEGIN = .;
    *(.autosar_const_asil_a .autosar_const_asil_a.*)
    . = ALIGN(8);
    __AUTOSAR_CONST_ASIL_A_END = .;
  } > DSPR0_DATA

  .autosar_code_asil_b : ALIGN(8)
  {
    __AUTOSAR_CODE_ASIL_B_BEGIN = .;
    *(.autosar_code_asil_b .autosar_code_asil_b.*)
    . = ALIGN(8);
    __AUTOSAR_CODE_ASIL_B_END = .;
  } > PSPR0

  .autosar_const_asil_b : ALIGN(8)
  {
    __AUTOSAR_CONST_ASIL_B_BEGIN = .;
    *(.autosar_const_asil_b .autosar_const_asil_b.*)
    . = ALIGN(8);
    __AUTOSAR_CONST_ASIL_B_END = .;
  } > DSPR0_DATA

  .autosar_code_asil_c : ALIGN(8)
  {
    __AUTOSAR_CODE_ASIL_C_BEGIN = .;
    *(.autosar_code_asil_c .autosar_code_asil_c.*)
    . = ALIGN(8);
    __AUTOSAR_CODE_ASIL_C_END = .;
  } > PSPR0

  .autosar_const_asil_c : ALIGN(8)
  {
    __AUTOSAR_CONST_ASIL_C_BEGIN = .;
    *(.autosar_const_asil_c .autosar_const_asil_c.*)
    . = ALIGN(8);
    __AUTOSAR_CONST_ASIL_C_END = .;
  } > DSPR0_DATA

  .autosar_code_asil_d : ALIGN(8)
  {
    __AUTOSAR_CODE_ASIL_D_BEGIN = .;
    *(.autosar_code_asil_d .autosar_code_asil_d.*)
    . = ALIGN(8);
    __AUTOSAR_CODE_ASIL_D_END = .;
  } > PSPR0

  .autosar_const_asil_d : ALIGN(8)
  {
    __AUTOSAR_CONST_ASIL_D_BEGIN = .;
    *(.autosar_const_asil_d .autosar_const_asil_d.*)
    . = ALIGN(8);
    __AUTOSAR_CONST_ASIL_D_END = .;
  } > DSPR0_DATA

  .sdata2 : ALIGN(4)
  {
    _SMALL_DATA2_ = .;
    *(.sdata2 .sdata2.* .srodata .srodata.* .zrodata .zrodata.*)
  } > DSPR0_DATA

  .init_array : ALIGN(4)
  {
    __init_array_start = .;
    KEEP(*(SORT_BY_INIT_PRIORITY(.init_array.*)))
    KEEP(*(.init_array))
    __init_array_end = .;
  } > DSPR0_DATA

  .fini_array : ALIGN(4)
  {
    __fini_array_start = .;
    KEEP(*(SORT_BY_INIT_PRIORITY(.fini_array.*)))
    KEEP(*(.fini_array))
    __fini_array_end = .;
  } > DSPR0_DATA

  .gcc_except_table : ALIGN(4)
  {
    KEEP(*(.gcc_except_table .gcc_except_table.*))
  } > DSPR0_DATA

  .eh_frame_hdr : ALIGN(4)
  {
    PROVIDE_HIDDEN(__eh_frame_hdr_start = .);
    KEEP(*(.eh_frame_hdr))
    PROVIDE_HIDDEN(__eh_frame_hdr_end = .);
  } > DSPR0_DATA

  .eh_frame : ALIGN(4)
  {
    PROVIDE_HIDDEN(__eh_frame_start = .);
    KEEP(*(.eh_frame .eh_frame.*))
    LONG(0);
    PROVIDE_HIDDEN(__eh_frame_end = .);
  } > DSPR0_DATA

  /* Linker-generated RAM-only startup clear table (leaves .mailbox untouched) */
  .clear_sec : ALIGN(4)
  {
    __clear_table = .;
    LONG(0 + ADDR(.bss));   LONG(SIZEOF(.bss));
    LONG(0 + ADDR(.sbss));  LONG(SIZEOF(.sbss));
    LONG(0 + ADDR(.sbss3)); LONG(SIZEOF(.sbss3));
    LONG(0 + ADDR(.sbss4)); LONG(SIZEOF(.sbss4));
    LONG(0 + ADDR(.autosar_bss_qm));        LONG(SIZEOF(.autosar_bss_qm));
    LONG(0 + ADDR(.autosar_bss_asil_a));    LONG(SIZEOF(.autosar_bss_asil_a));
    LONG(0 + ADDR(.autosar_bss_asil_b));    LONG(SIZEOF(.autosar_bss_asil_b));
    LONG(0 + ADDR(.autosar_bss_asil_c));    LONG(SIZEOF(.autosar_bss_asil_c));
    LONG(0 + ADDR(.autosar_bss_asil_d));    LONG(SIZEOF(.autosar_bss_asil_d));
    LONG(0 + ADDR(__llvm_prf_cnts)); LONG(SIZEOF(__llvm_prf_cnts));
    LONG(0 + ADDR(__llvm_prf_bits)); LONG(SIZEOF(__llvm_prf_bits));
    LONG(-1); LONG(-1);
  } > DSPR0_DATA

  /* Empty terminated startup copy table for sysroot tricore_crt0.s (data is already RAM-resident) */
  .copy_sec : ALIGN(4)
  {
    __copy_table = .;
    LONG(-1); LONG(-1); LONG(-1);
  } > DSPR0_DATA

  .sdata : ALIGN(4)
  {
    __SDATA_BEGIN = .;
    _SMALL_DATA_ = .;
    *(.sdata .sdata.*)
    . = ALIGN(4);
    __SDATA_END = .;
  } > DSPR0_DATA

  .sbss (NOLOAD) : ALIGN(4)
  {
    __SBSS_BEGIN = .;
    *(.sbss .sbss.*)
    . = ALIGN(4);
    __SBSS_END = .;
  } > DSPR0_DATA

  .sdata3 : ALIGN(4)
  {
    __SDATA3_BEGIN = .;
    _SMALL_DATA3_ = .;
    *(.sdata3 .sdata3.* .a8data .a8data.*)
    . = ALIGN(4);
    __SDATA3_END = .;
  } > DSPR0_DATA

  .sbss3 (NOLOAD) : ALIGN(4)
  {
    __SBSS3_BEGIN = .;
    *(.sbss3 .sbss3.*)
    . = ALIGN(4);
    __SBSS3_END = .;
  } > DSPR0_DATA

  .sdata4 : ALIGN(4)
  {
    __SDATA4_BEGIN = .;
    _SMALL_DATA4_ = .;
    *(.sdata4 .sdata4.* .a9data .a9data.*)
    . = ALIGN(4);
    __SDATA4_END = .;
  } > DSPR0_DATA

  .sbss4 (NOLOAD) : ALIGN(4)
  {
    __SBSS4_BEGIN = .;
    *(.sbss4 .sbss4.*)
    . = ALIGN(4);
    __SBSS4_END = .;
  } > DSPR0_DATA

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
  } > DSPR0_DATA

  __llvm_prf_cnts : ALIGN(8)
  {
    PROVIDE(__start___llvm_prf_cnts = .);
    KEEP(*(__llvm_prf_cnts))
    PROVIDE(__stop___llvm_prf_cnts = .);
  } > DSPR0_DATA

  __llvm_prf_bits : ALIGN(8)
  {
    PROVIDE(__start___llvm_prf_bits = .);
    KEEP(*(__llvm_prf_bits))
    PROVIDE(__stop___llvm_prf_bits = .);
  } > DSPR0_DATA

  .data : ALIGN(4)
  {
    __DATA_BEGIN = .;
    *(.data .data.*)
    . = ALIGN(4);
    __DATA_END = .;
  } > DSPR0_DATA

  .bss (NOLOAD) : ALIGN(4)
  {
    __BSS_BEGIN = .;
    *(.bss .bss.*)
    *(COMMON)
    . = ALIGN(4);
    __BSS_END = .;
  } > DSPR0_DATA
  __ALL_BSS_BEGIN = __SBSS_BEGIN;

  .noinit (NOLOAD) : ALIGN(4)
  {
    __NOINIT_BEGIN = .;
    *(.noinit .noinit.*)
    . = ALIGN(4);
    __NOINIT_END = .;
  } > DSPR0_DATA

  /* AUTOSAR MPU safety partition RAM sections (8-byte aligned) */

  .autosar_data_qm : ALIGN(8)
  {
    __AUTOSAR_DATA_QM_BEGIN = .;
    *(.autosar_data_qm .autosar_data_qm.*)
    . = ALIGN(8);
    __AUTOSAR_DATA_QM_END = .;
  } > DSPR0_DATA
  __AUTOSAR_DATA_QM_LMA = LOADADDR(.autosar_data_qm);

  .autosar_bss_qm (NOLOAD) : ALIGN(8)
  {
    __AUTOSAR_BSS_QM_BEGIN = .;
    *(.autosar_bss_qm .autosar_bss_qm.*)
    . = ALIGN(8);
    __AUTOSAR_BSS_QM_END = .;
  } > DSPR0_DATA

  .autosar_noinit_qm (NOLOAD) : ALIGN(8)
  {
    __AUTOSAR_NOINIT_QM_BEGIN = .;
    *(.autosar_noinit_qm .autosar_noinit_qm.*)
    . = ALIGN(8);
    __AUTOSAR_NOINIT_QM_END = .;
  } > DSPR0_DATA

  .autosar_data_asil_a : ALIGN(8)
  {
    __AUTOSAR_DATA_ASIL_A_BEGIN = .;
    *(.autosar_data_asil_a .autosar_data_asil_a.*)
    . = ALIGN(8);
    __AUTOSAR_DATA_ASIL_A_END = .;
  } > DSPR0_DATA
  __AUTOSAR_DATA_ASIL_A_LMA = LOADADDR(.autosar_data_asil_a);

  .autosar_bss_asil_a (NOLOAD) : ALIGN(8)
  {
    __AUTOSAR_BSS_ASIL_A_BEGIN = .;
    *(.autosar_bss_asil_a .autosar_bss_asil_a.*)
    . = ALIGN(8);
    __AUTOSAR_BSS_ASIL_A_END = .;
  } > DSPR0_DATA

  .autosar_noinit_asil_a (NOLOAD) : ALIGN(8)
  {
    __AUTOSAR_NOINIT_ASIL_A_BEGIN = .;
    *(.autosar_noinit_asil_a .autosar_noinit_asil_a.*)
    . = ALIGN(8);
    __AUTOSAR_NOINIT_ASIL_A_END = .;
  } > DSPR0_DATA

  .autosar_data_asil_b : ALIGN(8)
  {
    __AUTOSAR_DATA_ASIL_B_BEGIN = .;
    *(.autosar_data_asil_b .autosar_data_asil_b.*)
    . = ALIGN(8);
    __AUTOSAR_DATA_ASIL_B_END = .;
  } > DSPR0_DATA
  __AUTOSAR_DATA_ASIL_B_LMA = LOADADDR(.autosar_data_asil_b);

  .autosar_bss_asil_b (NOLOAD) : ALIGN(8)
  {
    __AUTOSAR_BSS_ASIL_B_BEGIN = .;
    *(.autosar_bss_asil_b .autosar_bss_asil_b.*)
    . = ALIGN(8);
    __AUTOSAR_BSS_ASIL_B_END = .;
  } > DSPR0_DATA

  .autosar_noinit_asil_b (NOLOAD) : ALIGN(8)
  {
    __AUTOSAR_NOINIT_ASIL_B_BEGIN = .;
    *(.autosar_noinit_asil_b .autosar_noinit_asil_b.*)
    . = ALIGN(8);
    __AUTOSAR_NOINIT_ASIL_B_END = .;
  } > DSPR0_DATA

  .autosar_data_asil_c : ALIGN(8)
  {
    __AUTOSAR_DATA_ASIL_C_BEGIN = .;
    *(.autosar_data_asil_c .autosar_data_asil_c.*)
    . = ALIGN(8);
    __AUTOSAR_DATA_ASIL_C_END = .;
  } > DSPR0_DATA
  __AUTOSAR_DATA_ASIL_C_LMA = LOADADDR(.autosar_data_asil_c);

  .autosar_bss_asil_c (NOLOAD) : ALIGN(8)
  {
    __AUTOSAR_BSS_ASIL_C_BEGIN = .;
    *(.autosar_bss_asil_c .autosar_bss_asil_c.*)
    . = ALIGN(8);
    __AUTOSAR_BSS_ASIL_C_END = .;
  } > DSPR0_DATA

  .autosar_noinit_asil_c (NOLOAD) : ALIGN(8)
  {
    __AUTOSAR_NOINIT_ASIL_C_BEGIN = .;
    *(.autosar_noinit_asil_c .autosar_noinit_asil_c.*)
    . = ALIGN(8);
    __AUTOSAR_NOINIT_ASIL_C_END = .;
  } > DSPR0_DATA

  .autosar_data_asil_d : ALIGN(8)
  {
    __AUTOSAR_DATA_ASIL_D_BEGIN = .;
    *(.autosar_data_asil_d .autosar_data_asil_d.*)
    . = ALIGN(8);
    __AUTOSAR_DATA_ASIL_D_END = .;
  } > DSPR0_DATA
  __AUTOSAR_DATA_ASIL_D_LMA = LOADADDR(.autosar_data_asil_d);

  .autosar_bss_asil_d (NOLOAD) : ALIGN(8)
  {
    __AUTOSAR_BSS_ASIL_D_BEGIN = .;
    *(.autosar_bss_asil_d .autosar_bss_asil_d.*)
    . = ALIGN(8);
    __AUTOSAR_BSS_ASIL_D_END = .;
  } > DSPR0_DATA

  .autosar_noinit_asil_d (NOLOAD) : ALIGN(8)
  {
    __AUTOSAR_NOINIT_ASIL_D_BEGIN = .;
    *(.autosar_noinit_asil_d .autosar_noinit_asil_d.*)
    . = ALIGN(8);
    __AUTOSAR_NOINIT_ASIL_D_END = .;
  } > DSPR0_DATA

  /* Hardware Context Save Area (CSA): strictly 64-byte aligned */
  .csa (NOLOAD) : ALIGN(64)
  {
    __CSA_BEGIN = .;
    . += __CSA_SIZE;
    . = ALIGN(64);
    __CSA_END = .;
  } > DSPR0_DATA

  .heap (NOLOAD) : ALIGN(8)
  {
    __HEAP_BEGIN = .;
    . += __HEAP_SIZE;
    . = ALIGN(8);
    __HEAP_END = .;
  } > DSPR0_DATA

  .istack (NOLOAD) : ALIGN(8)
  {
    __ISTACK0_END = .;
    . += __ISTACK0_SIZE;
    . = ALIGN(8);
    __ISTACK0 = .;
  } > DSPR0_DATA

  .stack (NOLOAD) : ALIGN(8)
  {
    __STACK_END = .;
    . += __STACK_SIZE;
    . = ALIGN(8);
    __STACK_BEGIN = .;
  } > DSPR0_DATA

  .mailbox (NOLOAD) : ALIGN(64)
  {
    __MAILBOX_BEGIN = .;
    . += 128;
    __MAILBOX_END = .;
  } > DSPR0_MBOX

  /DISCARD/ :
  {
    *(.ARM.exidx*)
  }
}
