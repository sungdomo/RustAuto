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

PROVIDE(__CSA_SIZE   = 16K); /* Must be a multiple of 64 bytes */
PROVIDE(__STACK_SIZE = 16K);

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

  /* Linker-generated startup clear & copy tables (iLLD/TASKING tuple layout) */
  .clear_sec : ALIGN(4)
  {
    __clear_table = .;
    LONG(0 + ADDR(.bss));   LONG(SIZEOF(.bss));
    LONG(0 + ADDR(.sbss));  LONG(SIZEOF(.sbss));
    LONG(0 + ADDR(.sbss3)); LONG(SIZEOF(.sbss3));
    LONG(0 + ADDR(.sbss4)); LONG(SIZEOF(.sbss4));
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
