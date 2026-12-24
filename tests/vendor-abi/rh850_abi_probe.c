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

/* Compatible subset across CC-RH V2.08.00 and RustAuto ELF-EABI */
uint32_t rh_scalars(uint32_t a, uint32_t b, uint32_t c, uint32_t d) {
  return a + b + c + d;
}

uint32_t rh_many_args(uint32_t a, uint32_t b, uint32_t c, uint32_t d,
                      uint32_t e, uint32_t f) {
  return a + b + c + d + e + f;
}

float rh_add_f32(float a, float b) { return a + b; }

double rh_add_f64(double a, double b) { return a + b; }

uint32_t rh_sum_pair(Pair p) { return p.a + p.b; }

int32_t rh_eval_mixed(MixedPI m) { return m.p ? (*m.p + m.n) : m.n; }

/* Documented CC-RH vs ELF-EABI divergence probes */
int64_t rh_delta_i32_i64(int32_t a, int64_t b) { return (int64_t)a + b; }

Pair rh_delta_make_pair(uint32_t a, uint32_t b) {
  Pair p = {a + 3u, b + 5u};
  return p;
}

uint32_t rh_delta_vararg_sum(uint32_t n, ...) {
  va_list ap;
  va_start(ap, n);
  uint32_t s = 0;
  for (uint32_t i = 0; i < n; ++i) {
    s += va_arg(ap, uint32_t);
  }
  va_end(ap);
  return s;
}
