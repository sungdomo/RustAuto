#include <math.h>
#include <stdint.h>

static uint32_t f32_to_u32(float x) {
  union { float f; uint32_t u; } u = { x };
  return u.u;
}
static float u32_to_f32(uint32_t x) {
  union { uint32_t u; float f; } u = { x };
  return u.f;
}
static uint64_t f64_to_u64(double x) {
  union { double d; uint64_t u; } u = { x };
  return u.u;
}
static double u64_to_f64(uint64_t x) {
  union { uint64_t u; double d; } u = { x };
  return u.d;
}

float fabsf(float x) { return u32_to_f32(f32_to_u32(x) & 0x7FFFFFFFu); }
double fabs(double x) { return u64_to_f64(f64_to_u64(x) & 0x7FFFFFFFFFFFFFFFULL); }

float copysignf(float x, float y) {
  return u32_to_f32((f32_to_u32(x) & 0x7FFFFFFFu) | (f32_to_u32(y) & 0x80000000u));
}

double copysign(double x, double y) {
  return u64_to_f64((f64_to_u64(x) & 0x7FFFFFFFFFFFFFFFULL) |
                    (f64_to_u64(y) & 0x8000000000000000ULL));
}

float truncf(float x) {
  uint32_t bits = f32_to_u32(x);
  int exp = (int)((bits >> 23) & 0xFFu) - 127;
  if (exp < 0)
    return copysignf(0.0f, x);
  if (exp >= 23)
    return x;
  uint32_t mask = 0x7FFFFFu >> exp;
  return u32_to_f32(bits & ~mask);
}

double trunc(double x) {
  uint64_t bits = f64_to_u64(x);
  int exp = (int)((bits >> 52) & 0x7FFu) - 1023;
  if (exp < 0)
    return copysign(0.0, x);
  if (exp >= 52)
    return x;
  uint64_t mask = 0x000FFFFFFFFFFFFFULL >> exp;
  return u64_to_f64(bits & ~mask);
}

float floorf(float x) {
  float t = truncf(x);
  return (x < t) ? (t - 1.0f) : t;
}

double floor(double x) {
  double t = trunc(x);
  return (x < t) ? (t - 1.0) : t;
}

float ceilf(float x) {
  float t = truncf(x);
  return (x > t) ? (t + 1.0f) : t;
}

double ceil(double x) {
  double t = trunc(x);
  return (x > t) ? (t + 1.0) : t;
}

float roundf(float x) {
  return (x >= 0.0f) ? floorf(x + 0.5f) : ceilf(x - 0.5f);
}

double round(double x) {
  return (x >= 0.0) ? floor(x + 0.5) : ceil(x - 0.5);
}

float fminf(float x, float y) {
  if (x != x) return y;
  if (y != y) return x;
  return (x < y) ? x : y;
}

double fmin(double x, double y) {
  if (x != x) return y;
  if (y != y) return x;
  return (x < y) ? x : y;
}

float fmaxf(float x, float y) {
  if (x != x) return y;
  if (y != y) return x;
  return (x > y) ? x : y;
}

double fmax(double x, double y) {
  if (x != x) return y;
  if (y != y) return x;
  return (x > y) ? x : y;
}

float fmaf(float x, float y, float z) { return (float)((double)x * (double)y + (double)z); }
double fma(double x, double y, double z) { return x * y + z; }

float sqrtf(float x) {
  if (x != x || x < 0.0f)
    return NAN;
  if (x == 0.0f || x == INFINITY)
    return x;
  double d = (double)x;
  uint64_t b = f64_to_u64(d);
  double g = u64_to_f64((b >> 1) + 0x1FF8000000000000ULL);
  for (int i = 0; i < 6; ++i)
    g = 0.5 * (g + d / g);
  return (float)g;
}

double sqrt(double x) {
  if (x != x || x < 0.0)
    return (double)NAN;
  if (x == 0.0 || x == (double)INFINITY)
    return x;
  uint64_t b = f64_to_u64(x);
  double g = u64_to_f64((b >> 1) + 0x1FF8000000000000ULL);
  for (int i = 0; i < 8; ++i)
    g = 0.5 * (g + x / g);
  return g;
}

static double reduce_pi(double x) {
  const double two_pi = 6.283185307179586476925286766559;
  double q = floor(x / two_pi + 0.5);
  return x - q * two_pi;
}

double sin(double x) {
  if (x != x)
    return x;
  x = reduce_pi(x);
  double x2 = x * x;
  double term = x;
  double sum = x;
  for (int i = 1; i <= 11; ++i) {
    term *= -x2 / (double)((2 * i) * (2 * i + 1));
    sum += term;
  }
  return sum;
}

double cos(double x) {
  if (x != x)
    return x;
  x = reduce_pi(x);
  double x2 = x * x;
  double term = 1.0;
  double sum = 1.0;
  for (int i = 1; i <= 11; ++i) {
    term *= -x2 / (double)((2 * i - 1) * (2 * i));
    sum += term;
  }
  return sum;
}

float sinf(float x) { return (float)sin((double)x); }
float cosf(float x) { return (float)cos((double)x); }
