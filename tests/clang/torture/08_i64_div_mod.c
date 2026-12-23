#include <stdint.h>
__attribute__((noinline)) uint32_t mix64(uint64_t a, uint64_t b) {
  uint64_t q = a / b;
  uint64_t r = a % b;
  return (uint32_t)((q ^ (r << 5)) & 0x7FFFFFFFULL);
}
unsigned rust_main(void) {
  return mix64(0x0000001234567890ULL, 0x0000000000012345ULL);
}
