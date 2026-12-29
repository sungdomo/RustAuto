/* GENERATED FILE -- DO NOT EDIT DIRECTLY.
 * Template:   bsp/common/ld/tricore-illd.ld.in
 * Parameters: bsp/common/ld/targets.json
 * Regenerate: python3 scripts/gen-bsp-linker-scripts.py
 */

/* Infineon AURIX TC3xx (TC1.6.2) iLLD / TASKING-Compatible GNU Linker Script */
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
  PFLASH0          (rx)  : ORIGIN = 0x80000000, LENGTH = 3M
  PFLASH1          (rx)  : ORIGIN = 0x80300000, LENGTH = 3M
  PFLASH2          (rx)  : ORIGIN = 0x80600000, LENGTH = 3M
  PFLASH3          (rx)  : ORIGIN = 0x80900000, LENGTH = 3M
  PFLASH4          (rx)  : ORIGIN = 0x80C00000, LENGTH = 3M
  PFLASH5          (rx)  : ORIGIN = 0x80F00000, LENGTH = 1M
  DFLASH0          (rx)  : ORIGIN = 0xAF000000, LENGTH = 1M
  DFLASH1          (rx)  : ORIGIN = 0xAFC00000, LENGTH = 128K
  UCB_BMHD0_ORIG   (rx)  : ORIGIN = 0xAF400000, LENGTH = 512
  UCB_BMHD0_COPY   (rx)  : ORIGIN = 0xAF401000, LENGTH = 512
  UCB_PFLASH_ORIG  (rx)  : ORIGIN = 0xAF402000, LENGTH = 512
  UCB_DFLASH_ORIG  (rx)  : ORIGIN = 0xAF402200, LENGTH = 512
  UCB_DBG_ORIG     (rx)  : ORIGIN = 0xAF402400, LENGTH = 512
  UCB_SWAP_ORIG    (rx)  : ORIGIN = 0xAF402E00, LENGTH = 512
  UCB_PFLASH_COPY  (rx)  : ORIGIN = 0xAF403000, LENGTH = 512
  UCB_DFLASH_COPY  (rx)  : ORIGIN = 0xAF403200, LENGTH = 512
  UCB_DBG_COPY     (rx)  : ORIGIN = 0xAF403400, LENGTH = 512
  UCB_SWAP_COPY    (rx)  : ORIGIN = 0xAF403E00, LENGTH = 512

  PSPR0            (rwx) : ORIGIN = 0x70100000, LENGTH = 64K
  PSPR1            (rwx) : ORIGIN = 0x60100000, LENGTH = 64K
  PSPR2            (rwx) : ORIGIN = 0x50100000, LENGTH = 64K
  PSPR3            (rwx) : ORIGIN = 0x40100000, LENGTH = 64K
  PSPR4            (rwx) : ORIGIN = 0x30100000, LENGTH = 64K
  PSPR5            (rwx) : ORIGIN = 0x10100000, LENGTH = 64K

  DSPR0            (rwx) : ORIGIN = 0x70000000, LENGTH = 240K
  DSPR1            (rwx) : ORIGIN = 0x60000000, LENGTH = 240K
  DSPR2            (rwx) : ORIGIN = 0x50000000, LENGTH = 96K
  DSPR3            (rwx) : ORIGIN = 0x40000000, LENGTH = 96K
  DSPR4            (rwx) : ORIGIN = 0x30000000, LENGTH = 96K
  DSPR5            (rwx) : ORIGIN = 0x10000000, LENGTH = 96K

  DLMU0            (rwx) : ORIGIN = 0x90000000, LENGTH = 64K
  DLMU1            (rwx) : ORIGIN = 0x90010000, LENGTH = 64K
  DLMU2            (rwx) : ORIGIN = 0x90020000, LENGTH = 64K
  DLMU3            (rwx) : ORIGIN = 0x90030000, LENGTH = 64K
  DLMU4            (rwx) : ORIGIN = 0x90100000, LENGTH = 64K
  DLMU5            (rwx) : ORIGIN = 0x90110000, LENGTH = 64K
}

