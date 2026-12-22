MEMORY
{
  NEAR (rx) : ORIGIN = 0x00000000, LENGTH = 64K
  FAR  (rx) : ORIGIN = 0x00400000, LENGTH = 64K
}
ENTRY(_start)
SECTIONS
{
  .text.near : { KEEP(*(.text.near)) } > NEAR
  .text.far  : { KEEP(*(.text.far)) } > FAR
}
