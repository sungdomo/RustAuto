#include <stdint.h>

/* Compiled without -fstack-size-section to exercise disassembly fallback. */
__attribute__((noinline)) uint32_t disasm_leaf(uint32_t x) {
  volatile uint32_t tmp[12];
  tmp[0] = x ^ 0x55AAu;
  tmp[11] = x + 3u;
  return tmp[0] + tmp[11];
}
