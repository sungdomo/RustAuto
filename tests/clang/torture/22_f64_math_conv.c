#include <stdint.h>

__attribute__((noinline)) static uint64_t f64_bits(double d) {
  union { double d; uint64_t u; } u;
  u.d = d;
  return u.u;
}

__attribute__((noinline)) static double bits_f64(uint64_t x) {
  union { uint64_t u; double d; } u;
  u.u = x;
  return u.d;
}

__attribute__((noinline)) static uint32_t f64_cmp_mask(double a, double b) {
  uint32_t m = 0;
  if (a == b) m |= 1u;
  if (a != b) m |= 2u;
  if (a < b) m |= 4u;
  if (a <= b) m |= 8u;
  if (a > b) m |= 16u;
  if (a >= b) m |= 32u;
  return m;
}

unsigned rust_main(void) {
  double neg_zero = bits_f64(0x8000000000000000ULL);
  double nan_val = bits_f64(0x7FF8000000000000ULL);
  double a = 12.75;
  double b = -3.125;
  double c = (a * b) + (a / 4.0) - (double)(float)b;

  uint32_t acc = 0;
  acc = acc * 37u + f64_cmp_mask(neg_zero, 0.0);
  acc = acc * 37u + f64_cmp_mask(nan_val, a);
  acc = acc * 37u + f64_cmp_mask(nan_val, nan_val);
  acc = acc * 37u + f64_cmp_mask(a, b);
  acc = acc * 37u + f64_cmp_mask((double)(float)a, a);

  uint64_t cb = f64_bits(c);
  acc ^= (uint32_t)(cb ^ (cb >> 32));

  int32_t si = -45678;
  uint32_t ui = 3000000123u;
  int64_t s64 = -1234567890123LL;
  uint64_t u64 = 987654321098ULL;
  acc ^= (uint32_t)(int32_t)((double)si * 0.5);
  acc ^= (uint32_t)((double)ui * 0.25);
  acc ^= (uint32_t)(int32_t)((double)s64 * 0.000001);
  acc ^= (uint32_t)((double)u64 * 0.000001);
  return acc;
}
