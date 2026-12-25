/* RustAuto LLD Linker Script Template for Infineon AURIX TC4Dx (Core 0, TC1.8) */
/* Memory map calibrated against TC4Dx User Manual v1.1:                          */
/*   NVM.PFLASH00 : 0x8000_0000 (2 MiB cached; 0xA000_0000 uncached)              */
/*   CPU0.DSPR    : 0x7000_0000 (240 KiB, + 16 KiB ext/DCACHE at 0x7003_C000)     */
/*   CPU0.PSPR    : 0x7010_0000 (64 KiB, + 32 KiB ext/PCACHE at 0x7011_0000)      */

MEMORY
{
  PFLASH00 (rx)  : ORIGIN = 0x80000000, LENGTH = 2M
  DSPR0    (rwx) : ORIGIN = 0x70000000, LENGTH = 240K
  PSPR0    (rwx) : ORIGIN = 0x70100000, LENGTH = 64K
}

ENTRY(_start)

__CSA_SIZE   = 16K;  /* Must be a multiple of 64 bytes */
__STACK_SIZE = 16K;

SECTIONS
{
  .text : ALIGN(4)
  {
    KEEP(*(.boot.bmhd))
    KEEP(*(.text._start))
    KEEP(*(.inttab*))
    KEEP(*(.traptab*))
    KEEP(*(.hvtab*))
    *(.text .text.*)
  } > PFLASH00

  .rodata : ALIGN(4)
  {
    *(.rodata .rodata.*)
  } > PFLASH00

  .sdata2 : ALIGN(4)
  {
    _SMALL_DATA2_ = .;
    *(.sdata2 .sdata2.* .srodata .srodata.* .zrodata .zrodata.*)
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

  .pspr_code : ALIGN(4)
  {
    __PSPR_BEGIN = .;
    *(.pspr .pspr.*)
    __PSPR_END = .;
  } > PSPR0 AT > PFLASH00
  __PSPR_LMA = LOADADDR(.pspr_code);

  .data : ALIGN(4)
  {
    __DATA_BEGIN = .;
    *(.data .data.*)
    __DATA_END = .;
  } > DSPR0 AT > PFLASH00
  __DATA_LMA = LOADADDR(.data);

  .sdata : ALIGN(4)
  {
    _SMALL_DATA_ = .;
    *(.sdata .sdata.*)
  } > DSPR0 AT > PFLASH00

  .sdata3 : ALIGN(4)
  {
    _SMALL_DATA3_ = .;
    *(.sdata3 .sdata3.* .a8data .a8data.*)
  } > DSPR0 AT > PFLASH00

  .sdata4 : ALIGN(4)
  {
    _SMALL_DATA4_ = .;
    *(.sdata4 .sdata4.* .a9data .a9data.*)
  } > DSPR0 AT > PFLASH00

  .bss (NOLOAD) : ALIGN(4)
  {
    __BSS_BEGIN = .;
    *(.bss .bss.*)
    *(COMMON)
    __BSS_END = .;
  } > DSPR0

  /* Hardware Context Save Area (CSA): strictly 64-byte aligned */
  .csa (NOLOAD) : ALIGN(64)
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

  /DISCARD/ :
  {
    *(.eh_frame*)
    *(.ARM.exidx*)
  }
}
