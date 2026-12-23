#include <stdint.h>
__attribute__((noinline)) uint32_t ack_small(uint32_t m, uint32_t n) {
  if (m == 0) return n + 1;
  if (n == 0) return ack_small(m - 1, 1);
  return ack_small(m - 1, ack_small(m, n - 1));
}
unsigned rust_main(void) { return ack_small(3, 1); } // 13 (fits 30-frame QEMU CSA pool)
