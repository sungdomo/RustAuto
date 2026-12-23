#include <stdint.h>
unsigned rust_main(void) {
  uint32_t a = 0x12345678u, b = 0xFEDCBA98u, c = 0;
  for (uint32_t i = 0; i < 32; ++i) {
    a = a * 1664525u + 1013904223u;
    b = b - (a >> 3) + i;
    c += (a ^ b);
  }
  return c & 0x7FFFFFFFu;
}
