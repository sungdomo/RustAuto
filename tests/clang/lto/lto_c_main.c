#include <stdint.h>

typedef struct {
  uint32_t a;
  uint32_t b;
  uint32_t c;
} LtoPair;

extern uint32_t lto_mix_pair(LtoPair p, uint32_t (*cb)(uint32_t));
extern float lto_scale_sum(const float *vals, uint32_t n);

static uint32_t step_cb(uint32_t x) { return (x << 1) ^ (x >> 3) ^ 0x5Au; }

int main(void) {
  LtoPair p = {11u, 23u, 37u};
  uint32_t h = lto_mix_pair(p, step_cb);
  float vals[4] = {2.0f, 4.0f, 6.0f, 8.0f};
  uint32_t s = (uint32_t)(int)lto_scale_sum(vals, 4u);
  return (int)(((h ^ s) % 120u) + 3u);
}
