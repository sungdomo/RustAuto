#include <stdint.h>
__attribute__((noinline)) uint32_t dot(const uint32_t *a, const uint32_t *b, int n) {
  uint32_t s = 0;
  for (int i = 0; i < n; ++i) s += a[i] * b[n - 1 - i];
  return s;
}
unsigned rust_main(void) {
  uint32_t a[8], b[8];
  for (uint32_t i = 0; i < 8; ++i) { a[i] = i + 3u; b[i] = i * 2u + 1u; }
  return dot(a, b, 8);
}
