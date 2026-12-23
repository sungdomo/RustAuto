#include <stdarg.h>
#include <stdint.h>

typedef struct {
  uint32_t a;
  uint32_t b;
} Pair;

typedef struct {
  uint32_t w[4];
} Big;

extern uint32_t rust_callback(uint32_t x, uint32_t y);

uint32_t c_sum_pair(Pair p) {
  return rust_callback(p.a, p.b);
}

Pair c_make_pair(uint32_t a, uint32_t b) {
  Pair p = {a + 3u, b + 5u};
  return p;
}

uint32_t c_sum_big(Big b) {
  return b.w[0] + b.w[1] + b.w[2] + b.w[3];
}

Big c_make_big(uint32_t seed) {
  Big b = {seed, seed + 10u, seed + 20u, seed + 30u};
  return b;
}

uint32_t c_vararg_sum(uint32_t n, ...) {
  va_list ap;
  va_start(ap, n);
  uint32_t s = 0;
  for (uint32_t i = 0; i < n; ++i) s += va_arg(ap, uint32_t);
  va_end(ap);
  return s;
}

float c_add_f32(float a, float b) {
  return a + b;
}

typedef struct {
  const int32_t *p;
  int32_t n;
} MixedPI;

typedef struct {
  const int32_t *a;
  const int32_t *b;
} TwoPtr;

int32_t c_mixed_pi_eval(MixedPI m) {
  return m.p ? (*m.p + m.n) : m.n;
}

int32_t c_two_ptr_sum(TwoPtr t) {
  return (t.a ? *t.a : 0) + (t.b ? *t.b : 0);
}
