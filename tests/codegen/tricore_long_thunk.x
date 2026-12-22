MEMORY
{
  NEAR (rx) : ORIGIN = 0x70100000, LENGTH = 64K
  FAR  (rx) : ORIGIN = 0x72000000, LENGTH = 64K
}
ENTRY(_start)
SECTIONS
{
  .text.near : { KEEP(*(.text.near)) } > NEAR
  .text.far  : { KEEP(*(.text.far)) } > FAR
}
