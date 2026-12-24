#include <stdint.h>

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

uint32_t rust_main(void) {
  volatile uint32_t frame[8];
  frame[0] = mid_stage(3u);
  return frame[0];
}
