#include <stdint.h>
typedef struct { uint32_t v[5]; } S5;
__attribute__((noinline)) S5 make_s5(uint32_t seed) {
  S5 s;
  for (int i = 0; i < 5; ++i) s.v[i] = seed + (uint32_t)(i * 17);
  return s;
}
__attribute__((noinline)) uint32_t sum_s5(S5 s) {
  return s.v[0] + s.v[1] * 2u + s.v[2] * 3u + s.v[3] * 4u + s.v[4] * 5u;
}
unsigned rust_main(void) { return sum_s5(make_s5(13u)); }
