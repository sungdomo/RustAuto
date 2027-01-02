/* GENERATED FILE -- DO NOT EDIT DIRECTLY.
 * Template:   bsp/common/ld/tricore-flash.x.in
 * Parameters: bsp/common/ld/targets.json
 * Regenerate: python3 scripts/gen-bsp-linker-scripts.py
 */

/* Infineon AURIX TC4Dx (TC1.8) iLLD / TASKING-Compatible GNU Linker Script */
/* Exports standard iLLD/TASKING multi-core symbols alongside RustAuto SDA & coverage. */

OUTPUT_FORMAT("elf32-tricore")
OUTPUT_ARCH(tricore)
ENTRY(_start)

PROVIDE(__CSA0_SIZE    = 8K);  /* Must be a multiple of 64 bytes */
PROVIDE(__USTACK0_SIZE = 16K);
PROVIDE(__ISTACK0_SIZE = 4K);
PROVIDE(__HEAP_SIZE    = 16K);

PROVIDE(__CSA1_SIZE    = 8K);
PROVIDE(__CSA2_SIZE    = 8K);
PROVIDE(__CSA3_SIZE    = 8K);
PROVIDE(__CSA4_SIZE    = 8K);
PROVIDE(__CSA5_SIZE    = 8K);

PROVIDE(__USTACK1_SIZE = 8K);
PROVIDE(__USTACK2_SIZE = 8K);
PROVIDE(__USTACK3_SIZE = 8K);
PROVIDE(__USTACK4_SIZE = 8K);
PROVIDE(__USTACK5_SIZE = 8K);

PROVIDE(__ISTACK1_SIZE = 4K);
PROVIDE(__ISTACK2_SIZE = 4K);
PROVIDE(__ISTACK3_SIZE = 4K);
PROVIDE(__ISTACK4_SIZE = 4K);
PROVIDE(__ISTACK5_SIZE = 4K);

MEMORY
{
  PFLASH0        (rx)  : ORIGIN = 0x80000000, LENGTH = 4M
  UCB_BMHD0_ORIG (rx)  : ORIGIN = 0xAE404800, LENGTH = 2K
  UCB_BMHD0_COPY (rx)  : ORIGIN = 0xAE405000, LENGTH = 2K

  PSPR0          (rwx) : ORIGIN = 0x70100000, LENGTH = 64K
  PSPR1          (rwx) : ORIGIN = 0x60100000, LENGTH = 64K
  PSPR2          (rwx) : ORIGIN = 0x50100000, LENGTH = 64K
  PSPR3          (rwx) : ORIGIN = 0x40100000, LENGTH = 64K
  PSPR4          (rwx) : ORIGIN = 0x30100000, LENGTH = 64K
  PSPR5          (rwx) : ORIGIN = 0x20100000, LENGTH = 64K

  DSPR0          (rwx) : ORIGIN = 0x70000000, LENGTH = 240K
  DSPR1          (rwx) : ORIGIN = 0x60000000, LENGTH = 240K
  DSPR2          (rwx) : ORIGIN = 0x50000000, LENGTH = 240K
  DSPR3          (rwx) : ORIGIN = 0x40000000, LENGTH = 240K
  DSPR4          (rwx) : ORIGIN = 0x30000000, LENGTH = 240K
  DSPR5          (rwx) : ORIGIN = 0x20000000, LENGTH = 240K

  DLMU0          (rwx) : ORIGIN = 0xB0000000, LENGTH = 512K
  DLMU1          (rwx) : ORIGIN = 0xB0080000, LENGTH = 512K
  DLMU2          (rwx) : ORIGIN = 0xB0100000, LENGTH = 512K
  DLMU3          (rwx) : ORIGIN = 0xB0180000, LENGTH = 512K
  DLMU4          (rwx) : ORIGIN = 0xB0200000, LENGTH = 512K
  DLMU5          (rwx) : ORIGIN = 0xB0280000, LENGTH = 512K
}

