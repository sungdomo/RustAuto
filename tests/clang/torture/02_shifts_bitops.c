#include <stdint.h>
unsigned rust_main(void) {
  uint32_t x = 0xA55AA55Au;
  int32_t y = -123456789;
  uint32_t acc = 0;
  for (unsigned s = 1; s < 31; ++s) {
    acc ^= (x << s) | (x >> (32u - s));
    acc += (uint32_t)(y >> (s & 15u));
  }
  return acc & 0x7FFFFFFFu;
}
