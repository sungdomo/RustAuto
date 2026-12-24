#include <stddef.h>
#include <stdint.h>

typedef struct {
  uint32_t w[4];
} Big;

extern const uint32_t *tc_gcc_mix(const uint32_t *p0, int32_t x1,
                                  const uint32_t *p2, int64_t y3, int32_t x4);
extern Big tc_gcc_make_big(uint32_t seed);
extern uint32_t tc_gcc_sum_big(Big b);

void *memcpy(void *dst, const void *src, size_t n) {
  unsigned char *d = (unsigned char *)dst;
  const unsigned char *s = (const unsigned char *)src;
  while (n-- > 0) {
    *d++ = *s++;
  }
  return dst;
}

void *memset(void *dst, int c, size_t n) {
  unsigned char *d = (unsigned char *)dst;
  while (n-- > 0) {
    *d++ = (unsigned char)c;
  }
  return dst;
}

uint32_t clang_abi_cb(uint32_t a, uint32_t b, uint32_t c, uint32_t d,
                      uint32_t e, uint32_t f) {
  const uint32_t arr[4] = {1u, 2u, 3u, 4u};
  const uint32_t *p = tc_gcc_mix(arr, 1, arr + 1, 0x0000000100000002LL, 3);
  Big big = tc_gcc_make_big(10u);
  return (a ^ b) + c + d + e + f + *p + tc_gcc_sum_big(big);
}