SECTIONS
{
  /* Dedicated DMU UCB Boot Mode Header regions (outside PFLASH0) */
  .bmhd_0 : ALIGN(4)
  {
    KEEP(*(.bmhd_0 .boot.bmhd))
  } > UCB_BMHD0_ORIG

  .bmhd_0_copy : ALIGN(4)
  {
    KEEP(*(.bmhd_0_copy))
  } > UCB_BMHD0_COPY

  /* Strictly monotonic PFLASH0 placement: .traptab_tc0..5 before .inttab_tc0..5 */
  .traptab_tc0 (0x80000100) : ALIGN(256)
  {
    __TRAPTAB_CPU0 = .;
    KEEP(*(.traptab_tc0 .traptab_tc0.* .traptab))
  } > PFLASH0

  .traptab_tc1 : ALIGN(256)
  {
    KEEP(*(.traptab_tc1 .traptab_tc1.*))
  } > PFLASH0

  .traptab_tc2 : ALIGN(256)
  {
    KEEP(*(.traptab_tc2 .traptab_tc2.*))
  } > PFLASH0

  .traptab_tc3 : ALIGN(256)
  {
    KEEP(*(.traptab_tc3 .traptab_tc3.*))
  } > PFLASH0

  .traptab_tc4 : ALIGN(256)
  {
    KEEP(*(.traptab_tc4 .traptab_tc4.*))
  } > PFLASH0

  .traptab_tc5 : ALIGN(256)
  {
    KEEP(*(.traptab_tc5 .traptab_tc5.*))
  } > PFLASH0

  PROVIDE(__TRAPTAB_CPU1 = (SIZEOF(.traptab_tc1) > 0) ? ADDR(.traptab_tc1) : __TRAPTAB_CPU0);
  PROVIDE(__TRAPTAB_CPU2 = (SIZEOF(.traptab_tc2) > 0) ? ADDR(.traptab_tc2) : __TRAPTAB_CPU0);
  PROVIDE(__TRAPTAB_CPU3 = (SIZEOF(.traptab_tc3) > 0) ? ADDR(.traptab_tc3) : __TRAPTAB_CPU0);
  PROVIDE(__TRAPTAB_CPU4 = (SIZEOF(.traptab_tc4) > 0) ? ADDR(.traptab_tc4) : __TRAPTAB_CPU0);
  PROVIDE(__TRAPTAB_CPU5 = (SIZEOF(.traptab_tc5) > 0) ? ADDR(.traptab_tc5) : __TRAPTAB_CPU0);

  .inttab_tc0 (0x80002000) : ALIGN(8192)
  {
    __INTTAB_CPU0 = .;
    KEEP(*(.inttab_tc0 .inttab_tc0.* .inttab))
  } > PFLASH0

  .inttab_tc1 : ALIGN(8192)
  {
    KEEP(*(.inttab_tc1 .inttab_tc1.*))
  } > PFLASH0

  .inttab_tc2 : ALIGN(8192)
  {
    KEEP(*(.inttab_tc2 .inttab_tc2.*))
  } > PFLASH0

  .inttab_tc3 : ALIGN(8192)
  {
    KEEP(*(.inttab_tc3 .inttab_tc3.*))
  } > PFLASH0

  .inttab_tc4 : ALIGN(8192)
  {
    KEEP(*(.inttab_tc4 .inttab_tc4.*))
  } > PFLASH0

  .inttab_tc5 : ALIGN(8192)
  {
    KEEP(*(.inttab_tc5 .inttab_tc5.*))
  } > PFLASH0

  PROVIDE(__INTTAB_CPU1 = (SIZEOF(.inttab_tc1) > 0) ? ADDR(.inttab_tc1) : __INTTAB_CPU0);
  PROVIDE(__INTTAB_CPU2 = (SIZEOF(.inttab_tc2) > 0) ? ADDR(.inttab_tc2) : __INTTAB_CPU0);
  PROVIDE(__INTTAB_CPU3 = (SIZEOF(.inttab_tc3) > 0) ? ADDR(.inttab_tc3) : __INTTAB_CPU0);
  PROVIDE(__INTTAB_CPU4 = (SIZEOF(.inttab_tc4) > 0) ? ADDR(.inttab_tc4) : __INTTAB_CPU0);
  PROVIDE(__INTTAB_CPU5 = (SIZEOF(.inttab_tc5) > 0) ? ADDR(.inttab_tc5) : __INTTAB_CPU0);

  .hvtab_tc0 : ALIGN(256)
  {
    __HVTAB_CPU0 = .;
    KEEP(*(.hvtab_tc0 .hvtab_tc0.* .hvtab))
  } > PFLASH0

  .hvtab_tc1 : ALIGN(256)
  {
    KEEP(*(.hvtab_tc1 .hvtab_tc1.*))
  } > PFLASH0

  .hvtab_tc2 : ALIGN(256)
  {
    KEEP(*(.hvtab_tc2 .hvtab_tc2.*))
  } > PFLASH0

  .hvtab_tc3 : ALIGN(256)
  {
    KEEP(*(.hvtab_tc3 .hvtab_tc3.*))
  } > PFLASH0

  .hvtab_tc4 : ALIGN(256)
  {
    KEEP(*(.hvtab_tc4 .hvtab_tc4.*))
  } > PFLASH0

  .hvtab_tc5 : ALIGN(256)
  {
    KEEP(*(.hvtab_tc5 .hvtab_tc5.*))
  } > PFLASH0

  PROVIDE(__HVTAB_CPU1 = (SIZEOF(.hvtab_tc1) > 0) ? ADDR(.hvtab_tc1) : __HVTAB_CPU0);
  PROVIDE(__HVTAB_CPU2 = (SIZEOF(.hvtab_tc2) > 0) ? ADDR(.hvtab_tc2) : __HVTAB_CPU0);
  PROVIDE(__HVTAB_CPU3 = (SIZEOF(.hvtab_tc3) > 0) ? ADDR(.hvtab_tc3) : __HVTAB_CPU0);
  PROVIDE(__HVTAB_CPU4 = (SIZEOF(.hvtab_tc4) > 0) ? ADDR(.hvtab_tc4) : __HVTAB_CPU0);
  PROVIDE(__HVTAB_CPU5 = (SIZEOF(.hvtab_tc5) > 0) ? ADDR(.hvtab_tc5) : __HVTAB_CPU0);

  .text : ALIGN(4)
  {
    KEEP(*(.text._start))
    *(.text .text.*)
    . = ALIGN(4);
  } > PFLASH0

  .rodata : ALIGN(4)
  {
    *(.rodata .rodata.*)
    . = ALIGN(4);
  } > PFLASH0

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
    __A1_MEM = .;
    _A1_DATA_ = .;
    *(.sdata2 .sdata2.* .srodata .srodata.* .zrodata .zrodata.*)
    . = ALIGN(4);
  } > PFLASH0

  .init_array : ALIGN(4)
  {
    PROVIDE_HIDDEN(__init_array_start = .);
    KEEP(*(SORT_BY_INIT_PRIORITY(.init_array.*)))
    KEEP(*(.init_array))
    PROVIDE_HIDDEN(__init_array_end = .);
  } > PFLASH0

  .fini_array : ALIGN(4)
  {
    PROVIDE_HIDDEN(__fini_array_start = .);
    KEEP(*(SORT_BY_INIT_PRIORITY(.fini_array.*)))
    KEEP(*(.fini_array))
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

  /* TASKING/iLLD startup clear & copy tables */
  .clear_sec : ALIGN(4)
  {
    __clear_table = .;
    LONG(0 + ADDR(.bss));             LONG(SIZEOF(.bss));
    LONG(0 + ADDR(.sbss));            LONG(SIZEOF(.sbss));
    LONG(0 + ADDR(.sbss3));           LONG(SIZEOF(.sbss3));
    LONG(0 + ADDR(.sbss4));           LONG(SIZEOF(.sbss4));
    LONG(0 + ADDR(.zbss));            LONG(SIZEOF(.zbss));
    LONG(0 + ADDR(.bss_tc1));         LONG(SIZEOF(.bss_tc1));
    LONG(0 + ADDR(.bss_tc2));         LONG(SIZEOF(.bss_tc2));
    LONG(0 + ADDR(.bss_tc3));         LONG(SIZEOF(.bss_tc3));
    LONG(0 + ADDR(.bss_tc4));         LONG(SIZEOF(.bss_tc4));
    LONG(0 + ADDR(.bss_tc5));         LONG(SIZEOF(.bss_tc5));
    LONG(0 + ADDR(.shared_bss));      LONG(SIZEOF(.shared_bss));
    LONG(0 + ADDR(.dlmu_bss_tc0));    LONG(SIZEOF(.dlmu_bss_tc0));
    LONG(0 + ADDR(.dlmu_bss_tc1));    LONG(SIZEOF(.dlmu_bss_tc1));
    LONG(0 + ADDR(.dlmu_bss_tc2));    LONG(SIZEOF(.dlmu_bss_tc2));
    LONG(0 + ADDR(.dlmu_bss_tc3));    LONG(SIZEOF(.dlmu_bss_tc3));
    LONG(0 + ADDR(.dlmu_bss_tc4));    LONG(SIZEOF(.dlmu_bss_tc4));
    LONG(0 + ADDR(.dlmu_bss_tc5));    LONG(SIZEOF(.dlmu_bss_tc5));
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
    LONG(LOADADDR(.pspr_code));       LONG(0 + ADDR(.pspr_code));       LONG(SIZEOF(.pspr_code));
    LONG(LOADADDR(.pspr_code_tc1));   LONG(0 + ADDR(.pspr_code_tc1));   LONG(SIZEOF(.pspr_code_tc1));
    LONG(LOADADDR(.pspr_code_tc2));   LONG(0 + ADDR(.pspr_code_tc2));   LONG(SIZEOF(.pspr_code_tc2));
    LONG(LOADADDR(.pspr_code_tc3));   LONG(0 + ADDR(.pspr_code_tc3));   LONG(SIZEOF(.pspr_code_tc3));
    LONG(LOADADDR(.pspr_code_tc4));   LONG(0 + ADDR(.pspr_code_tc4));   LONG(SIZEOF(.pspr_code_tc4));
    LONG(LOADADDR(.pspr_code_tc5));   LONG(0 + ADDR(.pspr_code_tc5));   LONG(SIZEOF(.pspr_code_tc5));
    LONG(LOADADDR(.data));            LONG(0 + ADDR(.data));            LONG(SIZEOF(.data));
    LONG(LOADADDR(.sdata));           LONG(0 + ADDR(.sdata));           LONG(SIZEOF(.sdata));
    LONG(LOADADDR(.sdata3));          LONG(0 + ADDR(.sdata3));          LONG(SIZEOF(.sdata3));
    LONG(LOADADDR(.sdata4));          LONG(0 + ADDR(.sdata4));          LONG(SIZEOF(.sdata4));
    LONG(LOADADDR(.zdata));           LONG(0 + ADDR(.zdata));           LONG(SIZEOF(.zdata));
    LONG(LOADADDR(.data_tc1));        LONG(0 + ADDR(.data_tc1));        LONG(SIZEOF(.data_tc1));
    LONG(LOADADDR(.data_tc2));        LONG(0 + ADDR(.data_tc2));        LONG(SIZEOF(.data_tc2));
    LONG(LOADADDR(.data_tc3));        LONG(0 + ADDR(.data_tc3));        LONG(SIZEOF(.data_tc3));
    LONG(LOADADDR(.data_tc4));        LONG(0 + ADDR(.data_tc4));        LONG(SIZEOF(.data_tc4));
    LONG(LOADADDR(.data_tc5));        LONG(0 + ADDR(.data_tc5));        LONG(SIZEOF(.data_tc5));
    LONG(LOADADDR(.shared_data));     LONG(0 + ADDR(.shared_data));     LONG(SIZEOF(.shared_data));
    LONG(LOADADDR(.dlmu_data_tc0));   LONG(0 + ADDR(.dlmu_data_tc0));   LONG(SIZEOF(.dlmu_data_tc0));
    LONG(LOADADDR(.dlmu_data_tc1));   LONG(0 + ADDR(.dlmu_data_tc1));   LONG(SIZEOF(.dlmu_data_tc1));
    LONG(LOADADDR(.dlmu_data_tc2));   LONG(0 + ADDR(.dlmu_data_tc2));   LONG(SIZEOF(.dlmu_data_tc2));
    LONG(LOADADDR(.dlmu_data_tc3));   LONG(0 + ADDR(.dlmu_data_tc3));   LONG(SIZEOF(.dlmu_data_tc3));
    LONG(LOADADDR(.dlmu_data_tc4));   LONG(0 + ADDR(.dlmu_data_tc4));   LONG(SIZEOF(.dlmu_data_tc4));
    LONG(LOADADDR(.dlmu_data_tc5));   LONG(0 + ADDR(.dlmu_data_tc5));   LONG(SIZEOF(.dlmu_data_tc5));
    LONG(LOADADDR(.cal_overlay));     LONG(0 + ADDR(.cal_overlay));     LONG(SIZEOF(.cal_overlay));
    LONG(LOADADDR(.autosar_data_qm));       LONG(0 + ADDR(.autosar_data_qm));       LONG(SIZEOF(.autosar_data_qm));
    LONG(LOADADDR(.autosar_data_asil_a));   LONG(0 + ADDR(.autosar_data_asil_a));   LONG(SIZEOF(.autosar_data_asil_a));
    LONG(LOADADDR(.autosar_data_asil_b));   LONG(0 + ADDR(.autosar_data_asil_b));   LONG(SIZEOF(.autosar_data_asil_b));
    LONG(LOADADDR(.autosar_data_asil_c));   LONG(0 + ADDR(.autosar_data_asil_c));   LONG(SIZEOF(.autosar_data_asil_c));
    LONG(LOADADDR(.autosar_data_asil_d));   LONG(0 + ADDR(.autosar_data_asil_d));   LONG(SIZEOF(.autosar_data_asil_d));
    LONG(LOADADDR(__llvm_prf_data));  LONG(0 + ADDR(__llvm_prf_data));  LONG(SIZEOF(__llvm_prf_data));
    LONG(-1); LONG(-1); LONG(-1);
  } > PFLASH0

  .pspr_code : ALIGN(4)
  {
    __PSPR_BEGIN = .;
    *(.pspr .pspr.*)
    *(.pspr_tc0 .pspr_tc0.* .pspr_code_tc0 .pspr_code_tc0.* .text_fast .text_fast.*)
    . = ALIGN(4);
    __PSPR_END = .;
  } > PSPR0 AT > PFLASH0
  __PSPR_LMA = LOADADDR(.pspr_code);

  .pspr_code_tc1 : ALIGN(4)
  {
    __PSPR_TC1_BEGIN = .;
    *(.pspr_code_tc1 .pspr_code_tc1.* .pspr_tc1 .pspr_tc1.*)
    . = ALIGN(4);
    __PSPR_TC1_END = .;
  } > PSPR1 AT > PFLASH0
  __PSPR_TC1_LMA = LOADADDR(.pspr_code_tc1);

  .pspr_code_tc2 : ALIGN(4)
  {
    __PSPR_TC2_BEGIN = .;
    *(.pspr_code_tc2 .pspr_code_tc2.* .pspr_tc2 .pspr_tc2.*)
    . = ALIGN(4);
    __PSPR_TC2_END = .;
  } > PSPR2 AT > PFLASH0
  __PSPR_TC2_LMA = LOADADDR(.pspr_code_tc2);

  .pspr_code_tc3 : ALIGN(4)
  {
    __PSPR_TC3_BEGIN = .;
    *(.pspr_code_tc3 .pspr_code_tc3.* .pspr_tc3 .pspr_tc3.*)
    . = ALIGN(4);
    __PSPR_TC3_END = .;
  } > PSPR3 AT > PFLASH0
  __PSPR_TC3_LMA = LOADADDR(.pspr_code_tc3);

  .pspr_code_tc4 : ALIGN(4)
  {
    __PSPR_TC4_BEGIN = .;
    *(.pspr_code_tc4 .pspr_code_tc4.* .pspr_tc4 .pspr_tc4.*)
    . = ALIGN(4);
    __PSPR_TC4_END = .;
  } > PSPR4 AT > PFLASH0
  __PSPR_TC4_LMA = LOADADDR(.pspr_code_tc4);

  .pspr_code_tc5 : ALIGN(4)
  {
    __PSPR_TC5_BEGIN = .;
    *(.pspr_code_tc5 .pspr_code_tc5.* .pspr_tc5 .pspr_tc5.*)
    . = ALIGN(4);
    __PSPR_TC5_END = .;
  } > PSPR5 AT > PFLASH0
  __PSPR_TC5_LMA = LOADADDR(.pspr_code_tc5);

  __llvm_prf_names : ALIGN(8)
  {
    PROVIDE(__start___llvm_prf_names = .);
    KEEP(*(__llvm_prf_names))
    PROVIDE(__stop___llvm_prf_names = .);
  } > PFLASH0

  .zdata : ALIGN(4)
  {
    *(.zdata .zdata.*)
    . = ALIGN(4);
  } > DSPR0 AT > PFLASH0

  .zbss (NOLOAD) : ALIGN(4)
  {
    *(.zbss .zbss.*)
    . = ALIGN(4);
  } > DSPR0

  __llvm_prf_data : ALIGN(8)
  {
    PROVIDE(__start___llvm_prf_data = .);
    KEEP(*(__llvm_prf_data))
    . = ALIGN(4);
    PROVIDE(__stop___llvm_prf_data = .);
  } > DSPR0 AT > PFLASH0

  __llvm_prf_cnts (NOLOAD) : ALIGN(8)
  {
    PROVIDE(__start___llvm_prf_cnts = .);
    KEEP(*(__llvm_prf_cnts))
    . = ALIGN(4);
    PROVIDE(__stop___llvm_prf_cnts = .);
  } > DSPR0

  __llvm_prf_bits (NOLOAD) : ALIGN(8)
  {
    PROVIDE(__start___llvm_prf_bits = .);
    KEEP(*(__llvm_prf_bits))
    . = ALIGN(4);
    PROVIDE(__stop___llvm_prf_bits = .);
  } > DSPR0

  .sdata : ALIGN(4)
  {
    __SDATA_BEGIN = .;
    _SMALL_DATA_ = .;
    __A0_MEM = .;
    _A0_DATA_ = .;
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
    __A8_MEM = .;
    _A8_DATA_ = .;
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
    __A9_MEM = .;
    _A9_DATA_ = .;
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
    *(.data_tc0 .data_tc0.*)
    . = ALIGN(4);
    __DATA_END = .;
  } > DSPR0 AT > PFLASH0
  __DATA_LMA = LOADADDR(.data);

  .bss (NOLOAD) : ALIGN(4)
  {
    __BSS_BEGIN = .;
    *(.bss .bss.*)
    *(.bss_tc0 .bss_tc0.*)
    *(COMMON)
    . = ALIGN(4);
    __BSS_END = .;
  } > DSPR0

  .noinit (NOLOAD) : ALIGN(4)
  {
    __NOINIT_BEGIN = .;
    *(.noinit .noinit.*)
    *(.noinit_tc0 .noinit_tc0.*)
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

  .csa (NOLOAD) : ALIGN(64)
  {
    __CSA0 = .;
    __CSA0_BEGIN = .;
    __CSA_BEGIN = .;
    . += __CSA0_SIZE;
    . = ALIGN(64);
    __CSA0_END = .;
    __CSA_END = .;
  } > DSPR0

  .heap (NOLOAD) : ALIGN(8)
  {
    __HEAP_BEGIN = .;
    . += __HEAP_SIZE;
    . = ALIGN(8);
    __HEAP_END = .;
  } > DSPR0

  .istack (NOLOAD) : ALIGN(8)
  {
    __ISTACK0_END = .;
    . += __ISTACK0_SIZE;
    . = ALIGN(8);
    __ISTACK0 = .;
  } > DSPR0

  .ustack (NOLOAD) : ALIGN(8)
  {
    __USTACK0_END = .;
    __STACK_END = .;
    . += __USTACK0_SIZE;
    . = ALIGN(8);
    __USTACK0 = .;
    __STACK_BEGIN = .;
  } > DSPR0

  /* Secondary Cores (CPU1..CPU5) per-core data, bss, noinit, CSA, and stacks */
  .data_tc1 : ALIGN(4)
  {
    __DATA_TC1_BEGIN = .;
    *(.data_tc1 .data_tc1.* .data.tc1 .data.tc1.*)
    . = ALIGN(4);
    __DATA_TC1_END = .;
  } > DSPR1 AT > PFLASH0
  __DATA_TC1_LMA = LOADADDR(.data_tc1);

  .bss_tc1 (NOLOAD) : ALIGN(4)
  {
    __BSS_TC1_BEGIN = .;
    *(.bss_tc1 .bss_tc1.* .bss.tc1 .bss.tc1.*)
    . = ALIGN(4);
    __BSS_TC1_END = .;
  } > DSPR1

  .noinit_tc1 (NOLOAD) : ALIGN(4)
  {
    __NOINIT_TC1_BEGIN = .;
    *(.noinit_tc1 .noinit_tc1.* .noinit.tc1 .noinit.tc1.*)
    . = ALIGN(4);
    __NOINIT_TC1_END = .;
  } > DSPR1

  .csa_tc1 (NOLOAD) : ALIGN(64)
  {
    __CSA1 = .;
    __CSA1_BEGIN = .;
    . += __CSA1_SIZE;
    . = ALIGN(64);
    __CSA1_END = .;
  } > DSPR1

  .istack_tc1 (NOLOAD) : ALIGN(8)
  {
    __ISTACK1_END = .;
    . += __ISTACK1_SIZE;
    . = ALIGN(8);
    __ISTACK1 = .;
  } > DSPR1

  .ustack_tc1 (NOLOAD) : ALIGN(8)
  {
    __USTACK1_END = .;
    . += __USTACK1_SIZE;
    . = ALIGN(8);
    __USTACK1 = .;
  } > DSPR1

  .data_tc2 : ALIGN(4)
  {
    __DATA_TC2_BEGIN = .;
    *(.data_tc2 .data_tc2.* .data.tc2 .data.tc2.*)
    . = ALIGN(4);
    __DATA_TC2_END = .;
  } > DSPR2 AT > PFLASH0
  __DATA_TC2_LMA = LOADADDR(.data_tc2);

  .bss_tc2 (NOLOAD) : ALIGN(4)
  {
    __BSS_TC2_BEGIN = .;
    *(.bss_tc2 .bss_tc2.* .bss.tc2 .bss.tc2.*)
    . = ALIGN(4);
    __BSS_TC2_END = .;
  } > DSPR2

  .noinit_tc2 (NOLOAD) : ALIGN(4)
  {
    __NOINIT_TC2_BEGIN = .;
    *(.noinit_tc2 .noinit_tc2.* .noinit.tc2 .noinit.tc2.*)
    . = ALIGN(4);
    __NOINIT_TC2_END = .;
  } > DSPR2

  .csa_tc2 (NOLOAD) : ALIGN(64)
  {
    __CSA2 = .;
    __CSA2_BEGIN = .;
    . += __CSA2_SIZE;
    . = ALIGN(64);
    __CSA2_END = .;
  } > DSPR2

  .istack_tc2 (NOLOAD) : ALIGN(8)
  {
    __ISTACK2_END = .;
    . += __ISTACK2_SIZE;
    . = ALIGN(8);
    __ISTACK2 = .;
  } > DSPR2

  .ustack_tc2 (NOLOAD) : ALIGN(8)
  {
    __USTACK2_END = .;
    . += __USTACK2_SIZE;
    . = ALIGN(8);
    __USTACK2 = .;
  } > DSPR2

  .data_tc3 : ALIGN(4)
  {
    __DATA_TC3_BEGIN = .;
    *(.data_tc3 .data_tc3.* .data.tc3 .data.tc3.*)
    . = ALIGN(4);
    __DATA_TC3_END = .;
  } > DSPR3 AT > PFLASH0
  __DATA_TC3_LMA = LOADADDR(.data_tc3);

  .bss_tc3 (NOLOAD) : ALIGN(4)
  {
    __BSS_TC3_BEGIN = .;
    *(.bss_tc3 .bss_tc3.* .bss.tc3 .bss.tc3.*)
    . = ALIGN(4);
    __BSS_TC3_END = .;
  } > DSPR3

  .noinit_tc3 (NOLOAD) : ALIGN(4)
  {
    __NOINIT_TC3_BEGIN = .;
    *(.noinit_tc3 .noinit_tc3.* .noinit.tc3 .noinit.tc3.*)
    . = ALIGN(4);
    __NOINIT_TC3_END = .;
  } > DSPR3

  .csa_tc3 (NOLOAD) : ALIGN(64)
  {
    __CSA3 = .;
    __CSA3_BEGIN = .;
    . += __CSA3_SIZE;
    . = ALIGN(64);
    __CSA3_END = .;
  } > DSPR3

  .istack_tc3 (NOLOAD) : ALIGN(8)
  {
    __ISTACK3_END = .;
    . += __ISTACK3_SIZE;
    . = ALIGN(8);
    __ISTACK3 = .;
  } > DSPR3

  .ustack_tc3 (NOLOAD) : ALIGN(8)
  {
    __USTACK3_END = .;
    . += __USTACK3_SIZE;
    . = ALIGN(8);
    __USTACK3 = .;
  } > DSPR3

  .data_tc4 : ALIGN(4)
  {
    __DATA_TC4_BEGIN = .;
    *(.data_tc4 .data_tc4.* .data.tc4 .data.tc4.*)
    . = ALIGN(4);
    __DATA_TC4_END = .;
  } > DSPR4 AT > PFLASH0
  __DATA_TC4_LMA = LOADADDR(.data_tc4);

  .bss_tc4 (NOLOAD) : ALIGN(4)
  {
    __BSS_TC4_BEGIN = .;
    *(.bss_tc4 .bss_tc4.* .bss.tc4 .bss.tc4.*)
    . = ALIGN(4);
    __BSS_TC4_END = .;
  } > DSPR4

  .noinit_tc4 (NOLOAD) : ALIGN(4)
  {
    __NOINIT_TC4_BEGIN = .;
    *(.noinit_tc4 .noinit_tc4.* .noinit.tc4 .noinit.tc4.*)
    . = ALIGN(4);
    __NOINIT_TC4_END = .;
  } > DSPR4

  .csa_tc4 (NOLOAD) : ALIGN(64)
  {
    __CSA4 = .;
    __CSA4_BEGIN = .;
    . += __CSA4_SIZE;
    . = ALIGN(64);
    __CSA4_END = .;
  } > DSPR4

  .istack_tc4 (NOLOAD) : ALIGN(8)
  {
    __ISTACK4_END = .;
    . += __ISTACK4_SIZE;
    . = ALIGN(8);
    __ISTACK4 = .;
  } > DSPR4

  .ustack_tc4 (NOLOAD) : ALIGN(8)
  {
    __USTACK4_END = .;
    . += __USTACK4_SIZE;
    . = ALIGN(8);
    __USTACK4 = .;
  } > DSPR4

  .data_tc5 : ALIGN(4)
  {
    __DATA_TC5_BEGIN = .;
    *(.data_tc5 .data_tc5.* .data.tc5 .data.tc5.*)
    . = ALIGN(4);
    __DATA_TC5_END = .;
  } > DSPR5 AT > PFLASH0
  __DATA_TC5_LMA = LOADADDR(.data_tc5);

  .bss_tc5 (NOLOAD) : ALIGN(4)
  {
    __BSS_TC5_BEGIN = .;
    *(.bss_tc5 .bss_tc5.* .bss.tc5 .bss.tc5.*)
    . = ALIGN(4);
    __BSS_TC5_END = .;
  } > DSPR5

  .noinit_tc5 (NOLOAD) : ALIGN(4)
  {
    __NOINIT_TC5_BEGIN = .;
    *(.noinit_tc5 .noinit_tc5.* .noinit.tc5 .noinit.tc5.*)
    . = ALIGN(4);
    __NOINIT_TC5_END = .;
  } > DSPR5

  .csa_tc5 (NOLOAD) : ALIGN(64)
  {
    __CSA5 = .;
    __CSA5_BEGIN = .;
    . += __CSA5_SIZE;
    . = ALIGN(64);
    __CSA5_END = .;
  } > DSPR5

  .istack_tc5 (NOLOAD) : ALIGN(8)
  {
    __ISTACK5_END = .;
    . += __ISTACK5_SIZE;
    . = ALIGN(8);
    __ISTACK5 = .;
  } > DSPR5

  .ustack_tc5 (NOLOAD) : ALIGN(8)
  {
    __USTACK5_END = .;
    . += __USTACK5_SIZE;
    . = ALIGN(8);
    __USTACK5 = .;
  } > DSPR5

  /* Shared Distributed LMU (DLMU0..DLMU5) and optional calibration overlay */
  .shared_data : ALIGN(4)
  {
    __SHARED_DATA_BEGIN = .;
    *(.shared_data .shared_data.*)
    . = ALIGN(4);
    __SHARED_DATA_END = .;
  } > DLMU0 AT > PFLASH0
  __SHARED_DATA_LMA = LOADADDR(.shared_data);

  .shared_bss (NOLOAD) : ALIGN(4)
  {
    __SHARED_BSS_BEGIN = .;
    *(.shared_bss .shared_bss.*)
    . = ALIGN(4);
    __SHARED_BSS_END = .;
  } > DLMU0

  .shared_noinit (NOLOAD) : ALIGN(4)
  {
    __SHARED_NOINIT_BEGIN = .;
    *(.shared_noinit .shared_noinit.*)
    . = ALIGN(4);
    __SHARED_NOINIT_END = .;
  } > DLMU0

  .dlmu_data_tc0 : ALIGN(4)
  {
    __DLMU_DATA_TC0_BEGIN = .;
    *(.dlmu_data_tc0 .dlmu_data_tc0.* .dlmu_data .dlmu_data.*)
    . = ALIGN(4);
    __DLMU_DATA_TC0_END = .;
  } > DLMU0 AT > PFLASH0
  __DLMU_DATA_TC0_LMA = LOADADDR(.dlmu_data_tc0);

  .dlmu_bss_tc0 (NOLOAD) : ALIGN(4)
  {
    __DLMU_BSS_TC0_BEGIN = .;
    *(.dlmu_bss_tc0 .dlmu_bss_tc0.* .dlmu_bss .dlmu_bss.*)
    . = ALIGN(4);
    __DLMU_BSS_TC0_END = .;
  } > DLMU0

  .dlmu_noinit_tc0 (NOLOAD) : ALIGN(4)
  {
    __DLMU_NOINIT_TC0_BEGIN = .;
    *(.dlmu_noinit_tc0 .dlmu_noinit_tc0.* .dlmu_noinit .dlmu_noinit.*)
    . = ALIGN(4);
    __DLMU_NOINIT_TC0_END = .;
  } > DLMU0

  .cal_overlay : ALIGN(4)
  {
    __CAL_OVERLAY_BEGIN = .;
    *(.cal_overlay .cal_overlay.*)
    . = ALIGN(4);
    __CAL_OVERLAY_END = .;
  } > DLMU0 AT > PFLASH0
  __CAL_OVERLAY_LMA = LOADADDR(.cal_overlay);

  .dlmu_data_tc1 : ALIGN(4)
  {
    __DLMU_DATA_TC1_BEGIN = .;
    *(.dlmu_data_tc1 .dlmu_data_tc1.*)
    . = ALIGN(4);
    __DLMU_DATA_TC1_END = .;
  } > DLMU1 AT > PFLASH0
  __DLMU_DATA_TC1_LMA = LOADADDR(.dlmu_data_tc1);

  .dlmu_bss_tc1 (NOLOAD) : ALIGN(4)
  {
    __DLMU_BSS_TC1_BEGIN = .;
    *(.dlmu_bss_tc1 .dlmu_bss_tc1.*)
    . = ALIGN(4);
    __DLMU_BSS_TC1_END = .;
  } > DLMU1

  .dlmu_noinit_tc1 (NOLOAD) : ALIGN(4)
  {
    __DLMU_NOINIT_TC1_BEGIN = .;
    *(.dlmu_noinit_tc1 .dlmu_noinit_tc1.*)
    . = ALIGN(4);
    __DLMU_NOINIT_TC1_END = .;
  } > DLMU1

  .dlmu_data_tc2 : ALIGN(4)
  {
    __DLMU_DATA_TC2_BEGIN = .;
    *(.dlmu_data_tc2 .dlmu_data_tc2.*)
    . = ALIGN(4);
    __DLMU_DATA_TC2_END = .;
  } > DLMU2 AT > PFLASH0
  __DLMU_DATA_TC2_LMA = LOADADDR(.dlmu_data_tc2);

  .dlmu_bss_tc2 (NOLOAD) : ALIGN(4)
  {
    __DLMU_BSS_TC2_BEGIN = .;
    *(.dlmu_bss_tc2 .dlmu_bss_tc2.*)
    . = ALIGN(4);
    __DLMU_BSS_TC2_END = .;
  } > DLMU2

  .dlmu_noinit_tc2 (NOLOAD) : ALIGN(4)
  {
    __DLMU_NOINIT_TC2_BEGIN = .;
    *(.dlmu_noinit_tc2 .dlmu_noinit_tc2.*)
    . = ALIGN(4);
    __DLMU_NOINIT_TC2_END = .;
  } > DLMU2

  .dlmu_data_tc3 : ALIGN(4)
  {
    __DLMU_DATA_TC3_BEGIN = .;
    *(.dlmu_data_tc3 .dlmu_data_tc3.*)
    . = ALIGN(4);
    __DLMU_DATA_TC3_END = .;
  } > DLMU3 AT > PFLASH0
  __DLMU_DATA_TC3_LMA = LOADADDR(.dlmu_data_tc3);

  .dlmu_bss_tc3 (NOLOAD) : ALIGN(4)
  {
    __DLMU_BSS_TC3_BEGIN = .;
    *(.dlmu_bss_tc3 .dlmu_bss_tc3.*)
    . = ALIGN(4);
    __DLMU_BSS_TC3_END = .;
  } > DLMU3

  .dlmu_noinit_tc3 (NOLOAD) : ALIGN(4)
  {
    __DLMU_NOINIT_TC3_BEGIN = .;
    *(.dlmu_noinit_tc3 .dlmu_noinit_tc3.*)
    . = ALIGN(4);
    __DLMU_NOINIT_TC3_END = .;
  } > DLMU3

  .dlmu_data_tc4 : ALIGN(4)
  {
    __DLMU_DATA_TC4_BEGIN = .;
    *(.dlmu_data_tc4 .dlmu_data_tc4.*)
    . = ALIGN(4);
    __DLMU_DATA_TC4_END = .;
  } > DLMU4 AT > PFLASH0
  __DLMU_DATA_TC4_LMA = LOADADDR(.dlmu_data_tc4);

  .dlmu_bss_tc4 (NOLOAD) : ALIGN(4)
  {
    __DLMU_BSS_TC4_BEGIN = .;
    *(.dlmu_bss_tc4 .dlmu_bss_tc4.*)
    . = ALIGN(4);
    __DLMU_BSS_TC4_END = .;
  } > DLMU4

  .dlmu_noinit_tc4 (NOLOAD) : ALIGN(4)
  {
    __DLMU_NOINIT_TC4_BEGIN = .;
    *(.dlmu_noinit_tc4 .dlmu_noinit_tc4.*)
    . = ALIGN(4);
    __DLMU_NOINIT_TC4_END = .;
  } > DLMU4

  .dlmu_data_tc5 : ALIGN(4)
  {
    __DLMU_DATA_TC5_BEGIN = .;
    *(.dlmu_data_tc5 .dlmu_data_tc5.*)
    . = ALIGN(4);
    __DLMU_DATA_TC5_END = .;
  } > DLMU5 AT > PFLASH0
  __DLMU_DATA_TC5_LMA = LOADADDR(.dlmu_data_tc5);

  .dlmu_bss_tc5 (NOLOAD) : ALIGN(4)
  {
    __DLMU_BSS_TC5_BEGIN = .;
    *(.dlmu_bss_tc5 .dlmu_bss_tc5.*)
    . = ALIGN(4);
    __DLMU_BSS_TC5_END = .;
  } > DLMU5

  .dlmu_noinit_tc5 (NOLOAD) : ALIGN(4)
  {
    __DLMU_NOINIT_TC5_BEGIN = .;
    *(.dlmu_noinit_tc5 .dlmu_noinit_tc5.*)
    . = ALIGN(4);
    __DLMU_NOINIT_TC5_END = .;
  } > DLMU5

  /DISCARD/ :
  {
    *(.ARM.exidx*)
  }
}
