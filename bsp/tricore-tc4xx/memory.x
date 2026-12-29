/* GENERATED FILE -- DO NOT EDIT DIRECTLY.
 * Template:   bsp/common/ld/tricore-flash.x.in
 * Parameters: bsp/common/ld/targets.json
 * Regenerate: python3 scripts/gen-bsp-linker-scripts.py
 */

/* RustAuto LLD Linker Script Template for Infineon AURIX TC4Dx (Multi-Core CPU0..CPU5, TC1.8) */
/* Memory map calibrated against TC4Dx User Manual v1.1:                                       */
/*   NVM.PFLASH00       : 0x8000_0000 (2 MiB cached; 0xA000_0000 uncached)                     */
/*   DMU.UCB_BMHD0_ORIG : 0xAE40_4800 (2 KiB; COPY at 0xAE40_5000)                             */
/*   CPU0..5 DSPR       : 0x7000_0000 .. 0x2000_0000 (240 KiB each)                            */
/*   CPU0..5 PSPR       : 0x7010_0000 .. 0x2010_0000 (64 KiB each)                             */
/*   DLMU0..5           : 0x9000_0000 .. 0x9028_0000 (512 KiB each)                            */

MEMORY
{
  PFLASH00         (rx)  : ORIGIN = 0x80000000, LENGTH = 2M
  PFLASH01         (rx)  : ORIGIN = 0x80200000, LENGTH = 2M
  PFLASH10         (rx)  : ORIGIN = 0x80400000, LENGTH = 2M
  PFLASH11         (rx)  : ORIGIN = 0x80600000, LENGTH = 2M
  PFLASH20         (rx)  : ORIGIN = 0x80800000, LENGTH = 2M
  PFLASH21         (rx)  : ORIGIN = 0x80A00000, LENGTH = 2M
  DFLASH0          (rx)  : ORIGIN = 0xAE000000, LENGTH = 1M
  DFLASH1          (rx)  : ORIGIN = 0xAE800000, LENGTH = 128K
  UCB_SWAP_ORIG    (rx)  : ORIGIN = 0xAE402000, LENGTH = 2K
  UCB_SWAP_COPY    (rx)  : ORIGIN = 0xAE402800, LENGTH = 2K
  UCB_BMHD0_ORIG   (rx)  : ORIGIN = 0xAE404800, LENGTH = 2K
  UCB_BMHD0_COPY   (rx)  : ORIGIN = 0xAE405000, LENGTH = 2K
  UCB_PFLASH_ORIG  (rx)  : ORIGIN = 0xAE405800, LENGTH = 2K
  UCB_PFLASH_COPY  (rx)  : ORIGIN = 0xAE406000, LENGTH = 2K
  UCB_DFLASH_ORIG  (rx)  : ORIGIN = 0xAE406800, LENGTH = 2K
  UCB_DFLASH_COPY  (rx)  : ORIGIN = 0xAE407000, LENGTH = 2K
  UCB_DBG_ORIG     (rx)  : ORIGIN = 0xAE407800, LENGTH = 2K
  UCB_DBG_COPY     (rx)  : ORIGIN = 0xAE408000, LENGTH = 2K

  DSPR0            (rwx) : ORIGIN = 0x70000000, LENGTH = 240K
  DSPR1            (rwx) : ORIGIN = 0x60000000, LENGTH = 240K
  DSPR2            (rwx) : ORIGIN = 0x50000000, LENGTH = 240K
  DSPR3            (rwx) : ORIGIN = 0x40000000, LENGTH = 240K
  DSPR4            (rwx) : ORIGIN = 0x30000000, LENGTH = 240K
  DSPR5            (rwx) : ORIGIN = 0x20000000, LENGTH = 240K

  PSPR0            (rwx) : ORIGIN = 0x70100000, LENGTH = 64K
  PSPR1            (rwx) : ORIGIN = 0x60100000, LENGTH = 64K
  PSPR2            (rwx) : ORIGIN = 0x50100000, LENGTH = 64K
  PSPR3            (rwx) : ORIGIN = 0x40100000, LENGTH = 64K
  PSPR4            (rwx) : ORIGIN = 0x30100000, LENGTH = 64K
  PSPR5            (rwx) : ORIGIN = 0x20100000, LENGTH = 64K

  DLMU0            (rwx) : ORIGIN = 0x90000000, LENGTH = 512K
  DLMU1            (rwx) : ORIGIN = 0x90080000, LENGTH = 512K
  DLMU2            (rwx) : ORIGIN = 0x90100000, LENGTH = 512K
  DLMU3            (rwx) : ORIGIN = 0x90180000, LENGTH = 512K
  DLMU4            (rwx) : ORIGIN = 0x90200000, LENGTH = 512K
  DLMU5            (rwx) : ORIGIN = 0x90280000, LENGTH = 512K
}

