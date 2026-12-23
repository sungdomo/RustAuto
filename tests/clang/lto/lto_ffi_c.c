#include <stdint.h>

typedef struct {
  int32_t x;
  int32_t y;
} LtoVec;

uint32_t c_lto_kernel(LtoVec v, uint32_t salt) {
  uint32_t h = (uint32_t)(v.x * 19 + v.y * 7) ^ salt;
  for (uint32_t i = 0; i < 4u; ++i)
    h = (h << 3) ^ (h >> 2) ^ (i + 11u);
  return h;
}
