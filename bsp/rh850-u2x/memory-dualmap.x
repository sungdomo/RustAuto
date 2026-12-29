/* RustAuto LLD Dual-Map Linker Script for Renesas RH850/U2B (Multi-PE PE0..PE3) */
/* Memory map per RH850/U2B Group Hardware User's Manual Table 4.1 (Dual Map A/B).
 * CFLASH_BANK_A (0x00000000, 3M) is the active execution bank.
 * CFLASH_BANK_B (0x00300000, 3M) is the inactive OTA staging bank.
 * DFLASH        (0xFF200000, 192K) provides Data Flash / EEPROM storage.
 * OPBT_AREA     (0xFF320080, 32) holds Option Bytes OPBT0..OPBT7.
 * LOCAL_RAM     (0xFDE00000, 64K) hosts .ram_code (FACI flash driver), .data, .bss, and stack. */

MEMORY
{
  CFLASH_BANK_A (rx)  : ORIGIN = 0x00000000, LENGTH = 3M
  CFLASH_BANK_B (rx)  : ORIGIN = 0x00300000, LENGTH = 3M
  DFLASH        (rx)  : ORIGIN = 0xFF200000, LENGTH = 192K
  OPBT_AREA     (rx)  : ORIGIN = 0xFF320080, LENGTH = 32
  LOCAL_RAM     (rwx) : ORIGIN = 0xFDE00000, LENGTH = 64K
  PE0_LRAM      (rwx) : ORIGIN = 0xFDC00000, LENGTH = 64K
  PE1_LRAM      (rwx) : ORIGIN = 0xFDA00000, LENGTH = 64K
  PE2_LRAM      (rwx) : ORIGIN = 0xFD800000, LENGTH = 64K
  PE3_LRAM      (rwx) : ORIGIN = 0xFD600000, LENGTH = 64K
  CLUSTER_RAM   (rwx) : ORIGIN = 0xFE000000, LENGTH = 384K
  CLUSTER1_RAM  (rwx) : ORIGIN = 0xFE100000, LENGTH = 384K
}

ENTRY(_start)

PROVIDE(__STACK_SIZE = 16K);
PROVIDE(__HEAP_SIZE  = 64K);
__LRAM_BEGIN = ORIGIN(LOCAL_RAM);
__LRAM_END   = ORIGIN(LOCAL_RAM) + LENGTH(LOCAL_RAM);
__CRAM_BEGIN = ORIGIN(CLUSTER_RAM);
__CRAM_END   = ORIGIN(CLUSTER_RAM) + LENGTH(CLUSTER_RAM);
__CFLASH_BANK_A_BEGIN = ORIGIN(CFLASH_BANK_A);
__CFLASH_BANK_A_END   = ORIGIN(CFLASH_BANK_A) + LENGTH(CFLASH_BANK_A);
__CFLASH_BANK_B_BEGIN = ORIGIN(CFLASH_BANK_B);
__CFLASH_BANK_B_END   = ORIGIN(CFLASH_BANK_B) + LENGTH(CFLASH_BANK_B);
__DFLASH_BEGIN        = ORIGIN(DFLASH);
__DFLASH_END          = ORIGIN(DFLASH) + LENGTH(DFLASH);

PROVIDE(__gp = ORIGIN(LOCAL_RAM) + 0x8000);
PROVIDE(__tp = ORIGIN(CFLASH_BANK_A));
PROVIDE(__ep = ORIGIN(LOCAL_RAM));

