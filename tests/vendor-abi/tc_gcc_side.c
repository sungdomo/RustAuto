#include <stdarg.h>
#include <stdint.h>

typedef struct {
  uint32_t a;
  uint32_t b;
} Pair;

typedef struct {
  const int32_t *p;
  int32_t n;
} MixedPI;

typedef struct {
  const int32_t *a;
  const int32_t *b;
} TwoPtr;

typedef struct {
  uint32_t w[4];
} Big;

extern uint32_t rust_abi_cb(uint32_t x, uint32_t y, const uint32_t *ptr);
extern uint32_t clang_abi_cb(uint32_t a, uint32_t b, uint32_t c, uint32_t d,
                             uint32_t e, uint32_t f);

const uint32_t *tc_gcc_mix(const uint32_t *p0, int32_t x1, const uint32_t *p2,
                           int64_t y3, int32_t x4) {
  uint32_t acc = *p0 + *p2 + (uint32_t)x1 + (uint32_t)y3 +
                 (uint32_t)(y3 >> 32) + (uint32_t)x4;
  return p0 + (acc & 3u);
}

Pair tc_gcc_make_pair(uint32_t a, uint32_t b) {
  Pair p = {a + 11u, b + 23u};
  return p;
}

uint32_t tc_gcc_sum_pair(Pair p) { return p.a * 3u + p.b; }

MixedPI tc_gcc_make_mixed(const int32_t *p, int32_t n) {
  MixedPI m = {p, n + 7};
  return m;
}

int32_t tc_gcc_eval_mixed(MixedPI m) { return m.p ? (*m.p + m.n) : m.n; }

TwoPtr tc_gcc_make_twoptr(const int32_t *a, const int32_t *b) {
  TwoPtr t = {b, a};
  return t;
}

int32_t tc_gcc_sum_twoptr(TwoPtr t) {
  return (t.a ? *t.a * 2 : 0) + (t.b ? *t.b : 0);
}

Big tc_gcc_make_big(uint32_t seed) {
  Big b = {{seed, seed + 10u, seed + 20u, seed + 30u}};
  return b;
}

uint32_t tc_gcc_sum_big(Big b) {
  return b.w[0] + b.w[1] + b.w[2] + b.w[3];
}

int64_t tc_gcc_add_i64(int64_t a, int64_t b) { return a + b; }

float tc_gcc_add_f32(float a, float b) { return a + b; }

double tc_gcc_add_f64(double a, double b) { return a + b; }

uint32_t tc_gcc_many_args(uint32_t a, uint32_t b, uint32_t c, uint32_t d,
                          uint32_t e, uint32_t f) {
  return a + b * 2u + c * 3u + d * 4u + e * 5u + f * 6u;
}

uint32_t tc_gcc_vararg_sum(uint32_t n, ...) {
  va_list ap;
  va_start(ap, n);
  uint32_t s = 0;
  for (uint32_t i = 0; i < n; ++i) {
    s += va_arg(ap, uint32_t);
  }
  va_end(ap);
  return s;
}

uint32_t tc_gcc_chain(uint32_t x, uint32_t y, const uint32_t *p) {
  uint32_t r = rust_abi_cb(x + 1u, y + 2u, p);
  uint32_t c = clang_abi_cb(r, x, y, 4u, 5u, 6u);
  return r + c;
}
