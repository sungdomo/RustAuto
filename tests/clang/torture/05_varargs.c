#include <stdarg.h>
#include <stdint.h>
__attribute__((noinline)) uint32_t vsum(uint32_t tag, int n, ...) {
  va_list ap;
  va_start(ap, n);
  uint32_t s = tag;
  for (int i = 0; i < n; ++i) s = s * 3u + va_arg(ap, uint32_t);
  va_end(ap);
  return s;
}
unsigned rust_main(void) { return vsum(7u, 5, 11u, 22u, 33u, 44u, 55u) & 0x7FFFFFFFu; }
