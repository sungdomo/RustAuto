#include <stdint.h>

__attribute__((noinline)) static uint32_t f32_bits(float f) {
  union { float f; uint32_t u; } u;
  u.f = f;
  return u.u;
}

__attribute__((noinline)) static float bits_f32(uint32_t x) {
  union { uint32_t u; float f; } u;
  u.u = x;
  return u.f;
}

__attribute__((noinline)) static uint32_t f32_cmp_mask(float a, float b) {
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
  float neg_zero = bits_f32(0x80000000u);
  float pos_zero = 0.0f;
  float nan_val = bits_f32(0x7FC00000u);
  float a = 3.25f;
  float b = -1.5f;

  uint32_t acc = 0;
  acc = acc * 31u + f32_cmp_mask(neg_zero, pos_zero);
  acc = acc * 31u + f32_cmp_mask(nan_val, a);
  acc = acc * 31u + f32_cmp_mask(nan_val, nan_val);
  acc = acc * 31u + f32_cmp_mask(a, b);
  acc = acc * 31u + f32_cmp_mask(b, a);

  float c = (a * b) + (a / 2.0f) - (b * 0.25f);
  acc ^= f32_bits(c);

  int32_t si = (int32_t)(-12345);
  uint32_t ui = 54321u;
  int64_t s64 = -987654321LL;
  uint64_t u64 = 1234567890ULL;
  float from_si = (float)si;
  float from_ui = (float)ui;
  float from_s64 = (float)s64;
  float from_u64 = (float)u64;
  acc ^= (uint32_t)(int32_t)from_si;
  acc ^= (uint32_t)from_ui;
  acc ^= (uint32_t)(int32_t)(from_s64 * 0.0001f);
  acc ^= (uint32_t)(from_u64 * 0.0001f);
  return acc;
}
