#include <stdint.h>

static const uint32_t ro_lut[8] = {
  0x10203040u, 0x50607080u, 0x90A0B0C0u, 0xD0E0F001u,
  0x11223344u, 0x55667788u, 0x99AABBCCu, 0xFFEEDDCCu
};
static uint32_t rw_data[4] = { 10u, 20u, 30u, 40u };
static uint32_t zero_bss[6];
static uint32_t *const rw_ptr = &rw_data[2];

__attribute__((noinline)) static uint32_t next_state(uint32_t x) {
  static uint32_t counter = 0x1357u;
  counter = counter * 1103515245u + 12345u;
  return counter ^ x;
}

unsigned rust_main(void) {
  for (unsigned i = 0; i < 6u; ++i) {
    zero_bss[i] += ro_lut[i] ^ rw_data[i & 3u];
  }
  *rw_ptr += 0x55u;
  uint32_t acc = 0;
  for (unsigned i = 0; i < 8u; ++i) {
    uint32_t v = ro_lut[i] + zero_bss[i % 6u];
    acc = next_state(acc + v);
  }
  return acc ^ rw_data[2];
}
