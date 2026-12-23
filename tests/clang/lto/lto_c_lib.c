#include <stdint.h>

typedef struct {
  uint32_t a;
  uint32_t b;
  uint32_t c;
} LtoPair;

uint32_t lto_mix_pair(LtoPair p, uint32_t (*cb)(uint32_t)) {
  uint32_t h = 2166136261u;
  uint32_t v = p.a * 13u + p.b * 7u + p.c;
  for (uint32_t i = 0; i < 6u; ++i) {
    v = cb ? cb(v + i) : (v + i);
    h = (h ^ v) * 16777619u;
  }
  return h;
}

float lto_scale_sum(const float *vals, uint32_t n) {
  float s = 0.0f;
  for (uint32_t i = 0; i < n; ++i)
    s += vals[i] * 1.5f;
  return s;
}
