#include <stdarg.h>
#include <stdint.h>

struct Pair {
  uint32_t a;
  uint32_t b;
};

struct Big {
  uint32_t w[6];
};

struct Flags {
  uint32_t lo : 5;
  uint32_t mid : 11;
  uint32_t hi : 16;
};

__attribute__((section(".sdata"))) uint32_t sda_counter = 100u;

static uint32_t g_atomic = 10u;

uint32_t c_sda_bump(uint32_t d) {
  sda_counter += d;
  return sda_counter;
}

uint32_t c_pair_sum(struct Pair p) { return p.a + p.b; }

struct Pair c_pair_make(uint32_t x) {
  struct Pair p = {x, x + 7u};
  return p;
}

uint32_t c_big_sum(struct Big b) {
  uint32_t s = 0;
  for (int i = 0; i < 6; ++i) s += b.w[i];
  return s;
}

struct Big c_big_make(uint32_t seed) {
  struct Big b;
  for (int i = 0; i < 6; ++i) b.w[i] = seed + (uint32_t)(i * 11);
  return b;
}

uint32_t c_bitfield_pack(uint32_t lo, uint32_t mid, uint32_t hi) {
  struct Flags f;
  f.lo = lo;
  f.mid = mid;
  f.hi = hi;
  return ((uint32_t)f.hi << 16) | ((uint32_t)f.mid << 5) | (uint32_t)f.lo;
}

uint64_t c_u64_mix(uint64_t a, uint64_t b) {
  return (a + b) ^ (a << 3);
}

float c_f32_mac(float a, float b, float c) { return a * b + c; }
double c_f64_mac(double a, double b, double c) { return a * b + c; }

uint32_t c_atomic_inc(uint32_t delta) {
  return __atomic_fetch_add(&g_atomic, delta, __ATOMIC_SEQ_CST);
}

uint32_t c_vararg_sum(int n, ...) {
  va_list ap;
  va_start(ap, n);
  uint32_t total = 0;
  for (int i = 0; i < n; ++i) total += va_arg(ap, uint32_t);
  va_end(ap);
  return total;
}

uint32_t c_switch_fsm(uint32_t s) {
  switch (s & 7u) {
  case 0: return 11u;
  case 1: return 22u;
  case 2: return 33u;
  case 3: return 44u;
  case 4: return 55u;
  default: return 99u;
  }
}
