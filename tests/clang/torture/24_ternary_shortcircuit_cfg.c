#include <stdint.h>

__attribute__((noinline)) static uint32_t cfg_work(uint32_t x, uint32_t y) {
  uint32_t state = 0;
  uint32_t out = 0x12345678u;
  for (uint32_t step = 0; step < 24u; ++step) {
    uint32_t v = (x ^ (step * 17u)) + y;
    if ((v & 1u) && ((v & 6u) == 2u || (v & 8u) != 0u)) {
      out += (v > 100u) ? (v >> 2) : (v << 1);
      state = 1u;
      goto next_iter;
    }
    if ((step % 5u) == 0u) {
      out ^= 0x55AA55AAu;
      continue;
    }
    switch (state) {
      case 0u:
        out = (out << 3) ^ v;
        state = (v & 3u);
        break;
      case 1u:
        out = (out >> 1) + (v * 3u);
        state = ((v & 1u) ? 2u : 0u);
        break;
      case 2u:
        out ^= (v << 4) - v;
        state = 3u;
        break;
      default:
        out += v ^ 0xA5A5u;
        state = 0u;
        if (out == 0u) break;
        break;
    }
  next_iter:
    x = (x * 5u) + 1u;
    y ^= (out >> 7);
  }
  return out ^ state;
}

unsigned rust_main(void) {
  return cfg_work(0x0F1E2D3Cu, 0x4B5A6978u) ^ cfg_work(0x11u, 0x99u);
}
