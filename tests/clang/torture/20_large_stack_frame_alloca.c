#include <stdint.h>

__attribute__((noinline)) static uint32_t vla_work(unsigned n, uint32_t seed) {
  uint32_t fixed[140];
  for (unsigned i = 0; i < 140u; ++i) {
    fixed[i] = seed + i * 2654435761u;
  }
  uint32_t vla[n];
  for (unsigned i = 0; i < n; ++i) {
    vla[i] = fixed[(i * 7u) % 140u] ^ (fixed[(139u - i) % 140u] >> 3);
  }
  uint32_t acc = 0;
  for (unsigned i = 0; i < n; ++i) {
    acc = (acc << 3) ^ (acc >> 5) ^ vla[i];
  }
  return acc ^ fixed[n & 127u] ^ fixed[139];
}

unsigned rust_main(void) {
  volatile unsigned n1 = 19u;
  volatile unsigned n2 = 37u;
  return vla_work(n1, 0x12345678u) ^ vla_work(n2, 0xCAFEBABEu);
}
