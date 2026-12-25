/* RustAuto Standalone C/C++17 Default Linker Script for TriCore (QEMU tc37x compatible) */

MEMORY
{
  PFLASH0 (rx)  : ORIGIN = 0x80000000, LENGTH = 3M
  DSPR0   (rwx) : ORIGIN = 0xD0000000, LENGTH = 48K
}

ENTRY(_start)
EXTERN(_start)

__CSA_SIZE   = 8K;   /* Must be a multiple of 64 bytes */
__STACK_SIZE = 16K;
__HEAP_SIZE  = 16K;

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
    PROVIDE(_SMALL_DATA2_ = .);
    *(.rodata .rodata.*)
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

  .data : ALIGN(4)
  {
    __DATA_BEGIN = .;
    PROVIDE(_SMALL_DATA_ = .);
    PROVIDE(_SMALL_DATA3_ = .);
    PROVIDE(_SMALL_DATA4_ = .);
    *(.data .data.*)
    *(.sdata .sdata.*)
    . = ALIGN(4);
    __DATA_END = .;
  } > DSPR0 AT > PFLASH0
  __DATA_LMA = LOADADDR(.data);

  .bss (NOLOAD) : ALIGN(4)
  {
    __BSS_BEGIN = .;
    *(.bss .bss.*)
    *(.sbss .sbss.*)
    *(COMMON)
    . = ALIGN(4);
    __BSS_END = .;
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