SECTIONS
{
  /* Dedicated RH850/U2x Option Byte (OPBT0..OPBT7) region in CSA */
  .opbt : ALIGN(4)
  {
    KEEP(*(.opbt .option_bytes))
  } > OPBT_AREA

  /* Data Flash / EEPROM emulation region */
  .dflash : ALIGN(4)
  {
    KEEP(*(.dflash .dflash.*))
  } > DFLASH

  /* Optional inactive OTA Bank B payload placement */
  .cflash_bank_b : ALIGN(4)
  {
    KEEP(*(.cflash_bank_b .cflash_bank_b.*))
  } > CFLASH_BANK_B

  .vectortable 0x00000000 : ALIGN(512)
  {
    KEEP(*(.vectortable))
  } > CFLASH_BANK_A

  .eiint_table : ALIGN(512)
  {
    __EIINT_TABLE = .;
    KEEP(*(.eiint_table .eiint_table.*))
  } > CFLASH_BANK_A

  .text : ALIGN(4)
  {
    KEEP(*(.text._start))
    *(.text .text.*)
  } > CFLASH_BANK_A

  .rodata : ALIGN(4)
  {
    *(.rodata .rodata.*)
  } > CFLASH_BANK_A

  .init_array : ALIGN(4)
  {
    PROVIDE_HIDDEN(__init_array_start = .);
    PROVIDE_HIDDEN(___init_array_start = .);
    KEEP(*(SORT_BY_INIT_PRIORITY(.init_array.*) SORT_BY_INIT_PRIORITY(.ctors.*)))
    KEEP(*(.init_array .ctors))
    PROVIDE_HIDDEN(__init_array_end = .);
    PROVIDE_HIDDEN(___init_array_end = .);
  } > CFLASH_BANK_A

  .fini_array : ALIGN(4)
  {
    PROVIDE_HIDDEN(__fini_array_start = .);
    PROVIDE_HIDDEN(___fini_array_start = .);
    KEEP(*(SORT_BY_INIT_PRIORITY(.fini_array.*) SORT_BY_INIT_PRIORITY(.dtors.*)))
    KEEP(*(.fini_array .dtors))
    PROVIDE_HIDDEN(__fini_array_end = .);
    PROVIDE_HIDDEN(___fini_array_end = .);
  } > CFLASH_BANK_A

  .gcc_except_table : ALIGN(4)
  {
    KEEP(*(.gcc_except_table .gcc_except_table.*))
  } > CFLASH_BANK_A

  .eh_frame_hdr : ALIGN(4)
  {
    PROVIDE_HIDDEN(__eh_frame_hdr_start = .);
    PROVIDE_HIDDEN(___eh_frame_hdr_start = .);
    KEEP(*(.eh_frame_hdr))
    PROVIDE_HIDDEN(__eh_frame_hdr_end = .);
    PROVIDE_HIDDEN(___eh_frame_hdr_end = .);
  } > CFLASH_BANK_A

  .eh_frame : ALIGN(4)
  {
    PROVIDE_HIDDEN(__eh_frame_start = .);
    PROVIDE_HIDDEN(___eh_frame_start = .);
    KEEP(*(.eh_frame .eh_frame.*))
    LONG(0);
    PROVIDE_HIDDEN(__eh_frame_end = .);
    PROVIDE_HIDDEN(___eh_frame_end = .);
  } > CFLASH_BANK_A

  __llvm_prf_names : ALIGN(8)
  {
    PROVIDE(__start___llvm_prf_names = .);
    PROVIDE(___start___llvm_prf_names = .);
    KEEP(*(__llvm_prf_names))
    PROVIDE(__stop___llvm_prf_names = .);
    PROVIDE(___stop___llvm_prf_names = .);
  } > CFLASH_BANK_A

  __llvm_prf_data : ALIGN(8)
  {
    PROVIDE(__start___llvm_prf_data = .);
    PROVIDE(___start___llvm_prf_data = .);
    KEEP(*(__llvm_prf_data))
    PROVIDE(__stop___llvm_prf_data = .);
    PROVIDE(___stop___llvm_prf_data = .);
  } > CFLASH_BANK_A

  __llvm_prf_cnts (NOLOAD) : ALIGN(8)
  {
    PROVIDE(__start___llvm_prf_cnts = .);
    PROVIDE(___start___llvm_prf_cnts = .);
    KEEP(*(__llvm_prf_cnts))
    PROVIDE(__stop___llvm_prf_cnts = .);
    PROVIDE(___stop___llvm_prf_cnts = .);
  } > LOCAL_RAM

  __llvm_prf_bits (NOLOAD) : ALIGN(8)
  {
    PROVIDE(__start___llvm_prf_bits = .);
    PROVIDE(___start___llvm_prf_bits = .);
    KEEP(*(__llvm_prf_bits))
    PROVIDE(__stop___llvm_prf_bits = .);
    PROVIDE(___stop___llvm_prf_bits = .);
  } > LOCAL_RAM

  .tdata (NOLOAD) : ALIGN(4)
  {
    __TDATA_BEGIN = .;
    *(.tdata .tdata.*)
    . = ALIGN(4);
    __TDATA_END = .;
  } > LOCAL_RAM

  /* RAM-resident code (e.g. FACI Flash P/E routines) executed from LOCAL_RAM */
  .ram_code : ALIGN(4)
  {
    __RAM_CODE_BEGIN = .;
    *(.ram_code .ram_code.*)
    . = ALIGN(4);
    __RAM_CODE_END = .;
  } > LOCAL_RAM AT > CFLASH_BANK_A
  __RAM_CODE_LMA = LOADADDR(.ram_code);

  .data : ALIGN(4)
  {
    __DATA_BEGIN = .;
    *(.data .data.*)
    *(.sdata .sdata.*)
    . = ALIGN(4);
    __DATA_END = .;
  } > LOCAL_RAM AT > CFLASH_BANK_A
  __DATA_LMA = LOADADDR(.data);

  .bss (NOLOAD) : ALIGN(4)
  {
    __BSS_BEGIN = .;
    *(.bss .bss.*)
    *(.sbss .sbss.*)
    *(COMMON)
    . = ALIGN(4);
    __BSS_END = .;
  } > LOCAL_RAM

  .stack (NOLOAD) : ALIGN(8)
  {
    __STACK_END = .;
    PROVIDE(___STACK_END = .);
    . += __STACK_SIZE;
    . = ALIGN(8);
    __STACK_BEGIN = .;
    PROVIDE(___STACK_BEGIN = .);
  } > LOCAL_RAM

  /* Shared multi-PE Cluster RAM sections */
  .shared_data : ALIGN(4)
  {
    __SHARED_DATA_BEGIN = .;
    *(.shared_data .shared_data.*)
    . = ALIGN(4);
    __SHARED_DATA_END = .;
  } > CLUSTER_RAM AT > CFLASH_BANK_A
  __SHARED_DATA_LMA = LOADADDR(.shared_data);

  .shared_bss (NOLOAD) : ALIGN(4)
  {
    __SHARED_BSS_BEGIN = .;
    *(.shared_bss .shared_bss.*)
    . = ALIGN(4);
    __SHARED_BSS_END = .;
  } > CLUSTER_RAM

  .heap (NOLOAD) : ALIGN(8)
  {
    __HEAP_BEGIN = .;
    PROVIDE(___HEAP_BEGIN = .);
    . += __HEAP_SIZE;
    . = ALIGN(8);
    __HEAP_END = .;
    PROVIDE(___HEAP_END = .);
  } > CLUSTER_RAM

  /DISCARD/ :
  {
    *(.ARM.exidx*)
  }
}
