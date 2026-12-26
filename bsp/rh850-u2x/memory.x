/* RustAuto LLD Linker Script Template for Renesas RH850/U2B (PE0 self view) */
/* Memory map per RH850/U2B Group Hardware User's Manual Table 4.1 (Single Map).
 * CFLASH defaults to 6M (valid on U2B6/U2B10/U2B24; U2B10=10M, U2B24=24M).
 * LOCAL_RAM is the 64 KB self-mapped PE LRAM (0xFDE00000-0xFDE0FFFF).
 * CLUSTER_RAM / GLOBAL_RAM uses Cluster 0 (512K at 0xFE000000; U2B6=384K). */

MEMORY
{
  CFLASH     (rx)  : ORIGIN = 0x00000000, LENGTH = 6M
  LOCAL_RAM  (rwx) : ORIGIN = 0xFDE00000, LENGTH = 64K
  CLUSTER_RAM (rwx): ORIGIN = 0xFE000000, LENGTH = 384K
}

ENTRY(_start)

PROVIDE(__STACK_SIZE = 16K);
__LRAM_BEGIN = ORIGIN(LOCAL_RAM);
__LRAM_END   = ORIGIN(LOCAL_RAM) + LENGTH(LOCAL_RAM);
PROVIDE(__gp = ORIGIN(LOCAL_RAM) + 0x8000);

SECTIONS
{
  .vectortable 0x00000000 : ALIGN(512)
  {
    KEEP(*(.vectortable))
    KEEP(*(.eiint_table))
  } > CFLASH

  .text : ALIGN(4)
  {
    KEEP(*(.text._start))
    *(.text .text.*)
  } > CFLASH

  .rodata : ALIGN(4)
  {
    *(.rodata .rodata.*)
  } > CFLASH

  __llvm_prf_names : ALIGN(8)
  {
    PROVIDE(__start___llvm_prf_names = .);
    KEEP(*(__llvm_prf_names))
    PROVIDE(__stop___llvm_prf_names = .);
  } > CFLASH

  __llvm_prf_data : ALIGN(8)
  {
    PROVIDE(__start___llvm_prf_data = .);
    KEEP(*(__llvm_prf_data))
    PROVIDE(__stop___llvm_prf_data = .);
  } > CFLASH

  __llvm_prf_cnts : ALIGN(8)
  {
    PROVIDE(__start___llvm_prf_cnts = .);
    KEEP(*(__llvm_prf_cnts))
    PROVIDE(__stop___llvm_prf_cnts = .);
  } > LOCAL_RAM

  __llvm_prf_bits : ALIGN(8)
  {
    PROVIDE(__start___llvm_prf_bits = .);
    KEEP(*(__llvm_prf_bits))
    PROVIDE(__stop___llvm_prf_bits = .);
  } > LOCAL_RAM

  .data : ALIGN(4)
  {
    __DATA_BEGIN = .;
    *(.data .data.*)
    *(.sdata .sdata.*)
    __DATA_END = .;
  } > LOCAL_RAM AT > CFLASH
  __DATA_LMA = LOADADDR(.data);

  .bss (NOLOAD) : ALIGN(4)
  {
    __BSS_BEGIN = .;
    *(.bss .bss.*)
    *(.sbss .sbss.*)
    *(COMMON)
    __BSS_END = .;
  } > LOCAL_RAM

  .stack (NOLOAD) : ALIGN(8)
  {
    __STACK_END = .;
    . += __STACK_SIZE;
    . = ALIGN(8);
    __STACK_BEGIN = .;
  } > LOCAL_RAM

  /DISCARD/ :
  {
    *(.eh_frame*)
  }
}
