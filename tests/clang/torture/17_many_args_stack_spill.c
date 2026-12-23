#include <stdint.h>

struct Pair { uint32_t lo, hi; };

__attribute__((noinline)) static uint32_t many_args(
    int8_t a, uint16_t b, uint32_t c, int64_t d, float e,
    const uint32_t *ptr, struct Pair p, uint8_t h, int16_t i, uint32_t j, int64_t k) {
  uint32_t res = (uint32_t)(int32_t)a + (uint32_t)b * 3u + c;
  res ^= (uint32_t)(d & 0xFFFFFFFFLL) + (uint32_t)((uint64_t)d >> 32);
  res += (uint32_t)(int32_t)e;
  res ^= ptr[0] + ptr[1];
  res += p.lo * 5u + p.hi * 7u;
  res ^= (uint32_t)h * 11u + (uint32_t)(int32_t)i * 13u + j;
  res += (uint32_t)((uint64_t)k ^ ((uint64_t)k >> 32));
  return res;
}

unsigned rust_main(void) {
  uint32_t arr[4] = { 0x1111u, 0x2222u, 0x3333u, 0x4444u };
  struct Pair p = { 0x10203u, 0x40506u };
  uint32_t acc = 0;
  for (int t = 0; t < 4; ++t) {
    acc = acc * 37u + many_args(
        (int8_t)(-5 - t), (uint16_t)(1000 + t * 17), 0x12340000u + (uint32_t)t,
        0x0102030405060708LL + t * 99, 12.5f + (float)t,
        &arr[t & 1], p, (uint8_t)(200 + t), (int16_t)(-300 + t * 5),
        0xABCD0001u + (uint32_t)t, -0x00112233445566LL + t);
  }
  return acc;
}
