#include <stdint.h>

static volatile uint8_t reg8;
static volatile uint16_t reg16;
static volatile uint32_t reg32;

__attribute__((noinline)) static uint32_t mmio_seq(uint32_t seed) {
  reg8 = (uint8_t)(seed & 0xFFu);
  reg16 = (uint16_t)((seed >> 4) & 0xFFFFu);
  reg32 = seed;
  __asm__ volatile("" ::: "memory");
  uint32_t a = reg8;
  reg8 = (uint8_t)(a ^ 0xA5u);
  __asm__ volatile("" ::: "memory");
  uint32_t b = reg16;
  reg16 = (uint16_t)(b + 0x1234u);
  __asm__ volatile("" ::: "memory");
  uint32_t c = reg32;
  reg32 = (c << 3) ^ (c >> 5) ^ a;
  __asm__ volatile("" ::: "memory");
  return (uint32_t)reg8 + ((uint32_t)reg16 << 3) + reg32;
}

unsigned rust_main(void) {
  uint32_t acc = 0x13579BDFu;
  for (uint32_t i = 0; i < 8u; ++i) {
    acc = mmio_seq(acc ^ (i * 0x01010101u));
  }
  return acc;
}
