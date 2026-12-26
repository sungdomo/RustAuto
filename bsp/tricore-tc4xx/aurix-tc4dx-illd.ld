/* Infineon AURIX TC4Dx (TC1.8) iLLD / TASKING-Compatible GNU Linker Script */
/* Exports standard iLLD/TASKING symbols alongside RustAuto SDA & coverage. */

OUTPUT_FORMAT("elf32-tricore")
OUTPUT_ARCH(tricore)
ENTRY(_start)

PROVIDE(__CSA0_SIZE    = 8K);  /* Must be a multiple of 64 bytes */
PROVIDE(__USTACK0_SIZE = 16K);
PROVIDE(__ISTACK0_SIZE = 4K);
PROVIDE(__HEAP_SIZE    = 16K);

MEMORY
{
  PFLASH0 (rx)  : ORIGIN = 0x80000000, LENGTH = 4M
  PSPR0   (rwx) : ORIGIN = 0x70100000, LENGTH = 64K
  DSPR0   (rwx) : ORIGIN = 0x70000000, LENGTH = 240K
  DLMU0   (rwx) : ORIGIN = 0x90000000, LENGTH = 512K
}

SECTIONS
{
  .bmhd_0 : ALIGN(4)
  {
    KEEP(*(.bmhd_0 .boot.bmhd))
  } > PFLASH0

  .text : ALIGN(4)
  {
    KEEP(*(.text._start))
    *(.text .text.*)
    . = ALIGN(4);
  } > PFLASH0

  .inttab_tc0 (0x80002000) : ALIGN(8192)
  {
    __INTTAB_CPU0 = .;
    KEEP(*(.inttab_tc0 .inttab*))
  } > PFLASH0

  .traptab_tc0 (0x80000100) : ALIGN(256)
  {
    __TRAPTAB_CPU0 = .;
    KEEP(*(.traptab_tc0 .traptab*))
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

  /* TASKING/iLLD startup copy & clear tables */
  .clear_sec : ALIGN(4)
  {
    __clear_table = .;
    LONG(0 + ADDR(.bss));   LONG(SIZEOF(.bss));
    LONG(0 + ADDR(.sbss));  LONG(SIZEOF(.sbss));
    LONG(0 + ADDR(.sbss3)); LONG(SIZEOF(.sbss3));
    LONG(0 + ADDR(.sbss4)); LONG(SIZEOF(.sbss4));
    LONG(0 + ADDR(.zbss));  LONG(SIZEOF(.zbss));
    LONG(-1); LONG(-1);
  } > PFLASH0

  .copy_sec : ALIGN(4)
  {
    __copy_table = .;
    LONG(LOADADDR(.data));   LONG(0 + ADDR(.data));   LONG(SIZEOF(.data));
    LONG(LOADADDR(.sdata));  LONG(0 + ADDR(.sdata));  LONG(SIZEOF(.sdata));
    LONG(LOADADDR(.sdata3)); LONG(0 + ADDR(.sdata3)); LONG(SIZEOF(.sdata3));
    LONG(LOADADDR(.sdata4)); LONG(0 + ADDR(.sdata4)); LONG(SIZEOF(.sdata4));
    LONG(LOADADDR(.zdata));  LONG(0 + ADDR(.zdata));  LONG(SIZEOF(.zdata));
    LONG(-1); LONG(-1); LONG(-1);
  } > PFLASH0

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
  } > DSPR0 AT > PFLASH0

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
    _SMALL_DATA3_ = .;
    __A8_MEM = .;
    _A8_DATA_ = .;
    *(.sdata3 .sdata3.* .a8data .a8data.*)
    . = ALIGN(4);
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
    _SMALL_DATA4_ = .;
    __A9_MEM = .;
    _A9_DATA_ = .;
    *(.sdata4 .sdata4.* .a9data .a9data.*)
    . = ALIGN(4);
  } > DSPR0 AT > PFLASH0

  .sbss4 (NOLOAD) : ALIGN(4)
  {
    __SBSS4_BEGIN = .;
    *(.sbss4 .sbss4.*)
    . = ALIGN(4);
    __SBSS4_END = .;
  } > DSPR0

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

  /DISCARD/ :
  {
    *(.ARM.exidx*)
  }
}
