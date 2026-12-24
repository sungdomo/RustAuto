#include <stdint.h>

extern uint32_t disasm_leaf(uint32_t x);

volatile uint32_t (*g_cb)(uint32_t);

__attribute__((noinline)) uint32_t cb_target(uint32_t x) {
  volatile uint32_t scratch[12];
  scratch[x & 7u] = x + 7u;
  return scratch[x & 7u];
}

__attribute__((noinline)) static uint32_t leaf_work(uint32_t x) {
  volatile uint32_t buf[16];
  buf[x & 15u] = x ^ 0xA5A5u;
  return buf[x & 15u] + 1u;
}

__attribute__((noinline)) static uint32_t mid_stage(uint32_t x) {
  volatile uint32_t scratch[32];
  scratch[0] = leaf_work(x);
  scratch[31] = leaf_work(x + 1u);
  return scratch[0] + scratch[31];
}

uint32_t isr_low(void) {
  volatile uint32_t loc[8];
  loc[0] = g_cb ? g_cb(5u) : 0u;
  return loc[0] + disasm_leaf(2u);
}

uint32_t isr_fast(void) {
  volatile uint32_t loc[4];
  loc[0] = disasm_leaf(9u);
  return loc[0];
}

uint32_t rust_main(void) {
  volatile uint32_t frame[8];
  frame[0] = mid_stage(3u);
  return frame[0];
}
