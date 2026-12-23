#include <stdint.h>

__attribute__((noinline)) static uint64_t mix64(uint64_t a, uint64_t b, unsigned s) {
  uint64_t p = a * b;
  uint64_t l = p << s;
  uint64_t r = p >> s;
  int64_t sa = (int64_t)(a ^ 0xF000000000000000ULL);
  uint64_t ar = (uint64_t)(sa >> s);
  return (p ^ l) + (r ^ ar);
}

__attribute__((noinline)) static uint32_t cmp64(int64_t a, int64_t b) {
  uint32_t m = 0;
  if (a < b) m |= 1u;
  if (a <= b) m |= 2u;
  if (a > b) m |= 4u;
  if (a >= b) m |= 8u;
  if (a == b) m |= 16u;
  if ((uint64_t)a < (uint64_t)b) m |= 32u;
  if ((uint64_t)a > (uint64_t)b) m |= 64u;
  return m;
}

unsigned rust_main(void) {
  static const unsigned shifts[] = { 0u, 1u, 7u, 31u, 32u, 33u, 48u, 63u };
  static const uint64_t vals[] = {
    0ULL, 1ULL, 0xFFFFFFFFULL, 0x100000000ULL,
    0x0123456789ABCDEFULL, 0x8000000000000001ULL, 0xFFFFFFFFFFFFFFFFULL
  };
  uint64_t acc = 0xDEADBEEFCAFEBABEULL;
  for (unsigned i = 0; i < 7; ++i) {
    for (unsigned j = 0; j < 7; ++j) {
      unsigned s = shifts[(i + j) & 7u];
      acc ^= mix64(vals[i] + 3ULL, vals[j] + 5ULL, s);
      acc = (acc * 6364136223846793005ULL) + 1442695040888963407ULL;
      acc ^= (uint64_t)cmp64((int64_t)vals[i], (int64_t)vals[j]);
    }
  }
  return (uint32_t)(acc ^ (acc >> 32));
}
