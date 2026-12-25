/* RustAuto LLD Linker Script for QEMU tricore_testboard (-M tricore_testboard) */

MEMORY
{
  PFLASH0 (rx)  : ORIGIN = 0x80000000, LENGTH = 3M
  DSPR0   (rwx) : ORIGIN = 0xD0000000, LENGTH = 240K
}

ENTRY(_start)

__CSA_SIZE   = 8K;   /* Must be a multiple of 64 bytes */
__STACK_SIZE = 16K;

SECTIONS
{
  .text : ALIGN(4)
  {
    KEEP(*(.boot.bmhd))
    KEEP(*(.text._start))
    KEEP(*(.inttab*))
    KEEP(*(.traptab*))
    *(.text .text.*)
  } > PFLASH0

  .rodata : ALIGN(4)
  {
    *(.rodata .rodata.*)
  } > PFLASH0

  .sdata2 : ALIGN(4)
  {
    _SMALL_DATA2_ = .;
    *(.sdata2 .sdata2.* .srodata .srodata.* .zrodata .zrodata.*)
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
  } > PFLASH0

  .data : ALIGN(4)
  {
    __DATA_BEGIN = .;
    *(.data .data.*)
    . = ALIGN(4);
    _SMALL_DATA_ = .;
    *(.sdata .sdata.*)
    . = ALIGN(4);
    _SMALL_DATA3_ = .;
    *(.sdata3 .sdata3.* .a8data .a8data.*)
    . = ALIGN(4);
    _SMALL_DATA4_ = .;
    *(.sdata4 .sdata4.* .a9data .a9data.*)
    . = ALIGN(4);
    __DATA_END = .;
  } > DSPR0 AT > PFLASH0
  __DATA_LMA = LOADADDR(.data);

  .bss (NOLOAD) : ALIGN(4)
  {
    __BSS_BEGIN = .;
    *(.bss .bss.*)
    *(COMMON)
    __BSS_END = .;
  } > DSPR0

  /* Hardware Context Save Area (CSA): strictly 64-byte aligned at segment 0xD + 0x1000 */
  .csa 0xD0001000 (NOLOAD) : ALIGN(64)
  {
    __CSA_BEGIN = .;
    . += __CSA_SIZE;
    . = ALIGN(64);
    __CSA_END = .;
  } > DSPR0

  .stack (NOLOAD) : ALIGN(8)
  {
    __STACK_END = .;
    . += __STACK_SIZE;
    . = ALIGN(8);
    __STACK_BEGIN = .;
  } > DSPR0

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

  /DISCARD/ :
  {
    *(.eh_frame*)
    *(.ARM.exidx*)
  }
}