SECTIONS
{
  /* Dedicated UCB Boot Mode Header regions (outside PFLASH0) */
  .bmhd_0 : ALIGN(4)
  {
    KEEP(*(.bmhd_0 .boot.bmhd))
  } > UCB_BMHD0_ORIG

  .bmhd_0_copy : ALIGN(4)
  {
    KEEP(*(.bmhd_0_copy))
  } > UCB_BMHD0_COPY

  .ucb_swap_orig : ALIGN(4)
  {
    KEEP(*(.ucb_swap_orig))
  } > UCB_SWAP_ORIG

  .ucb_swap_copy : ALIGN(4)
  {
    KEEP(*(.ucb_swap_copy))
  } > UCB_SWAP_COPY

  .ucb_pflash_orig : ALIGN(4)
  {
    KEEP(*(.ucb_pflash_orig))
  } > UCB_PFLASH_ORIG

  .ucb_pflash_copy : ALIGN(4)
  {
    KEEP(*(.ucb_pflash_copy))
  } > UCB_PFLASH_COPY

  .ucb_dflash_orig : ALIGN(4)
  {
    KEEP(*(.ucb_dflash_orig))
  } > UCB_DFLASH_ORIG

  .ucb_dflash_copy : ALIGN(4)
  {
    KEEP(*(.ucb_dflash_copy))
  } > UCB_DFLASH_COPY

  .ucb_dbg_orig : ALIGN(4)
  {
    KEEP(*(.ucb_dbg_orig))
  } > UCB_DBG_ORIG

  .ucb_dbg_copy : ALIGN(4)
  {
    KEEP(*(.ucb_dbg_copy))
  } > UCB_DBG_COPY

  .dflash0 : ALIGN(8)
  {
    KEEP(*(.dflash0 .dflash0.*))
  } > DFLASH0

  .dflash1 : ALIGN(8)
  {
    KEEP(*(.dflash1 .dflash1.*))
  } > DFLASH1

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
    LONG(0 + ADDR(__llvm_prf_cnts));  LONG(SIZEOF(__llvm_prf_cnts));
    LONG(0 + ADDR(__llvm_prf_bits));  LONG(SIZEOF(__llvm_prf_bits));
    LONG(-1); LONG(-1);
  } > PFLASH0

  .copy_sec : ALIGN(4)
  {
    __copy_table = .;
    LONG(LOADADDR(.pspr_code));       LONG(0 + ADDR(.pspr_code));       LONG(SIZEOF(.pspr_code));
    LONG(LOADADDR(.data));            LONG(0 + ADDR(.data));            LONG(SIZEOF(.data));
    LONG(LOADADDR(.sdata));           LONG(0 + ADDR(.sdata));           LONG(SIZEOF(.sdata));
    LONG(LOADADDR(.sdata3));          LONG(0 + ADDR(.sdata3));          LONG(SIZEOF(.sdata3));
    LONG(LOADADDR(.sdata4));          LONG(0 + ADDR(.sdata4));          LONG(SIZEOF(.sdata4));
    LONG(LOADADDR(.zdata));           LONG(0 + ADDR(.zdata));           LONG(SIZEOF(.zdata));
    LONG(LOADADDR(__llvm_prf_data));  LONG(0 + ADDR(__llvm_prf_data));  LONG(SIZEOF(__llvm_prf_data));
    LONG(-1); LONG(-1); LONG(-1);
  } > PFLASH0

  .pspr_code : ALIGN(4)
  {
    __PSPR_BEGIN = .;
    *(.pspr .pspr.*)
    . = ALIGN(4);
    __PSPR_END = .;
  } > PSPR0 AT > PFLASH0
  __PSPR_LMA = LOADADDR(.pspr_code);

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

  /* Secondary Cores (CPU1..CPU5) per-core CSA, Interrupt Stack, and User Stack */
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

  /DISCARD/ :
  {
    *(.ARM.exidx*)
  }
}