ENTRY(_start)

PROVIDE(__CSA_SIZE   = 16K);  /* Must be a multiple of 64 bytes */
PROVIDE(__STACK_SIZE = 16K);
PROVIDE(__ISTACK0_SIZE = 4K);
PROVIDE(__HEAP_SIZE  = 16K);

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

SECTIONS
{
  /* Dedicated DMU UCB Boot Mode Header regions (outside PFLASH00) */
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

  .traptab_tc0 : ALIGN(256)
  {
    __TRAPTAB_CPU0 = .;
    KEEP(*(.traptab_tc0 .traptab_tc0.* .traptab))
  } > PFLASH00

  .traptab_tc1 : ALIGN(256)
  {
    KEEP(*(.traptab_tc1 .traptab_tc1.*))
  } > PFLASH00

  .traptab_tc2 : ALIGN(256)
  {
    KEEP(*(.traptab_tc2 .traptab_tc2.*))
  } > PFLASH00

  .traptab_tc3 : ALIGN(256)
  {
    KEEP(*(.traptab_tc3 .traptab_tc3.*))
  } > PFLASH00

  .traptab_tc4 : ALIGN(256)
  {
    KEEP(*(.traptab_tc4 .traptab_tc4.*))
  } > PFLASH00

  .traptab_tc5 : ALIGN(256)
  {
    KEEP(*(.traptab_tc5 .traptab_tc5.*))
  } > PFLASH00

  PROVIDE(__TRAPTAB_CPU1 = (SIZEOF(.traptab_tc1) > 0) ? ADDR(.traptab_tc1) : __TRAPTAB_CPU0);
  PROVIDE(__TRAPTAB_CPU2 = (SIZEOF(.traptab_tc2) > 0) ? ADDR(.traptab_tc2) : __TRAPTAB_CPU0);
  PROVIDE(__TRAPTAB_CPU3 = (SIZEOF(.traptab_tc3) > 0) ? ADDR(.traptab_tc3) : __TRAPTAB_CPU0);
  PROVIDE(__TRAPTAB_CPU4 = (SIZEOF(.traptab_tc4) > 0) ? ADDR(.traptab_tc4) : __TRAPTAB_CPU0);
  PROVIDE(__TRAPTAB_CPU5 = (SIZEOF(.traptab_tc5) > 0) ? ADDR(.traptab_tc5) : __TRAPTAB_CPU0);

  .inttab_tc0 : ALIGN(8192)
  {
    __INTTAB_CPU0 = .;
    KEEP(*(.inttab_tc0 .inttab_tc0.* .inttab))
  } > PFLASH00

  .inttab_tc1 : ALIGN(8192)
  {
    KEEP(*(.inttab_tc1 .inttab_tc1.*))
  } > PFLASH00

  .inttab_tc2 : ALIGN(8192)
  {
    KEEP(*(.inttab_tc2 .inttab_tc2.*))
  } > PFLASH00

  .inttab_tc3 : ALIGN(8192)
  {
    KEEP(*(.inttab_tc3 .inttab_tc3.*))
  } > PFLASH00

  .inttab_tc4 : ALIGN(8192)
  {
    KEEP(*(.inttab_tc4 .inttab_tc4.*))
  } > PFLASH00

  .inttab_tc5 : ALIGN(8192)
  {
    KEEP(*(.inttab_tc5 .inttab_tc5.*))
  } > PFLASH00

  PROVIDE(__INTTAB_CPU1 = (SIZEOF(.inttab_tc1) > 0) ? ADDR(.inttab_tc1) : __INTTAB_CPU0);
  PROVIDE(__INTTAB_CPU2 = (SIZEOF(.inttab_tc2) > 0) ? ADDR(.inttab_tc2) : __INTTAB_CPU0);
  PROVIDE(__INTTAB_CPU3 = (SIZEOF(.inttab_tc3) > 0) ? ADDR(.inttab_tc3) : __INTTAB_CPU0);
  PROVIDE(__INTTAB_CPU4 = (SIZEOF(.inttab_tc4) > 0) ? ADDR(.inttab_tc4) : __INTTAB_CPU0);
  PROVIDE(__INTTAB_CPU5 = (SIZEOF(.inttab_tc5) > 0) ? ADDR(.inttab_tc5) : __INTTAB_CPU0);

  .hvtab_tc0 : ALIGN(256)
  {
    __HVTAB_CPU0 = .;
    KEEP(*(.hvtab_tc0 .hvtab_tc0.* .hvtab))
  } > PFLASH00

  .hvtab_tc1 : ALIGN(256)
  {
    KEEP(*(.hvtab_tc1 .hvtab_tc1.*))
  } > PFLASH00

  .hvtab_tc2 : ALIGN(256)
  {
    KEEP(*(.hvtab_tc2 .hvtab_tc2.*))
  } > PFLASH00

  .hvtab_tc3 : ALIGN(256)
  {
    KEEP(*(.hvtab_tc3 .hvtab_tc3.*))
  } > PFLASH00

  .hvtab_tc4 : ALIGN(256)
  {
    KEEP(*(.hvtab_tc4 .hvtab_tc4.*))
  } > PFLASH00

  .hvtab_tc5 : ALIGN(256)
  {
    KEEP(*(.hvtab_tc5 .hvtab_tc5.*))
  } > PFLASH00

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
  } > PFLASH00

  .rodata : ALIGN(4)
  {
    *(.rodata .rodata.*)
    . = ALIGN(4);
  } > PFLASH00

  .sdata2 : ALIGN(4)
  {
    _SMALL_DATA2_ = .;
    *(.sdata2 .sdata2.* .srodata .srodata.* .zrodata .zrodata.*)
    . = ALIGN(4);
  } > PFLASH00

  .init_array : ALIGN(4)
  {
    PROVIDE_HIDDEN(__init_array_start = .);
    KEEP(*(SORT_BY_INIT_PRIORITY(.init_array.*) SORT_BY_INIT_PRIORITY(.ctors.*)))
    KEEP(*(.init_array .ctors))
    PROVIDE_HIDDEN(__init_array_end = .);
  } > PFLASH00

  .fini_array : ALIGN(4)
  {
    PROVIDE_HIDDEN(__fini_array_start = .);
    KEEP(*(SORT_BY_INIT_PRIORITY(.fini_array.*) SORT_BY_INIT_PRIORITY(.dtors.*)))
    KEEP(*(.fini_array .dtors))
    PROVIDE_HIDDEN(__fini_array_end = .);
  } > PFLASH00

  .gcc_except_table : ALIGN(4)
  {
    KEEP(*(.gcc_except_table .gcc_except_table.*))
  } > PFLASH00

  .eh_frame_hdr : ALIGN(4)
  {
    PROVIDE_HIDDEN(__eh_frame_hdr_start = .);
    KEEP(*(.eh_frame_hdr))
    PROVIDE_HIDDEN(__eh_frame_hdr_end = .);
  } > PFLASH00

  .eh_frame : ALIGN(4)
  {
    PROVIDE_HIDDEN(__eh_frame_start = .);
    KEEP(*(.eh_frame .eh_frame.*))
    LONG(0);
    PROVIDE_HIDDEN(__eh_frame_end = .);
  } > PFLASH00

  /* Linker-generated startup clear & copy tables (iLLD/TASKING tuple layout) */
  .clear_sec : ALIGN(4)
  {
    __clear_table = .;
    LONG(0 + ADDR(.bss));   LONG(SIZEOF(.bss));
    LONG(0 + ADDR(.sbss));  LONG(SIZEOF(.sbss));
    LONG(0 + ADDR(.sbss3)); LONG(SIZEOF(.sbss3));
    LONG(0 + ADDR(.sbss4));           LONG(SIZEOF(.sbss4));
    LONG(0 + ADDR(.zbss));            LONG(SIZEOF(.zbss));
    LONG(0 + ADDR(__llvm_prf_cnts));  LONG(SIZEOF(__llvm_prf_cnts));
    LONG(0 + ADDR(__llvm_prf_bits));  LONG(SIZEOF(__llvm_prf_bits));
    LONG(-1); LONG(-1);
  } > PFLASH00

  .copy_sec : ALIGN(4)
  {
    __copy_table = .;
    LONG(LOADADDR(.pspr_code)); LONG(0 + ADDR(.pspr_code)); LONG(SIZEOF(.pspr_code));
    LONG(LOADADDR(.data));      LONG(0 + ADDR(.data));      LONG(SIZEOF(.data));
    LONG(LOADADDR(.sdata));     LONG(0 + ADDR(.sdata));     LONG(SIZEOF(.sdata));
    LONG(LOADADDR(.sdata3));    LONG(0 + ADDR(.sdata3));    LONG(SIZEOF(.sdata3));
    LONG(LOADADDR(.sdata4));    LONG(0 + ADDR(.sdata4));    LONG(SIZEOF(.sdata4));
    LONG(LOADADDR(.zdata));     LONG(0 + ADDR(.zdata));     LONG(SIZEOF(.zdata));
    LONG(-1); LONG(-1); LONG(-1);
  } > PFLASH00

  __llvm_prf_names : ALIGN(8)
  {
    PROVIDE(__start___llvm_prf_names = .);
    KEEP(*(__llvm_prf_names))
    PROVIDE(__stop___llvm_prf_names = .);
  } > PFLASH00

  __llvm_prf_data : ALIGN(8)
  {
    PROVIDE(__start___llvm_prf_data = .);
    KEEP(*(__llvm_prf_data))
    PROVIDE(__stop___llvm_prf_data = .);
  } > PFLASH00

  .zdata : ALIGN(4)
  {
    *(.zdata .zdata.*)
    . = ALIGN(4);
  } > DSPR0 AT > PFLASH00

  .zbss (NOLOAD) : ALIGN(4)
  {
    *(.zbss .zbss.*)
    . = ALIGN(4);
  } > DSPR0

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

  .pspr_code : ALIGN(4)
  {
    __PSPR_BEGIN = .;
    *(.pspr .pspr.*)
    . = ALIGN(4);
    __PSPR_END = .;
  } > PSPR0 AT > PFLASH00
  __PSPR_LMA = LOADADDR(.pspr_code);

  /* Paired Small Data Area sections in DSPR0 (contiguous per base register) */
  .sdata : ALIGN(4)
  {
    __SDATA_BEGIN = .;
    _SMALL_DATA_ = .;
    *(.sdata .sdata.*)
    . = ALIGN(4);
    __SDATA_END = .;
  } > DSPR0 AT > PFLASH00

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
  } > DSPR0 AT > PFLASH00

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
  } > DSPR0 AT > PFLASH00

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
  } > DSPR0 AT > PFLASH00
  __DATA_LMA = LOADADDR(.data);

  .bss (NOLOAD) : ALIGN(4)
  {
    __BSS_BEGIN = .;
    *(.bss .bss.*)
    *(COMMON)
    . = ALIGN(4);
    __BSS_END = .;
  } > DSPR0

  /* Core 0 Hardware Context Save Area (CSA), Heap, Interrupt Stack, and User Stack */
  .csa (NOLOAD) : ALIGN(64)
  {
    __CSA0_BEGIN = .;
    __CSA_BEGIN = .;
    . += __CSA_SIZE;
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

  .stack (NOLOAD) : ALIGN(8)
  {
    __USTACK0_END = .;
    __STACK_END = .;
    . += __STACK_SIZE;
    . = ALIGN(8);
    __USTACK0 = .;
    __STACK_BEGIN = .;
  } > DSPR0

  /* Secondary Cores (CPU1..CPU5) per-core CSA, Interrupt Stack, and User Stack */
  .csa_tc1 (NOLOAD) : ALIGN(64)
  {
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
