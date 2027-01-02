/* GENERATED FILE -- DO NOT EDIT DIRECTLY.
 * Template:   bsp/common/ld/tricore-qemu.x.in
 * Parameters: bsp/common/ld/targets.json
 * Regenerate: python3 scripts/gen-bsp-linker-scripts.py
 */

/* RustAuto Standalone C/C++17 Default Linker Script for TriCore (QEMU tc37x compatible) */

MEMORY
{
  PFLASH0        (rx)  : ORIGIN = 0x80000000, LENGTH = 3M
  PSPR0          (rwx) : ORIGIN = 0xC0000000, LENGTH = 48K
  DSPR0          (rwx) : ORIGIN = 0xD0000000, LENGTH = 48K
}

ENTRY(_start)
EXTERN(_start)

PROVIDE(__CSA_SIZE     = 8K);  /* Must be a multiple of 64 bytes */
PROVIDE(__STACK_SIZE   = 16K);
PROVIDE(__HEAP_SIZE    = 16K);

SECTIONS
{
  .text : ALIGN(4)
  {
    KEEP(*(.boot.bmhd))
    KEEP(*(.text._start))
    KEEP(*(.inttab*))
    KEEP(*(.traptab*))
    *(.text .text.*)
    . = ALIGN(4);
  } > PFLASH0

  .rodata : ALIGN(4)
  {
    *(.rodata .rodata.*)
    . = ALIGN(4);
  } > PFLASH0

  .cal_overlay : ALIGN(4)
  {
    __CAL_OVERLAY_BEGIN = .;
    *(.cal_overlay .cal_overlay.*)
    . = ALIGN(4);
    __CAL_OVERLAY_END = .;
  } > PFLASH0
  __CAL_OVERLAY_LMA = LOADADDR(.cal_overlay);

  /* AUTOSAR MPU safety partition code & const sections (8-byte aligned) */

  .autosar_code_qm : ALIGN(8)
  {
    __AUTOSAR_CODE_QM_BEGIN = .;
    *(.autosar_code_qm .autosar_code_qm.*)
    . = ALIGN(8);
    __AUTOSAR_CODE_QM_END = .;
  } > PFLASH0

  .autosar_const_qm : ALIGN(8)
  {
    __AUTOSAR_CONST_QM_BEGIN = .;
    *(.autosar_const_qm .autosar_const_qm.*)
    . = ALIGN(8);
    __AUTOSAR_CONST_QM_END = .;
  } > PFLASH0

  .autosar_code_asil_a : ALIGN(8)
  {
    __AUTOSAR_CODE_ASIL_A_BEGIN = .;
    *(.autosar_code_asil_a .autosar_code_asil_a.*)
    . = ALIGN(8);
    __AUTOSAR_CODE_ASIL_A_END = .;
  } > PFLASH0

  .autosar_const_asil_a : ALIGN(8)
  {
    __AUTOSAR_CONST_ASIL_A_BEGIN = .;
    *(.autosar_const_asil_a .autosar_const_asil_a.*)
    . = ALIGN(8);
    __AUTOSAR_CONST_ASIL_A_END = .;
  } > PFLASH0

  .autosar_code_asil_b : ALIGN(8)
  {
    __AUTOSAR_CODE_ASIL_B_BEGIN = .;
    *(.autosar_code_asil_b .autosar_code_asil_b.*)
    . = ALIGN(8);
    __AUTOSAR_CODE_ASIL_B_END = .;
  } > PFLASH0

  .autosar_const_asil_b : ALIGN(8)
  {
    __AUTOSAR_CONST_ASIL_B_BEGIN = .;
    *(.autosar_const_asil_b .autosar_const_asil_b.*)
    . = ALIGN(8);
    __AUTOSAR_CONST_ASIL_B_END = .;
  } > PFLASH0

  .autosar_code_asil_c : ALIGN(8)
  {
    __AUTOSAR_CODE_ASIL_C_BEGIN = .;
    *(.autosar_code_asil_c .autosar_code_asil_c.*)
    . = ALIGN(8);
    __AUTOSAR_CODE_ASIL_C_END = .;
  } > PFLASH0

  .autosar_const_asil_c : ALIGN(8)
  {
    __AUTOSAR_CONST_ASIL_C_BEGIN = .;
    *(.autosar_const_asil_c .autosar_const_asil_c.*)
    . = ALIGN(8);
    __AUTOSAR_CONST_ASIL_C_END = .;
  } > PFLASH0

  .autosar_code_asil_d : ALIGN(8)
  {
    __AUTOSAR_CODE_ASIL_D_BEGIN = .;
    *(.autosar_code_asil_d .autosar_code_asil_d.*)
    . = ALIGN(8);
    __AUTOSAR_CODE_ASIL_D_END = .;
  } > PFLASH0

  .autosar_const_asil_d : ALIGN(8)
  {
    __AUTOSAR_CONST_ASIL_D_BEGIN = .;
    *(.autosar_const_asil_d .autosar_const_asil_d.*)
    . = ALIGN(8);
    __AUTOSAR_CONST_ASIL_D_END = .;
  } > PFLASH0

  .sdata2 : ALIGN(4)
  {
    _SMALL_DATA2_ = .;
    *(.sdata2 .sdata2.* .srodata .srodata.* .zrodata .zrodata.*)
    . = ALIGN(4);
  } > PFLASH0

  .init_array : ALIGN(4)
  {
    PROVIDE_HIDDEN(__init_array_start = .);
    KEEP(*(SORT_BY_INIT_PRIORITY(.init_array.*) SORT_BY_INIT_PRIORITY(.ctors.*)))
    KEEP(*(.init_array .ctors))
    PROVIDE_HIDDEN(__init_array_end = .);
  } > PFLASH0

  .fini_array : ALIGN(4)
  {
    PROVIDE_HIDDEN(__fini_array_start = .);
    KEEP(*(SORT_BY_INIT_PRIORITY(.fini_array.*) SORT_BY_INIT_PRIORITY(.dtors.*)))
    KEEP(*(.fini_array .dtors))
    PROVIDE_HIDDEN(__fini_array_end = .);
  } > PFLASH0

  .gcc_except_table : ALIGN(4)
  {
    KEEP(*(.gcc_except_table .gcc_except_table.*))
  } > PFLASH0

  .eh_frame_hdr : ALIGN(4)
  {
    PROVIDE_HIDDEN(__eh_frame_hdr_start = .);
    KEEP(*(.eh_frame_hdr))
    PROVIDE_HIDDEN(__eh_frame_hdr_end = .);
  } > PFLASH0

  .eh_frame : ALIGN(4)
  {
    PROVIDE_HIDDEN(__eh_frame_start = .);
    KEEP(*(.eh_frame .eh_frame.*))
    LONG(0);
    PROVIDE_HIDDEN(__eh_frame_end = .);
  } > PFLASH0

  /* Linker-generated startup clear & copy tables (iLLD/TASKING tuple layout) */
  .clear_sec : ALIGN(4)
  {
    __clear_table = .;
    LONG(0 + ADDR(.bss));             LONG(SIZEOF(.bss));
    LONG(0 + ADDR(.sbss));            LONG(SIZEOF(.sbss));
    LONG(0 + ADDR(.zbss));            LONG(SIZEOF(.zbss));
    LONG(0 + ADDR(.sbss3));           LONG(SIZEOF(.sbss3));
    LONG(0 + ADDR(.sbss4));           LONG(SIZEOF(.sbss4));
    LONG(0 + ADDR(.autosar_bss_qm));        LONG(SIZEOF(.autosar_bss_qm));
    LONG(0 + ADDR(.autosar_bss_asil_a));    LONG(SIZEOF(.autosar_bss_asil_a));
    LONG(0 + ADDR(.autosar_bss_asil_b));    LONG(SIZEOF(.autosar_bss_asil_b));
    LONG(0 + ADDR(.autosar_bss_asil_c));    LONG(SIZEOF(.autosar_bss_asil_c));
    LONG(0 + ADDR(.autosar_bss_asil_d));    LONG(SIZEOF(.autosar_bss_asil_d));
    LONG(0 + ADDR(__llvm_prf_cnts));  LONG(SIZEOF(__llvm_prf_cnts));
    LONG(0 + ADDR(__llvm_prf_bits));  LONG(SIZEOF(__llvm_prf_bits));
    LONG(-1); LONG(-1);
  } > PFLASH0

  .copy_sec : ALIGN(4)
  {
    __copy_table = .;
    LONG(LOADADDR(.pspr_code)); LONG(0 + ADDR(.pspr_code)); LONG(SIZEOF(.pspr_code));
    LONG(LOADADDR(.data));      LONG(0 + ADDR(.data));      LONG(SIZEOF(.data));
    LONG(LOADADDR(.sdata));     LONG(0 + ADDR(.sdata));     LONG(SIZEOF(.sdata));
    LONG(LOADADDR(.zdata));     LONG(0 + ADDR(.zdata));     LONG(SIZEOF(.zdata));
    LONG(LOADADDR(.sdata3));    LONG(0 + ADDR(.sdata3));    LONG(SIZEOF(.sdata3));
    LONG(LOADADDR(.sdata4));    LONG(0 + ADDR(.sdata4));    LONG(SIZEOF(.sdata4));
    LONG(LOADADDR(.autosar_data_qm));       LONG(0 + ADDR(.autosar_data_qm));       LONG(SIZEOF(.autosar_data_qm));
    LONG(LOADADDR(.autosar_data_asil_a));   LONG(0 + ADDR(.autosar_data_asil_a));   LONG(SIZEOF(.autosar_data_asil_a));
    LONG(LOADADDR(.autosar_data_asil_b));   LONG(0 + ADDR(.autosar_data_asil_b));   LONG(SIZEOF(.autosar_data_asil_b));
    LONG(LOADADDR(.autosar_data_asil_c));   LONG(0 + ADDR(.autosar_data_asil_c));   LONG(SIZEOF(.autosar_data_asil_c));
    LONG(LOADADDR(.autosar_data_asil_d));   LONG(0 + ADDR(.autosar_data_asil_d));   LONG(SIZEOF(.autosar_data_asil_d));
    LONG(-1); LONG(-1); LONG(-1);
  } > PFLASH0

  .pspr_code : ALIGN(4)
  {
    __PSPR_BEGIN = .;
    *(.pspr .pspr.* .pspr_code_tc0 .pspr_code_tc0.* .text_fast .text_fast.*)
    . = ALIGN(4);
    __PSPR_END = .;
  } > PSPR0 AT > PFLASH0
  __PSPR_LMA = LOADADDR(.pspr_code);

  /* 18-bit absolute-addressable near data (.zdata / .zbss) in DSPR0 0xD0000000..0xD0000FFF */
  .zdata : ALIGN(4)
  {
    __ZDATA_BEGIN = .;
    *(.zdata .zdata.*)
    . = ALIGN(4);
    __ZDATA_END = .;
  } > DSPR0 AT > PFLASH0

  .zbss (NOLOAD) : ALIGN(4)
  {
    __ZBSS_BEGIN = .;
    *(.zbss .zbss.*)
    . = ALIGN(4);
    __ZBSS_END = .;
  } > DSPR0

  /* Hardware Context Save Area (CSA): strictly 64-byte aligned at segment 0xD + 0x1000 */
  .csa 0xD0001000 (NOLOAD) : ALIGN(64)
  {
    __CSA_BEGIN = .;
    . += __CSA_SIZE;
    . = ALIGN(64);
    __CSA_END = .;
  } > DSPR0

  __llvm_prf_names : ALIGN(8)
  {
    PROVIDE(__start___llvm_prf_names = .);
    KEEP(*(__llvm_prf_names))
    PROVIDE(__stop___llvm_prf_names = .);
  } > PFLASH0

  __llvm_prf_data : ALIGN(8)
  {
    PROVIDE(__start___llvm_prf_data = .);
    KEEP(*(__llvm_prf_data))
    PROVIDE(__stop___llvm_prf_data = .);
  } > PFLASH0

  __llvm_prf_cnts (NOLOAD) : ALIGN(8)
  {
    PROVIDE(__start___llvm_prf_cnts = .);
    KEEP(*(__llvm_prf_cnts))
    PROVIDE(__stop___llvm_prf_cnts = .);
  } > DSPR0

  __llvm_prf_bits (NOLOAD) : ALIGN(8)
  {
    PROVIDE(__start___llvm_prf_bits = .);
    KEEP(*(__llvm_prf_bits))
    PROVIDE(__stop___llvm_prf_bits = .);
  } > DSPR0

  /* Paired Small Data Area sections in DSPR0 (contiguous per base register) */
  .sdata : ALIGN(4)
  {
    __SDATA_BEGIN = .;
    _SMALL_DATA_ = .;
    *(.sdata .sdata.*)
    . = ALIGN(4);
    __SDATA_END = .;
  } > DSPR0 AT > PFLASH0

  .sbss (NOLOAD) : ALIGN(4)
  {
    __SBSS_BEGIN = .;
    *(.sbss .sbss.*)
    . = ALIGN(4);
    __SBSS_END = .;
  } > DSPR0

  .sdata3 : ALIGN(4)
  {
    __SDATA3_BEGIN = .;
    _SMALL_DATA3_ = .;
    *(.sdata3 .sdata3.* .a8data .a8data.*)
    . = ALIGN(4);
    __SDATA3_END = .;
  } > DSPR0 AT > PFLASH0

  .sbss3 (NOLOAD) : ALIGN(4)
  {
    __SBSS3_BEGIN = .;
    *(.sbss3 .sbss3.*)
    . = ALIGN(4);
    __SBSS3_END = .;
  } > DSPR0

  .sdata4 : ALIGN(4)
  {
    __SDATA4_BEGIN = .;
    _SMALL_DATA4_ = .;
    *(.sdata4 .sdata4.* .a9data .a9data.*)
    . = ALIGN(4);
    __SDATA4_END = .;
  } > DSPR0 AT > PFLASH0

  .sbss4 (NOLOAD) : ALIGN(4)
  {
    __SBSS4_BEGIN = .;
    *(.sbss4 .sbss4.*)
    . = ALIGN(4);
    __SBSS4_END = .;
  } > DSPR0

  .data : ALIGN(4)
  {
    __DATA_BEGIN = .;
    *(.data .data.*)
    . = ALIGN(4);
    __DATA_END = .;
  } > DSPR0 AT > PFLASH0
  __DATA_LMA = LOADADDR(.data);

  .bss (NOLOAD) : ALIGN(4)
  {
    __BSS_BEGIN = .;
    *(.bss .bss.*)
    *(COMMON)
    . = ALIGN(4);
    __BSS_END = .;
  } > DSPR0

  .noinit (NOLOAD) : ALIGN(4)
  {
    __NOINIT_BEGIN = .;
    *(.noinit .noinit.*)
    . = ALIGN(4);
    __NOINIT_END = .;
  } > DSPR0

  /* AUTOSAR MPU safety partition RAM sections (8-byte aligned) */

  .autosar_data_qm : ALIGN(8)
  {
    __AUTOSAR_DATA_QM_BEGIN = .;
    *(.autosar_data_qm .autosar_data_qm.*)
    . = ALIGN(8);
    __AUTOSAR_DATA_QM_END = .;
  } > DSPR0 AT > PFLASH0
  __AUTOSAR_DATA_QM_LMA = LOADADDR(.autosar_data_qm);

  .autosar_bss_qm (NOLOAD) : ALIGN(8)
  {
    __AUTOSAR_BSS_QM_BEGIN = .;
    *(.autosar_bss_qm .autosar_bss_qm.*)
    . = ALIGN(8);
    __AUTOSAR_BSS_QM_END = .;
  } > DSPR0

  .autosar_noinit_qm (NOLOAD) : ALIGN(8)
  {
    __AUTOSAR_NOINIT_QM_BEGIN = .;
    *(.autosar_noinit_qm .autosar_noinit_qm.*)
    . = ALIGN(8);
    __AUTOSAR_NOINIT_QM_END = .;
  } > DSPR0

  .autosar_data_asil_a : ALIGN(8)
  {
    __AUTOSAR_DATA_ASIL_A_BEGIN = .;
    *(.autosar_data_asil_a .autosar_data_asil_a.*)
    . = ALIGN(8);
    __AUTOSAR_DATA_ASIL_A_END = .;
  } > DSPR0 AT > PFLASH0
  __AUTOSAR_DATA_ASIL_A_LMA = LOADADDR(.autosar_data_asil_a);

  .autosar_bss_asil_a (NOLOAD) : ALIGN(8)
  {
    __AUTOSAR_BSS_ASIL_A_BEGIN = .;
    *(.autosar_bss_asil_a .autosar_bss_asil_a.*)
    . = ALIGN(8);
    __AUTOSAR_BSS_ASIL_A_END = .;
  } > DSPR0

  .autosar_noinit_asil_a (NOLOAD) : ALIGN(8)
  {
    __AUTOSAR_NOINIT_ASIL_A_BEGIN = .;
    *(.autosar_noinit_asil_a .autosar_noinit_asil_a.*)
    . = ALIGN(8);
    __AUTOSAR_NOINIT_ASIL_A_END = .;
  } > DSPR0

  .autosar_data_asil_b : ALIGN(8)
  {
    __AUTOSAR_DATA_ASIL_B_BEGIN = .;
    *(.autosar_data_asil_b .autosar_data_asil_b.*)
    . = ALIGN(8);
    __AUTOSAR_DATA_ASIL_B_END = .;
  } > DSPR0 AT > PFLASH0
  __AUTOSAR_DATA_ASIL_B_LMA = LOADADDR(.autosar_data_asil_b);

  .autosar_bss_asil_b (NOLOAD) : ALIGN(8)
  {
    __AUTOSAR_BSS_ASIL_B_BEGIN = .;
    *(.autosar_bss_asil_b .autosar_bss_asil_b.*)
    . = ALIGN(8);
    __AUTOSAR_BSS_ASIL_B_END = .;
  } > DSPR0

  .autosar_noinit_asil_b (NOLOAD) : ALIGN(8)
  {
    __AUTOSAR_NOINIT_ASIL_B_BEGIN = .;
    *(.autosar_noinit_asil_b .autosar_noinit_asil_b.*)
    . = ALIGN(8);
    __AUTOSAR_NOINIT_ASIL_B_END = .;
  } > DSPR0

  .autosar_data_asil_c : ALIGN(8)
  {
    __AUTOSAR_DATA_ASIL_C_BEGIN = .;
    *(.autosar_data_asil_c .autosar_data_asil_c.*)
    . = ALIGN(8);
    __AUTOSAR_DATA_ASIL_C_END = .;
  } > DSPR0 AT > PFLASH0
  __AUTOSAR_DATA_ASIL_C_LMA = LOADADDR(.autosar_data_asil_c);

  .autosar_bss_asil_c (NOLOAD) : ALIGN(8)
  {
    __AUTOSAR_BSS_ASIL_C_BEGIN = .;
    *(.autosar_bss_asil_c .autosar_bss_asil_c.*)
    . = ALIGN(8);
    __AUTOSAR_BSS_ASIL_C_END = .;
  } > DSPR0

  .autosar_noinit_asil_c (NOLOAD) : ALIGN(8)
  {
    __AUTOSAR_NOINIT_ASIL_C_BEGIN = .;
    *(.autosar_noinit_asil_c .autosar_noinit_asil_c.*)
    . = ALIGN(8);
    __AUTOSAR_NOINIT_ASIL_C_END = .;
  } > DSPR0

  .autosar_data_asil_d : ALIGN(8)
  {
    __AUTOSAR_DATA_ASIL_D_BEGIN = .;
    *(.autosar_data_asil_d .autosar_data_asil_d.*)
    . = ALIGN(8);
    __AUTOSAR_DATA_ASIL_D_END = .;
  } > DSPR0 AT > PFLASH0
  __AUTOSAR_DATA_ASIL_D_LMA = LOADADDR(.autosar_data_asil_d);

  .autosar_bss_asil_d (NOLOAD) : ALIGN(8)
  {
    __AUTOSAR_BSS_ASIL_D_BEGIN = .;
    *(.autosar_bss_asil_d .autosar_bss_asil_d.*)
    . = ALIGN(8);
    __AUTOSAR_BSS_ASIL_D_END = .;
  } > DSPR0

  .autosar_noinit_asil_d (NOLOAD) : ALIGN(8)
  {
    __AUTOSAR_NOINIT_ASIL_D_BEGIN = .;
    *(.autosar_noinit_asil_d .autosar_noinit_asil_d.*)
    . = ALIGN(8);
    __AUTOSAR_NOINIT_ASIL_D_END = .;
  } > DSPR0

  .heap (NOLOAD) : ALIGN(8)
  {
    __HEAP_BEGIN = .;
    . += __HEAP_SIZE;
    . = ALIGN(8);
    __HEAP_END = .;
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
